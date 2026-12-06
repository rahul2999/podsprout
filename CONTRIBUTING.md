# Contributing

Start with [AGENTS.md](AGENTS.md), [design](docs/design.md) and [safety](docs/safety.md). Keep changes focused and preserve the small offline core. Discuss new device layouts with reproducible, sanitized evidence before changing the writer.

1. Create a feature branch from `main`.
2. Add meaningful regression tests for binary, media or transaction changes. Use temporary fake devices and synthetic audio only.
3. Run formatting, warning-free Clippy, tests and a release build as listed in the README.
4. Update the relevant docs and compatibility claims.
5. Check staged files and history for music, library/profile/backup data, device identifiers, absolute home paths and credentials.
6. Open a pull request with the behavior change, validation and any remaining hardware limitations. Squash merge into `main` after CI passes. GitHub automatically deletes the merged remote branch.

Do not test writes on a contributor's physical iPod without their explicit authorization and an independent backup. Never upload private device databases or real recordings to an issue to make a test pass. Describe the format problem and construct the smallest synthetic reproducer possible.

Bug reports should include tool version, OS, generic device model, command, expected result and redacted error output. Do not include a GUID, full user path, library inventory, credentials, downloads or backups.

## Documentation site

The site uses Material for MkDocs and builds directly from the Markdown in `docs/`. The light and dark palettes live in `docs/assets/docs.css`. Update `mkdocs.yml` when you add a page or change the navigation. Use relative links to the Markdown files for links between guides.

With Python 3.12, run these commands from the repository root:

```sh
python3.12 -m venv .venv-docs
.venv-docs/bin/python -m pip install -r requirements-docs.txt
.venv-docs/bin/python -m mkdocs serve
```

Open the preview URL printed by MkDocs. Before opening a PR, run `.venv-docs/bin/python -m mkdocs build --strict`. The build validates the navigation, Markdown links, and heading anchors. GitHub Actions runs the same check and deploys successful builds from `main` to GitHub Pages.

Keep documentation examples synthetic and put public site assets in `docs/assets/`.

The docs build uses a pinned Material for MkDocs version. Upstream critical fixes and security updates end on 5 May 2027. Review the [upstream migration guide](https://zensical.org/docs/compatibility/mkdocs/migration/) when updating the theme.

Original code is MIT licensed. Retain BSD-3-Clause attribution for the adapted hash58 algorithm and the licenses of dependencies. Synthetic fixture provenance is in `tests/fixtures/README.md`.
