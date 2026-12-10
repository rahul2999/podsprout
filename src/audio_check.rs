//! Streaming checks on the exact audio being staged for import.
use crate::media::AudioInfo;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

const IMBALANCE_DB: f64 = 6.0;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ChannelCheck {
    Unavailable,
    Mono,
    Silent,
    SilentLeft,
    SilentRight,
    Stereo {
        left_rms_dbfs: f64,
        right_rms_dbfs: f64,
        difference_db: f64,
        imbalanced: bool,
    },
}

impl fmt::Display for ChannelCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => {
                f.write_str("Channel check skipped. Install FFmpeg to measure channel levels.")
            }
            Self::Mono => f.write_str("Mono audio"),
            Self::Silent => f.write_str("Warning: the audio is silent"),
            Self::SilentLeft => f.write_str("Warning: the left channel is silent"),
            Self::SilentRight => f.write_str("Warning: the right channel is silent"),
            Self::Stereo {
                left_rms_dbfs,
                right_rms_dbfs,
                difference_db,
                imbalanced,
            } => {
                if *imbalanced {
                    let quieter = if left_rms_dbfs < right_rms_dbfs {
                        "left"
                    } else {
                        "right"
                    };
                    write!(
                        f,
                        "Warning: the {quieter} channel averages {difference_db:.1} dB quieter"
                    )
                } else {
                    write!(
                        f,
                        "Stereo channels checked ({difference_db:.1} dB average difference)"
                    )
                }
            }
        }
    }
}

const WINDOW_MS: u64 = 100;
const SILENCE_POWER: f64 = 3.162_277_66e-6; // -55 dBFS
const DROPOUT_POWER: f64 = 1e-5; // -50 dBFS
const ACTIVE_POWER: f64 = 1e-4; // -40 dBFS
const DROPOUT_RATIO: f64 = 251.188_643_15; // 24 dB power ratio
const NEAR_FULL_SCALE: f32 = 0.999;
const REPEATED_PEAKS: u64 = 10;

#[derive(Debug, Deserialize, Serialize)]
pub struct AudioChecks {
    pub decoded_duration_ms: u64,
    pub findings: Vec<AudioFinding>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DurationReference {
    AudioMetadata,
    VideoMetadata,
}

impl fmt::Display for DurationReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AudioMetadata => f.write_str("audio metadata"),
            Self::VideoMetadata => f.write_str("video metadata"),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Left => "left",
            Self::Right => "right",
        })
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AudioFinding {
    ChannelDropout {
        channel: Side,
        start_ms: u64,
        end_ms: u64,
    },
    SilentGap {
        start_ms: u64,
        end_ms: u64,
    },
    DurationMismatch {
        decoded_ms: u64,
        expected_ms: u64,
        reference: DurationReference,
    },
    PossibleClipping {
        near_full_scale_samples: u64,
        peak_dbfs: f64,
    },
}

impl fmt::Display for AudioFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChannelDropout {
                channel,
                start_ms,
                end_ms,
            } => write!(
                f,
                "Possible {channel} channel dropout from {} to {}",
                timestamp(*start_ms),
                timestamp(*end_ms)
            ),
            Self::SilentGap { start_ms, end_ms } => write!(
                f,
                "Silent gap from {} to {}",
                timestamp(*start_ms),
                timestamp(*end_ms)
            ),
            Self::DurationMismatch {
                decoded_ms,
                expected_ms,
                reference,
            } => write!(
                f,
                "Decoded audio runs for {}, {} gives {}",
                timestamp(*decoded_ms),
                reference,
                timestamp(*expected_ms)
            ),
            Self::PossibleClipping {
                near_full_scale_samples,
                peak_dbfs,
            } => write!(
                f,
                "Possible clipping ({near_full_scale_samples} near-full-scale samples, peak {peak_dbfs:+.1} dBFS)"
            ),
        }
    }
}

fn timestamp(ms: u64) -> String {
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Silence,
    LeftDropout,
    RightDropout,
}

impl Region {
    fn detect(power: &[f64]) -> Option<Self> {
        if power.iter().all(|level| *level <= SILENCE_POWER) {
            return Some(Self::Silence);
        }
        let &[left, right] = power else {
            return None;
        };
        if left <= DROPOUT_POWER && right >= ACTIVE_POWER && right >= left * DROPOUT_RATIO {
            Some(Self::LeftDropout)
        } else if right <= DROPOUT_POWER && left >= ACTIVE_POWER && left >= right * DROPOUT_RATIO {
            Some(Self::RightDropout)
        } else {
            None
        }
    }

    fn finding(self, start_ms: u64, end_ms: u64) -> Option<AudioFinding> {
        let duration = end_ms - start_ms;
        match self {
            Self::Silence if duration >= 2000 => Some(AudioFinding::SilentGap { start_ms, end_ms }),
            Self::LeftDropout | Self::RightDropout if duration >= 500 => {
                let channel = if self == Self::LeftDropout {
                    Side::Left
                } else {
                    Side::Right
                };
                Some(AudioFinding::ChannelDropout {
                    channel,
                    start_ms,
                    end_ms,
                })
            }
            _ => None,
        }
    }
}

struct Scan {
    frames: u64,
    sum_squares: [f64; 2],
    peak: f32,
    peaks: u64,
    findings: Vec<AudioFinding>,
}

fn scan(mut input: impl Read, info: &AudioInfo) -> Result<Scan> {
    // FFmpeg's streamed Sun AU header supplies the decoded channel count and sample rate.
    let mut header = [0; 24];
    input
        .read_exact(&mut header)
        .context("FFmpeg returned no PCM header")?;
    let words = header.as_chunks::<4>().0;
    let data_offset = u32::from_be_bytes(words[1]);
    ensure!(
        &words[0] == b".snd"
            && (24..=4096).contains(&data_offset)
            && u32::from_be_bytes(words[3]) == 6,
        "FFmpeg returned an invalid PCM header"
    );
    ensure!(
        u32::from_be_bytes(words[4]) == info.sample_rate
            && u32::from_be_bytes(words[5]) == info.channels,
        "Decoded sample rate or channel count differs from audio metadata"
    );
    io::copy(
        &mut input.by_ref().take(u64::from(data_offset - 24)),
        &mut io::sink(),
    )?;

    let channels = info.channels as usize;
    let bytes_per_frame = channels * 4;
    let window_frames = u64::from(info.sample_rate) * WINDOW_MS / 1000;
    let time = |frames| frames * 1000 / u64::from(info.sample_rate);
    let mut scan = Scan {
        frames: 0,
        sum_squares: [0.0; 2],
        peak: 0.0,
        peaks: 0,
        findings: Vec::new(),
    };
    let mut active_region = None;
    let mut pcm = vec![0u8; window_frames as usize * bytes_per_frame];
    loop {
        let mut bytes = 0;
        while bytes < pcm.len() {
            let count = input.read(&mut pcm[bytes..])?;
            if count == 0 {
                break;
            }
            bytes += count;
        }
        if bytes == 0 {
            break;
        }
        ensure!(
            bytes % bytes_per_frame == 0,
            "Decoded audio ended within a sample frame"
        );
        let frames = (bytes / bytes_per_frame) as u64;
        let mut squares = [0.0; 2];
        for (channel, sample) in (0..channels).cycle().zip(pcm[..bytes].as_chunks::<4>().0) {
            let sample = f32::from_be_bytes(*sample);
            let magnitude = sample.abs();
            let value = f64::from(sample);
            squares[channel] += value * value;
            scan.peak = scan.peak.max(magnitude);
            scan.peaks += u64::from(magnitude >= NEAR_FULL_SCALE);
        }
        ensure!(
            squares.iter().all(|energy| energy.is_finite()),
            "Decoded audio contains invalid samples"
        );
        let power = squares.map(|energy| energy / frames as f64);
        let next_region = Region::detect(&power[..channels]);
        let start_ms = time(scan.frames);
        if active_region.map(|(region, _)| region) != next_region {
            if let Some((region, start)) = active_region {
                scan.findings.extend(region.finding(start, start_ms));
            }
            active_region = next_region.map(|region| (region, start_ms));
        }
        scan.frames += frames;
        for (total, window) in scan.sum_squares.iter_mut().zip(squares) {
            *total += window;
        }
    }
    ensure!(scan.frames != 0, "Decoded audio contains no samples");
    if let Some((region, start)) = active_region {
        scan.findings
            .extend(region.finding(start, time(scan.frames)));
    }
    Ok(scan)
}

pub(crate) fn check(
    ffmpeg: &Path,
    path: &Path,
    info: &AudioInfo,
    source_durations: [Option<(u64, DurationReference)>; 2],
) -> Result<(ChannelCheck, AudioChecks)> {
    let mut child = Command::new(ffmpeg)
        .args([
            "-nostdin",
            "-hide_banner",
            "-v",
            "error",
            "-xerror",
            "-err_detect",
            "explode",
            "-i",
        ])
        .arg(path)
        .args(["-map", "0:a:0", "-c:a", "pcm_f32be", "-f", "au", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Could not start FFmpeg for audio checks")?;
    let stdout = child.stdout.take().context("No FFmpeg audio output")?;
    let mut stderr = child.stderr.take().context("No FFmpeg error output")?;
    // Drain stderr concurrently and keep only a short diagnostic.
    let (scan, status, errors) = std::thread::scope(|scope| {
        let errors = scope.spawn(move || -> io::Result<Vec<u8>> {
            let mut log = Vec::new();
            stderr.by_ref().take(4096).read_to_end(&mut log)?;
            io::copy(&mut stderr, &mut io::sink())?;
            Ok(log)
        });
        let scan = scan(io::BufReader::new(stdout), info);
        if scan.is_err() {
            // A decoder still producing output must release its pipes after a read failure.
            let _ = child.kill();
        }
        let status = child.wait();
        (scan, status, errors.join())
    });
    let errors = errors.map_err(|_| anyhow::anyhow!("Could not read FFmpeg diagnostics"))??;
    let status = status?;
    if !status.success() && !errors.is_empty() {
        anyhow::bail!(
            "FFmpeg could not decode audio: {}",
            String::from_utf8_lossy(&errors).trim()
        );
    }
    let mut scan = scan?;
    ensure!(status.success(), "FFmpeg could not decode audio ({status})");
    let levels = scan
        .sum_squares
        .map(|energy| 10.0 * (energy / scan.frames as f64).log10());
    let [left, right] = levels;
    let channel_check = match (info.channels, left, right) {
        (_, f64::NEG_INFINITY, f64::NEG_INFINITY) => ChannelCheck::Silent,
        (1, _, _) => ChannelCheck::Mono,
        (_, f64::NEG_INFINITY, _) => ChannelCheck::SilentLeft,
        (_, _, f64::NEG_INFINITY) => ChannelCheck::SilentRight,
        _ => {
            let difference_db = (left - right).abs();
            ChannelCheck::Stereo {
                left_rms_dbfs: left,
                right_rms_dbfs: right,
                difference_db,
                imbalanced: difference_db >= IMBALANCE_DB,
            }
        }
    };
    let decoded_duration_ms = scan.frames * 1000 / u64::from(info.sample_rate);
    if let Some((expected_ms, reference)) = source_durations
        .into_iter()
        .flatten()
        .chain([(u64::from(info.length_ms), DurationReference::AudioMetadata)])
        .find(|(expected, _)| decoded_duration_ms.abs_diff(*expected) >= 2000.max(expected / 100))
    {
        scan.findings.push(AudioFinding::DurationMismatch {
            decoded_ms: decoded_duration_ms,
            expected_ms,
            reference,
        });
    }
    if scan.peaks >= REPEATED_PEAKS {
        scan.findings.push(AudioFinding::PossibleClipping {
            near_full_scale_samples: scan.peaks,
            peak_dbfs: 20.0 * f64::from(scan.peak).log10(),
        });
    }
    Ok((
        channel_check,
        AudioChecks {
            decoded_duration_ms,
            findings: scan.findings,
        },
    ))
}
