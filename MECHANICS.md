# AudioConvert: mechanics sheet

Source program: /run/user/1000/doc/VO0GZHnWa_W2CSN85GWTUw/dBPowerAmp.exe (32-bit Windows, stripped, MSVC).

## What was checked, and how

- The program's embedded component list was read with `strings` (ASCII and UTF-16) and byte offsets were recorded with `grep -b`. Those offsets are the sources below.
- The program's embedded pictures were extracted and viewed for style. Nothing from them is copied into the app.
- **Not done:** decompilation (Ghidra function listing and pseudocode). The craft-anything analysis tools (core, native, formats) are not reachable in the sessions so far, and no Ghidra is installed on this machine. No function addresses are given beyond the component offsets above. Values that would come from code are marked `estimated`.
- Partial check (raw PE scan, `objdump` and Python, not a decompiler): the component names "Multi-CPU" (VA 0x386843c) and "Tag From" (VA 0x38693dc) exist as ASCII strings in the data section. No direct 32-bit address references to them were found in the code section, so the functions that use them were not located. The mode labels "Level 5" and "Lossless Encoding" are not in the binary as text.
- Shell checks in this session: `ffmpeg` 9.0.2 and `ffprobe` were run on test files to decide which formats can carry album art and tags.

## Output formats ("Convert to" list)

The program ships one encoder/decoder component per format. Those present in the component list, with their file offsets:

| Format in app | Component in program | Offset | Status here |
|---|---|---|---|
| MP3 (LAME) | MP3 (LAME).dll | 54932939 | built (standalone LAME CLI, `-q` 0–9 default 3) |
| WAV | Wave.dll | (listed) | built (PCM 16/24) |
| FLAC | FLAC.dll | 54933895 | built |
| AIFF | Aiff.dll | 54934298 | built |
| M4A (AAC) | m4a.dll / M4A FDK (AAC).dll | 54934374 / 54939279 | built (Fraunhofer FDK via `fdkaac`) |
| M4B (audio book) | M4B (Audio Book).dll | (listed) | built (Fraunhofer FDK via `fdkaac`, M4B container) |
| Apple Lossless (ALAC) | Apple Lossless.dll | 54934499 | built (ffmpeg ALAC, the Apple reference implementation) |
| WavPack | WavPack.dll | 54940148 | built (reference `wavpack` CLI, all three modes) |
| Ogg Vorbis | Ogg Vorbis.dll | 54934637 | built (Xiph `oggenc` / libvorbis) |
| Opus | Opus.dll | 54934681 | built (Xiph `opusenc` / libopus) |
| Windows Media Audio 10 | Windows Media Audio 10.dll | 54939995 | built as Windows Media Audio 10 on Windows through `WMAEncodeRS.exe` (Voice 9, 9.2, 9.2 Lossless, 10 Professional); Linux build is labelled 9.2 and uses ffmpeg `wmav2` |
| Speex | Speex.dll | 54942921 | removed from this build at user request |
| Monkey's Audio (APE) | Monkeys Audio.dll | 54934452 | removed from this build at user request |
| Musepack (MPC) | Musepack.dll | 54934595 | removed from this build at user request |

Estimated: the set of formats shown in the right-click "Convert to" submenu is the set above. The program's own menu was not inspected.

## Encoder modes and sliders

Each format with modes has a mode list (the request's own names) and a slider. The slider steps run from lower to higher; each step shows its value and what it equals. Values are in `mechanics.json`. The program's own text for these labels was not found in its plain strings, so the names come from the request.

| Format | Modes (dropdown) | Slider / dropdown range | Built as |
|---|---|---|---|
| FLAC | Lossless Encoding | Level 0 (fastest) to Level 8 (Highest), default Level 5 (recommended) | flac -0 to -8 (Xiph reference encoder) |
| MP3 | VBR, CBR, ABR, Free Format | VBR V9 to V0 (step values shown as average kbps); CBR/ABR 32 to 320 kbps; Free Format 8 to 320 kbps; Advanced `-q` 0 to 9 (default 3) | standalone LAME `-V` / `-b` / `--abr` / `--freeformat`, all with `-q` |
| M4B | VBR, CBR | VBR quality 0.5 to 2.0; CBR 32 to 320 kbps | `fdkaac -m 3/4/5` for VBR, `-b` for CBR (FDK) |
| WavPack | Lossless, Lossy, Lossless & Lossy (correction file) | Lossless compression level 0 to 8; Lossy/Hybrid 2.0 to 5.0 bits/sample | `wavpack -f/-g/-h/-hh/-x1..-x5` for lossless; `-b` and `-c` for lossy/hybrid |
| Ogg Vorbis | VBR, CBR, ABR | VBR quality -1 to 10; CBR/ABR 64 to 320 kbps | `oggenc -q` / `--managed -b` / `-b` (Xiph) |
| Opus | VBR, CBR, ABR | 32 to 320 kbps | `opusenc --vbr` / `--hard-cbr` / `--cvbr` (Xiph) |
| Windows Media Audio 10 (Windows) | Voice 9, 9.2 Lossless, 9.2, 10 Professional | Voice 9 24 to 64 kbps; 9.2 64 to 256 kbps; Professional 128 to 512 kbps | `WMAEncodeRS.exe -c voice/std/lossless/pro -b <kbps>` |
| Windows Media Audio 9.2 (Linux) | Voice 9, 9.2 Lossless, 9.2, 10 Professional | Voice 9 24 to 64 kbps; 9.2 64 to 256 kbps; Lossless and Professional unavailable | `wmav2 -b:a <kbps>` |

- Free Format: LAME's native `--freeformat`; ffprobe cannot read free format streams, so the test decodes them with `lame --decode` instead. estimated: playback support in other players.
- MP3 is mono or stereo only; multichannel sources are downmixed to stereo when Channels = Keep, matching ffmpeg's old automatic libmp3lame behaviour.
- Voice 9 is approximated with the 9.2 encoder on Linux; Windows uses the real Voice profile through WMAEncodeRS. estimated.
- Unavailable Windows Media modes on Linux show their slider greyed out and report why when converting.
- Per-step kbps for VBR (MP3) and quality-to-kbps (Ogg Vorbis) are estimated averages, not measured.
- Encoder route: ffmpeg is used only to decode and apply audio effects to a temporary WAV. MP3, FLAC, M4A, M4B, WavPack, Ogg Vorbis and Opus are then written by their own native/reference CLI; ffmpeg is left only for WAV, AIFF, ALAC and Linux WMA. On Windows, WMA also goes through `WMAEncodeRS.exe` and the Windows Media runtime.
- WMA 9.2/Voice downmix surround input because `wmav2` accepts only one or two channels at 44.1/48 kHz. WMA 10 Professional and Lossless on Windows keep the original layout when the runtime exposes a matching profile.
- Large Ogg Vorbis cover art is written after encoding with `vorbiscomment -a -c <file>` instead of an oversized `oggenc -c METADATA_BLOCK_PICTURE=...` argument.
- If a native encoder is missing, the error names that tool; there is no silent ffmpeg fallback for formats with a native route.
- WavPack Lossy uses the reference `-b` bits/sample setting. Lossless & Lossy adds `-c` and writes a `.wvc` correction file beside the `.wv` file.
- M4B FDK VBR quality 0.5-2.0 is mapped to FDK VBR effort modes 3/4/5; the FDK library has no dBpoweramp-style numeric quality value. estimated.

## Multi-core batch processing

- "1 core per track" (person's request). Source: component "Multi-CPU Force.dll" at offset 54937660 (estimated: behaviour matches the request, not confirmed in code).
- Implementation: one worker per logical core; each worker takes one track, decodes with ffmpeg `-threads 1`, and runs the selected native encoder single-threaded. estimated.
- Cancel: stops new tracks; tracks already converting finish. estimated.

## Right-click menu

- In-app: "Convert to" submenu (all formats above) and "Edit ID Tags", plus "Audio info" and "Remove from list".
- File manager (Nautilus): a menu extension adds "Convert to" and "Edit ID Tags" to audio files. Source: components "Menu-Convert.png" (offset 54941161) and "Menu-IDTag.png" (offset 54941207), and dMCExplorerCommand.dll (the program's own shell-menu component).

## ID tags

- Editor layout: standard rows first (Artist, Title, Album, Track, Year, Genre, Disc, Album Artist, Composer), then every other tag the file holds, in its own name (for example MusicBrainz ids, REPLAYGAIN values, publisher, MEDIA). Each row has an x to remove it. Add adds a custom row, Clear empties the tags. Source of the layout: the person's screenshot (attachments/picture-1.png). Estimated: the standard row list.
- Album art panel: size in pixels, size in KB and format (JPEG or PNG), a View button, an x to remove, and Add From File. Search Internet and "..." are shown greyed out ("Not in this version"). Estimated: their purpose.
- Technical fields are never shown or copied: major brand, minor version, compatible brands, creation time, encoder, handler name, language. Estimated from the file's own fields.
- Reading: M4A and M4B tags are read straight from the file's tag block (every item, including freeform ones). Other formats are read through ffprobe. Source: the person's sample file, Nearly [2026] / 01 - Bullion - Very Few Inspirations.m4a (29 tags and a 1200 x 1200 JPEG).
- Writing: only changed rows are written, to every selected file; removed rows are removed; OK saves, Cancel discards. Writing keeps the audio unchanged.
- Writing per format: M4A/M4B/Apple Lossless rewrite the tag block directly (the ffmpeg MP4 muxer drops every tag outside its fixed list). MP3 uses a direct ID3v2.4 writer so free format streams are not remuxed; WAV uses ID3 frames, WavPack uses APE items, FLAC uses Xiph `metaflac` to write canonical Vorbis comments and the PICTURE block without remuxing. Vorbis-comment formats write MusicBrainz release type as both `MUSICBRAINZ_ALBUMTYPE` and `RELEASETYPE`, and status as both `MUSICBRAINZ_ALBUMSTATUS` and `RELEASESTATUS`, matching the dual spellings already present in the library. On conversion, Opus comments and pictures are written by `opusenc`; Ogg Vorbis text comments are written by `oggenc` and a large picture comment is appended by `vorbiscomment` from a file. Editing an existing Ogg/Opus file still uses ffmpeg's tag writer (Vorbis comments), as do AIFF (ID3) and Linux WMA (ASF). Windows WMA tags are written by `WMAEncodeRS.exe`.
- Verified by the app's tests: the sample M4A keeps all 21 tags and its art after an edit, and converts to MP3 with every tag and the art; a test MP3 converts to all available formats keeping art and title and artist.

## Album art and metadata on conversion (person's request)

- All text tags of the source file are copied (format and audio-stream tags, normalised names). Chapters are copied for the M4B output. Tag-from-name values are written on top. estimated: how the source program keeps tags is not read from its code.
- Album art (the first picture in the source) is copied into every output format, carried by the format that supports it:
  - MP3, FLAC, M4A, M4B, Apple Lossless, WMA, AIFF: attached picture stream.
  - Ogg Vorbis, Opus: picture block tag (base64 FLAC picture block). Ogg Vorbis writes it through `vorbiscomment` so a 1200×1200 cover does not exceed the argument limit.
  - WAV: ID3v2.4 chunk with text frames and the picture.
  - WavPack: APEv2 tag with the text items and "Cover Art (front)".
- Edit ID Tags on WAV and WavPack rewrites the file's tag block and keeps the picture. Other formats use the ffmpeg tag writer, which keeps the picture and chapters.
- Verified by the app's own test (`cargo test`): a sample MP3 with a cover and tags was converted to all available formats, and each output still had the cover and the title and artist. WAV and WavPack were also edited and kept the cover.
- WavPack encoding: the reference CLI takes PCM rather than compressed input, so the app decodes to a 16 or 24-bit WAV first, then runs `wavpack`. Hybrid mode also writes the `.wvc` correction file.

## Tag from file name

- Pattern placeholders {track}, {artist}, {title}, {album}, {year}, {genre}. Default pattern "{track} - {artist} - {title}". Source: "[Tag From Filename].dll" at offset 54942506 (estimated: default pattern).

## Effects and audio settings

| Setting | Value | Source |
|---|---|---|
| Default bit rate | 256 kbps | estimated |
| Bit rate range | 32 to 320 kbps | estimated |
| Sample rates | Keep, 8000 to 96000 Hz | estimated |
| Channels | Keep, Mono, Stereo | estimated |
| Bit depth | Keep, 16, 24 | estimated |
| Fade in / fade out | 0 to 30 s | estimated |
| Trim | start 0 to 600 s, end 0 (off) to 3600 s | estimated |
| Speed | 0.25 to 4.0 (tempo, pitch kept) | "Speed Up, Slow Down.dll" offset 54940490; range estimated |
| Volume normalize | loudness target -16 LUFS, true peak -1.5 dB, loudness range 11 | estimated |
| Reverse | on/off | "Reverse.dll" offset 54938478 |

## Output and files

- Output folder: same folder as the source, or a chosen folder. estimated.
- Overwrite existing files: off by default. Without it, a new name "(2)", "(3)" is used. estimated.
- Delete source after conversion: off by default. "Delete Source File.dll" offset 54935994.
- Delete output on error: on by default. Source: "Delete Destination File on Error.dll" (listed in component list). estimated default.
- Playlist: writes "playlist.m3u8" next to the converted files. Source: "Playlist Writer.dll" offset 54937880; file name estimated.
- Audio files accepted: mp3, flac, wav, ogg, opus, m4a, m4b, aac, wma, aif, aiff, wv. Speex, Monkey's Audio and Musepack inputs were removed with their output formats.
- Drag and drop: `raw.dropped_files` from egui feeds the same `add_paths` routine as the pickers. winit 0.30 has no Wayland implementation of `DroppedFile`, so on Linux the X11 backend is forced when `DISPLAY` is present (XWayland under Hyprland works). Pure Wayland sessions keep the Wayland backend and use the pickers.
- Window and font: 936×861 default inner size, reapplied on the first frames because XWayland can resize the window just after it is mapped; it stays resizable afterwards. Inter Regular and SemiBold are bundled and installed as the proportional/monospace face.
- Settings: every field of `Options` plus output-directory text, tag-from-file-name, the MP3 Advanced panel state and the dark/light choice are written to `settings.json` in the user config directory and restored on the next launch.
- Theme: the sun/moon button in the top-right applies `egui::Visuals::dark()` or `egui::Visuals::light()` immediately; dark is the default when the setting is missing. The glyphs are `☀` and `🌙`, both present in egui's bundled NotoEmoji fallback (`☾` is not, and rendered as a missing-glyph square).
- App icon: `icons/audioconvert.svg` is installed in the hicolor scalable icon theme, with a 256×256 PNG fallback and a `desktop` entry using `Icon=audioconvert`; `ViewportBuilder::with_icon` uses the PNG on platforms where winit supports window icons.

## Command line (used by the file manager menu)

- `audioconvert [files…]` opens with the files loaded.
- `--convert <format>` converts the files at once.
- `--edit-tags` opens the tag editor for the first file.
- `--screenshot <file.png>` draws about 120 frames, saves the window, and exits.

## Windows build

- `integration/build-windows.sh` cross-compiles `x86_64-pc-windows-gnu` with a MinGW-w64 `x86_64-w64-mingw32-gcc` linker and assembles a portable zip under `target/windows/`.
- Vendored tools are pinned by SHA-256: BtbN/FFmpeg-Builds `ffmpeg.exe`/`ffprobe.exe` (decode, WAV/AIFF/ALAC, inspection), Chocobo1 LAME, Xiph FLAC `flac.exe`/`metaflac.exe`, RareWares `fdkaac.exe`, reference `wavpack.exe`, Xiph Vorbis tools `oggenc.exe`/`vorbiscomment.exe`, Chocobo1 `opusenc.exe`, and MSIVST `WMAEncodeRS.exe` v0.5.2. The zip also pins the Microsoft VC++ runtime required by WMAEncodeRS and carries the FLAC/Vorbis DLLs those encoders load.
- The app resolves every encoder beside `audioconvert.exe` before falling back to PATH, so the zip works without an installer or environment changes.
- WMA Standard/Voice downmix to stereo/mono in the decoded PCM stage; WMA Professional and Lossless leave the channel layout to the Windows Media runtime. `WMAEncodeRS.exe` uses the Microsoft `wmvcore.dll` already present on Windows 10/11 and is licensed MIT.
- The zip includes a notice file naming each vendored tool, its version, source URL and license terms. FDK AAC has separate patent/licensing considerations; the Linux package is provided only as a convenience.
