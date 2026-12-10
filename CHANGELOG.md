# Changelog

## 0.1.0 — unreleased

- Native Rust CLI and guided terminal menu.
- Compatible local imports, optional conversion/YouTube helpers and source duplicate checks.
- Metadata edits, embedded covers and native nano artwork with incremental reuse.
- Arbitrary playlists and explicit category labels.
- Inventory export, reviewed-list comparisons and optional local screenshot OCR.
- Searchable Material for MkDocs site with light and dark themes, installation and command reference pages, and GitHub Pages publishing.
- Staged writes, verified backups, write-ahead journal, rollback and snapshot restoration.
- Synthetic integration tests, public-data checks, CI/release workflows and contributor/agent/design docs.
- Full snapshots validate the copied library, audio, and linked artwork before reporting success.
- A verified device update keeps its success status and backup path if local bookkeeping fails.
- YouTube's WebM/Opus fallback converts to Apple Lossless with FFmpeg.
- Import previews use FFmpeg when available to flag silent or substantially quieter audio channels.
- Pre-import audio checks report timestamped channel dropouts and silent gaps, duration mismatches, and possible clipping.

The Rust implementation has not completed a physical-device playback validation gate. No claim of support for untested models is made.
