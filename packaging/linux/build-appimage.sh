#!/usr/bin/env bash
# Package a release binary as an AppImage.
#
#   packaging/linux/build-appimage.sh <binary> <output.AppImage>
#
# The packaging tools are pinned and checked by SHA-256 before they run. Set
# APPIMAGE_TOOLS_DIR to a folder holding already-downloaded copies.
set -euo pipefail

if [ $# -ne 2 ]; then
    echo "usage: $0 <binary> <output.AppImage>" >&2
    exit 2
fi
binary=$1
output=$2
root=$(cd "$(dirname "$0")/../.." && pwd)

tool_url=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
tool_sha256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
runtime_url=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# fetch <url> <sha256> <destination>
fetch() {
    local cached="${APPIMAGE_TOOLS_DIR:-}/${1##*/}"
    if [ -n "${APPIMAGE_TOOLS_DIR:-}" ] && [ -f "$cached" ]; then
        cp "$cached" "$3"
    else
        curl --proto '=https' --fail --location --silent --show-error \
            --retry 3 --output "$3" "$1"
    fi
    echo "$2  $3" | sha256sum --check --quiet
}

fetch "$tool_url" "$tool_sha256" "$work/appimagetool"
fetch "$runtime_url" "$runtime_sha256" "$work/runtime"
chmod +x "$work/appimagetool"

cp -a "$root/AppDir" "$work/AppDir"
rm -f "$work/AppDir/usr/bin/.gitkeep"
install -m 755 "$binary" "$work/AppDir/usr/bin/dicom_to_excel"
install -D -m 644 "$root/LICENSE" "$work/AppDir/usr/share/licenses/dicom_to_excel/LICENSE"

if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$work/AppDir/dicom_to_excel.desktop"
fi

mkdir -p "$(dirname "$output")"
ARCH=x86_64 "$work/appimagetool" --appimage-extract-and-run \
    --no-appstream --runtime-file "$work/runtime" "$work/AppDir" "$output"
chmod +x "$output"
