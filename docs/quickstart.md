# Quickstart

Connect your iPod, preview one song, and verify the result. Start with [installation](installation.md) if you still need the executable.

## Connect and check the iPod

Mount your iPod and close other software that syncs it. Then run:

```sh
podsprout doctor
podsprout init
```

`doctor` checks device discovery and optional helpers. `init` validates the existing library and remembers the device locally. See [device setup](usage.md#device-setup) to specify the mount path or FireWire GUID.

## Preview your first import

Select a compatible MP3 or AAC file and choose a playlist name.

```sh
podsprout add "song.m4a" --playlist "Road Trip" --dry-run
```

Review the song and proposed changes. The terminal preview prints an `apply` command with the saved plan path. Run that command to import the song and create a verified backup of replaced files. For the guided menu, run `podsprout` with no arguments in a terminal.

## Verify and eject

```sh
podsprout verify
```

After the command finishes, eject the iPod through your file manager. See [backups](usage.md#backups) to inspect or restore your backup.
