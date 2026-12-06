<div class="doc-hero" markdown="1">
<div markdown="1">

# Podsprout

Manage music on a third-generation iPod nano. Import songs, edit tags and artwork, and preview changes before applying them.

[Get started](quickstart.md){: .btn .btn-primary }

</div>
<div markdown="1">

```sh
podsprout doctor
podsprout init
podsprout add "song.m4a" --dry-run
```

</div>
</div>

<div class="doc-grid" markdown="1">
<div markdown="1">

## [Usage](usage.md)

Import files, organize playlists, and look up command options.

</div>
<div markdown="1">

## [Safety and recovery](safety.md)

See how previews, backups, and restores protect your library.

</div>
<div markdown="1">

## [Design](design.md)

Explore the Rust implementation and supported device format.

</div>
</div>

Podsprout is pre-1.0. It supports the iPod nano 3rd generation with hash58 and iTunesDB version `0x75`. The new Rust writer’s physical-device playback validation is pending. See the [hardware release gate](safety.md#hardware-release-gate).
