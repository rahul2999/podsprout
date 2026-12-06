# ADR 0001: Native Rust core with optional media helpers

Status: accepted for the pre-1.0 implementation.

## Context

The tool should be easy to distribute, small on disk, fast to start, and conservative about device writes. A fully bundled Python environment, FFmpeg and downloader undermine the small-core goal. A browser-based desktop shell adds a runtime and background lifecycle without helping the initial device workflow.

## Decision

Use one Rust CLI executable, with a terminal menu for interactive use. Keep native tag/image and database handling in-process. Use optional external FFmpeg for conversion, yt-dlp for YouTube, curl for remote artwork, and platform OCR helpers for screenshots. Compatible local imports require none of these helpers.

Rust's supported size controls are documented in the [Cargo profiles reference](https://doc.rust-lang.org/cargo/reference/profiles.html). Use `opt-level = "s"`, thin LTO, one codegen unit and stripped symbols; measure real outputs. Do not promise that `z` is always smaller or faster. Keep dependencies/features and release artifacts minimal.

## Consequences

Runtime users need no Python or Rust installation. Contributors need Rust. Optional helper downloads and their own runtime/dependency sizes must be disclosed separately. No feature silently installs software. Core reads, writes, recovery and local metadata remain usable offline.

The implementation is longer than the prototype, but bounded binary access and explicit error propagation are suitable for a device database. Release size and latency remain measured properties, not language guarantees. A native GUI or broader platform support can be added later after the device core is validated.
