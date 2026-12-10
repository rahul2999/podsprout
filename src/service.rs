//! Public operations. Every device mutation goes through a completed local plan.
use crate::{
    artwork,
    db::{DB, Library, Metadata, normal, u32_at},
    media,
    transaction::{self, Plan, atomic_json, device_path, hash},
};
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub device: PathBuf,
    pub guid: String,
}
pub fn state_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("PODSPROUT_STATE") {
        return p.into();
    }
    if let Some(p) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(p).join("podsprout");
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into()));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/podsprout")
    } else {
        home.join(".local/state/podsprout")
    }
}
pub fn expand_path(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(path)
}
pub fn discover() -> Vec<PathBuf> {
    let mut candidates = vec![];
    for base in ["/Volumes", "/media", "/run/media", "/mnt"] {
        if let Ok(entries) = fs::read_dir(base) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.join(DB).is_file() {
                    candidates.push(path);
                } else if let Ok(children) = fs::read_dir(&path) {
                    for child in children.flatten() {
                        if child.path().join(DB).is_file() {
                            candidates.push(child.path());
                        }
                    }
                }
            }
        }
    }
    candidates.sort();
    candidates.dedup();
    candidates
}
pub fn device_guid(root: &Path) -> Option<String> {
    if let Ok(text) = fs::read_to_string(root.join("iPod_Control/Device/SysInfo")) {
        for line in text.lines() {
            if let Some((key, value)) = line.split_once(':')
                && key.eq_ignore_ascii_case("FirewireGuid")
            {
                let v = value.trim().trim_start_matches("0x");
                if v.len() == 16 && v.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return Some(v.to_uppercase());
                }
            }
        }
    }
    if let Ok(text) = fs::read_to_string(root.join("iPod_Control/Device/SysInfoExtended"))
        && let Some((_, tail)) = text.split_once("<key>FireWireGUID</key>")
    {
        if let Some((_, value)) = tail.split_once("<string>")
            && let Some((value, _)) = value.split_once("</string>")
        {
            let v = value.trim().trim_start_matches("0x");
            if v.len() == 16 && v.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Some(v.to_uppercase());
            }
        }
        if let Some((_, value)) = tail.split_once("<integer>")
            && let Some((value, _)) = value.split_once("</integer>")
            && let Ok(v) = value.trim().parse::<u64>()
        {
            return Some(format!("{v:016X}"));
        }
    }
    None
}
pub struct Context {
    pub root: PathBuf,
    pub guid: String,
    pub state: PathBuf,
    pub library: Option<Library>,
}
impl Context {
    pub fn open(
        state: PathBuf,
        device: Option<PathBuf>,
        guid: Option<String>,
        connect: bool,
    ) -> Result<Self> {
        let config_path = state.join("config.json");
        let config: Config = if config_path.exists() {
            serde_json::from_reader(File::open(config_path)?)?
        } else {
            Config::default()
        };
        let root = if let Some(device) = device {
            device
        } else if !config.device.as_os_str().is_empty() {
            config.device
        } else {
            let found = discover();
            ensure!(
                found.len() <= 1,
                "Multiple iPods detected. Select one with --device PATH."
            );
            found.into_iter().next().unwrap_or_default()
        };
        let root = if !root.as_os_str().is_empty() && root.is_dir() {
            root.canonicalize()?
        } else {
            root
        };
        let guid = guid
            .or({
                if config.guid.is_empty() {
                    None
                } else {
                    Some(config.guid)
                }
            })
            .or_else(|| device_guid(&root))
            .unwrap_or_default();
        let library = if connect {
            ensure!(
                !root.as_os_str().is_empty(),
                "No iPod found. Connect it, then run podsprout init --device /Volumes/IPOD."
            );
            Some(Library::parse(
                fs::read(device_path(&root, DB)?)
                    .context("No iPod library; this tool does not initialize blank devices")?,
                &guid,
            )?)
        } else {
            None
        };
        Ok(Self {
            root,
            guid,
            state,
            library,
        })
    }
    pub fn lib(&self) -> Result<&Library> {
        self.library.as_ref().context("Library is not connected")
    }
    pub fn reload(&mut self) -> Result<()> {
        self.library = Some(Library::parse(
            fs::read(device_path(&self.root, DB)?)?,
            &self.guid,
        )?);
        Ok(())
    }
    pub fn plan(&self, description: &str) -> Result<Plan> {
        Plan::new(&self.state, &self.root, &self.guid, description)
    }
    pub fn init(&self) -> Result<()> {
        ensure!(
            self.library.is_some(),
            "Connect and validate the iPod first"
        );
        fs::create_dir_all(&self.state)?;
        atomic_json(
            &self.state.join("config.json"),
            &Config {
                device: self.root.canonicalize()?,
                guid: self.guid.clone(),
            },
        )
    }
    pub fn labels(&self) -> Result<BTreeMap<String, String>> {
        let file = self.state.join("labels.json");
        if file.exists() {
            Ok(serde_json::from_reader(File::open(file)?)?)
        } else {
            Ok(BTreeMap::new())
        }
    }
    pub fn categories(&self) -> Result<BTreeSet<String>> {
        let file = self.state.join("categories.json");
        let mut names: BTreeSet<String> = if file.exists() {
            serde_json::from_reader(File::open(file)?)?
        } else {
            BTreeSet::new()
        };
        names.extend(self.labels()?.into_values());
        for name in &names {
            category_name(name)?;
        }
        Ok(names)
    }
    pub fn save_labels(&self, labels: &BTreeMap<String, String>) -> Result<()> {
        let mut names = self.categories()?;
        names.extend(labels.values().cloned());
        atomic_json(&self.state.join("categories.json"), &names)?;
        atomic_json(&self.state.join("labels.json"), labels)
    }
}
pub fn status(ctx: &Context) -> Result<Value> {
    let lib = ctx.lib()?;
    Ok(
        json!({"device":ctx.root,"tracks":lib.tracks.len(),"playlists":lib.playlists,"free_bytes":fs2::available_space(&ctx.root)?,"database_version":"0x75","signature":"valid"}),
    )
}
#[derive(Debug, Serialize)]
pub struct Mismatch {
    pub id: u32,
    pub path: String,
    pub field: String,
}
#[derive(Debug, Serialize)]
pub struct Verification {
    pub tracks: usize,
    pub signature: String,
    pub issues: Vec<String>,
    pub metadata_mismatches: Vec<Mismatch>,
    pub missing_embedded_artwork: Vec<u32>,
    pub artwork: Option<artwork::Report>,
}
pub fn verify(
    ctx: &Context,
    plan: Option<&Plan>,
    decode: bool,
    strict_art: bool,
) -> Result<Verification> {
    let path = if let Some(plan) = plan {
        plan.get(&ctx.root, DB)?
    } else {
        device_path(&ctx.root, DB)?
    };
    let lib = Library::parse(fs::read(path)?, &ctx.guid)?;
    verify_library(&lib, &ctx.root, plan, decode, strict_art)
}
fn verify_library(
    lib: &Library,
    root: &Path,
    plan: Option<&Plan>,
    decode: bool,
    strict_art: bool,
) -> Result<Verification> {
    let get = |rel: &str| {
        if let Some(p) = plan {
            p.get(root, rel)
        } else {
            device_path(root, rel)
        }
    };
    let mut out = Verification {
        tracks: lib.tracks.len(),
        signature: "valid".into(),
        issues: vec![],
        metadata_mismatches: vec![],
        missing_embedded_artwork: vec![],
        artwork: None,
    };
    for t in &lib.tracks {
        let check = (|| {
            let path = get(&t.path)?;
            ensure!(path.is_file(), "Audio file is missing");
            ensure!(
                path.metadata()?.len() == u64::from(t.size),
                "File size differs from library"
            );
            let meta = media::tags(&path)?;
            let actual = serde_json::to_value(meta)?;
            let mut effective = t.meta.clone();
            if effective.artist.is_empty() {
                effective.artist = "Unknown Artist".into();
            }
            if effective.albumartist.is_empty() {
                effective.albumartist = effective.artist.clone();
            }
            let expected = serde_json::to_value(&effective)?;
            for (field, value) in expected.as_object().context("Invalid metadata")? {
                if actual.get(field) != Some(value) {
                    out.metadata_mismatches.push(Mismatch {
                        id: t.id,
                        path: t.path.clone(),
                        field: field.clone(),
                    });
                }
            }
            if let Some(cover) = media::cover(&path)? {
                media::decode_image(&cover)?;
            } else {
                out.missing_embedded_artwork.push(t.id);
            }
            if decode {
                media::decode(&path)?;
            }
            Ok::<_, anyhow::Error>(())
        })();
        if let Err(e) = check {
            out.issues.push(format!("{}: {e:#}", t.meta.title));
        }
    }
    match artwork::verify(lib, root, plan) {
        Ok(report) => out.artwork = Some(report),
        Err(e) => out.issues.push(format!("Artwork cache: {e:#}")),
    }
    if strict_art
        && (!out.missing_embedded_artwork.is_empty()
            || out.artwork.as_ref().is_some_and(|a| !a.missing.is_empty()))
    {
        out.issues.push("Artwork is missing for some songs".into());
    }
    Ok(out)
}
pub fn apply(ctx: &mut Context, plan: &mut Plan) -> Result<PathBuf> {
    let changed: HashSet<String> = plan
        .data
        .changes
        .iter()
        .filter(|c| c.path.starts_with("iPod_Control/Music/"))
        .map(|c| c.path.clone())
        .collect();
    let strict = plan.data.notes.iter().any(|n| n == "require-art");
    let backup = transaction::apply(plan, &ctx.root, &ctx.state, &ctx.guid, |staged| {
        let report = verify(ctx, staged, false, strict)?;
        ensure!(
            report.issues.is_empty(),
            "Library did not verify: {}",
            report.issues.join("; ")
        );
        ensure!(
            !report
                .metadata_mismatches
                .iter()
                .any(|m| changed.contains(&m.path)),
            "Changed song tags do not match the library"
        );
        Ok(())
    })?;
    if let Err(error) = ctx.reload() {
        ctx.library = None;
        eprintln!("Warning: iPod update applied, but the library could not be reloaded: {error:#}");
    }
    if !plan.data.labels.is_empty() {
        let saved = ctx.labels().and_then(|mut labels| {
            labels.extend(plan.data.labels.clone());
            ctx.save_labels(&labels)
        });
        if let Err(error) = saved {
            eprintln!(
                "Warning: iPod update applied, but local category labels could not be saved: {error:#}"
            );
        }
    }
    Ok(backup)
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub albumartist: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub trackcount: Option<u32>,
    pub disc: Option<u32>,
    pub disccount: Option<u32>,
}
impl Patch {
    pub fn apply(&self, meta: &mut Metadata) -> Result<()> {
        for (dest, value) in [
            (&mut meta.title, &self.title),
            (&mut meta.artist, &self.artist),
            (&mut meta.album, &self.album),
            (&mut meta.albumartist, &self.albumartist),
            (&mut meta.genre, &self.genre),
            (&mut meta.composer, &self.composer),
        ] {
            if let Some(value) = value {
                *dest = value.clone();
            }
        }
        for (dest, value) in [
            (&mut meta.year, self.year),
            (&mut meta.track, self.track),
            (&mut meta.trackcount, self.trackcount),
            (&mut meta.disc, self.disc),
            (&mut meta.disccount, self.disccount),
        ] {
            if let Some(value) = value {
                *dest = value;
            }
        }
        if self.artist.is_some() && self.albumartist.is_none() {
            meta.albumartist = meta.artist.clone();
        }
        meta.validate()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Input {
    pub source: String,
    #[serde(flatten)]
    pub patch: Patch,
    pub cover: Option<String>,
    pub category: Option<String>,
    #[serde(default)]
    pub allow_duplicate: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edit {
    pub id: u32,
    #[serde(flatten)]
    pub patch: Patch,
    pub cover: Option<String>,
}
pub fn read_manifest<T: serde::de::DeserializeOwned>(path: &Path, key: &str) -> Result<Vec<T>> {
    let value: Value = serde_json::from_reader(File::open(path)?)?;
    let entries = if value.is_array() {
        value
    } else {
        ensure!(
            value
                .as_object()
                .is_some_and(|m| m.len() == 1 && m.contains_key(key)),
            "Manifest needs a single '{key}' array"
        );
        value[key].clone()
    };
    let mut entries = entries
        .as_array()
        .context("Manifest must contain a list")?
        .clone();
    let allowed = [
        "source",
        "id",
        "title",
        "artist",
        "album",
        "albumartist",
        "genre",
        "composer",
        "year",
        "track",
        "trackcount",
        "disc",
        "disccount",
        "cover",
        "category",
        "allow_duplicate",
    ];
    for entry in &mut entries {
        let map = entry
            .as_object_mut()
            .context("Each manifest entry must be an object")?;
        for k in map.keys() {
            ensure!(allowed.contains(&k.as_str()), "Unknown manifest field: {k}");
        }
        for field in ["source", "cover"] {
            if let Some(Value::String(value)) = map.get_mut(field)
                && !value.starts_with("https://")
            {
                let p = expand_path(value);
                if !p.is_absolute() {
                    *value = path
                        .canonicalize()?
                        .parent()
                        .context("No manifest directory")?
                        .join(p)
                        .to_string_lossy()
                        .into();
                }
            }
        }
    }
    Ok(serde_json::from_value(Value::Array(entries))?)
}
fn playlist_merge(lib: &Library, name: &str, ids: &[u32], append: bool) -> Result<Vec<u32>> {
    let matches: Vec<_> = lib
        .playlists
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(name))
        .collect();
    ensure!(matches.len() <= 1, "Ambiguous existing playlist name");
    ensure!(
        !matches.first().is_some_and(|p| p.main),
        "Cannot replace main library"
    );
    let mut out = if append {
        matches
            .first()
            .map(|p| p.members.clone())
            .unwrap_or_default()
    } else {
        vec![]
    };
    for id in ids {
        if !out.contains(id) {
            out.push(*id);
        }
    }
    Ok(out)
}
fn category_name(value: &str) -> Result<&str> {
    ensure!(
        !value.trim().is_empty() && value.chars().count() <= 120 && !value.contains('\0'),
        "Category names must be 1–120 characters"
    );
    Ok(value)
}
fn seed_category(ctx: &Context, name: &str, labels: &mut BTreeMap<String, String>) -> Result<()> {
    let lib = ctx.lib()?;
    for pl in &lib.playlists {
        if pl.name.eq_ignore_ascii_case(name) {
            ensure!(!pl.main, "Cannot use the main library as a category");
            for id in &pl.members {
                let t = lib
                    .tracks
                    .iter()
                    .find(|t| t.id == *id)
                    .context("Unknown category member")?;
                labels.entry(t.dbid.clone()).or_insert_with(|| name.into());
            }
        }
    }
    Ok(())
}

pub fn add(
    ctx: &Context,
    entries: &[Input],
    playlist: Option<&str>,
    fetch_art: bool,
    require_art: bool,
) -> Result<Plan> {
    ensure!(
        !entries.is_empty(),
        "Supply audio files, URLs or a batch manifest"
    );
    let lib = ctx.lib()?;
    let mut plan = ctx.plan("Add songs")?;
    let mut duplicates: HashSet<_> = lib
        .tracks
        .iter()
        .map(|t| (normal(&t.meta.title), normal(&t.meta.artist)))
        .collect();
    let mut sources = HashSet::new();
    for t in &lib.tracks {
        if let Some(url) = media::source_url(&device_path(&ctx.root, &t.path)?)? {
            sources.insert(url);
        }
    }
    let mut extra = vec![];
    let mut paths: HashSet<_> = lib.tracks.iter().map(|t| t.path.clone()).collect();
    for (index, entry) in entries.iter().enumerate() {
        let folder = plan.folder.join("inputs").join(index.to_string());
        fs::create_dir_all(&folder)?;
        let (source, mut meta, thumbnail, url, video_duration_ms) =
            if entry.source.starts_with("https://") {
                let canonical = media::youtube_url(&entry.source)?;
                if sources.contains(&canonical) {
                    plan.data
                        .notes
                        .push(format!("Skipped existing video: {canonical}"));
                    continue;
                }
                let downloaded = media::youtube(&canonical, &folder)?;
                (
                    downloaded.audio,
                    downloaded.metadata,
                    downloaded.thumbnail,
                    Some(downloaded.url),
                    downloaded.duration_ms,
                )
            } else {
                let source = expand_path(&entry.source)
                    .canonicalize()
                    .with_context(|| format!("Audio not found: {}", entry.source))?;
                let meta = media::tags(&source)?;
                let url = media::source_url(&source)?;
                (source, meta, None, url, None)
            };
        if url.as_ref().is_some_and(|url| sources.contains(url)) {
            plan.data
                .notes
                .push(format!("Skipped existing source: {}", meta.title));
            continue;
        }
        entry.patch.apply(&mut meta)?;
        let identity = (normal(&meta.title), normal(&meta.artist));
        if duplicates.contains(&identity) && !entry.allow_duplicate {
            plan.data.notes.push(format!(
                "Skipped matching title/artist: {} — {}",
                meta.title, meta.artist
            ));
            continue;
        }
        let category = entry.category.as_deref().map(category_name).transpose()?;
        let media::PreparedAudio {
            path: audio,
            converted,
            channel_check,
            checks,
        } = media::prepare_import(&source, &folder.join("prepared"), video_duration_ms)
            .with_context(|| format!("Could not prepare audio for {}", meta.title))?;
        let mut cover = if let Some(image) = &entry.cover {
            Some(media::image_input(image, &folder)?)
        } else if media::is_webm(&source) {
            None
        } else {
            media::cover(&source)?
        };
        if cover.is_none() && fetch_art {
            match media::catalogue(&meta, &folder) {
                Ok(value) => cover = value,
                Err(e) => plan.data.notes.push(format!("Cover lookup failed: {e:#}")),
            }
        }
        if cover.is_none()
            && let Some(thumbnail) = thumbnail
        {
            match media::image_input(&thumbnail, &folder) {
                Ok(image) => {
                    cover = Some(image);
                    plan.data.notes.push(format!(
                        "{}: using the selected video's thumbnail; album artwork was not verified.",
                        meta.title
                    ));
                }
                Err(e) => plan
                    .data
                    .notes
                    .push(format!("Video artwork unavailable: {e:#}")),
            }
        }
        ensure!(
            !require_art || cover.is_some(),
            "No artwork for {}. Supply --cover or omit --require-art.",
            meta.title
        );
        media::write_tags(&audio, &meta, cover.as_deref(), url.as_deref())?;
        let info = media::info(&audio)?;
        let ext = if info.format == "mp3" { "mp3" } else { "m4a" };
        let path = loop {
            let path = format!("iPod_Control/Music/F00/{:08X}.{ext}", rand::random::<u32>());
            if !paths.contains(&path) && !device_path(&ctx.root, &path)?.exists() {
                paths.insert(path.clone());
                break path;
            }
        };
        let raw = lib.new_track(&meta, &info, &path, &extra)?;
        let track = crate::db::track(&raw)?;
        if let Some(label) = &entry.category {
            plan.data.labels.insert(track.dbid.clone(), label.clone());
        }
        let playlists: Vec<_> = category
            .into_iter()
            .chain(playlist.filter(|name| Some(*name) != category))
            .collect();
        plan.data.details.push(json!({
            "id": track.id,
            "metadata": meta,
            "audio": if converted {
                "Converted to 16-bit/44.1 kHz Apple Lossless"
            } else {
                "Encoded audio preserved"
            },
            "channel_check": channel_check,
            "audio_checks": checks,
            "artwork": cover.is_some(),
            "playlist": playlists.first(),
            "playlists": playlists,
        }));
        plan.add(&ctx.root, &path, Some(&audio))?;
        extra.push(raw);
        duplicates.insert(identity);
        if let Some(url) = url {
            sources.insert(url);
        }
    }
    if extra.is_empty() {
        plan.data
            .notes
            .push("No new songs; matching entries were skipped.".into());
        plan.ready()?;
        return Ok(plan);
    }
    let ids = extra
        .iter()
        .map(|r| u32_at(r, 16))
        .collect::<Result<Vec<_>>>()?;
    let mut updates = BTreeMap::new();
    if let Some(name) = playlist {
        updates.insert(name.into(), playlist_merge(lib, name, &ids, true)?);
    }
    let categories: BTreeSet<String> = plan.data.labels.values().cloned().collect();
    let extra_tracks = extra
        .iter()
        .map(|raw| crate::db::track(raw))
        .collect::<Result<Vec<_>>>()?;
    let mut old_labels = ctx.labels()?;
    for name in categories {
        let ids = extra_tracks
            .iter()
            .filter(|t| plan.data.labels.get(&t.dbid) == Some(&name))
            .map(|t| t.id)
            .collect::<Vec<_>>();
        let existing =
            updates
                .get(&name)
                .cloned()
                .unwrap_or(playlist_merge(lib, &name, &[], true)?);
        let mut merged = existing;
        for id in ids {
            if !merged.contains(&id) {
                merged.push(id);
            }
        }
        updates.insert(name.clone(), merged);
        seed_category(ctx, &name, &mut old_labels)?;
    }
    for (id, label) in old_labels {
        plan.data.labels.entry(id).or_insert(label);
    }
    let mut tracks = lib.raw_tracks.clone();
    tracks.extend(extra);
    let data = lib.render(tracks, &updates, &ids, true, true)?;
    let updated = Library::parse(data, &ctx.guid)?;
    let data = artwork::rebuild(
        &updated,
        &ctx.root,
        &mut plan,
        false,
        fetch_art,
        require_art,
    )?;
    plan.bytes(&ctx.root, DB, &data)?;
    if require_art {
        plan.data.notes.push("require-art".into());
    }
    plan.ready()?;
    Ok(plan)
}
pub fn edit(ctx: &Context, entries: &[Edit], require_art: bool) -> Result<Plan> {
    ensure!(!entries.is_empty(), "No metadata edits supplied");
    let lib = ctx.lib()?;
    let mut plan = ctx.plan("Edit metadata/artwork")?;
    let mut raw = lib.raw_tracks.clone();
    let mut seen = HashSet::new();
    for entry in entries {
        ensure!(seen.insert(entry.id), "Repeated track ID");
        let index = lib
            .tracks
            .iter()
            .position(|t| t.id == entry.id)
            .context("Unknown track ID")?;
        let t = &lib.tracks[index];
        let mut meta = t.meta.clone();
        entry.patch.apply(&mut meta)?;
        let source = device_path(&ctx.root, &t.path)?;
        let target = plan.folder.join("edited").join(&t.path);
        fs::create_dir_all(target.parent().context("No edit staging parent")?)?;
        fs::copy(&source, &target)?;
        let image = entry
            .cover
            .as_ref()
            .map(|c| media::image_input(c, &plan.folder))
            .transpose()?;
        let url = media::source_url(&source)?;
        media::write_tags(&target, &meta, image.as_deref(), url.as_deref())?;
        raw[index] = lib.edit(&raw[index], &meta, u32::try_from(target.metadata()?.len())?)?;
        plan.add(&ctx.root, &t.path, Some(&target))?;
        plan.data
            .details
            .push(json!({"id":t.id,"before":t.meta,"after":meta,"cover":entry.cover}));
    }
    let data = lib.render(raw, &BTreeMap::new(), &[], true, true)?;
    let data = artwork::rebuild(
        &Library::parse(data, &ctx.guid)?,
        &ctx.root,
        &mut plan,
        false,
        false,
        require_art,
    )?;
    plan.bytes(&ctx.root, DB, &data)?;
    if require_art {
        plan.data.notes.push("require-art".into());
    }
    plan.ready()?;
    Ok(plan)
}
pub fn repair_artwork(ctx: &Context, fetch: bool, require_art: bool) -> Result<Plan> {
    let mut plan = ctx.plan("Repair embedded and native artwork")?;
    let data = artwork::rebuild(ctx.lib()?, &ctx.root, &mut plan, true, fetch, require_art)?;
    plan.bytes(&ctx.root, DB, &data)?;
    if require_art {
        plan.data.notes.push("require-art".into());
    }
    plan.ready()?;
    Ok(plan)
}
pub fn playlist(ctx: &Context, name: &str, ids: &[u32], append: bool) -> Result<Plan> {
    ensure!(!ids.is_empty(), "Choose at least one song");
    let lib = ctx.lib()?;
    let ids = playlist_merge(lib, name, ids, append)?;
    let mut plan = ctx.plan(&format!("Update playlist: {name}"))?;
    plan.bytes(
        &ctx.root,
        DB,
        &lib.render(
            lib.raw_tracks.clone(),
            &BTreeMap::from([(name.into(), ids.clone())]),
            &[],
            false,
            false,
        )?,
    )?;
    plan.data
        .details
        .push(json!({"playlist":name,"songs":ids.len(),"append":append}));
    plan.ready()?;
    Ok(plan)
}
pub fn organize(ctx: &Context) -> Result<Plan> {
    let lib = ctx.lib()?;
    let labels = ctx.labels()?;
    let mut updates = BTreeMap::new();
    for name in ctx.categories()? {
        let mut selected: Vec<_> = lib
            .tracks
            .iter()
            .filter(|t| labels.get(&t.dbid) == Some(&name))
            .collect();
        selected.sort_by_key(|t| normal(&t.meta.title));
        updates.insert(name, selected.iter().map(|t| t.id).collect());
    }
    let mut plan = ctx.plan("Refresh category playlists")?;
    plan.bytes(
        &ctx.root,
        DB,
        &lib.render(lib.raw_tracks.clone(), &updates, &[], false, false)?,
    )?;
    for (name, ids) in updates {
        plan.data
            .details
            .push(json!({"playlist":name,"songs":ids.len()}));
    }
    plan.data
        .notes
        .push("Unclassified songs remain in the main library; categories are explicit.".into());
    plan.ready()?;
    Ok(plan)
}
pub fn label(ctx: &Context, category: &str, ids: &[u32]) -> Result<()> {
    category_name(category)?;
    let lib = ctx.lib()?;
    let mut labels = ctx.labels()?;
    seed_category(ctx, category, &mut labels)?;
    for id in ids {
        let t = lib
            .tracks
            .iter()
            .find(|t| t.id == *id)
            .context("Unknown track ID")?;
        labels.insert(t.dbid.clone(), category.into());
    }
    ctx.save_labels(&labels)
}
fn collect_files(root: &Path, directory: &Path, out: &mut Vec<String>) -> Result<()> {
    if !directory.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let rel = path
            .strip_prefix(root)?
            .to_str()
            .context("Non-UTF-8 device path")?
            .to_string();
        let safe = device_path(root, &rel)?;
        if safe.is_dir() {
            collect_files(root, &safe, out)?;
        } else if safe.is_file()
            && !safe
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with("._")
        {
            out.push(rel);
        }
    }
    out.sort();
    Ok(())
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema: u32,
    kind: String,
    guid: String,
    files: BTreeMap<String, String>,
}
pub fn snapshot(ctx: &Context) -> Result<PathBuf> {
    let _ = ctx.lib()?;
    let folder = ctx.state.join("snapshots").join(transaction::unique_id());
    fs::create_dir_all(folder.parent().context("No snapshot directory")?)?;
    fs::create_dir(&folder)?;
    if let Err(error) = copy_snapshot(ctx, &folder) {
        let _ = fs::remove_dir_all(&folder);
        return Err(error);
    }
    Ok(folder)
}
fn copy_snapshot(ctx: &Context, folder: &Path) -> Result<()> {
    let live_db = device_path(&ctx.root, DB)?;
    let before = hash(&live_db)?;
    let copied = folder.join("files");
    let mut paths = vec![];
    for directory in ["iTunes", "Artwork", "Music"] {
        collect_files(
            &ctx.root,
            &ctx.root.join("iPod_Control").join(directory),
            &mut paths,
        )?;
    }
    let mut files = BTreeMap::new();
    for rel in paths {
        let source = device_path(&ctx.root, &rel)?;
        let expected = hash(&source)?;
        let target = copied.join(&rel);
        fs::create_dir_all(target.parent().context("No backup directory")?)?;
        fs::copy(&source, &target)?;
        ensure!(
            hash(&target)? == expected && hash(&source)? == expected,
            "File changed during snapshot; retry with syncing closed"
        );
        files.insert(rel, expected);
    }
    let lib = Library::parse(fs::read(device_path(&copied, DB)?)?, &ctx.guid)?;
    let report = verify_library(&lib, &copied, None, false, false)?;
    ensure!(
        report.issues.is_empty(),
        "Snapshot did not verify: {}",
        report.issues.join("; ")
    );
    let missing_artwork: HashSet<_> = report
        .artwork
        .context("Snapshot has no artwork report")?
        .missing
        .into_iter()
        .collect();
    ensure!(
        !lib.tracks
            .iter()
            .any(|t| t.artwork_id != 0 && missing_artwork.contains(&t.id)),
        "Snapshot did not verify: linked artwork is missing or incomplete"
    );
    ensure!(
        files.get(DB) == Some(&before) && hash(&live_db)? == before,
        "Library changed during snapshot; retry with syncing closed"
    );
    atomic_json(
        &folder.join("manifest.json"),
        &Snapshot {
            schema: 1,
            kind: "snapshot".into(),
            guid: ctx.guid.clone(),
            files,
        },
    )
}
pub fn restore(ctx: &Context, backup: &Path) -> Result<Plan> {
    let value: Value = serde_json::from_reader(File::open(backup.join("manifest.json"))?)?;
    if value["kind"] != "snapshot" {
        return transaction::restore(backup, &ctx.root, &ctx.state, &ctx.guid);
    }
    let saved: Snapshot = serde_json::from_value(value)?;
    ensure!(
        saved.schema == 1 && saved.guid == ctx.guid,
        "Snapshot belongs to another device"
    );
    let mut plan = ctx.plan("Restore full snapshot (removes later music/cache files)")?;
    for (rel, expected) in &saved.files {
        let source = device_path(&backup.join("files"), rel)?;
        ensure!(&hash(&source)? == expected, "Snapshot is corrupt");
        plan.add(&ctx.root, rel, Some(&source))?;
    }
    let mut existing = vec![];
    for directory in ["Music", "Artwork"] {
        collect_files(
            &ctx.root,
            &ctx.root.join("iPod_Control").join(directory),
            &mut existing,
        )?;
    }
    for rel in existing {
        if !saved.files.contains_key(&rel) {
            plan.add(&ctx.root, &rel, None)?;
        }
    }
    plan.ready()?;
    Ok(plan)
}
pub fn saved_items(state: &Path, kind: &str) -> Result<Vec<Value>> {
    let mut out = vec![];
    let parent = state.join(kind);
    if parent.exists() {
        for entry in fs::read_dir(parent)? {
            let path = entry?.path();
            let file = path.join(if kind == "plans" {
                "plan.json"
            } else {
                "manifest.json"
            });
            if file.is_file() {
                let data: Value = serde_json::from_reader(File::open(file)?)?;
                out.push(json!({"folder":path,"status":data["status"],"description":data["description"],"kind":data["kind"]}));
            }
        }
    }
    out.sort_by_key(|v| v["folder"].as_str().unwrap_or("").to_string());
    Ok(out)
}
pub fn compare(ctx: &Context, path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path)?;
    let entries: Vec<Value> = if path.extension().is_some_and(|s| s == "json") {
        let value: Value = serde_json::from_str(&text)?;
        if value.is_array() {
            serde_json::from_value(value)?
        } else {
            serde_json::from_value(value["songs"].clone())?
        }
    } else {
        text.lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| json!({"title":s}))
            .collect()
    };
    let mut matched = vec![];
    let mut missing = vec![];
    let mut ambiguous = vec![];
    for entry in entries {
        let title = entry
            .as_str()
            .or_else(|| entry["title"].as_str())
            .context("Every comparison entry needs a title")?;
        let artist = entry["artist"].as_str();
        let hits: Vec<_> = ctx
            .lib()?
            .tracks
            .iter()
            .filter(|t| {
                normal(&t.meta.title) == normal(title)
                    && artist.is_none_or(|a| normal(&t.meta.artist) == normal(a))
            })
            .collect();
        match hits.len() {
            0 => missing.push(entry),
            1 => matched.push(json!({"song":entry,"id":hits[0].id})),
            _ => ambiguous.push(json!({"song":entry,"candidates":hits})),
        }
    }
    Ok(
        json!({"matched":matched,"missing_exact_matches":missing,"needs_review":ambiguous,"note":"Review spelling, recording versions and artists before importing. Nothing was downloaded."}),
    )
}
