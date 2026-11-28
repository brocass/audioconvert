# AudioConvert

A batch audio converter and tag editor for Linux and Windows, built with Rust and `eframe`.

AudioConvert copies all readable metadata and embedded album art when converting, runs one conversion worker per CPU core, and adds `Convert to` / `Edit ID Tags` entries to the Nautilus file manager.

## Features

- Convert tracks to MP3, WAV, FLAC, AIFF, M4A, M4B, Apple Lossless, WavPack, Ogg Vorbis, Opus, Windows Media Audio and Speex.
- MP3 uses the standalone [LAME](https://lame.sourceforge.io/) encoder and is labelled **MP3 (LAME)**. The **Advanced…** button sets LAME's `-q` effort from 0 (slowest, highest quality) to 9 (fastest, lowest quality); the default is `-q 3`. The setting applies to VBR, ABR, CBR and Free Format.
- FLAC uses the official Xiph Free Lossless Audio Codec reference `flac` encoder.
- FLAC tags and cover art are written directly with Xiph `metaflac`; no ffmpeg remux is used for tagging.
- Per-format encoder modes and sliders.
- Copies all text tags the source exposes, including MusicBrainz and ReplayGain fields.
- Copies embedded album art to every supported output format.
- Tag editor lists every tag in a file and shows album art details.
- One worker per logical CPU core.
- Nautilus right-click integration.

## Requirements

Linux build and runtime tools:

- Rust/Cargo
- `ffmpeg` and `ffprobe`
- `lame` command-line encoder (for MP3)
- Xiph `flac` and `metaflac`
- optional: `nautilus-python` for the file-manager menu

## Build

```bash
cargo build --release
```

The binary is written to:

```text
target/release/audioconvert
```

## Install

```bash
./integration/install.sh
```

This builds the release binary, installs it to `~/.local/bin/audioconvert`, and installs the Nautilus extension.

You can also install only the binary:

```bash
install -Dm755 target/release/audioconvert ~/.local/bin/audioconvert
```

## Usage

```bash
audioconvert                      # open the app
audioconvert file1.flac file2.m4a # open with tracks loaded
audioconvert --convert FLAC *.m4a # convert files without opening the UI
audioconvert --edit-tags file.flac
```

## Tests

The test suite exercises every available encoder mode and checks that tags and album art survive conversion.

```bash
cargo test --release
```

To run the optional M4A sample checks against your own file:

```bash
AUDIOCONVERT_SAMPLE_M4A="/path/to/sample.m4a" cargo test --release m4a -- --nocapture
```

## Notes

LAME only encodes mono or stereo MP3; multichannel sources are downmixed to stereo unless **Mono** is selected.

The project was originally built as a recreation of dBpoweramp; `MECHANICS.md` records the reference-program evidence and which values are estimated. AudioConvert is an independent implementation and is not affiliated with Illustrate or dBpoweramp.
