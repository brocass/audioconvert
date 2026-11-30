#!/usr/bin/env bash
# Build a per-user Windows setup.exe from the portable payload produced by
# build-windows.sh. The setup installs to %LOCALAPPDATA%\AudioConvert and adds
# Explorer "Add to AudioConvert" verbs for supported files and folders.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="${CARGO_TARGET_DIR:-$root/target}/windows"
vendor="$out/vendor"
payload="$out/work/payload"
work="$out/installer"
sfx="$vendor/7zS.sfx"
installer="$out/audioconvert-windows-setup.exe"

sevenzip_name='7z920_extra.7z'
sevenzip_url='https://www.7-zip.org/a/7z920_extra.7z'
sevenzip_sha='d65a1d1a050e4fd7912c18468954f64db824a1e1b621235a153d010beae14757'

sha256_of() { sha256sum "$1" | awk '{print $1}'; }

[[ -d "$payload" ]] || {
  echo "ERROR: $payload is missing; run integration/build-windows.sh first" >&2
  exit 1
}
for tool in 7z unzip; do
  command -v "$tool" >/dev/null 2>&1 || { echo "ERROR: $tool is required" >&2; exit 1; }
done

if [[ ! -f "$vendor/$sevenzip_name" ]]; then
  echo "Downloading $sevenzip_name"
  mkdir -p "$vendor"
  curl --fail --location --retry 3 --output "$vendor/$sevenzip_name.part" "$sevenzip_url"
  mv "$vendor/$sevenzip_name.part" "$vendor/$sevenzip_name"
fi
actual="$(sha256_of "$vendor/$sevenzip_name")"
if [[ "$actual" != "$sevenzip_sha" ]]; then
  echo "ERROR: $sevenzip_name SHA-256 mismatch: expected $sevenzip_sha, got $actual" >&2
  exit 1
fi

if [[ ! -f "$sfx" ]]; then
  echo "Extracting Windows 7-Zip installer SFX module"
  7z x -y -bso0 -o"$vendor" "$vendor/$sevenzip_name" 7zS.sfx >/dev/null
fi
[[ -f "$sfx" ]] || { echo "ERROR: 7zS.sfx was not extracted" >&2; exit 1; }

rm -rf "$work"
mkdir -p "$work/stage"
cp -a "$payload/." "$work/stage/"
cp "$root/integration/install-windows.ps1" "$work/stage/"
cp "$root/integration/uninstall-windows.ps1" "$work/stage/"

{
  printf '%s\r\n' ';!@Install@!UTF-8!'
  printf '%s\r\n' 'Title="AudioConvert Setup"'
  printf '%s\r\n' 'Directory=""'
  printf '%s\r\n' 'RunProgram="powershell.exe -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command & '\''%%T\install-windows.ps1'\''"'
  printf '%s\r\n' ';!@InstallEnd@!'
} > "$work/config.txt"

(cd "$work/stage" && 7z a -t7z -mx=5 -bso0 "$work/payload.7z" .)
cat "$sfx" "$work/config.txt" "$work/payload.7z" > "$installer"

echo "Built $installer"
echo "SHA-256: $(sha256_of "$installer")"
