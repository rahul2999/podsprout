# Installation

Build Podsprout from source to try the current version. Tagged binary archives appear on GitHub Releases when published. The same executable provides the CLI and the guided terminal menu.

## Device support

| Requirement | Support |
|---|---|
| iPod | iPod nano, 3rd generation |
| Library | Mounted filesystem with a hash58-signed iTunesDB version `0x75` |
| Hosts | macOS and Linux builds are checked in CI |
| Status | Pre-1.0, with physical playback validation pending for the Rust writer |

See [device setup](usage.md#device-setup) for mount paths and the FireWire GUID. See the [hardware release gate](safety.md#hardware-release-gate) for the remaining validation work.

## Install the executable

=== "Build from source"

    Install Rust 1.89 or newer, then clone and build the repository:

    ```sh
    git clone https://github.com/rahul2999/podsprout.git
    cd podsprout
    cargo build --locked --release
    ./target/release/podsprout --version
    ```

=== "Release archive"

    Download the archive for your platform from [GitHub Releases](https://github.com/rahul2999/podsprout/releases) when a release is available. Verify the archive against the published SHA-256 checksum, extract it, and run this command from the extracted directory:

    ```sh
    ./podsprout --version
    ```

To use the examples throughout the guide, put the executable in a directory on your PATH. For a source build, run:

```sh
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/podsprout "$HOME/.local/bin/podsprout"
```

For a release archive, substitute the extracted executable for `target/release/podsprout`. Add `$HOME/.local/bin` to PATH if needed.

## Optional helpers

Compatible MP3 and AAC imports, tags, playlists, and backups work with the core executable. Install helpers as needed for conversion, YouTube imports, remote artwork, or screenshot text extraction. [Helper setup](usage.md#optional-helpers)

[Import your first song](quickstart.md){ .md-button .md-button--primary }
