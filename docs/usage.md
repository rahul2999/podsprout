# Usage

Start with [installation](installation.md) and the [quickstart](quickstart.md). See the [command reference](cli.md) for an overview of commands and global options.

## Device setup

Connect the iPod and wait for its filesystem to mount. On macOS mounts are normally under `/Volumes`; on Linux they can be under `/media`, `/run/media` or `/mnt`. Podsprout searches these locations and refuses to choose between multiple candidates.

```sh
podsprout doctor
podsprout init
```

If automatic GUID discovery is unavailable, find `FirewireGuid` in the device's `iPod_Control/Device/SysInfo` text file or `FireWireGUID` in its extended plist. Supply the 16 hexadecimal digits for that device. Binary extended plists are not parsed by this version; convert/read one with a trusted local plist tool or supply the GUID explicitly. The signature verifies the supplied value before a write is possible.

```sh
podsprout init --device /path/to/mount --guid YOUR_16_DIGIT_FIREWIRE_GUID
```

Use the mount root, not an `iTunesDB` file. `init` stores the selection locally; it does not initialize an empty device. If a mount is renamed, pass `--device` again. Use a separate `--state /path/to/private-state` folder for each iPod. Never commit that folder.

## Imports and metadata

```sh
podsprout add "song.mp3" --playlist "Road Trip"
podsprout add "song.flac" --title "Example Song" --artist "Example Artist" \
  --album "Example Album" --album-artist "Example Artist" --year 2001 \
  --cover "cover.jpg" --dry-run
podsprout add --manifest examples/songs.json --yes
```

A preview is always shown. Interactive use asks `[y/N]`; noninteractive use previews without applying unless `--yes` was supplied. `--dry-run` never writes to the iPod. To apply a saved plan, use the same state/device selection and `podsprout apply /path/to/plan --yes`.

The preview lists each song's destination playlists. JSON output includes them in `details[].playlists`. The `playlist` field gives the first destination when there is one. All imported songs also appear in the main library.

Manifest relative paths resolve beside the manifest. Metadata overrides apply to a single source; for batches use per-song fields in JSON. Fields are `title`, `artist`, `album`, `albumartist`, `genre`, `composer`, `year`, `track`, `trackcount`, `disc` and `disccount`. Numbers must be 0–9999. Optional `cover`, `category` and `allow_duplicate` are per-song options. Unknown field names are rejected.

Imports skip a repeat stored source URL or matching normalized title/artist. This can also match alternate recordings; `allow_duplicate: true` explicitly permits title/artist duplicates in a batch. It does not bypass repeat video IDs. No search automatically chooses a YouTube recording for a missing title.

Individual YouTube watch, youtu.be, shorts and live URLs are accepted. Radio/playlist parameters are removed. Generic uploads retain `Unknown Artist` when a performer is not established; uploader names and upload dates are not used as release metadata. The video's thumbnail is a labelled fallback, not a verified album cover. Override questionable fields in the manifest. Login/DRM/access restrictions are not bypassed.

YouTube imports prefer AAC-LC and preserve compatible streams. When yt-dlp selects WebM/Opus instead, Podsprout uses FFmpeg to create a 16-bit, 44.1 kHz stereo Apple Lossless file. Install FFmpeg if this fallback is needed.

### Audio channel check

With FFmpeg installed, Podsprout decodes each prepared track before building the import plan, for both local and YouTube sources. The preview shows the average left–right difference and warns if a stereo channel is silent or at least 6 dB quieter. It identifies mono separately and reports fully silent tracks. JSON output includes the result in `details[].channel_check`, with per-channel levels in dBFS for measured stereo tracks with signal on both sides.

The same decode runs these checks for each prepared track.

| Check | What appears in the preview |
|---|---|
| Channel dropout | Start and end times when one stereo channel stays at or below −50 dBFS RMS and at least 24 dB below the other for 0.5 seconds or more. The other side must be at or above −40 dBFS RMS. |
| Silent gap | Start and end times for 2 seconds or more at or below −55 dBFS RMS on every channel. This includes silence at the beginning and end. |
| Duration mismatch | Decoded and expected lengths when they differ by at least 2 seconds or 1% of the expected length, whichever is greater. Expected lengths come from audio metadata and, when supplied by the downloader, video metadata. |
| Possible clipping | Number of decoded samples at 99.9% of digital full scale or higher and the maximum sample level. The warning requires at least 10 such samples. |

Timestamps are relative to the start of the prepared audio and use approximately 100 ms windows. A warning can reflect an intentional pause, stereo mix, or video introduction. The peak check is a cue to listen for distortion. It does not measure intersample peaks. Decode failures and empty audio stop the import. Quality findings are advisory and do not rebalance, trim, or normalize the audio.

Use `--dry-run` to review the warnings before applying. JSON output includes `details[].audio_checks.decoded_duration_ms` and `details[].audio_checks.findings`. Timed findings include `start_ms` and `end_ms`. If FFmpeg is unavailable, compatible imports still work, the preview reports that the checks were skipped, and `audio_checks` is `null`.

## Edits and artwork

```sh
podsprout list "Example"
podsprout edit examples/edits.json --dry-run
podsprout artwork
podsprout artwork --fetch --require-art
podsprout verify --strict-art
podsprout verify --decode
```

Use the current IDs from `list`, not a file's random device filename. `edit` changes file tags and database metadata, preserving encoded audio, persistent IDs and counts. An artist override also sets album artist unless you explicitly provide `albumartist`.

`artwork` rebuilds native thumbnails from embedded covers; `--fetch` optionally looks up missing album covers. Known album/artist covers can be shared within that same album. Blank/unknown identities do not borrow unrelated covers. Existing native entries are retained when no embedded source is available; missing sources are reported. JPEG and PNG inputs are supported, up to 20 MB and 25 million pixels.

Existing images are not automatically authenticated. For a wrong image, set an explicit `cover` in an edit. Missing artwork is permitted with a report by default; `--require-art` makes it a blocking issue. An invalid cache must be repaired before a changed library can be applied.

## Playlists and categories

```sh
podsprout playlist "My Mix" 52 53 54
podsprout playlist "My Mix" 55 --append
podsprout add --manifest examples/songs.json --dry-run
podsprout organize --dry-run
```

Choose playlist names with `playlist` or `add --playlist`. Use the manifest’s `category` field for a custom category name. Run `podsprout label --help` and `podsprout add --help` for the category values accepted directly on the command line. A category is a named playlist maintained from explicit local labels. Selecting an existing playlist as a category adopts its current members without overriding explicit labels. `label` saves categories locally; `organize` refreshes those playlists in title order. Empty registered categories can be cleared. Unclassified songs remain in the main library.

Normal imports append to selected playlists. Explicit playlist replacement/organization turns the selected playlist into a regular playlist; smart rules on that selected playlist are lost. Unrelated playlists are preserved; smart rules are not recalculated automatically. The main library cannot be replaced as a user playlist.

## Inventory and screenshots

```sh
podsprout export inventory.json
podsprout export song-list.txt
podsprout screenshots /path/to/screenshots --output raw-text.txt
podsprout compare examples/compare.json --output comparison.json
```

OCR produces raw text, including UI text and duplicates. Review it into a one-title-per-line text file or JSON entries with `title` and optional `artist`. `compare` reports exact matches, missing exact matches and ambiguous matches. Spelling variations and recording editions need human review. Raw OCR is never treated as an approved import list.

Exports and reports contain your own metadata and can include device/local paths. Keep them private or redact them before posting.

## Backups

```sh
podsprout backup
podsprout backups
podsprout plans
podsprout restore /path/to/backup --dry-run
```

Every applied update backs up replaced files. `backup` additionally takes a full music/artwork/library snapshot and verifies the copied library, including referenced tracks and linked thumbnails. Allow enough local disk space. A snapshot restore removes later music/cache files, so review its deletion count. See [safety and recovery](safety.md) for recovery details.

## Optional helpers

`podsprout doctor` lists helpers. Compatible local imports, native tags, artwork and backups require none. Install helpers separately from their official projects or a trusted package manager; Podsprout does not install them automatically.

- [FFmpeg](https://ffmpeg.org/download.html): format conversion, pre-import audio checks, and `verify --decode`.
- [yt-dlp](https://github.com/yt-dlp/yt-dlp#installation): individual YouTube downloads. Its standalone releases can avoid a separate Python install. Follow its current JavaScript/runtime requirements; yt-dlp/EJS and a supported runtime are independent of the Podsprout core.
- curl: HTTPS artwork requests. Native system certificate validation is retained.
- macOS Swift/Command Line Tools: Apple Vision OCR; otherwise optional Tesseract.

Point to a non-PATH helper with `PODSPROUT_FFMPEG`, `PODSPROUT_YT_DLP`, `PODSPROUT_CURL`, `PODSPROUT_SWIFT` or `PODSPROUT_TESSERACT` containing its full executable path. Node/deno detection also accepts `PODSPROUT_NODE` / `PODSPROUT_DENO`.

## Scripting

`--json` produces structured output for inventory, verification, previews and application results. Check the exit status. A verified device update returns success with `status: "applied"` and the backup path even if local bookkeeping fails. Those warnings go to stderr. `--yes` authorizes the reviewed operation without a terminal prompt. Global options may be supplied before or after the subcommand. Run `podsprout --help` and `podsprout add --help` for all flags.
