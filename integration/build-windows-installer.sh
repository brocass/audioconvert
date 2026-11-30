#!/usr/bin/env bash
# Build a real per-user Windows installer from the portable payload produced
# by build-windows.sh. The installer is compiled with Inno Setup and adds
# Explorer context menus plus Start Menu/desktop shortcuts with the app icon.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="${CARGO_TARGET_DIR:-$root/target}/windows"
vendor="$out/vendor"
payload="$out/work/payload"
installer="$out/audioconvert-windows-setup.exe"
iss="$root/integration/audioconvert.iss"
icon="$root/icons/audioconvert.ico"

inno_name='innosetup-6.7.4.exe'
inno_url='https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe'
inno_sha='a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c'

sha256_of() { sha256sum "$1" | awk '{print $1}'; }

require_command() {
  command -v "$1" >/dev/null 2>&1 || { echo "ERROR: $1 is required" >&2; exit 1; }
}

for tool in curl wine winepath; do
  require_command "$tool"
done
[[ -d "$payload" ]] || {
  echo "ERROR: $payload is missing; run integration/build-windows.sh first" >&2
  exit 1
}
[[ -f "$icon" ]] || { echo "ERROR: $icon is missing" >&2; exit 1; }
[[ -f "$iss" ]] || { echo "ERROR: $iss is missing" >&2; exit 1; }

if [[ ! -f "$vendor/$inno_name" ]]; then
  echo "Downloading $inno_name"
  mkdir -p "$vendor"
  curl --fail --location --retry 3 --output "$vendor/$inno_name.part" "$inno_url"
  mv "$vendor/$inno_name.part" "$vendor/$inno_name"
fi
actual="$(sha256_of "$vendor/$inno_name")"
if [[ "$actual" != "$inno_sha" ]]; then
  echo "ERROR: $inno_name SHA-256 mismatch: expected $inno_sha, got $actual" >&2
  exit 1
fi

prefix="${INNO_WINEPREFIX:-${WINEPREFIX:-$HOME/.wine}}"
iscc="${INNO_ISCC:-$prefix/drive_c/InnoSetup/ISCC.exe}"
if [[ ! -f "$iscc" ]]; then
  echo "Installing Inno Setup into $prefix"
  rm -rf "$prefix"
  mkdir -p "$prefix"
  WINEPREFIX="$prefix" WINEDEBUG=-all wineboot -i >/dev/null 2>&1 || true
  WINEPREFIX="$prefix" WINEDEBUG=-all \
    wine "$vendor/$inno_name" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- \
    /DIR='C:\InnoSetup' >/dev/null 2>&1
fi
[[ -f "$iscc" ]] || {
  echo "ERROR: ISCC.exe was not installed in $prefix. Inno Setup's compiler is" >&2
  echo "       32-bit, so use a Wine prefix with WoW64 support or set INNO_ISCC." >&2
  exit 1
}

iss_win="$(WINEPREFIX="$prefix" WINEDEBUG=-all winepath -w "$iss")"
out_win="$(WINEPREFIX="$prefix" WINEDEBUG=-all winepath -w "$out")"

echo "Compiling $iss"
rm -f "$installer"
WINEPREFIX="$prefix" WINEDEBUG=-all \
  wine "$iscc" /Qp "/o$out_win" "$iss_win"

[[ -f "$installer" ]] || { echo "ERROR: installer was not created" >&2; exit 1; }
echo "Built $installer"
echo "SHA-256: $(sha256_of "$installer")"
