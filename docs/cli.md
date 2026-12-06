# Command line

Run `podsprout --help` for the current command list. Run `podsprout add --help` or the equivalent for another command to see its options.

## Inspect the device

| Command | Result |
|---|---|
| `podsprout doctor` | Check detected devices and optional helpers. |
| `podsprout init` | Validate the library and save the device selection locally. |
| `podsprout status` | Show song count, free space, and playlists. |
| `podsprout list "query"` | Search the library and get track IDs for edits and playlists. |
| `podsprout verify` | Check the library, tags, audio files, and native artwork. Use `--decode` with FFmpeg for full decoding. |
| `podsprout menu` | Open the guided menu. Running `podsprout` by itself in a terminal also opens it. |

## Manage music

| Command | Result |
|---|---|
| `podsprout add "song.m4a"` | Preview a local file or individual YouTube URL. Use `--manifest FILE` for a batch. |
| `podsprout edit FILE` | Preview metadata or cover edits from a JSON manifest. |
| `podsprout artwork --fetch` | Rebuild artwork and look up missing covers. |
| `podsprout playlist "My Mix" 52 53` | Create or replace a playlist. Use `--append` to keep its current songs. |
| `podsprout label CATEGORY 52` | Save a category label for a track locally. |
| `podsprout organize` | Preview playlist updates based on the saved categories. |
| `podsprout export FILE` | Export the inventory to JSON or plain text. |
| `podsprout compare FILE` | Compare a reviewed song list with the iPod. |
| `podsprout screenshots IMAGE --output FILE` | Extract screenshot text with an optional OCR helper. |

## Back up and apply

| Command | Result |
|---|---|
| `podsprout backup` | Take a verified local snapshot of music, artwork, and library files. |
| `podsprout backups` | List transaction backups and full snapshots. |
| `podsprout plans` | List saved plans. |
| `podsprout restore BACKUP` | Preview a restore from a transaction backup or snapshot. |
| `podsprout apply PLAN` | Review a saved plan and apply it after confirmation. |

Commands that change the iPod accept `--dry-run` to save a preview and `--yes` to apply without the interactive prompt. See [safety and recovery](safety.md) for what a backup can restore.

## Global options

| Option | Purpose |
|---|---|
| `--device PATH` | Select the mounted iPod filesystem. |
| `--guid GUID` | Supply the 16-digit hexadecimal FireWire GUID. |
| `--state PATH` | Use a separate directory for configuration, plans, and backups. |
| `--json` | Request structured output where supported. |

See [usage](usage.md) for examples and [device setup](usage.md#device-setup) for manual configuration.
