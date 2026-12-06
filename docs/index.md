# Podsprout

Manage music on a third-generation iPod nano. Import songs, edit tags and artwork, and preview changes before applying them.
{ .intro }

[Install Podsprout](installation.md){ .md-button .md-button--primary }
[Import your first song](quickstart.md){ .md-button }

## Preview an import

```sh
podsprout doctor
podsprout init
podsprout add "song.m4a" --dry-run
```

The preview lists the proposed changes and saves a plan. Applying the plan checks the library and backs up the files it replaces.

## Work with your library

<div class="grid cards" markdown>

-   :material-music-note-plus: **Manage your music**

    Add files, edit tags and cover art, and arrange songs into playlists.

    [Read the usage guide](usage.md)

-   :material-backup-restore: **Back up and recover**

    Check the device library, make a full snapshot, or restore from a backup.

    [Read the recovery guide](safety.md)

-   :material-console: **Find a command**

    Look up the options for imports, verification, and device selection.

    [Open the command reference](cli.md)

-   :material-memory: **Check device support**

    Confirm your iPod model and library format before setting up the tool.

    [Check compatibility](installation.md#device-support)

</div>
