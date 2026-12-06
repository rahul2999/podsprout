//! nano 3G RGB565 caches. Unchanged native artwork is reused during imports.
use crate::{
    db::{
        self, ART, Library, children, chunks, header, list_parts, list_section, pack, record, set,
        u32_at,
    },
    media,
    transaction::{Plan, device_path},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
};
const FORMATS: [(u32, u32); 4] = [(1055, 128), (1068, 128), (1060, 320), (1061, 56)];
fn empty() -> Result<Vec<u8>> {
    let mut sections = vec![];
    for (kind, magic) in [(1, b"mhli"), (2, b"mhla"), (3, b"mhlf")] {
        let mut sh = header(b"mhsd", 96);
        set(&mut sh, 12, kind);
        let mut entries = vec![];
        if kind == 3 {
            for (fmt, size) in FORMATS {
                let mut e = header(b"mhif", 124);
                set(&mut e, 8, 124);
                set(&mut e, 16, fmt);
                set(&mut e, 20, size * size * 2);
                entries.push(e);
            }
        }
        sections.push(list_section(sh, header(magic, 92), &entries)?);
    }
    let mut h = header(b"mhfd", 132);
    set(&mut h, 16, 2);
    set(&mut h, 20, 3);
    set(&mut h, 28, 1);
    h[48] = 2;
    pack(h, &sections.concat())
}
fn filename(name: &str) -> Vec<u8> {
    let payload: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let padding = (4 - (payload.len() + 36) % 4) % 4;
    let mut h = header(b"mhod", 36);
    for (p, n) in [
        (4, 24),
        (8, (36 + payload.len() + padding) as u32),
        (12, 3),
        (24, payload.len() as u32),
    ] {
        set(&mut h, p, n);
    }
    h[15] = padding as u8;
    h[28] = 2;
    h.extend(payload);
    h.resize(h.len() + padding, 0);
    h
}
fn thumbnail(image: &image::DynamicImage, size: u32) -> (Vec<u8>, [u16; 4]) {
    let fit = image
        .resize(size, size, image::imageops::FilterType::Lanczos3)
        .to_rgb8();
    let (w, h) = fit.dimensions();
    let (x, y) = ((size - w) / 2, (size - h) / 2);
    let mut out = vec![0u8; (size * size * 2) as usize];
    for (py, row) in fit.rows().enumerate() {
        for (px, pixel) in row.enumerate() {
            let [r, g, b] = pixel.0;
            let word = ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3);
            let offset = (((py as u32 + y) * size + px as u32 + x) * 2) as usize;
            out[offset..offset + 2].copy_from_slice(&word.to_le_bytes());
        }
    }
    (out, [y as u16, x as u16, (y + h) as u16, (x + w) as u16])
}
fn album_key(t: &db::Track) -> Option<(String, String)> {
    let artist = if t.meta.albumartist.is_empty() {
        &t.meta.artist
    } else {
        &t.meta.albumartist
    };
    if t.meta.album.trim().is_empty()
        || artist.is_empty()
        || artist == "Unknown Artist"
        || t.meta.album.ends_with(" — YouTube uploads")
    {
        None
    } else {
        Some((t.meta.album.to_lowercase(), artist.to_lowercase()))
    }
}
pub fn rebuild(
    lib: &Library,
    root: &Path,
    plan: &mut Plan,
    full: bool,
    fetch: bool,
    require_art: bool,
) -> Result<Vec<u8>> {
    let mut covers = HashMap::new();
    let mut shared = HashMap::new();
    for t in &lib.tracks {
        if let Some(cover) = media::cover(&plan.get(root, &t.path)?)? {
            media::decode_image(&cover)?;
            if let Some(key) = album_key(t) {
                shared.insert(key, cover.clone());
            }
            covers.insert(t.id, cover);
        }
    }
    let mut raw = lib.raw_tracks.clone();
    let mut missing = vec![];
    for (i, t) in lib.tracks.iter().enumerate() {
        if covers.contains_key(&t.id) {
            continue;
        }
        let mut image = album_key(t).and_then(|key| shared.get(&key).cloned());
        if image.is_none() && fetch {
            match media::catalogue(&t.meta, &plan.folder) {
                Ok(value) => image = value,
                Err(error) => plan.data.notes.push(format!(
                    "{}: cover lookup unavailable ({error})",
                    t.meta.title
                )),
            }
        }
        if let Some(image) = image {
            let source = plan.get(root, &t.path)?;
            let target = plan.folder.join("cover-edits").join(&t.path);
            fs::create_dir_all(target.parent().context("No artwork staging parent")?)?;
            fs::copy(&source, &target)?;
            let provenance = media::source_url(&source)?;
            media::write_tags(&target, &t.meta, Some(&image), provenance.as_deref())?;
            raw[i] = lib.edit(&raw[i], &t.meta, u32::try_from(target.metadata()?.len())?)?;
            plan.add(root, &t.path, Some(&target))?;
            covers.insert(t.id, image);
        } else {
            missing.push(t.meta.title.clone());
        }
    }
    ensure!(
        !require_art || missing.is_empty(),
        "Missing artwork for {}. Supply an explicit cover or omit --require-art.",
        missing.join(", ")
    );
    if !missing.is_empty() {
        plan.data.notes.push(format!(
            "{} songs have no embedded artwork; no cover was guessed.",
            missing.len()
        ));
    }
    let old_file = device_path(root, ART)?;
    let old = if old_file.exists() {
        fs::read(old_file)?
    } else {
        empty()?
    };
    ensure!(
        old.starts_with(b"mhfd") && u32_at(&old, 8)? as usize == old.len(),
        "Invalid ArtworkDB"
    );
    let sections = chunks(&old, u32_at(&old, 4)? as usize)?;
    ensure!(
        sections
            .iter()
            .map(|s| u32_at(s, 12))
            .collect::<Result<HashSet<_>>>()?
            == HashSet::from([1, 2, 3]),
        "Unsupported artwork sections"
    );
    let images = sections
        .iter()
        .find(|s| u32_at(s, 12).ok() == Some(1))
        .context("Missing artwork images")?;
    let (sh, lh, entries) = list_parts(images)?;
    let formats = sections
        .iter()
        .find(|s| u32_at(s, 12).ok() == Some(3))
        .context("Missing artwork formats")?;
    ensure!(
        list_parts(formats)?
            .2
            .iter()
            .map(|s| u32_at(s, 16))
            .collect::<Result<HashSet<_>>>()?
            == FORMATS.iter().map(|(id, _)| *id).collect(),
        "Unsupported artwork profile"
    );
    let by_id = entries
        .iter()
        .map(|e| Ok((u32_at(e, 16)?, e)))
        .collect::<Result<HashMap<_, _>>>()?;
    let mut next = entries
        .iter()
        .map(|e| u32_at(e, 16))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .context("Artwork ID overflow")?;
    let mut version = 1u32;
    let directory = root.join("iPod_Control/Artwork");
    if directory.exists() {
        for entry in fs::read_dir(directory)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if name.starts_with('F')
                && name.ends_with(".ithmb")
                && let Some(v) = name
                    .trim_end_matches(".ithmb")
                    .split('_')
                    .next_back()
                    .and_then(|s| s.parse::<u32>().ok())
            {
                version = version.max(v.checked_add(1).context("Cache version overflow")?);
            }
        }
    }
    let mut blobs: BTreeMap<u32, Vec<u8>> = FORMATS.iter().map(|(id, _)| (*id, vec![])).collect();
    let mut result = vec![];
    let mut regenerated = 0;
    for (i, t) in lib.tracks.iter().enumerate() {
        let n = u32_at(&raw[i], 4)? as usize;
        let mut h = raw[i][..n].to_vec();
        let changed = plan.data.changes.iter().any(|c| c.path == t.path);
        let existing = by_id.get(&t.artwork_id);
        if ((!full && !changed) || !covers.contains_key(&t.id))
            && existing.is_some_and(|e| e.get(20..28) == raw[i].get(112..120))
        {
            result.push((*existing.context("Missing cached entry")?).clone());
            continue;
        }
        if let Some(cover) = covers.get(&t.id) {
            let id = next;
            next = next.checked_add(1).context("Artwork ID overflow")?;
            h[124..126].copy_from_slice(&1u16.to_le_bytes());
            set(&mut h, 128, cover.len() as u32);
            set(&mut h, 352, id);
            h[164] = 1;
            let image = media::decode_image(cover)?;
            let mut locations = vec![];
            for (fmt, size) in FORMATS {
                let (pixels, dims) = thumbnail(&image, size);
                let blob = blobs.get_mut(&fmt).context("Missing thumbnail format")?;
                let offset = u32::try_from(blob.len())?;
                blob.extend_from_slice(&pixels);
                let filename = filename(&format!(":F{fmt}_{version}.ithmb"));
                let mut ni = header(b"mhni", 76);
                for (p, v) in [
                    (12, 1),
                    (16, fmt),
                    (20, offset),
                    (24, pixels.len() as u32),
                    (36, pixels.len() as u32),
                ] {
                    set(&mut ni, p, v);
                }
                for (p, value) in [28, 30, 32, 34].into_iter().zip(dims) {
                    ni[p..p + 2].copy_from_slice(&value.to_le_bytes());
                }
                let ni = pack(ni, &filename)?;
                let mut mhod = header(b"mhod", 24);
                set(&mut mhod, 12, 2);
                locations.push(pack(mhod, &ni)?);
            }
            let mut image_header = header(b"mhii", 152);
            set(&mut image_header, 16, id);
            image_header[20..28].copy_from_slice(&raw[i][112..120]);
            set(&mut image_header, 40, db::mac_time());
            set(&mut image_header, 44, db::mac_time());
            set(&mut image_header, 48, cover.len() as u32);
            result.push(record(image_header, &locations)?);
            regenerated += 1;
        } else {
            h[124..126].fill(0);
            set(&mut h, 128, 0);
            set(&mut h, 352, 0);
            h[164] = 2;
        }
        h.extend_from_slice(&raw[i][n..]);
        raw[i] = h;
    }
    if regenerated > 0 {
        for (fmt, bytes) in blobs {
            plan.bytes(
                root,
                &format!("iPod_Control/Artwork/F{fmt}_{version}.ithmb"),
                &bytes,
            )?;
        }
    }
    let mut updated = vec![];
    for s in sections {
        if u32_at(&s, 12)? == 1 {
            updated.push(list_section(sh.clone(), lh.clone(), &result)?);
        } else {
            updated.push(s);
        }
    }
    let mut h = old[..u32_at(&old, 4)? as usize].to_vec();
    set(&mut h, 28, next);
    plan.bytes(root, ART, &pack(h, &updated.concat())?)?;
    plan.data.notes.push(format!(
        "Native artwork: {regenerated} regenerated, {} reused.",
        result.len() - regenerated
    ));
    lib.render(raw, &BTreeMap::new(), &[], false, false)
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub linked: usize,
    pub thumbnails: usize,
    pub missing: Vec<u32>,
}
pub fn verify(lib: &Library, root: &Path, plan: Option<&Plan>) -> Result<Report> {
    let get = |rel: &str| {
        if let Some(p) = plan {
            p.get(root, rel)
        } else {
            device_path(root, rel)
        }
    };
    let path = get(ART)?;
    if !path.exists() {
        return Ok(Report {
            linked: 0,
            thumbnails: 0,
            missing: lib.tracks.iter().map(|t| t.id).collect(),
        });
    }
    let data = fs::read(path)?;
    ensure!(
        data.starts_with(b"mhfd") && u32_at(&data, 8)? as usize == data.len(),
        "Invalid ArtworkDB length"
    );
    let sections = chunks(&data, u32_at(&data, 4)? as usize)?;
    let section = sections
        .iter()
        .find(|s| u32_at(s, 12).ok() == Some(1))
        .context("Missing artwork image list")?;
    let entries = list_parts(section)?.2;
    let by_id = entries
        .iter()
        .map(|e| Ok((u32_at(e, 16)?, e)))
        .collect::<Result<HashMap<_, _>>>()?;
    ensure!(by_id.len() == entries.len(), "Duplicate artwork IDs");
    let mut result = Report {
        linked: 0,
        thumbnails: 0,
        missing: vec![],
    };
    for (raw, t) in lib.raw_tracks.iter().zip(&lib.tracks) {
        let Some(e) = by_id.get(&t.artwork_id) else {
            result.missing.push(t.id);
            continue;
        };
        ensure!(
            e.get(20..28) == raw.get(112..120),
            "Artwork links to another song"
        );
        let mut formats = HashSet::new();
        for c in children(e)? {
            if u32_at(&c, 12)? & 0xffff != 2 {
                continue;
            }
            let ni = c
                .get(u32_at(&c, 4)? as usize..)
                .context("Truncated thumbnail")?;
            let fmt = u32_at(ni, 16)?;
            let offset = u32_at(ni, 20)? as u64;
            let size = u32_at(ni, 24)? as u64;
            let width = FORMATS
                .iter()
                .find(|(id, _)| *id == fmt)
                .map(|(_, size)| *size)
                .context("Unknown thumbnail format")?;
            ensure!(
                size == u64::from(width) * u64::from(width) * 2,
                "Invalid thumbnail size"
            );
            let string = ni
                .get(u32_at(ni, 4)? as usize..)
                .context("Missing cache filename")?;
            let length = u32_at(string, 24)? as usize;
            ensure!(length.is_multiple_of(2), "Invalid filename encoding");
            let bytes = string
                .get(36..36usize.checked_add(length).context("Filename overflow")?)
                .context("Truncated cache filename")?;
            let name = String::from_utf16(
                &bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect::<Vec<_>>(),
            )?;
            let name = name.trim_start_matches(':');
            ensure!(
                name.starts_with('F')
                    && name.ends_with(".ithmb")
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_digit() || b"F_.ithmb".contains(&c)),
                "Unsafe cache filename"
            );
            let file = get(&format!("iPod_Control/Artwork/{name}"))?;
            ensure!(
                file.is_file()
                    && offset + size <= file.metadata()?.len()
                    && offset.is_multiple_of(size),
                "Missing/truncated thumbnail cache"
            );
            ensure!(formats.insert(fmt), "Repeated thumbnail format");
            result.thumbnails += 1;
        }
        if formats.len() == FORMATS.len() {
            result.linked += 1;
        } else {
            result.missing.push(t.id);
        }
    }
    Ok(result)
}
