# Instructions for contributors and coding agents

## Scope

Podsprout is a standalone Rust CLI for the verified iPod nano 3G hash58 / iTunesDB 0x75 layout. Keep the core small and fast. Do not introduce a Python runtime, web server, Electron, a GUI framework, bundled FFmpeg or a downloader into the core executable.

## Before changing code

Read `docs/design.md`, `docs/safety.md` and the relevant module. Preserve unknown binary records, persistent song IDs, play counts and unrelated playlists. An unsupported format must return an error. Never guess binary offsets or disable signature validation to make a fixture pass.

## Commands

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets -- -D warnings`
- `cargo test --locked --all-targets`
- `cargo build --locked --release`
- For docs changes, run `python -m mkdocs build --strict` after installing `requirements-docs.txt` in a virtual environment. See [CONTRIBUTING.md](CONTRIBUTING.md#documentation-site).

Tests use generated signals and temporary directories. Never test a write on a physical iPod unless the user explicitly requests that device action. Changes to the parser, writer, artwork or transaction logic require meaningful regression tests. Do not weaken a test to accommodate a broken writer.

## Device writes

All device changes must be staged through `transaction::Plan`; no command may write media/database files directly. Validate staged data before writing, back up replaced files, persist the write-ahead journal, and publish the signed iTunesDB last. On ordinary failures attempt rollback. Never overwrite a concurrent external edit during rollback. Never replay an unfinished or already used plan. Keep durable writes and file locking when optimizing performance.

## Privacy and public artifacts

Do not commit real music, real library databases, device GUIDs, personal profiles, local paths, downloaded images, credentials, backups, generated plans or user inventories. Test assets must be synthetic and documented in `tests/fixtures/README.md`. Do not copy the old personalized Python tool into this repository. The public tool must work without the original chat or its workspace. Keep branch names, commit messages, pull request titles and descriptions, and documentation focused on Podsprout. Treat other repositories supplied as design references as private guidance.

## Helpers and networking

Use native tags/images for compatible local files. Spawn optional helpers with argument arrays, never a shell command assembled from input. No helper installation or update without user intent. Preserve honest metadata: a YouTube uploader is not necessarily the performer; an upload date is not a release year. Existing artwork validity is not proof of its album identity. OCR output requires review before song comparison/import.

## Release claims

Read `docs/releasing.md`. Keep hardware/OS support and test claims precise. Do not call an untested physical write validated. Report the core binary size separately from optional helpers and their runtimes. GitHub releases must originate from CI, with checksums. Do not publish a final release while required checks fail.
