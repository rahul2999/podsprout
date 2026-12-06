# Release checklist

## Pull requests

Work on a feature branch. Run formatting, warning-free Clippy, integration tests, public-file checks and a release build. Push the branch and open a PR. Wait for the macOS/Linux and minimum-Rust checks to pass before merging to `main`. Never push a failing implementation into main to avoid a PR check.

GitHub Actions are pinned to immutable commits. Review upgrades and maintain the pinned development toolchain. The crate's minimum compiler is tested separately. Optional Linux conversion tests use FFmpeg; other core tests do not depend on helpers.

## Before a tag

- Complete the [hardware gate](safety.md#hardware-release-gate) before claiming device playback validation or stable support. Pre-1.0 releases must retain the current limitation.
- Check package version, changelog, supported OS/CPU targets and README claims.
- Review the full tracked tree and commit history for personal data and credentials. The public-file regression tests are useful guardrails, not proof that all metadata is nonpersonal.
- Verify compressed-audio preservation, database signing, incremental artwork, changed-file backups, snapshot undo, failed-write recovery and symlink/path rejection.
- Measure core binary size and representative startup latency. Report optional helpers separately. Do not count a toolchain or helper installation as part of the tiny core claim.
- Review dependency licenses and the collected full notices. Do not publish an archive missing notices. CI collects metadata locally and strips build paths from its license index.

## Documentation publishing

The documentation workflow builds MkDocs in strict mode on pull requests. Successful builds from `main` deploy to GitHub Pages through the `github-pages` environment. The repository’s Pages publishing source is GitHub Actions. See the [local preview instructions](https://github.com/rahul2999/podsprout/blob/main/CONTRIBUTING.md#documentation-site).

Check the site after updating the install instructions or supported-device guidance. [Podsprout documentation](https://rahul2999.github.io/podsprout/)

## Publishing

Release binaries are built from a version-tagged commit on `main`. Push a matching `vVERSION` tag only when intentionally publishing. This workflow does not publish releases on ordinary pushes or PR merges.

The release workflow tests the code, builds separate Apple Silicon macOS, Intel macOS and x86-64 GNU/Linux binaries, adds license texts and generates SHA-256 checksums. It marks releases as prereleases. The Linux binary is linked against the runner's glibc; it is not a universal static Linux binary. macOS binaries are not Developer ID signed or notarized by this workflow; don't describe them as such.

No Rust runtime, Python, FFmpeg, yt-dlp, user state or test recordings are bundled with the core binary. The optional Swift OCR source is compiled into the executable as a small text resource; running it requires the user's local Swift/Command Line Tools.

crates.io publication, Homebrew taps, installers, signing/notarization and Windows writes are not configured in this initial version. Release archives are generated only by CI. If a release check fails, fix it on a feature branch and merge green checks before tagging again.
