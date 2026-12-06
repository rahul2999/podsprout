# Quickstart

Podsprout manages a mounted iPod nano 3rd generation with hash58 and iTunesDB version `0x75`. Use a [build for your platform](https://github.com/rahul2999/podsprout/releases) when available. To build from the repository, install Rust and run:

```sh
git clone https://github.com/rahul2999/podsprout.git
cd podsprout
cargo build --locked --release
```

Run `./target/release/podsprout` from the repository, or install it in a directory on your PATH. The examples below assume `podsprout` is on PATH.

## Connect and check the iPod

Mount your iPod and close other software that syncs it. Run:

```sh
podsprout doctor
podsprout init
```

`doctor` checks device discovery and optional helpers. `init` validates the existing library and remembers the device locally. See [device setup](usage.md#device-setup) if you need to specify the mount path or FireWire GUID.

## Preview your first import

Use a compatible MP3 or AAC file and choose a playlist name:

```sh
podsprout add "song.m4a" --playlist "Road Trip" --dry-run
```

Review the song and the list of proposed changes. The preview prints a command for applying its saved plan. Applying creates a verified backup of replaced files. If you prefer a guided workflow, run `podsprout` with no arguments in a terminal.

## Verify and eject

```sh
podsprout verify
```

After the command finishes, eject the iPod through your file manager. See [backups](usage.md#backups) to inspect or restore a backup, and [optional helpers](usage.md#optional-helpers) for conversion, remote artwork, and YouTube imports.
