#!/usr/bin/env bash
# Build a portable Windows x64 zip with every encoder beside audioconvert.exe.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cargo="${CARGO:-cargo}"
target="${CARGO_TARGET_DIR:-$root/target}"
out="$target/windows"
vendor="${VENDOR_DIR:-$out/vendor}"
work="$out/work"
payload="$work/payload"
zip="$out/audioconvert-windows-x64.zip"
windows_cc="${WINDOWS_CC:-x86_64-w64-mingw32-gcc}"
windows_cxx="${WINDOWS_CXX:-${windows_cc%gcc}g++}"

sha256_of() { sha256sum "$1" | awk '{print $1}'; }

fetch() {
  local name="$1" url="$2" expected="$3"
  local path="$vendor/$name" actual
  if [[ ! -f "$path" ]]; then
    echo "Downloading $name"
    mkdir -p "$vendor"
    curl --fail --location --retry 3 --output "$path.part" "$url"
    mv "$path.part" "$path"
  fi
  actual="$(sha256_of "$path")"
  if [[ "$actual" != "$expected" ]]; then
    echo "ERROR: $name SHA-256 mismatch: expected $expected, got $actual" >&2
    exit 1
  fi
  echo "Verified $name"
}

require_command() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "ERROR: $1 is required to build the Windows package" >&2
    exit 1
  }
}

require_command curl
require_command unzip
require_command 7z
require_command zip
require_command python3
require_command objdump
if [[ "$windows_cc" == */* ]]; then
  [[ -x "$windows_cc" ]] || { echo "ERROR: WINDOWS_CC is not executable: $windows_cc" >&2; exit 1; }
else
  require_command "$windows_cc"
fi

fetch ffmpeg.zip \
  'https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip' \
  '95486f5d30bfb219e1a83ee8d5dbb15cfaf3e141c2b096fe3629d92946af4fce'
fetch lame.exe \
  'https://github.com/Chocobo1/lame_win32-build/releases/download/2026.07.17/lame.exe' \
  'b7ba6b92ca8fb79e50cb899ec6e9996cc21407f10e502610279cd20150553ab4'
fetch fdkaac.zip \
  'https://www.rarewares.org/files/aac/fdkaac-1.0.5-x64.zip' \
  '2717cf55c641326cd7551f337ca5b2220764ce21aea609b24dd3d52755f32d4a'
fetch flac.zip \
  'https://downloads.xiph.org/releases/flac/flac-1.5.0-win.zip' \
  '53f1500f0d6e7c61379d7fee50d4a9f7f504c650009506d9ba015530d76c0dde'
fetch vorbis-tools.7z \
  'https://downloads.xiph.org/releases/vorbis/vorbis-tools-win32-bin.7z' \
  '5f622659797b39b375fe9b2b8678935f4a4b3a264976f538883583d713752aef'
fetch wavpack.zip \
  'https://github.com/dbry/WavPack/releases/download/5.9.0/wavpack-5.9.0-winXP-x64.zip' \
  'bebe516e7da6e501e02e9cd6d2a1fc432069350c319a9142bc45ea53e903b101'
fetch opus-tools.exe \
  'https://github.com/Chocobo1/opus-tools_win32-build/releases/download/2026.11.22/opus-tools.exe' \
  '6f0610145604b45c403043c09edb0bd49879ac6164daa3239dcf7a8af9109831'
fetch WMAEncodeRS.exe \
  'https://github.com/MSIVST/WMAEncodeRS/releases/download/v0.5.2/WMAEncodeRS.exe' \
  '865cb751a48a14f0b253cfdd0b258ed86925791e57c2a1bc542107522af8c0ca'
fetch WMAEncodeRS-LICENSE.txt \
  'https://raw.githubusercontent.com/MSIVST/WMAEncodeRS/v0.5.2/LICENSE' \
  '068f0a3be59f35f252d24cafb44339c5441194769dd631ceb10b1212dc388f9e'
fetch vcruntime-nuget.nupkg \
  'https://api.nuget.org/v3-flatcontainer/thinkgeo.dependency.microsoftvisualcruntime140/14.5.4/thinkgeo.dependency.microsoftvisualcruntime140.14.5.4.nupkg' \
  '45569ca4bef1617cf34d03dcc7b4514808ffb4593e5690912ba2b099d124a12b'

echo "Cross-compiling audioconvert.exe"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$windows_cc"
export CC_x86_64_pc_windows_gnu="$windows_cc"
export CXX_x86_64_pc_windows_gnu="$windows_cxx"
mingw_kernel32="$("$windows_cc" -print-file-name=libkernel32.a)"
mingw_lib_dir="$(cd "$(dirname "$mingw_kernel32")" && pwd)"
# GNU ld can leave some MinGW auto-import IAT slots outside their import
# descriptor, which makes Windows jump into the hint/name table before main().
# Ask for those slots so fix-pe-autoimport.py can add the matching names.
# Linkers such as Zig's lld handle auto-import themselves and reject the flag.
probe_dir="$(mktemp -d)"
if printf 'int dummy;\n' | "$windows_cc" -x c - -shared -nostdlib -Wl,--enable-auto-import -o "$probe_dir/probe.dll" >/dev/null 2>&1; then
  export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,--enable-auto-import"
else
  echo "Linker handles MinGW auto-import natively"
fi
rm -rf "$probe_dir"
"$cargo" build --release --manifest-path "$root/Cargo.toml" --target x86_64-pc-windows-gnu

app_exe="$target/x86_64-pc-windows-gnu/release/audioconvert.exe"
[[ -f "$app_exe" ]] || { echo "ERROR: cross-compiled binary not found: $app_exe" >&2; exit 1; }
echo "Repairing Windows import table"
MINGW_LIB_DIR="$mingw_lib_dir" python3 "$root/integration/fix-pe-autoimport.py" "$app_exe"

rm -rf "$work" "$zip"
mkdir -p "$payload/licenses" "$work/extract"

cp "$app_exe" "$payload/audioconvert.exe"
cp "$root/README.md" "$payload/README.md"
cp "$root/icons/audioconvert.png" "$payload/audioconvert.png"
cp "$root/icons/audioconvert.ico" "$payload/audioconvert.ico"

unzip -qo "$vendor/ffmpeg.zip" \
  'ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe' \
  'ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe' \
  -d "$work/extract/ffmpeg"
cp "$work/extract/ffmpeg/ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe" "$payload/"
cp "$work/extract/ffmpeg/ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe" "$payload/"
unzip -p "$vendor/ffmpeg.zip" 'ffmpeg-master-latest-win64-gpl/LICENSE.txt' > "$payload/licenses/ffmpeg-LICENSE.txt"

# The upstream lame.exe is a self-extracting 7z archive, not the encoder.
7z x -y -bso0 -o"$work/extract/lame" "$vendor/lame.exe" >/dev/null
cp "$work/extract/lame/x64/lame.exe" "$payload/lame.exe"
cp "$work/extract/lame/x64/libmpg123-0.dll" "$payload/libmpg123-0.dll"
cp "$work/extract/lame/Readme.md" "$payload/licenses/lame-Readme.md"
unzip -qo "$vendor/fdkaac.zip" -d "$work/extract/fdk"
cp "$work/extract/fdk/fdkaac.exe" "$payload/fdkaac.exe"

unzip -qo "$vendor/flac.zip" -d "$work/extract/flac"
flac_dir="$work/extract/flac/flac-1.5.0-win"
cp "$flac_dir/Win64/flac.exe" "$payload/flac.exe"
cp "$flac_dir/Win64/metaflac.exe" "$payload/metaflac.exe"
cp "$flac_dir/Win64/libFLAC.dll" "$payload/libFLAC.dll"
cp "$flac_dir/COPYING.Xiph" "$payload/licenses/flac-COPYING.Xiph"
cp "$flac_dir/COPYING.GPL" "$payload/licenses/flac-COPYING.GPL"
cp "$flac_dir/COPYING.LGPL" "$payload/licenses/flac-COPYING.LGPL"
cp "$flac_dir/COPYING.FDL" "$payload/licenses/flac-COPYING.FDL"

7z x -y -bso0 -o"$work/extract/vorbis" "$vendor/vorbis-tools.7z" >/dev/null
for tool in oggenc.exe vorbiscomment.exe; do
  cp "$work/extract/vorbis/$tool" "$payload/$tool"
done
for dll in libFLAC_dynamic.dll libogg.dll libvorbis.dll libvorbisfile.dll; do
  cp "$work/extract/vorbis/$dll" "$payload/$dll"
done
cp "$work/extract/vorbis/LICENSE" "$payload/licenses/vorbis-LICENSE"

unzip -qo "$vendor/wavpack.zip" -d "$work/extract/wavpack"
cp "$work/extract/wavpack/wavpack.exe" "$payload/wavpack.exe"
cp "$work/extract/wavpack/license.txt" "$payload/licenses/wavpack-license.txt"

7z x -y -bso0 -o"$work/extract/opus" "$vendor/opus-tools.exe" >/dev/null
cp "$work/extract/opus/opus-tools/x64/opusenc.exe" "$payload/opusenc.exe"
cp "$work/extract/opus/opus-tools/Readme.md" "$payload/licenses/opus-Readme.md"

cp "$vendor/WMAEncodeRS.exe" "$payload/WMAEncodeRS.exe"
cp "$vendor/WMAEncodeRS-LICENSE.txt" "$payload/licenses/WMAEncodeRS-LICENSE.txt"

unzip -qo "$vendor/vcruntime-nuget.nupkg" -d "$work/extract/vcruntime"
for dll in vcruntime140.dll vcruntime140_1.dll; do
  cp "$work/extract/vcruntime/runtimes/win-x64/native/$dll" "$payload/$dll"
done
cp "$work/extract/vcruntime/LICENSE.txt" "$payload/licenses/vcruntime-LICENSE.txt"

cat > "$payload/THIRD-PARTY-NOTICES.md" <<'EOF'
# Third-party notices

AudioConvert is a portable build. The following unmodified binaries are placed
beside `audioconvert.exe`; the app resolves them there before looking on PATH.

- FFmpeg and ffprobe (master win64 GPL build): decoding, WAV/AIFF/ALAC, media
  inspection. GPL v2 or later; full license in `licenses/ffmpeg-LICENSE.txt`.
- LAME (Chocobo1 x64 build): MP3 encoder with its libmpg123-0.dll. LGPL v2.1
  or later; see `licenses/lame-Readme.md`.
- fdkaac 1.0.5 (RareWares build): M4A/M4B AAC encoder. FDK AAC has separate
  patent and licensing considerations; check local requirements before
  redistribution.
- FLAC 1.5.0 and metaflac (Xiph Windows build): FLAC encoder and tagger.
  BSD/GPL/LGPL; licenses in `licenses/flac-*`.
- Vorbis Tools (Xiph Windows build): `oggenc.exe` and `vorbiscomment.exe`.
  BSD-like license in `licenses/vorbis-LICENSE`.
- WavPack 5.9.0: WavPack encoder. BSD-like license in
  `licenses/wavpack-license.txt`.
- Opus Tools: `opusenc.exe`. BSD license; see `licenses/opus-Readme.md`.
- WMAEncodeRS 0.5.2 by MSIVST: WMA Voice 9, 9.2, 9.2 Lossless and 10
  Professional encoder using the Windows Media runtime (`wmvcore.dll`) included
  with Windows 10/11. MIT license in `licenses/WMAEncodeRS-LICENSE.txt`.
- Microsoft Visual C++ runtime 14.44.35211.0: `vcruntime140.dll` and
  `vcruntime140_1.dll`, required by WMAEncodeRS. Redistributed under the
  Microsoft Visual C++ 2015-2022 Redistributable license; see
  `licenses/vcruntime-LICENSE.txt`.

Source URLs and SHA-256 pins for every download are recorded in
`integration/build-windows.sh` in the source repository.
EOF

(cd "$payload" && zip -qr "$zip" .)
echo "Built $zip"
echo "SHA-256: $(sha256_of "$zip")"
