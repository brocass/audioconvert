# AudioConvert

A batch audio converter and tag editor for Linux and Windows, built with Rust and `eframe`.

AudioConvert copies all readable metadata and embedded album art when converting, runs one conversion worker per CPU core, and adds file-manager context menus: `Convert to` / `Edit ID Tags` on Nautilus and `Add to AudioConvert` on Windows Explorer.

## Features

- Convert tracks to MP3, WAV, FLAC, AIFF, M4A, M4B, Apple Lossless, WavPack, Ogg Vorbis, Opus and Windows Media Audio. Speex, Monkey's Audio and Musepack are no longer offered.
- Where dBpoweramp ships a dedicated encoder component with a Linux reference build, AudioConvert uses that same encoder instead of ffmpeg: LAME for MP3, Xiph `flac` for FLAC, Fraunhofer FDK (`fdkaac`) for M4A/M4B, reference `wavpack`, Xiph `oggenc` for Ogg Vorbis and Xiph `opusenc` for Opus.
- MP3 is labelled **MP3 (LAME)**. The **Advanced…** button sets LAME's `-q` effort from 0 (slowest, highest quality) to 9 (fastest, lowest quality); the default is `-q 3`. The setting applies to VBR, ABR, CBR and Free Format.
- FLAC tags and cover art are written directly with Xiph `metaflac`. Ogg Vorbis comments and large picture comments are written by `oggenc` and `vorbiscomment` from files, avoiding command-line length limits; Opus comments and pictures are written by `opusenc`. No ffmpeg remux is used for those formats. MusicBrainz release type and status are written under both spellings used in Vorbis-comment libraries (`MUSICBRAINZ_ALBUMTYPE` / `RELEASETYPE` and `MUSICBRAINZ_ALBUMSTATUS` / `RELEASESTATUS`) so Picard, Plex, Mp3tag and dBpoweramp all see the value.
- WavPack supports Lossless, Lossy and Lossless & Lossy (correction file) modes; hybrid conversions write a matching `.wvc` file beside the `.wv` file.
- On Linux, WAV, AIFF, Apple Lossless and Windows Media Audio use ffmpeg: WAV/AIFF are plain PCM, ffmpeg's ALAC is the Apple reference implementation, and no Microsoft WMA encoder is available there. The Linux format is labelled **Windows Media Audio 9.2**; multichannel input is downmixed to stereo and WMA Voice 9 is approximated with WMA 9.2.
- On Windows, the bundled `WMAEncodeRS.exe` uses the Windows Media runtime (`wmvcore.dll`) and exposes WMA Voice 9, WMA 9.2, WMA 9.2 Lossless and real WMA 10 Professional. Standard and Voice modes downmix surround input; Pro and Lossless keep the source layout when the runtime supports it.
- The **Convert to** dropdown and right-click **Convert to** menu list formats alphabetically.
- Per-format encoder modes and sliders.
- Each track has its own subtle box with a live status bar showing its worker core and progress while encoding.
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
- Windows Explorer right-click integration: **Add to AudioConvert** on supported audio files, folders and folder backgrounds.

On Linux, AudioConvert prefers the X11/XWayland backend when `DISPLAY` is available: the windowing library used by `eframe` cannot deliver file-drop events on Wayland. On a Wayland-only session without X11, the app still runs normally, but use **Add files…** / **Add folder…** instead of dragging.

## Downloads

Ready-to-run builds are published on the [releases page](https://github.com/brocass/audioconvert/releases):

- `audioconvert-linux-x64` — Linux binary; install your distro's encoder tools first.
- `audioconvert-windows-setup.exe` — per-user Windows installer with Explorer context menus.
- `audioconvert-windows-x64.zip` — portable Windows bundle with bundled encoders.

`SHA256SUMS.txt` in each release lists the checksums for those assets.

## Requirements

Linux build and runtime tools:

- Rust/Cargo
- `ffmpeg` and `ffprobe` (decoding, PCM/ALAC/WMA, and media inspection)
- `lame` command-line encoder (MP3)
- Xiph `flac` and `metaflac` (FLAC)
- `fdkaac` / libfdk-aac (M4A and M4B)
- `wavpack` (all WavPack modes)
- `vorbis-tools` (`oggenc` and `vorbiscomment` for Ogg Vorbis)
- `opus-tools` (`opusenc` for Opus)
- optional: `nautilus-python` for the file-manager menu

On Arch Linux:

```bash
sudo pacman -S --needed ffmpeg lame flac fdkaac wavpack vorbis-tools opus-tools
```

## Build

```bash
cargo build --release
```

The binary is written to:

```text
target/release/audioconvert
```

### Windows build

`integration/build-windows.sh` cross-compiles the app to `x86_64-pc-windows-gnu`
and bundles the encoder tools beside the executable, so no separate encoder or
PATH setup is needed. It requires the Rust Windows GNU target, a MinGW-w64
cross compiler, `curl`, `unzip`, `7z` and `zip`.

```bash
rustup target add x86_64-pc-windows-gnu
./integration/build-windows.sh
```

If the compiler is not named `x86_64-w64-mingw32-gcc` on `PATH`, set
`WINDOWS_CC` to its absolute path. The script verifies every vendor download
against a pinned SHA-256 and writes:

```text
target/windows/audioconvert-windows-x64.zip
```

Extract the zip anywhere on Windows 10 or 11 and run `audioconvert.exe`.
WMA encoding uses `WMAEncodeRS.exe` and the Windows Media runtime included with
Windows. The bundle also carries the FLAC/Vorbis DLLs those tools need and a
pinned Microsoft Visual C++ runtime for WMAEncodeRS, so a clean Windows install
needs no separate encoder setup. `THIRD-PARTY-NOTICES.md` lists every component
and license; FDK AAC has separate patent considerations, so check local
requirements before redistributing that build.

`integration/build-windows-installer.sh` compiles that payload into
`target/windows/audioconvert-windows-setup.exe` with Inno Setup, producing a
standard Windows installer rather than a self-extracting archive. It requires
`wine` and `winepath` on the build machine, plus a Wine prefix with WoW64
support; set `INNO_WINEPREFIX` if the default prefix does not contain Inno
Setup. The installer copies AudioConvert to
`%LOCALAPPDATA%\AudioConvert`, adds a properly iconed Start Menu shortcut, offers
an optional desktop shortcut, and registers **Add to AudioConvert** with the
same icon on supported audio files, folders and folder backgrounds in Explorer.
It does not require administrator rights and provides normal Add/Remove Programs
integration with an uninstaller.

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
