#![allow(dead_code)]
use podsprout::{
    db::*,
    media,
    service::{Context, Input, Patch},
    transaction,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub const GUID: &str = "0123456789ABCDEF";
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}
pub fn empty_database() -> Vec<u8> {
    let mut template = header(b"mhod", 648);
    set(&mut template, 4, 24);
    set(&mut template, 8, 648);
    set(&mut template, 12, 100);
    let mut main = make_playlist("iPod", &[], 1, &template).unwrap();
    main[20] = 1;
    let mut sections = vec![];
    for (kind, magic, entries) in [
        (1, b"mhlt", vec![]),
        (2, b"mhlp", vec![main.clone()]),
        (3, b"mhlp", vec![main]),
        (4, b"mhla", vec![]),
    ] {
        let mut sh = header(b"mhsd", 96);
        set(&mut sh, 12, kind);
        sections.push(list_section(sh, header(magic, 92), &entries).unwrap());
    }
    let mut h = header(b"mhbd", 244);
    set(&mut h, 16, 117);
    set(&mut h, 20, sections.len() as u32);
    h[48] = 1;
    let mut data = pack(h, &sections.concat()).unwrap();
    let sig = signature(&data, GUID).unwrap();
    data[88..108].copy_from_slice(&sig);
    data
}
pub struct Device {
    pub temp: tempfile::TempDir,
    pub root: PathBuf,
    pub ctx: Context,
}
impl Device {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("IPOD");
        fs::create_dir_all(root.join("iPod_Control/iTunes")).unwrap();
        fs::write(root.join(DB), empty_database()).unwrap();
        let ctx = Context::open(
            temp.path().join("state"),
            Some(root.clone()),
            Some(GUID.into()),
            true,
        )
        .unwrap();
        Self { temp, root, ctx }
    }
    pub fn input(&self, title: &str, category: &str) -> Input {
        Input {
            source: fixture("tone.m4a").to_string_lossy().into(),
            patch: Patch {
                title: Some(title.into()),
                artist: Some("Test Artist".into()),
                album: Some("Test Album".into()),
                composer: Some("Test Composer".into()),
                year: Some(2001),
                track: Some(3),
                trackcount: Some(12),
                ..Default::default()
            },
            cover: Some(fixture("cover.png").to_string_lossy().into()),
            category: Some(category.into()),
            allow_duplicate: false,
        }
    }
    pub fn add(&mut self, title: &str, category: &str) -> transaction::Plan {
        let mut plan =
            podsprout::service::add(&self.ctx, &[self.input(title, category)], None, false, true)
                .unwrap();
        podsprout::service::apply(&mut self.ctx, &mut plan).unwrap();
        plan
    }
}
pub fn seeded_database(count: usize) -> Vec<u8> {
    let lib = Library::parse(empty_database(), GUID).unwrap();
    let mut extra = vec![];
    let info = media::info(&fixture("tone.m4a")).unwrap();
    for i in 0..count {
        let meta = Metadata {
            title: format!("Song {i}"),
            artist: "Test Artist".into(),
            album: "Test Album".into(),
            albumartist: "Test Artist".into(),
            ..Default::default()
        };
        let path = format!("iPod_Control/Music/F00/{i:08}.m4a");
        extra.push(lib.new_track(&meta, &info, &path, &extra).unwrap());
    }
    let ids = extra
        .iter()
        .map(|r| u32_at(r, 16).unwrap())
        .collect::<Vec<_>>();
    lib.render(extra, &Default::default(), &ids, true, true)
        .unwrap()
}
