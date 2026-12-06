//! Guardrails against accidentally publishing local device data.
//! Not a substitute for reviewing the staged tree and commit history.
use std::{fs, path::Path, process::Command};

#[test]
fn tracked_files_exclude_private_profiles_media_and_home_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("git")
        .args(["ls-files", "-z", "--cached"])
        .current_dir(root)
        .output()
        .unwrap();
    if !out.status.success() {
        return;
    } // A packaged crate need not have Git metadata.
    let user_prefix = ["/", "Users", "/"].concat();
    let linux_prefix = ["/", "home", "/"].concat();
    for bytes in out.stdout.split(|b| *b == 0).filter(|b| !b.is_empty()) {
        let name = std::str::from_utf8(bytes).unwrap();
        let path = root.join(name);
        let basename = path.file_name().unwrap().to_string_lossy();
        assert!(
            ![
                "iTunesDB",
                "ArtworkDB",
                "config.json",
                "labels.json",
                "categories.json"
            ]
            .contains(&basename.as_ref()),
            "Private file tracked: {name}"
        );
        assert!(
            !name.starts_with(".podsprout/")
                && !name.starts_with("data/")
                && !name.starts_with("backups/")
                && !name.starts_with("plans/"),
            "User state tracked: {name}"
        );
        let is_fixture = name.starts_with("tests/fixtures/");
        let extension = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        assert!(
            is_fixture
                || !["mp3", "m4a", "flac", "ithmb", "png", "jpg", "jpeg", "heic"]
                    .contains(&extension.as_str()),
            "Unexpected media tracked: {name}"
        );
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        assert!(
            !text.contains(&user_prefix) && !text.contains(&linux_prefix),
            "Absolute home path tracked in {name}"
        );
        // Fictional fixture GUID is the only complete 16-hex token permitted.
        for token in text.split(|c: char| !c.is_ascii_hexdigit()) {
            if token.len() == 16 {
                assert_eq!(
                    token, "0123456789ABCDEF",
                    "Possible real device identifier in {name}"
                );
            }
        }
    }
}
