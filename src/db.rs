//! Bounds-checked hash58 iTunesDB reader/writer. See THIRD_PARTY_NOTICES.md.
use anyhow::{Context, Result, bail, ensure};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

pub const DB: &str = "iPod_Control/iTunes/iTunesDB";
pub const ART: &str = "iPod_Control/Artwork/ArtworkDB";
pub fn u32_at(b: &[u8], p: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        b.get(p..p.checked_add(4).context("Offset overflow")?)
            .context("Truncated integer")?
            .try_into()?,
    ))
}
pub fn u64_at(b: &[u8], p: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(
        b.get(p..p.checked_add(8).context("Offset overflow")?)
            .context("Truncated integer")?
            .try_into()?,
    ))
}
pub fn set(b: &mut [u8], p: usize, n: u32) {
    b[p..p + 4].copy_from_slice(&n.to_le_bytes());
}
pub fn header(magic: &[u8; 4], n: usize) -> Vec<u8> {
    let mut h = vec![0; n];
    h[..4].copy_from_slice(magic);
    set(&mut h, 4, n as u32);
    h
}
pub fn pack(mut h: Vec<u8>, body: &[u8]) -> Result<Vec<u8>> {
    let n = h
        .len()
        .checked_add(body.len())
        .context("Record too large")?;
    ensure!(n <= u32::MAX as usize, "Record exceeds format limit");
    set(&mut h, 8, n as u32);
    h.extend_from_slice(body);
    Ok(h)
}
pub fn record(mut h: Vec<u8>, kids: &[Vec<u8>]) -> Result<Vec<u8>> {
    set(&mut h, 12, kids.len() as u32);
    pack(h, &kids.concat())
}
pub fn chunks(b: &[u8], mut p: usize) -> Result<Vec<Vec<u8>>> {
    ensure!(p <= b.len(), "Invalid record boundary");
    let mut out = vec![];
    while p < b.len() {
        let tail = &b[p..];
        let h = u32_at(tail, 4)? as usize;
        let n = u32_at(tail, 8)? as usize;
        ensure!(
            h >= 12 && n >= h && n <= tail.len(),
            "Invalid record size at {p}"
        );
        out.push(tail[..n].to_vec());
        p += n;
    }
    Ok(out)
}
pub fn children(b: &[u8]) -> Result<Vec<Vec<u8>>> {
    chunks(b, u32_at(b, 4)? as usize)
}
pub type ListParts = (Vec<u8>, Vec<u8>, Vec<Vec<u8>>);
pub fn list_parts(s: &[u8]) -> Result<ListParts> {
    let p = u32_at(s, 4)? as usize;
    ensure!(p <= s.len(), "Invalid section header");
    let n = u32_at(&s[p..], 4)? as usize;
    ensure!(n >= 12 && n <= s.len() - p, "Invalid list header");
    let kids = chunks(s, p + n)?;
    ensure!(
        kids.len() == u32_at(&s[p..], 8)? as usize,
        "List count mismatch"
    );
    Ok((s[..p].to_vec(), s[p..p + n].to_vec(), kids))
}
pub fn list_section(sh: Vec<u8>, mut lh: Vec<u8>, entries: &[Vec<u8>]) -> Result<Vec<u8>> {
    set(&mut lh, 8, entries.len() as u32);
    pack(sh, &[lh, entries.concat()].concat())
}
pub fn text(kind: u32, value: &str) -> Result<Vec<u8>> {
    ensure!(
        !value.contains('\0') && value.len() <= 40000,
        "Invalid metadata text"
    );
    let mut payload = vec![];
    for c in value.encode_utf16() {
        payload.extend_from_slice(&c.to_le_bytes());
    }
    let mut h = header(b"mhod", 40);
    for (p, n) in [
        (4, 24),
        (8, 40 + payload.len() as u32),
        (12, kind),
        (24, 1),
        (28, payload.len() as u32),
        (32, 1),
    ] {
        set(&mut h, p, n);
    }
    h.extend(payload);
    Ok(h)
}
pub fn text_value(c: &[u8]) -> Result<String> {
    let n = u32_at(c, 28)? as usize;
    ensure!(n.is_multiple_of(2), "Invalid UTF-16 length");
    let bytes = c
        .get(40..40usize.checked_add(n).context("String overflow")?)
        .context("Truncated string")?;
    Ok(String::from_utf16(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .collect::<Vec<_>>(),
    )?
    .trim_end_matches('\0')
    .to_string())
}
pub fn strings(b: &[u8]) -> Result<BTreeMap<u32, String>> {
    let mut out = BTreeMap::new();
    let kids = children(b)?;
    ensure!(
        kids.len() == u32_at(b, 12)? as usize,
        "Track metadata count mismatch"
    );
    for c in kids {
        ensure!(c.starts_with(b"mhod"), "Invalid track data");
        let kind = u32_at(&c, 12)?;
        if [
            1, 2, 3, 4, 5, 6, 8, 9, 12, 13, 14, 18, 22, 23, 27, 28, 29, 30, 31, 200, 201, 202,
        ]
        .contains(&kind)
        {
            out.insert(kind, text_value(&c)?);
        }
    }
    Ok(out)
}
pub fn safe_rel(s: &str) -> Result<&str> {
    ensure!(
        !s.contains(['\\', '\0', ':'])
            && s.split('/').next() == Some("iPod_Control")
            && s.split('/').all(|p| !p.is_empty() && p != "." && p != ".."),
        "Unsafe device-relative path: {s}"
    );
    Ok(s)
}
pub fn normal(s: &str) -> String {
    s.nfkd()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn sort_key(s: &str) -> String {
    let lower = s.to_lowercase();
    normal(
        ["the ", "a ", "an "]
            .iter()
            .find_map(|p| lower.strip_prefix(p))
            .unwrap_or(&lower),
    )
}
fn gf(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b > 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        a = (a << 1) ^ if a & 128 != 0 { 0x1b } else { 0 };
        b >>= 1;
    }
    out
}
fn gcd(mut a: u16, mut b: u16) -> u16 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}
pub fn signature(b: &[u8], guid: &str) -> Result<[u8; 20]> {
    ensure!(
        guid.len() == 16 && guid.bytes().all(|c| c.is_ascii_hexdigit()),
        "A 16-digit FireWire GUID is required"
    );
    ensure!(b.len() >= 108, "Truncated database");
    let mut s = [0u8; 256];
    let mut inv = [0u8; 256];
    for (x, item) in s.iter_mut().enumerate() {
        let mut v = if x == 0 { 0 } else { 1 };
        if x > 0 {
            for _ in 0..254 {
                v = gf(v, x as u8);
            }
        }
        *item =
            v ^ v.rotate_left(1) ^ v.rotate_left(2) ^ v.rotate_left(3) ^ v.rotate_left(4) ^ 0x63;
        inv[*item as usize] = x as u8;
    }
    let f = (0..8)
        .map(|i| u16::from_str_radix(&guid[2 * i..2 * i + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut key_input = vec![];
    for pair in f.as_chunks::<2>().0 {
        let a = pair[0];
        let b = pair[1];
        let n = if a == 0 || b == 0 {
            1
        } else {
            a * b / gcd(a, b)
        };
        for x in [(n >> 8) as usize, (n & 255) as usize] {
            key_input.extend([s[x], inv[x]]);
        }
    }
    let mut h = Sha1::new();
    h.update([
        0x67, 0x23, 0xfe, 0x30, 0x45, 0x33, 0xf8, 0x90, 0x99, 0x21, 0x07, 0xc1, 0xd0, 0x12, 0xb2,
        0xa1, 0x07, 0x81,
    ]);
    h.update(key_input);
    let key = h.finalize();
    let mut data = b.to_vec();
    for (p, n) in [(24, 8), (50, 20), (88, 20)] {
        data[p..p + n].fill(0);
    }
    data[48..50].copy_from_slice(&[1, 0]);
    let mut mac = Hmac::<Sha1>::new_from_slice(&key)?;
    mac.update(&data);
    Ok(mac.finalize().into_bytes().into())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Metadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub albumartist: String,
    pub genre: String,
    pub composer: String,
    pub year: u32,
    pub track: u32,
    pub trackcount: u32,
    pub disc: u32,
    pub disccount: u32,
}
impl Metadata {
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.title.trim().is_empty(), "Every song needs a title");
        for s in [
            &self.title,
            &self.artist,
            &self.album,
            &self.albumartist,
            &self.genre,
            &self.composer,
        ] {
            ensure!(
                !s.contains('\0') && s.len() <= 10000,
                "Invalid metadata text"
            );
        }
        ensure!(
            [
                self.year,
                self.track,
                self.trackcount,
                self.disc,
                self.disccount
            ]
            .iter()
            .all(|n| *n <= 9999),
            "Invalid numeric metadata"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: u32,
    pub dbid: String,
    #[serde(flatten)]
    pub meta: Metadata,
    pub path: String,
    pub size: u32,
    pub length_ms: u32,
    pub artwork_id: u32,
}
pub fn track(b: &[u8]) -> Result<Track> {
    let s = strings(b)?;
    let value = |k| s.get(&k).cloned().unwrap_or_default();
    let path = value(2);
    ensure!(
        path.starts_with(":iPod_Control:"),
        "Invalid track file path"
    );
    let path = path[1..].replace(':', "/");
    safe_rel(&path)?;
    Ok(Track {
        id: u32_at(b, 16)?,
        dbid: format!("{:016X}", u64_at(b, 112)?),
        meta: Metadata {
            title: value(1),
            artist: value(4),
            album: value(3),
            albumartist: value(22),
            genre: value(5),
            composer: value(12),
            year: u32_at(b, 52)?,
            track: u32_at(b, 44)?,
            trackcount: u32_at(b, 48)?,
            disc: u32_at(b, 92)?,
            disccount: u32_at(b, 96)?,
        },
        path,
        size: u32_at(b, 36)?,
        length_ms: u32_at(b, 40)?,
        artwork_id: u32_at(b, 352)?,
    })
}
#[derive(Clone, Debug, Serialize)]
pub struct Playlist {
    pub name: String,
    pub id: u64,
    pub main: bool,
    pub members: Vec<u32>,
}
fn pl_name(b: &[u8]) -> Result<String> {
    for c in children(b)? {
        if c.starts_with(b"mhod") && u32_at(&c, 12)? == 1 {
            return text_value(&c);
        }
    }
    Ok(String::new())
}
fn members(b: &[u8]) -> Result<Vec<u32>> {
    children(b)?
        .iter()
        .filter(|c| c.starts_with(b"mhip"))
        .map(|c| u32_at(c, 24))
        .collect()
}
pub fn member(id: u32, position: usize) -> Result<Vec<u8>> {
    let mut h = header(b"mhip", 76);
    for (p, n) in [(8, 120), (12, 1), (24, id)] {
        set(&mut h, p, n);
    }
    let mut d = header(b"mhod", 44);
    for (p, n) in [(4, 24), (8, 44), (12, 100), (24, position as u32)] {
        set(&mut d, p, n);
    }
    h.extend(d);
    Ok(h)
}
pub fn make_playlist(name: &str, ids: &[u32], persistent: u64, template: &[u8]) -> Result<Vec<u8>> {
    let mut h = header(b"mhyp", 108);
    set(&mut h, 12, 2);
    set(&mut h, 16, ids.len() as u32);
    set(&mut h, 24, mac_time());
    h[28..36].copy_from_slice(&persistent.to_le_bytes());
    h[40..42].copy_from_slice(&1u16.to_le_bytes());
    set(&mut h, 44, 3);
    let mut kids = vec![text(1, name)?, template.to_vec()];
    for (i, id) in ids.iter().enumerate() {
        kids.push(member(*id, i)?);
    }
    pack(h, &kids.concat())
}
pub fn mac_time() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_add(2082844800)
        .min(u32::MAX as u64) as u32
}
#[derive(Clone)]
pub struct Library {
    pub data: Vec<u8>,
    pub guid: String,
    pub sections: Vec<Vec<u8>>,
    pub raw_tracks: Vec<Vec<u8>>,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
}
impl Library {
    pub fn parse(data: Vec<u8>, guid: &str) -> Result<Self> {
        ensure!(
            data.starts_with(b"mhbd") && data.len() >= 244,
            "Not a supported iTunesDB"
        );
        ensure!(u32_at(&data, 4)? == 244, "Unsupported database header size");
        ensure!(
            u32_at(&data, 8)? as usize == data.len(),
            "Database length mismatch"
        );
        ensure!(
            u32_at(&data, 16)? == 117 && data[48..50] == [1, 0],
            "Unsupported database: only nano 3G hash58 / version 0x75 is supported"
        );
        ensure!(
            signature(&data, guid)?.as_slice() == &data[88..108],
            "Database signature/GUID mismatch"
        );
        let sections = chunks(&data, 244)?;
        ensure!(
            sections.len() == u32_at(&data, 20)? as usize,
            "Section count mismatch"
        );
        let ts = sections
            .iter()
            .find(|s| u32_at(s, 12).ok() == Some(1))
            .context("Missing track section")?;
        let raw_tracks = list_parts(ts)?.2;
        let mut tracks = vec![];
        let mut ids = HashSet::new();
        let mut persistent = HashSet::new();
        let mut paths = HashSet::new();
        for raw in &raw_tracks {
            ensure!(
                raw.starts_with(b"mhit") && u32_at(raw, 4)? as usize >= 536,
                "Unsupported track layout"
            );
            let t = track(raw)?;
            ensure!(
                ids.insert(t.id)
                    && persistent.insert(t.dbid.clone())
                    && paths.insert(t.path.clone()),
                "Duplicate song ID or path"
            );
            tracks.push(t);
        }
        let mut playlists = vec![];
        for section in &sections {
            let kind = u32_at(section, 12)?;
            if [2, 3, 5].contains(&kind) {
                for pl in list_parts(section)?.2 {
                    ensure!(
                        pl.starts_with(b"mhyp") && pl.len() >= 108,
                        "Invalid playlist"
                    );
                    let mem = members(&pl)?;
                    ensure!(
                        mem.len() == u32_at(&pl, 16)? as usize
                            && mem.iter().all(|id| ids.contains(id)),
                        "Invalid playlist members"
                    );
                    if [2, 3].contains(&kind) && pl[20] != 0 {
                        ensure!(
                            mem.len() == tracks.len()
                                && mem.iter().collect::<HashSet<_>>().len() == tracks.len(),
                            "Main playlist must contain every song exactly once"
                        );
                    }
                    let count = children(&pl)?
                        .iter()
                        .filter(|c| c.starts_with(b"mhod"))
                        .count();
                    ensure!(
                        count == u32_at(&pl, 12)? as usize,
                        "Playlist data count mismatch"
                    );
                    if kind == 2 {
                        playlists.push(Playlist {
                            name: pl_name(&pl)?,
                            id: u64_at(&pl, 28)?,
                            main: pl[20] != 0,
                            members: mem,
                        });
                    }
                }
            }
        }
        ensure!(
            playlists.iter().filter(|p| p.main).count() == 1,
            "Expected one main library playlist"
        );
        Ok(Self {
            data,
            guid: guid.into(),
            sections,
            raw_tracks,
            tracks,
            playlists,
        })
    }
    pub fn edit(&self, raw: &[u8], meta: &Metadata, size: u32) -> Result<Vec<u8>> {
        meta.validate()?;
        let old = track(raw)?;
        let n = u32_at(raw, 4)? as usize;
        let mut h = raw[..n].to_vec();
        let mut replacements = BTreeMap::new();
        let pairs = [
            (1, &meta.title, &old.meta.title, 27),
            (4, &meta.artist, &old.meta.artist, 23),
            (3, &meta.album, &old.meta.album, 28),
            (22, &meta.albumartist, &old.meta.albumartist, 29),
            (5, &meta.genre, &old.meta.genre, 0),
            (12, &meta.composer, &old.meta.composer, 30),
        ];
        let mut remove = HashSet::new();
        for (k, value, previous, sort) in pairs {
            if value != previous {
                replacements.insert(k, value);
                remove.insert(k);
                if sort > 0 {
                    remove.insert(sort);
                }
            }
        }
        for (p, v) in [
            (36, size),
            (300, size),
            (44, meta.track),
            (48, meta.trackcount),
            (52, meta.year),
            (92, meta.disc),
            (96, meta.disccount),
        ] {
            set(&mut h, p, v);
        }
        let mut kids = vec![];
        for c in children(raw)? {
            if !remove.contains(&u32_at(&c, 12)?) {
                kids.push(c);
            }
        }
        for (k, v) in replacements {
            if !v.is_empty() {
                kids.push(text(k, v)?);
            }
        }
        record(h, &kids)
    }
    pub fn new_track(
        &self,
        meta: &Metadata,
        info: &crate::media::AudioInfo,
        path: &str,
        extra: &[Vec<u8>],
    ) -> Result<Vec<u8>> {
        meta.validate()?;
        safe_rel(path)?;
        let mut h = header(b"mhit", 624);
        let prior = self.raw_tracks.iter().chain(extra.iter());
        let tid = prior
            .clone()
            .map(|r| u32_at(r, 16))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .max()
            .unwrap_or(51)
            .checked_add(1)
            .context("Track ID overflow")?;
        let used = prior
            .map(|r| u64_at(r, 112))
            .collect::<Result<HashSet<_>>>()?;
        let mut persistent = rand::random::<u64>();
        while persistent == 0 || used.contains(&persistent) {
            persistent = rand::random();
        }
        h[24..28].copy_from_slice(if info.format == "mp3" {
            b" 3PM"
        } else {
            b" A4M"
        });
        if info.format == "mp3" {
            h[28..30].copy_from_slice(&[1, 1]);
        }
        h[30] = u8::from(meta.albumartist == "Various Artists");
        let now = mac_time();
        for (p, v) in [
            (16, tid),
            (20, 1),
            (32, now),
            (36, info.size),
            (40, info.length_ms),
            (44, meta.track),
            (48, meta.trackcount),
            (52, meta.year),
            (56, info.bitrate),
            (60, info.sample_rate << 16),
            (92, meta.disc),
            (96, meta.disccount),
            (104, now),
            (208, 1),
            (300, info.size),
            (360, 1),
            (524, info.channels),
            (532, 1),
        ] {
            set(&mut h, p, v);
        }
        h[112..120].copy_from_slice(&persistent.to_le_bytes());
        h[168..176].copy_from_slice(&persistent.to_le_bytes());
        h[136..140].copy_from_slice(&(info.sample_rate as f32).to_le_bytes());
        h[292..300].copy_from_slice(&self.data[36..44]);
        h[308..316].copy_from_slice(&[128, 128, 128, 128, 128, 128, 0, 0]);
        let desc = match info.format.as_str() {
            "mp3" => "MPEG audio file",
            "aac" => "AAC audio file",
            "alac" => "Apple Lossless audio file",
            _ => bail!("Unsupported audio codec"),
        };
        let location = format!(":{}", path.replace('/', ":"));
        let fields = [
            (1, meta.title.as_str()),
            (2, &location),
            (3, &meta.album),
            (4, &meta.artist),
            (5, &meta.genre),
            (6, desc),
            (12, &meta.composer),
            (22, &meta.albumartist),
        ];
        let kids = fields
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| text(k, v))
            .collect::<Result<Vec<_>>>()?;
        record(h, &kids)
    }
    pub fn render(
        &self,
        mut tracks: Vec<Vec<u8>>,
        updates: &BTreeMap<String, Vec<u32>>,
        added: &[u32],
        regroup: bool,
        reindex: bool,
    ) -> Result<Vec<u8>> {
        let infos = tracks
            .iter()
            .map(|r| Ok((u32_at(r, 16)?, track(r)?)))
            .collect::<Result<HashMap<_, _>>>()?;
        let mut update_keys = HashSet::new();
        for (name, ids) in updates {
            ensure!(
                !name.trim().is_empty() && name.chars().count() <= 120 && !name.contains('\0'),
                "Invalid playlist name"
            );
            ensure!(
                update_keys.insert(name.to_lowercase()),
                "Duplicate playlist names"
            );
            ensure!(
                ids.iter().all(|id| infos.contains_key(id))
                    && ids.iter().collect::<HashSet<_>>().len() == ids.len(),
                "Invalid playlist members"
            );
            ensure!(
                !self
                    .playlists
                    .iter()
                    .any(|p| p.main && p.name.eq_ignore_ascii_case(name)),
                "Cannot replace main library"
            );
        }
        let mut albums = vec![];
        if regroup {
            let mut groups: BTreeMap<(String, String), u32> = BTreeMap::new();
            let mut artist_ids = HashMap::new();
            for raw in &self.raw_tracks {
                let t = track(raw)?;
                let id = u32_at(raw, 480)?;
                if id > 0 {
                    artist_ids.insert(t.meta.artist, id);
                }
            }
            let old: HashMap<_, _> = self.tracks.iter().map(|t| (t.id, &t.meta.artist)).collect();
            for raw in &mut tracks {
                let t = track(raw)?;
                let artist = if t.meta.albumartist.is_empty() {
                    &t.meta.artist
                } else {
                    &t.meta.albumartist
                };
                let key = (t.meta.album.clone(), artist.clone());
                let next = groups.len() as u32 + 1;
                let aid = *groups.entry(key).or_insert(next);
                set(raw, 288, aid);
                if old.get(&t.id).copied() != Some(&t.meta.artist) {
                    let next = artist_ids.values().max().copied().unwrap_or(0) + 1;
                    let id = *artist_ids.entry(t.meta.artist).or_insert(next);
                    set(raw, 480, id);
                }
            }
            for ((album, artist), id) in groups {
                let mut h = header(b"mhia", 88);
                set(&mut h, 16, id);
                set(&mut h, 28, 2);
                h[20..28].copy_from_slice(&rand::random::<u64>().to_le_bytes());
                albums.push(record(
                    h,
                    &[text(200, &album)?, text(201, &artist)?, text(202, &artist)?],
                )?);
            }
        }
        let mut new_ids = HashMap::new();
        let mut used: HashSet<u64> = self.playlists.iter().map(|p| p.id).collect();
        for name in updates.keys() {
            let mut id = rand::random::<u64>();
            while id == 0 || used.contains(&id) {
                id = rand::random();
            }
            used.insert(id);
            new_ids.insert(name.to_lowercase(), id);
        }
        let mut sections = vec![];
        for s in &self.sections {
            let kind = u32_at(s, 12)?;
            match kind {
                1 => {
                    let (sh, lh, _) = list_parts(s)?;
                    sections.push(list_section(sh, lh, &tracks)?);
                }
                4 if regroup => {
                    let (sh, lh, _) = list_parts(s)?;
                    sections.push(list_section(sh, lh, &albums)?);
                }
                2 | 3 => {
                    let (sh, lh, pls) = list_parts(s)?;
                    let mut template = None;
                    for pl in &pls {
                        for c in children(pl)? {
                            if c.starts_with(b"mhod") && u32_at(&c, 12)? == 100 {
                                template = Some(c);
                                break;
                            }
                        }
                        if template.is_some() {
                            break;
                        }
                    }
                    let template = template.context("Missing playlist display template")?;
                    let mut seen = HashSet::new();
                    let mut result = vec![];
                    for pl in pls {
                        let name = pl_name(&pl)?;
                        let update = updates
                            .iter()
                            .find(|(key, _)| key.eq_ignore_ascii_case(&name));
                        if let Some((key, ids)) = update {
                            ensure!(pl[20] == 0, "Cannot replace main library");
                            ensure!(
                                seen.insert(key.to_lowercase()),
                                "Ambiguous existing playlist name"
                            );
                            result.push(make_playlist(key, ids, u64_at(&pl, 28)?, &template)?);
                        } else if pl[20] != 0
                            && (!added.is_empty() || reindex && tracks != self.raw_tracks)
                        {
                            let mut ids = members(&pl)?;
                            ids.extend_from_slice(added);
                            let mut h = pl[..u32_at(&pl, 4)? as usize].to_vec();
                            let mut kids = vec![];
                            let mut mem = vec![];
                            for c in children(&pl)? {
                                if c.starts_with(b"mhod") {
                                    if ![52, 53].contains(&u32_at(&c, 12)?) {
                                        kids.push(c);
                                    }
                                } else {
                                    mem.push(c);
                                }
                            }
                            kids.extend(indexes(&ids, &infos)?);
                            set(&mut h, 12, kids.len() as u32);
                            set(&mut h, 16, ids.len() as u32);
                            let old_len = mem.len();
                            for (i, id) in added.iter().enumerate() {
                                mem.push(member(*id, old_len + i)?);
                            }
                            kids.extend(mem);
                            result.push(pack(h, &kids.concat())?);
                        } else {
                            result.push(pl);
                        }
                    }
                    for (name, ids) in updates {
                        if !seen.contains(&name.to_lowercase()) {
                            result.push(make_playlist(
                                name,
                                ids,
                                new_ids[&name.to_lowercase()],
                                &template,
                            )?);
                        }
                    }
                    sections.push(list_section(sh, lh, &result)?);
                }
                _ => sections.push(s.clone()),
            }
        }
        let mut data = pack(self.data[..244].to_vec(), &sections.concat())?;
        let sig = signature(&data, &self.guid)?;
        data[88..108].copy_from_slice(&sig);
        Self::parse(data.clone(), &self.guid)?;
        Ok(data)
    }
}
fn indexes(ids: &[u32], tracks: &HashMap<u32, Track>) -> Result<Vec<Vec<u8>>> {
    let mut out = vec![];
    for kind in [3, 5, 4, 7, 18] {
        let field = |t: &Track| match kind {
            3 => t.meta.title.clone(),
            5 => t.meta.artist.clone(),
            4 => t.meta.album.clone(),
            7 => t.meta.genre.clone(),
            _ => t.meta.composer.clone(),
        };
        let mut order: Vec<usize> = (0..ids.len()).collect();
        order.sort_by_key(|i| {
            let t = &tracks[&ids[*i]];
            (
                sort_key(&field(t)),
                if kind == 3 {
                    String::new()
                } else {
                    sort_key(&t.meta.album)
                },
                if kind == 3 { 0 } else { t.meta.disc },
                if kind == 3 { 0 } else { t.meta.track },
                sort_key(&t.meta.title),
            )
        });
        let mut h = header(b"mhod", 72);
        for (p, n) in [
            (4, 24),
            (8, 72 + 4 * order.len() as u32),
            (12, 52),
            (24, kind),
            (28, order.len() as u32),
        ] {
            set(&mut h, p, n);
        }
        for i in &order {
            h.extend_from_slice(&(*i as u32).to_le_bytes());
        }
        out.push(h);
        let mut groups: Vec<(u32, u32, u32)> = vec![];
        for (pos, index) in order.iter().enumerate() {
            let s = sort_key(&field(&tracks[&ids[*index]]));
            let letter = s
                .bytes()
                .next()
                .filter(|c| c.is_ascii_lowercase())
                .map(|c| c.to_ascii_uppercase())
                .unwrap_or(b'0') as u32;
            if let Some(last) = groups.last_mut().filter(|g| g.0 == letter) {
                last.2 += 1;
            } else {
                groups.push((letter, pos as u32, 1));
            }
        }
        let mut h = header(b"mhod", 40);
        for (p, n) in [
            (4, 24),
            (8, 40 + 12 * groups.len() as u32),
            (12, 53),
            (24, kind),
            (28, groups.len() as u32),
        ] {
            set(&mut h, p, n);
        }
        for (a, b, c) in groups {
            for v in [a, b, c] {
                h.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.push(h);
    }
    Ok(out)
}
