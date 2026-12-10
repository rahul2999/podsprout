//! Native tags and image parsing; optional external helpers for conversion/downloads.
use crate::db::{Metadata, normal};
use anyhow::{Context, Result, ensure};
use lofty::{
    config::{ParseOptions, WriteOptions},
    file::{AudioFile, FileType, TaggedFileExt},
    picture::{Picture, PictureType},
    prelude::Accessor,
    tag::{ItemKey, Tag},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    fs::{self, File},
    io::Cursor,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioInfo {
    pub format: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub bitrate: u32,
    pub length_ms: u32,
    pub size: u32,
    pub bits: u8,
}
pub fn helper(name: &str) -> Option<PathBuf> {
    let key = format!("PODSPROUT_{}", name.to_uppercase().replace('-', "_"));
    if let Some(value) = std::env::var_os(key) {
        let p = PathBuf::from(value);
        return p.is_file().then_some(p);
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}
fn run(command: &mut Command) -> Result<std::process::Output> {
    let out = command.output()?;
    ensure!(
        out.status.success(),
        "Helper failed: {}",
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(1500)
            .collect::<String>()
    );
    Ok(out)
}
pub fn info(path: &Path) -> Result<AudioInfo> {
    let file = lofty::read_from_path(path)
        .with_context(|| format!("Cannot parse audio: {}", path.display()))?;
    let p = file.properties();
    let mut format = "unsupported";
    if file.file_type() == FileType::Mpeg {
        format = "mp3";
    } else if file.file_type() == FileType::Mp4 {
        use lofty::mp4::{AudioObjectType, Mp4Codec, Mp4File};
        let mp4 = Mp4File::read_from(&mut File::open(path)?, ParseOptions::new())?;
        let m = mp4.properties();
        ensure!(!m.is_drm_protected(), "DRM-protected audio is unsupported");
        format = match (m.codec(), m.audio_object_type()) {
            (Some(Mp4Codec::ALAC), _) => "alac",
            (Some(Mp4Codec::AAC), Some(AudioObjectType::AacLowComplexity)) => "aac",
            _ => "unsupported",
        };
    }
    let length_ms =
        u32::try_from(p.duration().as_millis()).context("Audio is too long for the device")?;
    ensure!(length_ms > 0, "Audio has no duration");
    let size =
        u32::try_from(path.metadata()?.len()).context("File exceeds the iPod format limit")?;
    Ok(AudioInfo {
        format: format.into(),
        sample_rate: p.sample_rate().unwrap_or(0),
        channels: p.channels().unwrap_or(0) as u32,
        bitrate: p.audio_bitrate().unwrap_or(0),
        length_ms,
        size,
        bits: p.bit_depth().unwrap_or(16),
    })
}
pub fn compatible(p: &AudioInfo) -> bool {
    p.sample_rate > 0
        && p.sample_rate <= 48000
        && p.channels > 0
        && p.channels <= 2
        && match p.format.as_str() {
            "aac" | "mp3" => p.bitrate <= 320,
            "alac" => p.bits <= 16,
            _ => false,
        }
}
pub fn tags(path: &Path) -> Result<Metadata> {
    let file = lofty::read_from_path(path)?;
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let val = |key| {
        tag.and_then(|t| t.get_string(key))
            .unwrap_or("")
            .to_string()
    };
    let number = |key| {
        val(key)
            .split('/')
            .next()
            .unwrap_or("")
            .parse::<u32>()
            .unwrap_or(0)
    };
    let mut meta = Metadata {
        title: val(ItemKey::TrackTitle),
        artist: val(ItemKey::TrackArtist),
        album: val(ItemKey::AlbumTitle),
        albumartist: val(ItemKey::AlbumArtist),
        genre: val(ItemKey::Genre),
        composer: val(ItemKey::Composer),
        year: val(ItemKey::RecordingDate)
            .get(..4)
            .unwrap_or("")
            .parse()
            .unwrap_or(0),
        track: tag
            .and_then(|t| t.track())
            .unwrap_or_else(|| number(ItemKey::TrackNumber)),
        trackcount: tag.and_then(|t| t.track_total()).unwrap_or(0),
        disc: tag.and_then(|t| t.disk()).unwrap_or(0),
        disccount: tag.and_then(|t| t.disk_total()).unwrap_or(0),
    };
    if meta.title.is_empty() {
        meta.title = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into();
    }
    if meta.artist.is_empty() {
        meta.artist = "Unknown Artist".into();
    }
    if meta.albumartist.is_empty() {
        meta.albumartist = meta.artist.clone();
    }
    Ok(meta)
}
pub fn cover(path: &Path) -> Result<Option<Vec<u8>>> {
    let file = lofty::read_from_path(path)?;
    let picture = file
        .tags()
        .iter()
        .find_map(|t| t.get_picture_type(PictureType::CoverFront))
        .or_else(|| file.tags().iter().find_map(|t| t.pictures().first()));
    Ok(picture.map(|p| p.data().to_vec()))
}
pub fn source_url(path: &Path) -> Result<Option<String>> {
    let file = lofty::read_from_path(path)?;
    for tag in file.tags() {
        if let Some(comment) = tag.get_string(ItemKey::Comment)
            && let Some(line) = comment
                .lines()
                .find_map(|s| s.strip_prefix("podsprout-source: "))
        {
            return Ok(Some(line.into()));
        }
    }
    Ok(None)
}
pub fn payload_hash(path: &Path) -> Result<String> {
    let data = fs::read(path)?;
    let mut hash = Sha256::new();
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("mp3"))
    {
        let mut start = 0;
        if data.starts_with(b"ID3") {
            ensure!(data.len() >= 10, "Truncated ID3");
            let mut n = 0usize;
            for c in &data[6..10] {
                ensure!(*c < 128, "Invalid ID3 length");
                n = (n << 7) | *c as usize;
            }
            start = 10
                + n
                + if data[3] == 4 && data[5] & 16 != 0 {
                    10
                } else {
                    0
                };
        }
        let end = if data.len() >= 128 && &data[data.len() - 128..data.len() - 125] == b"TAG" {
            data.len() - 128
        } else {
            data.len()
        };
        ensure!(start < end, "No MP3 audio payload");
        hash.update(&data[start..end]);
    } else {
        let (mut p, mut found) = (0usize, false);
        while data.len() - p >= 8 {
            let mut n = u32::from_be_bytes(data[p..p + 4].try_into()?) as u64;
            let kind = &data[p + 4..p + 8];
            let mut h = 8;
            if n == 1 {
                ensure!(data.len() - p >= 16, "Truncated extended MP4 atom");
                n = u64::from_be_bytes(data[p + 8..p + 16].try_into()?);
                h = 16;
            }
            if n == 0 {
                n = (data.len() - p) as u64;
            }
            ensure!(
                n >= h as u64 && n <= (data.len() - p) as u64,
                "Invalid MP4 atom"
            );
            if kind == b"mdat" {
                hash.update(&data[p + h..p + n as usize]);
                found = true;
            }
            p += n as usize;
        }
        ensure!(found, "No MP4 audio payload");
        if p < data.len() {
            hash.update(&data[p..]);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub fn write_tags(
    path: &Path,
    meta: &Metadata,
    image: Option<&[u8]>,
    source: Option<&str>,
) -> Result<()> {
    meta.validate()?;
    let before = payload_hash(path)?;
    let mut file = lofty::read_from_path(path)?;
    let kind = file.primary_tag_type();
    if file.primary_tag().is_none() {
        file.insert_tag(Tag::new(kind));
    }
    let tag = file.primary_tag_mut().context("No writable tag")?;
    for (key, value) in [
        (ItemKey::TrackTitle, &meta.title),
        (ItemKey::TrackArtist, &meta.artist),
        (ItemKey::AlbumTitle, &meta.album),
        (ItemKey::AlbumArtist, &meta.albumartist),
        (ItemKey::Genre, &meta.genre),
        (ItemKey::Composer, &meta.composer),
    ] {
        tag.remove_key(key);
        if !value.is_empty() {
            tag.insert_text(key, value.clone());
        }
    }
    for key in [
        ItemKey::TrackTitleSortOrder,
        ItemKey::TrackArtistSortOrder,
        ItemKey::AlbumTitleSortOrder,
        ItemKey::AlbumArtistSortOrder,
        ItemKey::ComposerSortOrder,
    ] {
        tag.remove_key(key);
    }
    for (key, n) in [
        (ItemKey::RecordingDate, meta.year),
        (ItemKey::TrackNumber, meta.track),
        (ItemKey::TrackTotal, meta.trackcount),
        (ItemKey::DiscNumber, meta.disc),
        (ItemKey::DiscTotal, meta.disccount),
    ] {
        tag.remove_key(key);
        if n > 0 {
            tag.insert_text(key, n.to_string());
        }
    }
    if let Some(url) = source {
        tag.insert_text(ItemKey::Comment, format!("podsprout-source: {url}"));
    }
    if let Some(bytes) = image {
        decode_image(bytes)?;
        while !tag.pictures().is_empty() {
            tag.remove_picture(0);
        }
        let mut picture = Picture::from_reader(&mut Cursor::new(bytes))?;
        picture.set_pic_type(PictureType::CoverFront);
        tag.push_picture(picture);
    }
    let options = WriteOptions::new().use_id3v23(true);
    file.save_to_path(path, options)?;
    ensure!(
        payload_hash(path)? == before,
        "Metadata operation changed encoded audio; staged file will not be applied"
    );
    Ok(())
}
pub fn decode_image(bytes: &[u8]) -> Result<image::DynamicImage> {
    ensure!(bytes.len() <= 20_000_000, "Image exceeds 20 MB limit");
    let format = image::guess_format(bytes)?;
    ensure!(
        matches!(format, image::ImageFormat::Jpeg | image::ImageFormat::Png),
        "Artwork must be JPEG or PNG"
    );
    let (w, h) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_dimensions()?;
    ensure!(
        w >= 32 && h >= 32 && u64::from(w) * u64::from(h) <= 25_000_000,
        "Artwork dimensions out of bounds"
    );
    Ok(image::load_from_memory_with_format(bytes, format)?)
}
pub fn image_input(source: &str, folder: &Path) -> Result<Vec<u8>> {
    let data = if source.starts_with("https://") {
        download(source, &folder.join("cover-download"), 20_000_000)?;
        fs::read(folder.join("cover-download"))?
    } else {
        let path = Path::new(source);
        ensure!(
            path.metadata()?.len() <= 20_000_000,
            "Cover exceeds size limit"
        );
        fs::read(path)?
    };
    decode_image(&data)?;
    Ok(data)
}
pub fn decode(path: &Path) -> Result<()> {
    let ff = helper("ffmpeg")
        .context("FFmpeg is required for full audio decoding; run podsprout doctor")?;
    run(Command::new(ff)
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-f", "null", "-"]))?;
    Ok(())
}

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

fn check_channels(ffmpeg: &Path, path: &Path, channels: u32) -> Result<ChannelCheck> {
    // The filter logs one full-track RMS value for each decoded channel.
    let output = run(Command::new(ffmpeg)
        .args([
            "-nostdin",
            "-hide_banner",
            "-nostats",
            "-v",
            "info",
            "-xerror",
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            "0:a:0",
            "-af",
            "astats=measure_perchannel=RMS_level:measure_overall=none",
            "-f",
            "null",
            "-",
        ]))?;
    let levels = String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| {
            line.strip_prefix("[Parsed_astats_")?
                .split_once("] RMS level dB: ")
                .map(|(_, value)| value.trim().parse::<f64>())
        })
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Invalid FFmpeg channel measurement")?;
    ensure!(
        levels.len() == channels as usize
            && levels
                .iter()
                .all(|level| level.is_finite() || *level == f64::NEG_INFINITY),
        "FFmpeg did not measure every audio channel"
    );
    match levels.as_slice() {
        [f64::NEG_INFINITY] | [f64::NEG_INFINITY, f64::NEG_INFINITY] => Ok(ChannelCheck::Silent),
        [_] => Ok(ChannelCheck::Mono),
        [f64::NEG_INFINITY, _] => Ok(ChannelCheck::SilentLeft),
        [_, f64::NEG_INFINITY] => Ok(ChannelCheck::SilentRight),
        &[left, right] => {
            let difference_db = (left - right).abs();
            Ok(ChannelCheck::Stereo {
                left_rms_dbfs: left,
                right_rms_dbfs: right,
                difference_db,
                imbalanced: difference_db >= IMBALANCE_DB,
            })
        }
        _ => anyhow::bail!("Unsupported channel count"),
    }
}

pub(crate) fn is_webm(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("webm"))
}
pub fn prepare(source: &Path, folder: &Path) -> Result<(PathBuf, bool)> {
    let (path, converted, _) = prepare_import(source, folder)?;
    Ok((path, converted))
}
pub(crate) fn prepare_import(
    source: &Path,
    folder: &Path,
) -> Result<(PathBuf, bool, ChannelCheck)> {
    fs::create_dir_all(folder)?;
    // The downloader can select WebM when AAC is unavailable. Lofty cannot parse it.
    let webm = is_webm(source);
    let native = (!webm)
        .then(|| info(source))
        .transpose()?
        .filter(compatible);
    let dest = folder.join(if native.as_ref().is_some_and(|p| p.format == "mp3") {
        "audio.mp3"
    } else {
        "audio.m4a"
    });
    let converted = native.is_none();
    let ffmpeg = helper("ffmpeg");
    if !converted {
        fs::copy(source, &dest)?;
        ensure!(
            payload_hash(source)? == payload_hash(&dest)?,
            "Audio copy changed"
        );
    } else {
        let ff = ffmpeg.as_deref().context(
            "This format needs conversion. Install FFmpeg; podsprout doctor shows optional helpers.",
        )?;
        let mut command = Command::new(ff);
        command.args(["-nostdin", "-v", "error", "-xerror", "-y"]);
        if webm {
            command.args(["-f", "matroska"]);
        }
        run(command
            .arg("-i")
            .arg(source)
            .args([
                "-map",
                "0:a:0",
                "-c:a",
                "alac",
                "-sample_fmt",
                "s16p",
                "-ar",
                "44100",
                "-ac",
                "2",
                "-movflags",
                "+faststart",
            ])
            .arg(&dest))?;
    }
    let prepared = info(&dest)?;
    ensure!(
        compatible(&prepared),
        "Prepared file is not nano-compatible"
    );
    let channels = match ffmpeg {
        Some(ffmpeg) => check_channels(&ffmpeg, &dest, prepared.channels)?,
        None => ChannelCheck::Unavailable,
    };
    Ok((dest, converted, channels))
}
fn download(url: &str, path: &Path, max: u64) -> Result<()> {
    ensure!(
        url.starts_with("https://"),
        "Only HTTPS downloads are supported"
    );
    let curl = helper("curl").context("curl is required for remote artwork lookup")?;
    run(Command::new(curl)
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "30",
            "--max-filesize",
        ])
        .arg(max.to_string())
        .arg("--output")
        .arg(path)
        .arg(url))?;
    ensure!(path.metadata()?.len() <= max, "Download exceeds limit");
    Ok(())
}
pub fn youtube_url(url: &str) -> Result<String> {
    let rest = url
        .strip_prefix("https://")
        .context("Use an HTTPS YouTube URL")?;
    let (host, path) = rest.split_once('/').context("Invalid YouTube URL")?;
    let id = match host.to_ascii_lowercase().as_str() {
        "youtu.be" => path.split(['?', '#', '/']).next(),
        "youtube.com" | "www.youtube.com" | "music.youtube.com" => {
            if let Some(query) = path.strip_prefix("watch?") {
                query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("v="))
                    .map(|s| s.split('#').next().unwrap_or(s))
            } else {
                path.strip_prefix("shorts/")
                    .or_else(|| path.strip_prefix("live/"))
                    .and_then(|s| s.split(['?', '#', '/']).next())
            }
        }
        _ => None,
    }
    .context("Expected an individual YouTube video")?;
    ensure!(
        id.len() == 11
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
        "Invalid YouTube video ID"
    );
    Ok(format!("https://www.youtube.com/watch?v={id}"))
}
pub struct Youtube {
    pub audio: PathBuf,
    pub metadata: Metadata,
    pub thumbnail: Option<String>,
    pub url: String,
}
pub fn youtube(input: &str, folder: &Path) -> Result<Youtube> {
    fs::create_dir_all(folder)?;
    let url = youtube_url(input)?;
    let yt = helper("yt-dlp").context(
        "YouTube import needs yt-dlp. Run podsprout doctor for optional helper guidance.",
    )?;
    let mut command = Command::new(yt);
    command
        .args([
            "--ignore-config",
            "--no-playlist",
            "--no-progress",
            "--no-warnings",
            "--write-info-json",
            "--format",
            "bestaudio[acodec=mp4a.40.2]/bestaudio",
            "--output",
        ])
        .arg(folder.join("source.%(ext)s"))
        .args([
            "--print",
            "after_move:filepath",
            "--socket-timeout",
            "30",
            "--retries",
            "2",
        ]);
    if let Some(ff) = helper("ffmpeg") {
        command.arg("--ffmpeg-location").arg(ff);
    }
    if let Some(node) = helper("node") {
        command
            .arg("--js-runtimes")
            .arg(format!("node:{}", node.display()));
    } else if let Some(deno) = helper("deno") {
        command
            .arg("--js-runtimes")
            .arg(format!("deno:{}", deno.display()));
    }
    command.arg(&url);
    let out = run(&mut command)?;
    let stdout = String::from_utf8(out.stdout)?;
    let audio = PathBuf::from(
        stdout
            .lines()
            .last()
            .context("Downloader produced no path")?,
    );
    ensure!(
        audio.canonicalize()?.starts_with(folder.canonicalize()?),
        "Downloader path escaped staging area"
    );
    let info_path = folder.join("source.info.json");
    let info: serde_json::Value = serde_json::from_reader(File::open(&info_path)?)?;
    let string = |k| {
        info.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let provided = string("description").contains("Provided to YouTube");
    let artist = if provided {
        string("artist")
    } else {
        String::new()
    };
    let artist = if artist.is_empty() {
        "Unknown Artist".into()
    } else {
        artist
    };
    let title = if provided && !string("track").is_empty() {
        string("track")
    } else {
        string("title")
    };
    let metadata = Metadata {
        title,
        artist: artist.clone(),
        albumartist: artist,
        album: if provided {
            string("album")
        } else {
            format!("{} — YouTube uploads", string("channel"))
        },
        year: if provided {
            info["release_year"].as_u64().unwrap_or(0).min(9999) as u32
        } else {
            0
        },
        ..Default::default()
    };
    let thumbnail = info["thumbnail"].as_str().map(str::to_string);
    crate::transaction::atomic_json(
        &info_path,
        &serde_json::json!({"url":url,"metadata":metadata,"thumbnail":thumbnail}),
    )?;
    Ok(Youtube {
        audio,
        metadata,
        thumbnail,
        url,
    })
}
fn encode(s: &str) -> String {
    let mut out = String::new();
    for c in s.bytes() {
        if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}
pub fn catalogue(meta: &Metadata, folder: &Path) -> Result<Option<Vec<u8>>> {
    if meta.album.is_empty() || meta.artist.is_empty() || meta.artist == "Unknown Artist" {
        return Ok(None);
    }
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity=album&limit=25",
        encode(&format!("{} {}", meta.artist, meta.album))
    );
    let path = folder.join("catalogue.json");
    download(&url, &path, 2_000_000)?;
    let info: serde_json::Value = serde_json::from_reader(File::open(&path)?)?;
    if let Some(results) = info["results"].as_array() {
        for r in results {
            let album = r["collectionName"].as_str().unwrap_or("");
            let artist = r["artistName"].as_str().unwrap_or("");
            if !artist.is_empty()
                && normal(album) == normal(&meta.album)
                && normal(artist) == normal(&meta.artist)
                && let Some(art) = r["artworkUrl100"].as_str()
            {
                return image_input(&art.replace("100x100bb", "600x600bb"), folder).map(Some);
            }
        }
    }
    Ok(None)
}
