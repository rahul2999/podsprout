# Security and privacy reports

This is pre-1.0 software with a restricted device compatibility target. See [the safety model](docs/safety.md).

For a vulnerability, use GitHub's private vulnerability reporting feature on this repository if enabled. If unavailable, open an issue requesting a private contact without posting exploit details or user data. Ordinary bugs can use a redacted public issue.

Never attach music, screenshots of a personal library, iTunesDB/ArtworkDB files, device GUIDs, credentials or backup folders. Use a synthetic reproducer. Diagnostic exports and local state can contain personal paths and metadata; redact them before sharing.

Podsprout has no telemetry. Local state is not encrypted and is not a security boundary against another process running as the same user. Treat downloaded plans/backups as untrusted and do not apply them without inspection.
