mod common;
use common::*;
use podsprout::{
    artwork,
    db::*,
    media,
    service::{self, Context, Edit, Patch},
    transaction::{self},
};
use std::{collections::BTreeMap, fs, process::Command};

#[test]
fn imports_preserve_payload_and_tags_skip_duplicates_and_undo() {
    let mut d = Device::new();
    let original = media::payload_hash(&fixture("tone.m4a")).unwrap();
    let plan = d.add("First Song", "Acoustic");
    let lib = d.ctx.lib().unwrap();
    assert_eq!(lib.tracks.len(), 1);
    let t = lib.tracks[0].clone();
    assert_eq!(
        media::payload_hash(&d.root.join(&t.path)).unwrap(),
        original
    );
    assert_eq!(t.meta.track, 3);
    assert_eq!(t.meta.trackcount, 12);
    assert_eq!(t.meta.composer, "Test Composer");
    let report = service::verify(&d.ctx, None, false, true).unwrap();
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    assert!(
        report.metadata_mismatches.is_empty(),
        "{:?}",
        report.metadata_mismatches
    );
    assert_eq!(report.artwork.unwrap().thumbnails, 4);
    let duplicate = service::add(
        &d.ctx,
        &[d.input("First Song", "Acoustic")],
        None,
        false,
        true,
    )
    .unwrap();
    assert!(duplicate.data.changes.is_empty());
    let mut restore = service::restore(&d.ctx, plan.data.backup.as_ref().unwrap()).unwrap();
    service::apply(&mut d.ctx, &mut restore).unwrap();
    assert!(d.ctx.lib().unwrap().tracks.is_empty());
    assert!(!d.root.join(t.path).exists());
}
#[test]
fn incremental_artwork_reuses_unchanged_images() {
    let mut d = Device::new();
    d.add("First Song", "Acoustic");
    let original = d.ctx.lib().unwrap().tracks[0].clone();
    let original_cache = fs::read_dir(d.root.join("iPod_Control/Artwork"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "ithmb"))
        .collect::<Vec<_>>();
    let plan = d.add("Second Song", "Focus");
    let after = d.ctx.lib().unwrap();
    assert_eq!(after.tracks[0].artwork_id, original.artwork_id);
    assert!(!plan.data.changes.iter().any(|c| c.path == original.path));
    for p in original_cache {
        assert!(!plan.data.changes.iter().any(|c| d.root.join(&c.path) == p));
    }
    assert_eq!(artwork::verify(after, &d.root, None).unwrap().linked, 2);
    assert!(
        plan.data
            .notes
            .iter()
            .any(|n| n.contains("1 regenerated, 1 reused"))
    );
}
#[test]
fn metadata_edits_preserve_identity_counts_and_unrelated_playlists() {
    let mut d = Device::new();
    d.add("First Song", "Acoustic");
    d.add("Second Song", "Focus");
    let t = d.ctx.lib().unwrap().tracks[0].clone();
    let payload = media::payload_hash(&d.root.join(&t.path)).unwrap();
    let mut pl = service::playlist(&d.ctx, "My Mix", &[t.id], false).unwrap();
    service::apply(&mut d.ctx, &mut pl).unwrap();
    let old_id = d
        .ctx
        .lib()
        .unwrap()
        .playlists
        .iter()
        .find(|p| p.name == "My Mix")
        .unwrap()
        .id;
    let changes = [Edit {
        id: t.id,
        patch: Patch {
            title: Some("Corrected Song".into()),
            artist: Some("Corrected Artist".into()),
            trackcount: Some(15),
            ..Default::default()
        },
        cover: None,
    }];
    let mut plan = service::edit(&d.ctx, &changes, true).unwrap();
    service::apply(&mut d.ctx, &mut plan).unwrap();
    let lib = d.ctx.lib().unwrap();
    assert_eq!(lib.tracks[0].dbid, t.dbid);
    assert_eq!(lib.tracks[0].meta.track, 3);
    assert_eq!(lib.tracks[0].meta.trackcount, 15);
    assert_eq!(
        lib.playlists
            .iter()
            .find(|p| p.name == "My Mix")
            .unwrap()
            .id,
        old_id
    );
    assert_eq!(media::payload_hash(&d.root.join(&t.path)).unwrap(), payload);
    service::label(&d.ctx, "Focus", &[t.id]).unwrap();
    let mut organize = service::organize(&d.ctx).unwrap();
    service::apply(&mut d.ctx, &mut organize).unwrap();
    assert_eq!(
        d.ctx
            .lib()
            .unwrap()
            .playlists
            .iter()
            .find(|p| p.name == "Focus")
            .unwrap()
            .members
            .len(),
        2
    );
}
#[test]
fn artwork_only_repair_preserves_playlist_bytes() {
    let mut d = Device::new();
    d.add("First Song", "Acoustic");
    let before = d
        .ctx
        .lib()
        .unwrap()
        .sections
        .iter()
        .filter(|s| [2, 3, 5].contains(&u32_at(s, 12).unwrap()))
        .cloned()
        .collect::<Vec<_>>();
    let mut plan = service::repair_artwork(&d.ctx, false, true).unwrap();
    service::apply(&mut d.ctx, &mut plan).unwrap();
    let after = d
        .ctx
        .lib()
        .unwrap()
        .sections
        .iter()
        .filter(|s| [2, 3, 5].contains(&u32_at(s, 12).unwrap()))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(before, after);
}
#[test]
fn snapshot_restores_music_and_can_recover_corrupt_library() {
    let mut d = Device::new();
    d.add("First Song", "Acoustic");
    let snapshot = service::snapshot(&d.ctx).unwrap();
    let original = d.ctx.lib().unwrap().data.clone();
    d.add("Second Song", "Focus");
    let second = d.ctx.lib().unwrap().tracks[1].path.clone();
    fs::write(d.root.join(DB), b"corrupt database").unwrap();
    let mut recovery = Context::open(
        d.ctx.state.clone(),
        Some(d.root.clone()),
        Some(GUID.into()),
        false,
    )
    .unwrap();
    let mut plan = service::restore(&recovery, &snapshot).unwrap();
    service::apply(&mut recovery, &mut plan).unwrap();
    assert_eq!(recovery.lib().unwrap().data, original);
    assert!(!d.root.join(second).exists());
}
#[test]
fn snapshot_rejects_missing_track_or_linked_artwork() {
    let mut d = Device::new();
    d.add("First Song", "Acoustic");
    let track = &d.ctx.lib().unwrap().tracks[0];
    let cache = fs::read_dir(d.root.join("iPod_Control/Artwork"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "ithmb"))
        .unwrap();
    for (path, reason) in [
        (d.root.join(&track.path), "Audio file is missing"),
        (cache, "Missing/truncated thumbnail cache"),
        (d.root.join(ART), "linked artwork is missing"),
    ] {
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        let error = service::snapshot(&d.ctx).unwrap_err();
        assert!(format!("{error:#}").contains(reason), "{error:#}");
        assert!(
            service::saved_items(&d.ctx.state, "snapshots")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            fs::read_dir(d.ctx.state.join("snapshots")).unwrap().count(),
            0
        );
        fs::write(path, bytes).unwrap();
    }
    assert!(
        service::snapshot(&d.ctx)
            .unwrap()
            .join("manifest.json")
            .is_file()
    );
}
#[test]
fn stale_and_modified_plans_fail_before_device_mutations() {
    let mut d = Device::new();
    let mut plan =
        service::add(&d.ctx, &[d.input("First", "Acoustic")], None, false, true).unwrap();
    let original = fs::read(d.root.join(DB)).unwrap();
    fs::write(d.root.join(DB), b"externally changed").unwrap();
    assert!(service::apply(&mut d.ctx, &mut plan).is_err());
    assert_eq!(fs::read(d.root.join(DB)).unwrap(), b"externally changed");
    fs::write(d.root.join(DB), &original).unwrap();
    fs::write(plan.folder.join("files").join(DB), b"staging was modified").unwrap();
    assert!(service::apply(&mut d.ctx, &mut plan).is_err());
    assert_eq!(fs::read(d.root.join(DB)).unwrap(), original);
}
#[test]
fn committed_transaction_keeps_backup_when_plan_save_fails() {
    let mut d = Device::new();
    d.add("First Song", "Acoustic");
    let id = d.ctx.lib().unwrap().tracks[0].id;
    let mut plan = service::playlist(&d.ctx, "Example Mix", &[id], false).unwrap();
    let saved_plan = plan.folder.join("plan.json");
    let backup = transaction::apply(&mut plan, &d.root, &d.ctx.state, GUID, |stage| {
        if stage.is_none() {
            fs::remove_file(&saved_plan)?;
            fs::create_dir(&saved_plan)?;
        }
        Ok(())
    })
    .unwrap();

    assert_eq!(plan.data.status, "applied");
    assert_eq!(plan.data.backup, Some(backup.clone()));
    assert!(backup.join("files").join(DB).is_file());
    assert!(service::restore(&d.ctx, &backup).is_ok());
    d.ctx.reload().unwrap();
    assert!(
        d.ctx
            .lib()
            .unwrap()
            .playlists
            .iter()
            .any(|p| p.name == "Example Mix")
    );
}
#[test]
fn failed_postvalidation_rolls_back_every_written_file() {
    let d = Device::new();
    let mut plan =
        service::add(&d.ctx, &[d.input("First", "Acoustic")], None, false, true).unwrap();
    let original = fs::read(d.root.join(DB)).unwrap();
    let result = transaction::apply(&mut plan, &d.root, &d.ctx.state, GUID, |stage| {
        if stage.is_none() {
            anyhow::bail!("simulated write verification failure");
        }
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(plan.data.status, "rolled_back");
    assert_eq!(fs::read(d.root.join(DB)).unwrap(), original);
    for c in &plan.data.changes {
        if c.before.is_none() {
            assert!(!d.root.join(&c.path).exists());
        }
    }
}
#[test]
fn rollback_preserves_concurrent_external_changes() {
    let d = Device::new();
    let rel = "iPod_Control/Music/F00/TEST.m4a";
    let target = d.root.join(rel);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, b"original").unwrap();
    let source = d.temp.path().join("new");
    fs::write(&source, b"new").unwrap();
    let mut plan = d.ctx.plan("Concurrent change test").unwrap();
    plan.add(&d.root, rel, Some(&source)).unwrap();
    plan.ready().unwrap();
    let result = transaction::apply(&mut plan, &d.root, &d.ctx.state, GUID, |stage| {
        if stage.is_none() {
            fs::write(&target, b"external edit")?;
            anyhow::bail!("external sync detected");
        }
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read(target).unwrap(), b"external edit");
    assert_eq!(plan.data.status, "recovery_required");
}
#[test]
fn unfinished_and_used_plans_cannot_be_replayed() {
    let mut d = Device::new();
    let mut plan = d.ctx.plan("unfinished").unwrap();
    plan.add(
        &d.root,
        "iPod_Control/Music/F00/NEW.m4a",
        Some(&fixture("tone.m4a")),
    )
    .unwrap();
    assert!(service::apply(&mut d.ctx, &mut plan).is_err());
    let mut added = d.add("First", "Acoustic");
    assert!(service::apply(&mut d.ctx, &mut added).is_err());
}
#[test]
fn parser_rejects_corrupt_counts_signatures_and_paths_without_panicking() {
    let data = seeded_database(3);
    let lib = Library::parse(data.clone(), GUID).unwrap();
    assert_eq!(lib.tracks.len(), 3);
    assert_eq!(
        lib.render(lib.raw_tracks.clone(), &BTreeMap::new(), &[], false, false)
            .unwrap(),
        data
    );
    assert!(Library::parse(data.clone(), &GUID.chars().rev().collect::<String>()).is_err());
    for length in 0..data.len().min(2000) {
        assert!(
            std::panic::catch_unwind(|| Library::parse(data[..length].to_vec(), GUID))
                .unwrap()
                .is_err()
        );
    }
    for offset in [4, 8, 16, 20, 244 + 4, 244 + 8, 244 + 96 + 8] {
        let mut bad = data.clone();
        set(&mut bad, offset, u32::MAX);
        let sig = signature(&bad, GUID).unwrap();
        bad[88..108].copy_from_slice(&sig);
        assert!(
            std::panic::catch_unwind(|| Library::parse(bad, GUID))
                .unwrap()
                .is_err()
        );
    }
    for path in [
        "../escape",
        "/tmp/file",
        "iPod_Control/../file",
        "iPod_Control//file",
        "iPod_Control/F00:file",
    ] {
        assert!(safe_rel(path).is_err());
    }
}
#[test]
fn symlinks_cannot_escape_device_or_backup_staging() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let d = Device::new();
        let outside = d.temp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, d.root.join("iPod_Control/Music")).unwrap();
        assert!(transaction::device_path(&d.root, "iPod_Control/Music/file").is_err());
    }
}
#[test]
fn native_tagging_preserves_mp3_payload() {
    let temp = tempfile::tempdir().unwrap();
    let mp3 = temp.path().join("song.mp3");
    fs::copy(fixture("tone.mp3"), &mp3).unwrap();
    let before = media::payload_hash(&mp3).unwrap();
    let meta = Metadata {
        title: "Tag test".into(),
        artist: "Test Artist".into(),
        albumartist: "Test Artist".into(),
        year: 2001,
        track: 2,
        trackcount: 10,
        ..Default::default()
    };
    media::write_tags(
        &mp3,
        &meta,
        Some(&fs::read(fixture("cover.png")).unwrap()),
        Some("https://www.youtube.com/watch?v=abcdefghijk"),
    )
    .unwrap();
    assert_eq!(media::payload_hash(&mp3).unwrap(), before);
    assert_eq!(media::tags(&mp3).unwrap(), meta);
    assert_eq!(
        media::source_url(&mp3).unwrap().unwrap(),
        "https://www.youtube.com/watch?v=abcdefghijk"
    );
}
#[test]
fn conversion_uses_optional_ffmpeg_when_available() {
    if media::helper("ffmpeg").is_none() {
        eprintln!("FFmpeg not installed; conversion integration check skipped");
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let (audio, converted) = media::prepare(&fixture("tone.flac"), temp.path()).unwrap();
    assert!(converted);
    assert_eq!(media::info(&audio).unwrap().format, "alac");
    media::decode(&audio).unwrap();
}

#[test]
fn import_checks_prepared_audio_channels_before_device_writes() {
    let Some(ffmpeg) = media::helper("ffmpeg") else {
        eprintln!("FFmpeg not installed; channel check integration test skipped");
        return;
    };
    let d = Device::new();
    let original = transaction::hash(&d.root.join(DB)).unwrap();
    for (name, filter, expected_status) in [
        ("balanced", "pan=stereo|c0=c0|c1=c0", "stereo"),
        ("quiet right", "pan=stereo|c0=c0|c1=0.45*c0", "stereo"),
        ("quiet left", "pan=stereo|c0=0.45*c0|c1=c0", "stereo"),
        ("silent right", "pan=stereo|c0=c0|c1=0*c0", "silent_right"),
        ("silent left", "pan=stereo|c0=0*c0|c1=c0", "silent_left"),
        ("mono", "pan=mono|c0=c0", "mono"),
        ("silent", "volume=0", "silent"),
    ] {
        let input = d.temp.path().join(format!("{name}.m4a"));
        let encoded = Command::new(&ffmpeg)
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(fixture("tone.flac"))
            .args(["-af", filter, "-c:a", "alac"])
            .arg(&input)
            .output()
            .unwrap();
        assert!(
            encoded.status.success(),
            "{}",
            String::from_utf8_lossy(&encoded.stderr)
        );

        let mut entry = d.input(name, "Examples");
        entry.source = input.to_string_lossy().into();
        let plan = service::add(&d.ctx, &[entry], None, false, false).unwrap();
        let check = &plan.data.details[0]["channel_check"];
        assert_eq!(check["status"], expected_status, "{name}: {check}");
        if name == "balanced" {
            assert_eq!(
                plan.data.details[0]["audio_checks"]["findings"],
                serde_json::json!([])
            );
        }
        if expected_status == "stereo" {
            let difference = check["difference_db"].as_f64().unwrap();
            let imbalanced = name != "balanced";
            assert_eq!(check["imbalanced"], imbalanced);
            if imbalanced {
                assert!((6.8..7.1).contains(&difference), "{check}");
                let out = Command::new(env!("CARGO_BIN_EXE_podsprout"))
                    .arg("--state")
                    .arg(&d.ctx.state)
                    .arg("--device")
                    .arg(&d.root)
                    .args(["--guid", GUID, "apply"])
                    .arg(&plan.folder)
                    .arg("--dry-run")
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let preview = String::from_utf8_lossy(&out.stdout);
                assert!(preview.contains(&format!(
                    "Warning: the {} channel averages",
                    name.trim_start_matches("quiet ")
                )));
            } else {
                assert!(difference < 0.01, "{check}");
            }
        }
        assert_eq!(transaction::hash(&d.root.join(DB)).unwrap(), original);
    }
}

#[test]
fn import_reports_timed_audio_findings_without_changing_the_audio() {
    let Some(ffmpeg) = media::helper("ffmpeg") else {
        eprintln!("FFmpeg not installed; timed audio integration test skipped");
        return;
    };
    let d = Device::new();
    let audio = d.temp.path().join("timed.m4a");
    // Audible segments are 2–4 s and 6–8 s. Each side drops out once.
    let audible = "gte(t,2)*(lt(t,4)+gte(t,6)*lt(t,8))";
    let left =
        format!("if(between(t,7,7.1),0.99999,0.2*sin(2*PI*440*t))*{audible}*not(gte(t,6)*lt(t,7))");
    let right = format!("0.2*sin(2*PI*440*t)*{audible}*not(gte(t,2.5)*lt(t,3.5))");
    let output = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("aevalsrc=exprs='{left}|{right}':s=44100:d=10"))
        .args(["-c:a", "alac", "-sample_fmt", "s16p"])
        .arg(&audio)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut entry = d.input("Timestamp fixture", "Examples");
    entry.source = audio.to_string_lossy().into();
    let plan = service::add(&d.ctx, &[entry], None, false, false).unwrap();
    let checks = &plan.data.details[0]["audio_checks"];
    assert_eq!(checks["decoded_duration_ms"], 10_000);
    let findings = checks["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 6, "{findings:#?}");
    assert_eq!(
        &findings[..5],
        &[
            serde_json::json!({"kind":"silent_gap","start_ms":0,"end_ms":2000}),
            serde_json::json!({"kind":"channel_dropout","channel":"right","start_ms":2500,"end_ms":3500}),
            serde_json::json!({"kind":"silent_gap","start_ms":4000,"end_ms":6000}),
            serde_json::json!({"kind":"channel_dropout","channel":"left","start_ms":6000,"end_ms":7000}),
            serde_json::json!({"kind":"silent_gap","start_ms":8000,"end_ms":10000}),
        ]
    );
    assert_eq!(findings[5]["kind"], "possible_clipping");
    assert!(findings[5]["near_full_scale_samples"].as_u64().unwrap() > 4_000);
    let staged = plan
        .data
        .changes
        .iter()
        .find(|file| file.path.starts_with("iPod_Control/Music/"))
        .unwrap();
    assert_eq!(
        media::payload_hash(&audio).unwrap(),
        media::payload_hash(&plan.folder.join("files").join(&staged.path)).unwrap()
    );

    let preview = Command::new(env!("CARGO_BIN_EXE_podsprout"))
        .arg("--state")
        .arg(&d.ctx.state)
        .arg("--device")
        .arg(&d.root)
        .args(["--guid", GUID, "apply"])
        .arg(&plan.folder)
        .arg("--dry-run")
        .output()
        .unwrap();
    assert!(
        preview.status.success(),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    let stdout = String::from_utf8(preview.stdout).unwrap();
    assert!(stdout.contains("right channel dropout from 0:02.500 to 0:03.500"));
    assert!(stdout.contains("Silent gap from 0:08.000 to 0:10.000"));
    assert!(stdout.contains("Possible clipping"));
    assert!(!d.root.join(&staged.path).exists());
}

#[test]
fn corrupt_audio_stops_import_before_device_writes() {
    if media::helper("ffmpeg").is_none() {
        eprintln!("FFmpeg not installed; corrupt audio integration test skipped");
        return;
    }
    let d = Device::new();
    let original = transaction::hash(&d.root.join(DB)).unwrap();
    let mut data = fs::read(fixture("tone.m4a")).unwrap();
    let header = data.windows(4).position(|bytes| bytes == b"mdat").unwrap();
    let size = u32::from_be_bytes(data[header - 4..header].try_into().unwrap()) as usize;
    data[header + 4..header - 4 + size].fill(0xff);
    let file = d.temp.path().join("corrupt.m4a");
    fs::write(&file, data).unwrap();
    assert!(
        media::info(&file).is_ok(),
        "The header must still be readable"
    );
    let mut entry = d.input("Unreadable audio", "Examples");
    entry.source = file.to_string_lossy().into();
    let error = service::add(&d.ctx, &[entry], None, false, false)
        .err()
        .unwrap();
    assert!(
        format!("{error:#}").contains("FFmpeg could not decode audio"),
        "{error:#}"
    );
    assert_eq!(transaction::hash(&d.root.join(DB)).unwrap(), original);
}

#[cfg(unix)]
#[test]
fn youtube_webm_fallback_imports_as_alac_with_source_metadata() {
    use std::os::unix::fs::PermissionsExt;

    let Some(ffmpeg) = media::helper("ffmpeg") else {
        eprintln!("FFmpeg not installed; WebM conversion integration check skipped");
        return;
    };
    let mut d = Device::new();
    let webm = d.temp.path().join("tone.webm");
    let encoded = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(fixture("tone.flac"))
        .args(["-c:a", "libopus"])
        .arg(&webm)
        .output()
        .unwrap();
    assert!(
        encoded.status.success(),
        "{}",
        String::from_utf8_lossy(&encoded.stderr)
    );

    let downloader = d.temp.path().join("fake-yt-dlp");
    fs::write(
        &downloader,
        r#"#!/bin/sh
set -eu
while [ "$1" != "--output" ]; do shift; done
base=${2%.%(ext)s}
cp "$PODSPROUT_TEST_WEBM" "$base.webm"
printf '%s\n' '{"title":"WebM example","channel":"Test Channel","duration":8}' > "$base.info.json"
printf '%s\n' "$base.webm"
"#,
    )
    .unwrap();
    fs::set_permissions(&downloader, fs::Permissions::from_mode(0o700)).unwrap();
    let url = "https://www.youtube.com/watch?v=abcdefghijk";
    let add = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podsprout"));
        cmd.arg("--state")
            .arg(&d.ctx.state)
            .arg("--device")
            .arg(&d.root)
            .args(["--guid", GUID, "--json", "add", url, "--yes"])
            .env("PODSPROUT_YT_DLP", &downloader)
            .env("PODSPROUT_TEST_WEBM", &webm);
        cmd
    };
    let original = transaction::hash(&d.root.join(DB)).unwrap();
    let missing_helper = add()
        .env("PODSPROUT_FFMPEG", d.temp.path().join("missing-ffmpeg"))
        .output()
        .unwrap();
    assert!(!missing_helper.status.success());
    assert!(String::from_utf8_lossy(&missing_helper.stderr).contains("Install FFmpeg"));
    assert_eq!(transaction::hash(&d.root.join(DB)).unwrap(), original);

    let result = add().output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let applied: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(applied["details"][0]["channel_check"]["status"], "stereo");
    assert_eq!(applied["details"][0]["channel_check"]["imbalanced"], false);
    let findings = applied["details"][0]["audio_checks"]["findings"]
        .as_array()
        .unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["kind"], "duration_mismatch");
    assert_eq!(findings[0]["reference"], "video_metadata");
    assert_eq!(findings[0]["expected_ms"], 8000);
    assert!(findings[0]["decoded_ms"].as_u64().unwrap() < 1000);
    d.ctx.reload().unwrap();
    let track = &d.ctx.lib().unwrap().tracks[0];
    assert_eq!(track.meta.title, "WebM example");
    assert_eq!(track.meta.artist, "Unknown Artist");
    let audio = d.root.join(&track.path);
    assert!(track.path.ends_with(".m4a"));
    assert_eq!(media::source_url(&audio).unwrap().as_deref(), Some(url));
    let info = media::info(&audio).unwrap();
    assert_eq!(
        (
            info.format.as_str(),
            info.sample_rate,
            info.channels,
            info.bits
        ),
        ("alac", 44100, 2, 16)
    );
    media::decode(&audio).unwrap();
}
#[test]
fn unknown_albums_never_borrow_unrelated_covers() {
    let d = Device::new();
    let first = d.input("Covered", "Acoustic");
    let mut second = d.input("No cover", "Acoustic");
    second.cover = None;
    second.patch.album = Some(String::new());
    second.patch.artist = Some("Unknown Artist".into());
    let mut first = first;
    first.patch.album = Some(String::new());
    first.patch.artist = Some("Unknown Artist".into());
    assert!(service::add(&d.ctx, &[first, second], None, false, true).is_err());
    assert!(d.ctx.lib().unwrap().tracks.is_empty());
}
#[test]
fn batch_manifest_paths_are_relative_and_typos_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("songs.json");
    fs::write(
        &file,
        r#"{"songs":[{"source":"audio.m4a","title":"Example","cover":"cover.png"}]}"#,
    )
    .unwrap();
    let entries: Vec<service::Input> = service::read_manifest(&file, "songs").unwrap();
    assert_eq!(
        std::path::Path::new(&entries[0].source),
        temp.path().canonicalize().unwrap().join("audio.m4a")
    );
    fs::write(
        &file,
        r#"{"songs":[{"source":"audio.m4a","titel":"Typo"}]}"#,
    )
    .unwrap();
    assert!(service::read_manifest::<service::Input>(&file, "songs").is_err());
}
#[test]
fn youtube_normalization_never_imports_a_radio_playlist() {
    assert_eq!(
        media::youtube_url(
            "https://www.youtube.com/watch?v=abcdefghijk&list=RDabcdefghijk&start_radio=1"
        )
        .unwrap(),
        "https://www.youtube.com/watch?v=abcdefghijk"
    );
    assert_eq!(
        media::youtube_url("https://youtu.be/abcdefghijk?t=15").unwrap(),
        "https://www.youtube.com/watch?v=abcdefghijk"
    );
    for bad in [
        "http://youtu.be/abcdefghijk",
        "https://youtube.com.evil/watch?v=abcdefghijk",
        "https://youtube.com/playlist?list=PL123",
        "https://youtube.com/watch?v=short",
    ] {
        assert!(media::youtube_url(bad).is_err());
    }
}
#[test]
fn cli_help_and_disconnected_doctor_do_not_need_helpers() {
    let exe = env!("CARGO_BIN_EXE_podsprout");
    let out = Command::new(exe).arg("--help").output().unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("Add audio files")
    );
    let temp = tempfile::tempdir().unwrap();
    let out = Command::new(exe)
        .arg("--state")
        .arg(temp.path())
        .args(["--device", "/definitely/missing/ipod", "--json", "doctor"])
        .output()
        .unwrap();
    assert!(out.status.success());
    serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap();
}
#[test]
fn optional_saved_device_database_is_read_only() {
    let Ok(path) = std::env::var("PODSPROUT_TEST_DB") else {
        return;
    };
    let guid = std::env::var("PODSPROUT_TEST_GUID").unwrap();
    let bytes = fs::read(path).unwrap();
    let lib = Library::parse(bytes.clone(), &guid).unwrap();
    assert!(!lib.tracks.is_empty());
    assert_eq!(
        lib.render(lib.raw_tracks.clone(), &BTreeMap::new(), &[], false, false)
            .unwrap(),
        bytes
    );
}

#[test]
fn cli_dry_run_apply_json_and_relative_export_work_end_to_end() {
    let mut d = Device::new();
    let exe = env!("CARGO_BIN_EXE_podsprout");
    let base = |json: bool| {
        let mut cmd = Command::new(exe);
        cmd.arg("--state")
            .arg(&d.ctx.state)
            .arg("--device")
            .arg(&d.root)
            .args(["--guid", GUID])
            .env("PODSPROUT_FFMPEG", "/missing/optional-helper");
        if json {
            cmd.arg("--json");
        }
        cmd
    };
    let out = base(true)
        .arg("add")
        .arg(fixture("tone.m4a"))
        .args([
            "--title",
            "CLI Song",
            "--artist",
            "Example Artist",
            "--playlist",
            "Example Mix",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let preview: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(preview["status"], "preview");
    assert_eq!(
        preview["details"][0]["channel_check"]["status"],
        "unavailable"
    );
    assert!(preview["details"][0]["audio_checks"].is_null());
    assert_eq!(preview["details"][0]["playlist"], "Example Mix");
    assert_eq!(
        preview["details"][0]["playlists"],
        serde_json::json!(["Example Mix"])
    );
    assert!(d.ctx.lib().unwrap().tracks.is_empty());
    let saved = base(false)
        .arg("apply")
        .arg(preview["plan"].as_str().unwrap())
        .arg("--dry-run")
        .output()
        .unwrap();
    assert!(
        saved.status.success(),
        "{}",
        String::from_utf8_lossy(&saved.stderr)
    );
    assert!(String::from_utf8_lossy(&saved.stdout).contains("Playlists: Example Mix"));
    let out = base(true)
        .arg("apply")
        .arg(preview["plan"].as_str().unwrap())
        .arg("--yes")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let applied: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(applied["status"], "applied");
    assert_eq!(applied["details"], preview["details"]);
    let out = base(true)
        .args(["export", "inventory.json"])
        .current_dir(d.temp.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(d.temp.path().join("inventory.json").is_file());
    d.ctx.reload().unwrap();
    let lib = d.ctx.lib().unwrap();
    assert_eq!(lib.tracks.len(), 1);
    let playlist = lib
        .playlists
        .iter()
        .find(|p| p.name == "Example Mix")
        .unwrap();
    assert_eq!(playlist.members, [lib.tracks[0].id]);
}

#[test]
fn import_preview_lists_each_playlist_once_and_excludes_the_main_library() {
    let d = Device::new();
    let mut without_category = d.input("No Category", "Focus");
    without_category.category = None;
    let entries = [
        d.input("Both Destinations", "Focus"),
        d.input("Overlapping Destination", "Example Mix"),
        without_category.clone(),
    ];
    let plan = service::add(&d.ctx, &entries, Some("Example Mix"), false, false).unwrap();
    for (detail, expected) in plan.data.details.iter().zip([
        serde_json::json!(["Focus", "Example Mix"]),
        serde_json::json!(["Example Mix"]),
        serde_json::json!(["Example Mix"]),
    ]) {
        assert_eq!(detail["playlists"], expected);
    }
    let plan = service::add(&d.ctx, &[without_category], None, false, false).unwrap();
    assert!(plan.data.details[0]["playlist"].is_null());
    assert_eq!(plan.data.details[0]["playlists"], serde_json::json!([]));
}

#[test]
fn cli_apply_reports_success_and_backup_when_local_labels_are_corrupt() {
    let mut d = Device::new();
    let plan = service::add(&d.ctx, &[d.input("New Song", "Focus")], None, false, true).unwrap();
    let labels = d.ctx.state.join("labels.json");
    fs::write(&labels, b"{").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_podsprout"))
        .arg("--state")
        .arg(&d.ctx.state)
        .arg("--device")
        .arg(&d.root)
        .args(["--guid", GUID, "--json", "apply"])
        .arg(&plan.folder)
        .arg("--yes")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(
        stderr.contains("iPod update applied") && stderr.contains("local category labels"),
        "{stderr}"
    );
    let output: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(output["status"], "applied");
    let backup = std::path::Path::new(output["backup"].as_str().unwrap());
    assert!(backup.join("files").join(DB).is_file());
    let persisted = transaction::Plan::load(&plan.folder).unwrap();
    assert_eq!(persisted.data.status, "applied");
    assert_eq!(persisted.data.backup.as_deref(), Some(backup));
    assert_eq!(fs::read(labels).unwrap(), b"{");
    d.ctx.reload().unwrap();
    assert_eq!(d.ctx.lib().unwrap().tracks[0].meta.title, "New Song");
}

#[test]
fn selected_categories_adopt_existing_members_and_can_be_emptied() {
    let mut d = Device::new();
    d.add("First Song", "Acoustic");
    let first = d.ctx.lib().unwrap().tracks[0].id;
    let mut custom = service::playlist(&d.ctx, "Custom", &[first], false).unwrap();
    service::apply(&mut d.ctx, &mut custom).unwrap();
    // Explicit labels take precedence when adopting another playlist.
    service::label(&d.ctx, "Custom", &[first]).unwrap();
    let mut organize = service::organize(&d.ctx).unwrap();
    service::apply(&mut d.ctx, &mut organize).unwrap();
    assert!(
        d.ctx
            .lib()
            .unwrap()
            .playlists
            .iter()
            .find(|p| p.name == "Acoustic")
            .unwrap()
            .members
            .is_empty()
    );
    assert_eq!(
        d.ctx
            .lib()
            .unwrap()
            .playlists
            .iter()
            .find(|p| p.name == "Custom")
            .unwrap()
            .members,
        vec![first]
    );
}

#[test]
fn inconsistent_track_counts_and_orphaned_tracks_are_rejected() {
    let bytes = seeded_database(2);
    let lib = Library::parse(bytes.clone(), GUID).unwrap();
    let first = bytes.windows(4).position(|s| s == b"mhit").unwrap();
    let mut bad = bytes;
    set(&mut bad, first + 12, u32::MAX);
    let sig = signature(&bad, GUID).unwrap();
    bad[88..108].copy_from_slice(&sig);
    assert!(Library::parse(bad, GUID).is_err());
    let info = media::info(&fixture("tone.m4a")).unwrap();
    let meta = Metadata {
        title: "Orphan".into(),
        artist: "Example Artist".into(),
        ..Default::default()
    };
    let new = lib
        .new_track(&meta, &info, "iPod_Control/Music/F00/ORPHAN.m4a", &[])
        .unwrap();
    let mut tracks = lib.raw_tracks.clone();
    tracks.push(new);
    assert!(
        lib.render(tracks, &BTreeMap::new(), &[], true, true)
            .is_err()
    );
}
