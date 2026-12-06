# Device safety and recovery

## Invariants

- Only the supported nano 3G database/header, hash58 scheme and native artwork profile may be written.
- A matching FireWire GUID and a valid signature are required. Never substitute a GUID to bypass a validation error.
- Paths must stay inside `iPod_Control`; traversal, embedded separators/colons and symlinked child paths are rejected.
- Stage locally. Only `prepared` plans may apply; drafts and used/failed plans cannot be replayed.
- Check current/staged hashes, available device space and the staged library before replacing device data.
- Hold a device lock, verify backups, journal attempts before writes, and publish signed iTunesDB last.
- Rollback restores only expected before/after contents. A concurrent edit must not be overwritten.

The lock coordinates Podsprout processes. Apple Music, Finder sync and other tools do not share it; close syncing software. Hash checks detect many intervening changes, but cannot make concurrent external writers safe.

## Transaction states

Plans: `draft → prepared → applied`. Failed updates become `rolled_back` or `recovery_required`.

Backup journals: `backing_up → applying → complete`. Attempts are persisted before each replacement. Replacements use a temporary file, file sync, atomic rename and directory sync. The journal is durable evidence for an interrupted run; a filesystem/device can still lose data during physical removal or power failure.

Errors while replacing or validating device files trigger a rollback attempt. Once the live library passes validation, the CLI reports the update as applied and prints the backup path. Failures to finalize local records, reload the library, or save category labels produce warnings. Keep the backup and check those warnings before retrying.

Panics, SIGKILL, power loss and a disconnected device may prevent automatic rollback. Reconnect and use the saved journal and backup after inspecting the current state. Never claim a multi-file device update is a single atomic transaction.

## Restore behavior

Transaction undo restores expected changed files only, refuses later edits and requires newer changes to be undone first. A full snapshot restores the saved media/artwork/library state and deliberately removes later music/cache files. Device settings outside these areas are not restored or removed.

A full snapshot checks that the copied database matches the live database and passes signature validation. It verifies the copied audio and linked artwork that the database references before saving the manifest. Songs can have no cover, but missing tracks or broken artwork links cause the snapshot to fail.

Restoration can stage a valid saved library even if the current signature is damaged. Arbitrary corrupt live contents may not match an incremental backup's expected hashes; a full snapshot can be necessary. A restore makes another backup when applied. Old prototype backup formats are not accepted as this format.

Keep backups outside the device and do not delete state automatically. Plans retain downloads and staged files for review/recovery. Disk usage can grow; cleanup and cache garbage collection are not automatic in this version.

## Verification limits

A valid signature is an integrity/layout check, not a security authentication mechanism: hash58 is an old device compatibility format. The SHA-256 plan guards protect against accidental changes, not a malicious process with control of the user's account/state files. Only restore backups and plans you trust.

An image can be valid but depict the wrong album. A title/artist pair can identify multiple versions. Exact comparisons and thumbnails must be reviewed when recording identity matters. Unsupported codecs, DRM and unknown layouts fail; conversion cannot improve source fidelity.

## Hardware release gate

Before calling a release hardware-validated: use a disposable/copied test library, make an independent full backup, authorize the device write, verify browsing/playlists/artwork/playback, test eject/reconnect, and check undo. Keep this test separate from unattended CI. The initial Rust port has not completed this gate.
