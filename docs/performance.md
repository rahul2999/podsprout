# Size and performance

The design favors a small core, fast startup and fewer device writes. These are measured properties; Rust by itself does not guarantee them.

## Local measurement

An optimized Apple Silicon macOS build measured on 6 December 2026:

| Measurement | Result |
|---|---:|
| Core executable, uncompressed | About 3.1 MB / 3.0 MiB |
| Process launch plus `--version`, median | About 1.7 ms |
| Process launch plus signature/metadata/playlist read for 128 synthetic songs, median | About 2.4 ms |

Method: release profile from Cargo.toml; 3 warmup runs, then 40 measured runs per command, median elapsed time. The filesystem cache was warm. The benchmark includes process-launch overhead and uses a generated library in a temporary directory. It does not use a personal library or access a USB device. These rounded numbers are a local snapshot, not cross-machine performance promises.

Reproduce:

```sh
cargo build --locked --release
cargo run --locked --release --example benchmark -- target/release/podsprout
```

The benchmark prints architecture, OS, exact binary bytes and timings, without host names, home paths or device identifiers. Different CPUs, compilers, signing/quarantine checks and caches change the result. The published binary must be measured independently on each target.

## What the size excludes

FFmpeg, yt-dlp, a JavaScript runtime, curl and OCR tools are optional external helpers. Their installations and runtimes are additional. No Python or Rust runtime is bundled with the core. Release archives also include license notices; their archive size differs from executable size. Build toolchains, Cargo caches, synthetic fixtures, backups and user state are not shipped in binary archives.

## Work that dominates

Audio conversion, network downloads, verifying/copying backup files and USB transfers can take far longer than startup. Do not extrapolate the library-read timing to a full import or verification run. `verify --decode` intentionally reads and decodes every song.

Imports regenerate native thumbnails for changed/new media and reuse unchanged entries. This reduces image processing and writes. Explicit artwork repair can rebuild all thumbnails. Core compatible imports copy the existing encoded audio. When FFmpeg is available, one full decode during preparation supplies the integrity and quality checks. Podsprout reads the samples in short windows without saving a decoded file.

Keep SHA-256 guards, durable journals, backup verification and device signatures when tuning performance. The release profile uses `s`, thin LTO and symbol stripping. Do not set abort-on-panic or remove recovery checks to hit a smaller size number.
