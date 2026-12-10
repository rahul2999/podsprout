# Podsprout

**A small, fast music manager for your iPod nano.**

Add songs, fix tags and artwork, manage playlists, and keep verified backups—from a single Rust executable. No Python environment, background service, account or web app.

> Pre-1.0. Currently supports the **iPod nano 3rd generation with hash58 / iTunesDB version `0x75`**. macOS and Linux builds are checked in CI. Other iPod models, Windows device writes, and physical-device playback with this new Rust implementation are not yet validated.

## Get started

The searchable documentation covers installation, imports, optional helpers, and recovery. [Podsprout documentation](https://rahul2999.github.io/podsprout/) · [Installation](docs/installation.md) · [Command reference](docs/cli.md)

Build from source to try the current version:

```sh
cargo build --locked --release
./target/release/podsprout
```

Check [GitHub Releases](https://github.com/rahul2999/podsprout/releases) for tagged binary archives. To install a locally built binary:

```sh
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/podsprout "$HOME/.local/bin/podsprout"
```

Add `~/.local/bin` to your PATH if needed. Connect the iPod, let it mount, then run:

```sh
podsprout doctor
podsprout init
podsprout
```

`init` validates the library and saves the device selection **locally**. If there are multiple devices or automatic identification is unavailable, use `--device /path/to/mount --guid YOUR_16_DIGIT_FIREWIRE_GUID`. See [device setup](docs/usage.md#device-setup). Podsprout does not initialize or erase a blank iPod.

Running `podsprout` opens a simple terminal menu. Commands that change the iPod show a preview and ask for confirmation. Use `--dry-run` for a saved plan with no device writes, or `--yes` for an already authorized operation. Eject through your file manager when finished.

## Everyday commands

```sh
podsprout add "song.m4a" --playlist "Road Trip"
podsprout add "album/song.flac" --title "Example Song" --artist "Example Artist"
podsprout add "https://www.youtube.com/watch?v=abcdefghijk" --playlist "New Finds"
podsprout add --manifest examples/songs.json --dry-run
podsprout list "artist or song"
podsprout playlist "My Mix" 52 53 54
podsprout artwork --fetch
podsprout verify
podsprout backup
```

The YouTube URL above is a placeholder; use a real individual video link. Import only material you are entitled to download and use. Playback quality is limited by the source.

Compatible MP3 and AAC-LC files are copied without re-encoding. Apple Lossless is supported within the conservative device profile. Other supported inputs can be converted to **16-bit, 44.1 kHz stereo Apple Lossless** with optional FFmpeg. This avoids another lossy encode and can use substantially more space; it does not improve the source recording.

YouTube imports prefer AAC-LC. If the downloader selects WebM/Opus, FFmpeg is required to convert it to Apple Lossless.

With FFmpeg installed, the import preview checks stereo balance, timestamps channel dropouts and silent gaps, and flags duration mismatches and possible clipping. It preserves the source balance. [Audio checks](docs/usage.md#audio-channel-check)

Artwork is embedded in the song **and** stored in the iPod's four native thumbnail formats. Imports reuse unchanged native artwork instead of rebuilding every image. Local imports work offline. Online cover lookup is opt-in (`--fetch-art` / `artwork --fetch`), and requires an exact normalized artist-and-album match. Existing images are validated structurally, not authenticated as the correct release artwork. Supply an explicit cover when needed.

Choose playlist names directly and set custom category names in a batch manifest. Missing artwork is reported without inventing a cover; `--require-art` requires every song to have one. [Full usage and examples →](docs/usage.md)

## Small core, optional helpers

| Capability | Additional software |
|---|---|
| Read the library, import compatible MP3/AAC, edit tags/artwork, playlists, backups | None |
| Convert formats, run pre-import audio checks, or fully decode audio for verification | FFmpeg |
| YouTube imports | yt-dlp and a supported JavaScript runtime; FFmpeg if conversion is needed |
| Fetch remote artwork | curl |
| Screenshot text extraction | macOS Swift/Command Line Tools or Tesseract |

Helpers are never downloaded, installed or updated automatically. The tool finds them on PATH; `podsprout doctor` shows what is available. See [helper configuration](docs/usage.md#optional-helpers). Their size is **additional to the core binary**. The [performance notes](docs/performance.md) record measured core size and timing rather than promising a universal number.

## Careful writes and recovery

Podsprout validates the device signature and binary layout, stages changes locally, checks for intervening edits, backs up replaced files, and writes the signed library last. A write-ahead journal records progress. Ordinary failures attempt rollback; disconnects or concurrent changes can require recovery. Close other iPod syncing software while it runs.

```sh
podsprout backups
podsprout plans
podsprout restore "/path/to/backup" --dry-run
podsprout apply "/path/to/completed/plan" --yes
```

A full snapshot restore removes music/cache files added after the snapshot. Review the deletion count. Keep backups until playback has been checked on the actual device. [Safety model and limitations →](docs/safety.md)

## Privacy

No telemetry or uploaded library inventory. Profiles, GUIDs, labels, downloads, plans and backups stay in the local state directory. Network access occurs only for requested YouTube downloads or opt-in artwork lookup; the latter sends artist/album search terms to Apple's catalogue. `doctor`, exports and error reports can contain local paths—redact them before sharing.

This repository contains only source, docs, build configuration and **synthetic** test assets. No real songs, album covers, screenshots, library databases, device profiles or backups are included. [Privacy and contributor rules →](AGENTS.md)

## Contribute

Requires Rust **1.89 or later**. Runtime users of release binaries do not need Rust.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
```

Read [CONTRIBUTING.md](CONTRIBUTING.md), [AGENTS.md](AGENTS.md), the [design](docs/design.md), and the [release checklist](docs/releasing.md). Optional conversion tests run when FFmpeg is available. Tests never write to a physical iPod. Opening an issue does not require uploading your library or music files.

MIT for original code; the adapted hash58 algorithm retains its BSD-3-Clause notice. [Third-party notices](THIRD_PARTY_NOTICES.md).
