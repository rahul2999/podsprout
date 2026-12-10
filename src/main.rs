use anyhow::{Context as _, Result, ensure};
use clap::{Args, CommandFactory, Parser, Subcommand};
use podsprout::{
    db::normal,
    media,
    service::{self, Context, Input, Patch},
    transaction::{self, Plan},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Parser, Clone)]
#[command(
    version,
    about = "A small, careful music manager for iPod nano 3G",
    after_help = "Start with no arguments for the guided menu. No device writes occur before a preview and confirmation."
)]
struct Cli {
    #[arg(long, global = true)]
    device: Option<PathBuf>,
    #[arg(long, global = true)]
    guid: Option<String>,
    #[arg(long, global = true)]
    state: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Cmd>,
}
#[derive(Subcommand, Clone)]
enum Cmd {
    /// Open the guided terminal menu
    Menu,
    /// Detect dependencies and connected devices; no iPod writes
    Doctor,
    /// Validate and remember this iPod locally
    Init,
    /// Show song count, free space and playlists
    Status,
    /// Search songs and print the IDs used for playlists/edits
    List {
        #[arg(default_value = "")]
        query: String,
    },
    /// Save a complete library inventory as JSON or plain text
    Export { output: PathBuf },
    /// Check library, tags, audio files and native artwork
    Verify {
        #[arg(long)]
        decode: bool,
        #[arg(long)]
        strict_art: bool,
    },
    /// Add audio files or individual YouTube links
    Add {
        sources: Vec<String>,
        #[arg(long, conflicts_with = "sources")]
        manifest: Option<PathBuf>,
        #[command(flatten)]
        metadata: Box<MetadataArgs>,
        #[arg(long)]
        cover: Option<String>,
        #[arg(long,value_parser=["english","hindi","mantra","other"])]
        category: Option<String>,
        #[arg(long)]
        playlist: Option<String>,
        #[arg(long)]
        fetch_art: bool,
        #[arg(long)]
        require_art: bool,
        #[command(flatten)]
        action: Action,
    },
    /// Edit titles, metadata or covers using a JSON manifest of track IDs
    Edit {
        manifest: PathBuf,
        #[arg(long)]
        require_art: bool,
        #[command(flatten)]
        action: Action,
    },
    /// Rebuild native artwork and optionally look up missing album covers
    Artwork {
        #[arg(long)]
        fetch: bool,
        #[arg(long)]
        require_art: bool,
        #[command(flatten)]
        action: Action,
    },
    /// Create or replace a regular playlist; use --append to keep its songs
    Playlist {
        name: String,
        #[arg(required = true)]
        ids: Vec<u32>,
        #[arg(long)]
        append: bool,
        #[command(flatten)]
        action: Action,
    },
    /// Save explicit category labels locally, then run organize
    Label {
        #[arg(value_parser=["english","hindi","mantra","other"])]
        category: String,
        #[arg(required = true)]
        ids: Vec<u32>,
    },
    /// Refresh playlists from your explicit category labels
    Organize {
        #[command(flatten)]
        action: Action,
    },
    /// Make a full, verified local snapshot of music, artwork and library files
    Backup,
    /// List transaction backups and full snapshots
    Backups,
    /// List saved plans, including unfinished imports
    Plans,
    /// Restore a transaction backup or full snapshot
    Restore {
        backup: PathBuf,
        #[command(flatten)]
        action: Action,
    },
    /// Apply a completed saved plan after checking for intervening changes
    Apply {
        plan: PathBuf,
        #[command(flatten)]
        action: Action,
    },
    /// Compare a reviewed title/artist list with this iPod
    Compare {
        list: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Extract raw screenshot text locally for review (optional OCR helper)
    Screenshots {
        #[arg(required = true)]
        images: Vec<PathBuf>,
        #[arg(long)]
        output: PathBuf,
    },
}
#[derive(Args, Clone, Default)]
struct Action {
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
    #[arg(long)]
    dry_run: bool,
}
#[derive(Args, Clone, Default)]
struct MetadataArgs {
    #[arg(long)]
    title: Option<String>,
    #[arg(long)]
    artist: Option<String>,
    #[arg(long)]
    album: Option<String>,
    #[arg(long, alias = "albumartist")]
    album_artist: Option<String>,
    #[arg(long)]
    genre: Option<String>,
    #[arg(long)]
    composer: Option<String>,
    #[arg(long)]
    year: Option<u32>,
    #[arg(long)]
    track: Option<u32>,
    #[arg(long)]
    trackcount: Option<u32>,
    #[arg(long)]
    disc: Option<u32>,
    #[arg(long)]
    disccount: Option<u32>,
}
impl MetadataArgs {
    fn patch(&self) -> Patch {
        Patch {
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            albumartist: self.album_artist.clone(),
            genre: self.genre.clone(),
            composer: self.composer.clone(),
            year: self.year,
            track: self.track,
            trackcount: self.trackcount,
            disc: self.disc,
            disccount: self.disccount,
        }
    }
}
fn emit(value: &impl serde::Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
fn ask(prompt: &str) -> Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut line = String::new();
    ensure!(io::stdin().read_line(&mut line)? > 0, "Input closed");
    Ok(line.trim().trim_matches(['\'', '"']).to_string())
}
fn context(cli: &Cli, connect: bool) -> Result<Context> {
    Context::open(
        cli.state.clone().unwrap_or_else(service::state_dir),
        cli.device.clone(),
        cli.guid.clone(),
        connect,
    )
}
fn preview(ctx: &mut Context, plan: &mut Plan, action: &Action, json_output: bool) -> Result<()> {
    let writes = plan
        .data
        .changes
        .iter()
        .filter(|c| c.after.is_some())
        .count();
    let deletes = plan.data.changes.len() - writes;
    let mut report = json!({"plan":plan.folder,"description":plan.data.description,"files_to_write":writes,"files_to_delete":deletes,"details":plan.data.details,"notes":plan.data.notes,"status":"preview"});
    if !json_output {
        println!("\n{}", plan.data.description);
        for detail in &plan.data.details {
            if let Some(meta) = detail.get("metadata") {
                println!(
                    "  {} — {} [{}]",
                    meta["title"].as_str().unwrap_or(""),
                    meta["artist"].as_str().unwrap_or(""),
                    meta["album"].as_str().unwrap_or("")
                );
                println!("    {}", detail["audio"].as_str().unwrap_or(""));
                if let Some(check) = detail.get("channel_check") {
                    let check: media::ChannelCheck = serde_json::from_value(check.clone())?;
                    println!("    {check}");
                }
                if let Some(checks) = detail.get("audio_checks").filter(|value| !value.is_null()) {
                    let checks: media::AudioChecks = serde_json::from_value(checks.clone())?;
                    for finding in checks.findings {
                        println!("    Warning: {finding}");
                    }
                }
                if let Some(playlists) = detail["playlists"].as_array() {
                    let names: Vec<_> = playlists.iter().filter_map(Value::as_str).collect();
                    if !names.is_empty() {
                        println!("    Playlists: {}", names.join(", "));
                    }
                } else if let Some(name) = detail["playlist"].as_str() {
                    println!("    Playlists: {name}");
                }
            } else {
                println!("  {}", serde_json::to_string(detail)?);
            }
        }
        for note in &plan.data.notes {
            if note != "require-art" {
                println!("  {note}");
            }
        }
        println!(
            "{writes} files to write; {deletes} to delete.\nPlan: {}",
            plan.folder.display()
        );
    }
    if plan.data.changes.is_empty() {
        if json_output {
            report["status"] = json!("unchanged");
            emit(&report)?;
        } else {
            println!("No changes needed.");
        }
        return Ok(());
    }
    let yes = action.yes
        || (!action.dry_run
            && !json_output
            && io::stdin().is_terminal()
            && ask("Apply with a verified backup? [y/N] ")?.eq_ignore_ascii_case("y"));
    if yes {
        let backup = service::apply(ctx, plan)?;
        if json_output {
            report["status"] = json!("applied");
            report["backup"] = json!(backup);
        } else {
            println!(
                "Updated iPod. Backup: {}\nEject in your file manager before disconnecting.",
                backup.display()
            );
        }
    } else if !json_output {
        println!(
            "iPod unchanged. Apply later: podsprout apply {:?} --yes",
            plan.folder
        );
    }
    if json_output {
        emit(&report)?;
    }
    Ok(())
}
fn doctor(cli: &Cli) -> Result<()> {
    let ctx = context(cli, false)?;
    let mut helpers = serde_json::Map::new();
    for name in [
        "ffmpeg",
        "yt-dlp",
        "node",
        "deno",
        "curl",
        "swift",
        "tesseract",
    ] {
        helpers.insert(name.into(), json!(media::helper(name)));
    }
    let mut result = json!({"version":env!("CARGO_PKG_VERSION"),"state":ctx.state,"device":if ctx.root.as_os_str().is_empty(){None}else{Some(&ctx.root)},"detected_devices":service::discover(),"helpers":helpers});
    if !ctx.root.as_os_str().is_empty() && ctx.root.join(podsprout::db::DB).is_file() {
        match context(cli, true) {
            Ok(c) => {
                result["library"] = json!({"signature":"valid","songs":c.lib()?.tracks.len()});
            }
            Err(e) => {
                result["library_error"] = json!(format!("{e:#}"));
            }
        }
    }
    if cli.json {
        emit(&result)?;
    } else {
        println!(
            "Podsprout {}\nState: {}",
            env!("CARGO_PKG_VERSION"),
            ctx.state.display()
        );
        println!(
            "Device: {}",
            if ctx.root.as_os_str().is_empty() {
                "not connected".into()
            } else {
                ctx.root.display().to_string()
            }
        );
        if let Some(error) = result.get("library_error") {
            println!("Library: {error}");
        } else if result.get("library").is_some() {
            println!("Library: valid, {} songs", result["library"]["songs"]);
        }
        println!("\nOptional helpers (compatible MP3/AAC imports need none):");
        for (name, path) in helpers {
            println!("  {name}: {}", path.as_str().unwrap_or("not installed"));
        }
        println!(
            "FFmpeg: conversion/full decoding. yt-dlp + JS runtime: YouTube. curl: remote artwork."
        );
    }
    ensure!(
        result.get("library_error").is_none(),
        "Library validation failed"
    );
    Ok(())
}
fn screenshots(cli: &Cli, inputs: &[PathBuf], output: &Path) -> Result<()> {
    let mut images = vec![];
    for input in inputs {
        if input.is_dir() {
            for entry in fs::read_dir(input)? {
                let path = entry?.path();
                if path.extension().is_some_and(|e| {
                    ["png", "jpg", "jpeg", "heic"]
                        .iter()
                        .any(|s| e.eq_ignore_ascii_case(s))
                }) {
                    images.push(path);
                }
            }
        } else {
            images.push(input.clone());
        }
    }
    images.sort();
    ensure!(
        !images.is_empty() && images.iter().all(|p| p.is_file()),
        "No images found, or an input path does not exist"
    );
    let mut text = String::new();
    if cfg!(target_os = "macos") && media::helper("swift").is_some() {
        let state = cli
            .state
            .clone()
            .unwrap_or_else(service::state_dir)
            .join("ocr");
        fs::create_dir_all(state.join("cache"))?;
        let script = state.join("ocr.swift");
        transaction::atomic_bytes(&script, include_bytes!("../assets/ocr.swift"))?;
        let out = Command::new(media::helper("swift").context("Swift unavailable")?)
            .arg("-module-cache-path")
            .arg(state.join("cache"))
            .arg(script)
            .args(&images)
            .output()?;
        ensure!(
            out.status.success(),
            "Vision OCR failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        text = String::from_utf8(out.stdout)?;
    } else {
        let ocr = media::helper("tesseract")
            .context("OCR needs macOS Swift/Command Line Tools or optional tesseract")?;
        for image in images {
            let out = Command::new(&ocr).arg(&image).arg("stdout").output()?;
            ensure!(
                out.status.success(),
                "OCR failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            text.push_str(&format!(
                "\n# {}\n{}",
                image.display(),
                String::from_utf8(out.stdout)?
            ));
        }
    }
    transaction::atomic_bytes(output, text.as_bytes())?;
    if cli.json {
        emit(&json!({"output":output,"requires_review":true}))?;
    } else {
        println!(
            "Saved raw text: {}\nReview titles/artists and remove UI text before using compare.",
            output.display()
        );
    }
    Ok(())
}
fn execute(cli: &Cli, cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Menu => return menu(cli),
        Cmd::Doctor => return doctor(cli),
        Cmd::Screenshots { images, output } => return screenshots(cli, &images, &output),
        Cmd::Backups | Cmd::Plans => {
            let state = cli.state.clone().unwrap_or_else(service::state_dir);
            let kind = if matches!(cmd, Cmd::Plans) {
                "plans"
            } else {
                "backups"
            };
            let mut values = service::saved_items(&state, kind)?;
            if kind == "backups" {
                values.extend(service::saved_items(&state, "snapshots")?);
            }
            return emit(&values);
        }
        _ => {}
    }
    let mut ctx = context(cli, !matches!(cmd, Cmd::Restore { .. } | Cmd::Apply { .. }))?;
    match cmd {
        Cmd::Init => {
            ctx.init()?;
            if cli.json {
                emit(&json!({"status":"configured","device":ctx.root,"state":ctx.state}))?;
            } else {
                println!(
                    "Configured {}. Run podsprout to open the menu.",
                    ctx.root.display()
                );
            }
        }
        Cmd::Status => {
            let value = service::status(&ctx)?;
            if cli.json {
                emit(&value)?;
            } else {
                println!(
                    "{} songs · {:.2} GB free",
                    ctx.lib()?.tracks.len(),
                    value["free_bytes"].as_u64().unwrap_or(0) as f64 / 1e9
                );
                for pl in &ctx.lib()?.playlists {
                    println!("  {} ({})", pl.name, pl.members.len());
                }
            }
        }
        Cmd::List { query } => {
            let tracks: Vec<_> = ctx
                .lib()?
                .tracks
                .iter()
                .filter(|t| {
                    normal(&format!(
                        "{} {} {}",
                        t.meta.title, t.meta.artist, t.meta.album
                    ))
                    .contains(&normal(&query))
                })
                .collect();
            if cli.json {
                emit(&tracks)?;
            } else {
                for t in tracks {
                    println!(
                        "{:5}  {} — {} [{}]",
                        t.id, t.meta.title, t.meta.artist, t.meta.album
                    );
                }
            }
        }
        Cmd::Export { output } => {
            let content = if output.extension().is_some_and(|s| s == "txt") {
                ctx.lib()?
                    .tracks
                    .iter()
                    .map(|t| format!("{} — {} [{}]\n", t.meta.title, t.meta.artist, t.meta.album))
                    .collect::<String>()
                    .into_bytes()
            } else {
                serde_json::to_vec_pretty(
                    &json!({"tracks":ctx.lib()?.tracks,"playlists":ctx.lib()?.playlists}),
                )?
            };
            transaction::atomic_bytes(&output, &content)?;
            println!("Saved: {}", output.display());
        }
        Cmd::Verify { decode, strict_art } => {
            let report = service::verify(&ctx, None, decode, strict_art)?;
            emit(&report)?;
            ensure!(
                report.issues.is_empty() && report.metadata_mismatches.is_empty(),
                "Library checks found issues; see report above"
            );
        }
        Cmd::Add {
            sources,
            manifest,
            metadata,
            cover,
            category,
            playlist,
            fetch_art,
            require_art,
            action,
        } => {
            let patch = metadata.patch();
            let has_overrides = serde_json::to_value(&patch)?
                .as_object()
                .context("Invalid overrides")?
                .values()
                .any(|v| !v.is_null());
            ensure!(
                !has_overrides || manifest.is_none() && sources.len() == 1,
                "Metadata overrides require one source; use per-song fields in a manifest for batches"
            );
            ensure!(
                cover.is_none() || sources.len() == 1,
                "--cover requires one source; use a manifest for batches"
            );
            let entries = if let Some(path) = manifest {
                let mut entries: Vec<Input> = service::read_manifest(&path, "songs")?;
                for entry in &mut entries {
                    if entry.category.is_none() {
                        entry.category = category.clone();
                    }
                }
                entries
            } else {
                sources
                    .into_iter()
                    .map(|source| Input {
                        source,
                        patch: patch.clone(),
                        cover: cover.clone(),
                        category: category.clone(),
                        allow_duplicate: false,
                    })
                    .collect()
            };
            let mut plan =
                service::add(&ctx, &entries, playlist.as_deref(), fetch_art, require_art)?;
            preview(&mut ctx, &mut plan, &action, cli.json)?;
        }
        Cmd::Edit {
            manifest,
            require_art,
            action,
        } => {
            let changes = service::read_manifest(&manifest, "changes")?;
            let mut plan = service::edit(&ctx, &changes, require_art)?;
            preview(&mut ctx, &mut plan, &action, cli.json)?;
        }
        Cmd::Artwork {
            fetch,
            require_art,
            action,
        } => {
            let mut plan = service::repair_artwork(&ctx, fetch, require_art)?;
            preview(&mut ctx, &mut plan, &action, cli.json)?;
        }
        Cmd::Playlist {
            name,
            ids,
            append,
            action,
        } => {
            let mut plan = service::playlist(&ctx, &name, &ids, append)?;
            preview(&mut ctx, &mut plan, &action, cli.json)?;
        }
        Cmd::Label { category, ids } => {
            service::label(&ctx, &category, &ids)?;
            println!("Saved categories locally. Run podsprout organize to update playlists.");
        }
        Cmd::Organize { action } => {
            let mut plan = service::organize(&ctx)?;
            preview(&mut ctx, &mut plan, &action, cli.json)?;
        }
        Cmd::Backup => {
            let backup = service::snapshot(&ctx)?;
            if cli.json {
                emit(&json!({"backup":backup}))?;
            } else {
                println!("Verified snapshot: {}", backup.display());
            }
        }
        Cmd::Restore { backup, action } => {
            let mut plan = service::restore(&ctx, &backup)?;
            preview(&mut ctx, &mut plan, &action, cli.json)?;
        }
        Cmd::Apply { plan, action } => {
            let mut plan = Plan::load(&plan)?;
            preview(&mut ctx, &mut plan, &action, cli.json)?;
        }
        Cmd::Compare { list, output } => {
            let value = service::compare(&ctx, &list)?;
            if let Some(path) = output {
                transaction::atomic_json(&path, &value)?;
                println!("Saved: {}", path.display());
            } else {
                emit(&value)?;
            }
        }
        _ => unreachable!("handled earlier"),
    }
    Ok(())
}
fn menu(cli: &Cli) -> Result<()> {
    ensure!(
        io::stdin().is_terminal(),
        "The menu requires a terminal; use podsprout --help for scriptable commands"
    );
    loop {
        println!(
            "\nPodsprout\n  1  Library and playlists\n  2  Add a song or YouTube link\n  3  Add songs from a JSON manifest\n  4  Check library and artwork\n  5  Repair artwork\n  6  Create/update a playlist\n  7  Full backup\n  8  Restore backup\n  9  Connection and helpers\n  0  Quit"
        );
        let choice = ask("Choose: ")?;
        let command = match choice.as_str() {
            "0" => return Ok(()),
            "1" => Cmd::Status,
            "2" => {
                let source = ask("Audio path or individual YouTube URL: ")?;
                let mut metadata = MetadataArgs::default();
                for (slot, prompt) in [
                    (&mut metadata.title, "Title"),
                    (&mut metadata.artist, "Artist"),
                    (&mut metadata.album, "Album"),
                ] {
                    let value = ask(&format!("{prompt} (blank keeps source tags): "))?;
                    if !value.is_empty() {
                        *slot = Some(value);
                    }
                }
                let cover = ask("Cover file (optional): ")?;
                let playlist = ask("Playlist name (optional): ")?;
                Cmd::Add {
                    sources: vec![source],
                    manifest: None,
                    metadata: Box::new(metadata),
                    cover: (!cover.is_empty()).then_some(cover),
                    category: None,
                    playlist: (!playlist.is_empty()).then_some(playlist),
                    fetch_art: false,
                    require_art: false,
                    action: Action::default(),
                }
            }
            "3" => Cmd::Add {
                sources: vec![],
                manifest: Some(service::expand_path(&ask("JSON manifest path: ")?)),
                metadata: Box::default(),
                cover: None,
                category: None,
                playlist: None,
                fetch_art: false,
                require_art: false,
                action: Action::default(),
            },
            "4" => Cmd::Verify {
                decode: false,
                strict_art: false,
            },
            "5" => Cmd::Artwork {
                fetch: ask("Look up missing covers online? [y/N] ")?.eq_ignore_ascii_case("y"),
                require_art: false,
                action: Action::default(),
            },
            "6" => {
                let name = ask("Playlist name: ")?;
                execute(
                    cli,
                    Cmd::List {
                        query: ask("Search songs (blank lists all): ")?,
                    },
                )?;
                let ids = ask("Track IDs separated by spaces: ")?
                    .split_whitespace()
                    .map(str::parse)
                    .collect::<std::result::Result<Vec<u32>, _>>()?;
                Cmd::Playlist {
                    name,
                    ids,
                    append: true,
                    action: Action::default(),
                }
            }
            "7" => Cmd::Backup,
            "8" => {
                execute(cli, Cmd::Backups)?;
                Cmd::Restore {
                    backup: service::expand_path(&ask("Backup folder path: ")?),
                    action: Action::default(),
                }
            }
            "9" => Cmd::Doctor,
            _ => continue,
        };
        if let Err(error) = execute(cli, command) {
            eprintln!("Stopped: {error:#}");
        }
    }
}
fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let command = cli.command.clone().unwrap_or_else(|| {
        if io::stdin().is_terminal() {
            Cmd::Menu
        } else {
            let _ = Cli::command().print_help();
            Cmd::Doctor
        }
    });
    match execute(&cli, command) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if cli.json {
                eprintln!("{}", json!({"error":format!("{error:#}")}));
            } else {
                eprintln!("Stopped: {error:#}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}
