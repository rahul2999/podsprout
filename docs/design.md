# Design

## Product boundary

Podsprout is a local command-line music manager. The terminal menu and scriptable commands use the same operations. There is no daemon, server, browser shell, account service or telemetry. The initial device target is the verified nano 3G hash58 / iTunesDB `0x75` layout; unknown models/layouts fail closed.

The public distribution contains no personal defaults. Device identity is discovered or configured locally. Playlists and categories are chosen by users. The old personalized implementation is not shipped.

## Why Rust

| Candidate | Strength | Tradeoff for this project |
|---|---|---|
| Rust | Native binary, memory safety, explicit errors, good binary-format/tag/image libraries | More code and a compiler needed for contributors |
| Go | Native distribution and straightforward concurrency | Garbage-collected runtime; tag-writing support would need more evaluation |
| Swift | Excellent macOS media/OCR integration | Less suitable for a shared macOS/Linux device-management core |
| Python | Fast iteration and mature media tools | Runtime/environment setup and heavier full dependency installation |
| C/C++ | Low overhead and small binaries | More manual memory-safety work around untrusted binary records |

Rust is the selected implementation. This is a packaging and safety decision, not a claim that language alone makes every operation faster. USB copies, backup hashing, image resizing and transcoding can dominate. A GUI can be considered later without changing the core transaction layer.

Build with symbol stripping, thin LTO, one codegen unit and size-oriented optimization (`s`). Keep unwinding; do not set `panic = "abort"` as a size shortcut. Ordinary errors return `Result` and trigger rollback. Unwinding is not a substitute for the durable journal, and panics/process termination are not promised to roll back automatically. See [ADR 0001](adr/0001-native-rust-cli.md).

## Modules

- `main`: CLI parsing, menu, human/JSON output, confirmation and optional OCR helper execution.
- `service`: use cases, device discovery/profile, metadata patches, duplicate checks, categories, snapshots and verification.
- `db`: bounded binary reads, UTF-16 metadata, tracks/playlists/albums, preserved records and hash58 signing.
- `media`: native tags and compressed-payload hashes; conservative compatibility checks; optional helpers.
- `artwork`: RGB565 thumbnail generation and artwork links for the four nano formats; unchanged caches reused during imports.
- `transaction`: local plans, locks, guards, atomic replacement, verified backup, journal and restore.

The core has no HTTP/TLS or asynchronous runtime. Native metadata/image libraries handle compatible local imports. curl, FFmpeg, yt-dlp, JavaScript runtimes and OCR tools remain optional executables. All helper arguments are passed as arrays, not shell text. No automatic helper installation occurs.

## Data flow

1. Select a mounted device and validate its GUID/signature and layout.
2. Read sources and overrides; skip matching source URLs or title/artist pairs.
3. Prepare a compatible local audio copy and preserve encoded audio when possible. If FFmpeg is available, stream decoded samples from the prepared track to check duration, peaks, channel balance, and silent or one-sided regions.
4. Update tags with a compressed-payload hash guard.
5. Build new track/album/playlist records and native artwork; preserve unrelated records.
6. Persist a completed plan and present its details.
7. On confirmation, lock the device, recheck baseline/stage hashes and validate the staged library.
8. Back up replaced files, persist the journal and copy media/caches before publishing ArtworkDB and iTunesDB.
9. Validate the live result, then finalize the local journal and plan and save local category labels. Local failures after validation warn and preserve the applied result and backup path.

`--dry-run` can download and stage local files but does not write to the iPod. An unfinished plan remains `draft`; only completed `prepared` plans may apply.

Full snapshots validate the signed database and referenced audio and artwork against the copied files before writing the manifest.

## Preservation and compatibility

Existing song IDs, persistent IDs, play counts, unknown records and unrelated sections/playlists are preserved. Album/artist IDs are updated when metadata changes. Main-library sort indexes are regenerated when required. Artwork-only work preserves playlist sections byte-for-byte.

Explicitly replacing a playlist creates a regular playlist. Replacing a smart playlist drops its selected smart rules; unrelated smart playlists are preserved. Smart playlist contents are not automatically recalculated. Existing caches are not garbage-collected automatically; verified backups and original caches remain available.

Native artwork formats are 1055 and 1068 (128 square), 1060 (320 square), and 1061 (56 square), in RGB565 little-endian. JPEG/PNG cover dimensions and allocation are bounded. Invalid or unrelated artwork is not inferred from a song title.

## Local state and categories

State lives under the OS user state directory, or `--state` / `PODSPROUT_STATE`. It contains `config.json`, `labels.json`, `categories.json`, `plans/`, `backups/`, `snapshots/` and optional OCR cache files. It is not part of the repository or release archives. Use a separate state folder for another iPod.

Categories are arbitrary user-selected playlist names. Explicit labels are keyed by persistent song ID. When a selected category already names a playlist, its existing members are adopted without overriding explicit labels. The category registry retains empty categories, so moving all songs out can clear that playlist on `organize`. Unclassified songs stay in the main library. There is no language inference.

## Verification boundary

Automated tests use generated audio and temporary fake devices. Optional read-only tests can consume a local saved library without bundling it. Software tests do not establish playback correctness on hardware. A new writer needs the device checks in [releasing.md](releasing.md) before a stable release claim.
