# AudioConvert

A batch audio converter and tag editor for Linux and Windows, built with Rust and `eframe`.

AudioConvert copies all readable metadata and embedded album art when converting, runs one conversion worker per CPU core, and adds `Convert to` / `Edit ID Tags` entries to the Nautilus file manager.

## Features

- Convert tracks to MP3, WAV, FLAC, AIFF, M4A, M4B, Apple Lossless, WavPack, Ogg Vorbis, Opus, Windows Media Audio, Speex and Musepack.
- Where dBpoweramp ships a dedicated encoder component with a Linux reference build, AudioConvert uses that same encoder instead of ffmpeg: LAME for MP3, Xiph `flac` for FLAC, Fraunhofer FDK (`fdkaac`) for M4A/M4B, reference `wavpack`, Xiph `oggenc` for Ogg Vorbis, Xiph `opusenc` for Opus, reference `speexenc` for Speex and reference `mpcenc` for Musepack.
- MP3 is labelled **MP3 (LAME)**. The **Advanced…** button sets LAME's `-q` effort from 0 (slowest, highest quality) to 9 (fastest, lowest quality); the default is `-q 3`. The setting applies to VBR, ABR, CBR and Free Format.
- FLAC tags and cover art are written directly with Xiph `metaflac`; Ogg Vorbis, Opus and Speex comments and pictures are written by their native encoders. No ffmpeg remux is used for those formats. MusicBrainz release type and status are written under both spellings used in Vorbis-comment libraries (`MUSICBRAINZ_ALBUMTYPE` / `RELEASETYPE` and `MUSICBRAINZ_ALBUMSTATUS` / `RELEASESTATUS`) so Picard, Plex, Mp3tag and dBpoweramp all see the value.
- WavPack supports Lossless, Lossy and Lossless & Lossy (correction file) modes; hybrid conversions write a matching `.wvc` file beside the `.wv` file.
- WAV, AIFF, Apple Lossless and Windows Media Audio still use ffmpeg: WAV/AIFF are plain PCM, ffmpeg's ALAC is the Apple reference implementation, and no Microsoft WMA encoder is available on Linux. WMA Voice 9 is approximated with WMA 9.2.
- Monkey's Audio (APE) remains unavailable because no Linux command-line encoder is available.
- Per-format encoder modes and sliders.
- Copies all text tags the source exposes, including MusicBrainz and ReplayGain fields.
- Copies embedded album art to every supported output format.
- Tag editor lists every tag in a file and shows album art details.
- Drag files or folders from the file manager onto the main panel to add them; the drop area highlights while files are hovering over it.
- Format, quality levels, effects and output choices are saved between runs in `~/.config/audioconvert/settings.json` (or `%APPDATA%/AudioConvert/settings.json` on Windows).
- The interface uses the bundled Inter font — the same face as Tag:Rename — and opens at 936×861, matching the measured default window. The window remains resizable.
- A sun/moon button in the top-right switches between dark and light themes; the choice is saved with the other settings.
- The bundled `A` icon is installed as the desktop launcher icon and used as the window icon on platforms that support it.
- One worker per logical CPU core.
- Nautilus right-click integration.

On Linux, AudioConvert prefers the X11/XWayland backend when `DISPLAY` is available: the windowing library used by `eframe` cannot deliver file-drop events on Wayland. On a Wayland-only session without X11, the app still runs normally, but use **Add files…** / **Add folder…** instead of dragging.

## Requirements

Linux build and runtime tools:

- Rust/Cargo
- `ffmpeg` and `ffprobe` (decoding, PCM/ALAC/WMA, and media inspection)
- `lame` command-line encoder (MP3)
- Xiph `flac` and `metaflac` (FLAC)
- `fdkaac` / libfdk-aac (M4A and M4B)
- `wavpack` (all WavPack modes)
- `vorbis-tools` (`oggenc` for Ogg Vorbis)
- `opus-tools` (`opusenc` for Opus)
- `speex` (`speexenc` for Speex)
- `musepack-tools` (`mpcenc` for Musepack)
- optional: `nautilus-python` for the file-manager menu

On Arch Linux:

```bash
sudo pacman -S --needed ffmpeg lame flac fdkaac wavpack vorbis-tools opus-tools speex musepack-tools
```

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

LAME only encodes mono or stereo MP3; multichannel sources are downmixed to stereo unless **Mono** is selected. If a native encoder is missing, the conversion error names the missing tool instead of silently falling back to ffmpeg.

The project was originally built as a recreation of dBpoweramp; `MECHANICS.md` records the reference-program evidence and which values are estimated. AudioConvert is an independent implementation and is not affiliated with Illustrate or dBpoweramp.
