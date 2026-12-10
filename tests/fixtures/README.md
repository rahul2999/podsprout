# Synthetic test assets

`tone.mp3`, `tone.m4a` and `tone.flac` are 0.25-second, 440 Hz sine waves generated with FFmpeg's `sine` source. They are not recordings of music. `cover.png` is a solid green square generated for tests. These generated assets are dedicated to the public domain under CC0 1.0: https://creativecommons.org/publicdomain/zero/1.0/.

Example generation:

```sh
ffmpeg -f lavfi -i 'sine=frequency=440:duration=0.25' -ar 44100 -ac 2 -c:a aac -b:a 128k tone.m4a
ffmpeg -f lavfi -i 'sine=frequency=440:duration=0.25' -ar 44100 -ac 2 -c:a libmp3lame -b:a 128k tone.mp3
ffmpeg -f lavfi -i 'sine=frequency=440:duration=0.25' -ar 44100 -ac 2 -c:a flac tone.flac
```

Every iTunesDB and backup fixture is generated in a temporary directory with a fictional GUID. No user libraries or device identifiers are bundled.

The audio quality tests generate a timed stereo signal with FFmpeg for dropouts, silent gaps, and near-full-scale samples. They corrupt a temporary copy of the synthetic AAC payload to exercise decode failure.
