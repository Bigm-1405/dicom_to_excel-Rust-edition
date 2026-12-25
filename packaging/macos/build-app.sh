#!/usr/bin/env bash
# Wrap a single-architecture release binary in "DICOM to Excel.app" and zip it.
# Runs on macOS only.
#
#   packaging/macos/build-app.sh <binary> <arm64|x86_64> <version> <output.zip>
#
# The bundle gets an ad-hoc signature. It is not signed with a Developer ID or
# notarized, so Gatekeeper asks the user to allow it on first launch.
set -euo pipefail

if [ $# -ne 4 ]; then
    echo "usage: $0 <binary> <arm64|x86_64> <version> <output.zip>" >&2
    exit 2
fi
binary=$1
arch=$2
version=$3
output=$4
root=$(cd "$(dirname "$0")/../.." && pwd)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/DICOM to Excel.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

install -m 755 "$binary" "$app/Contents/MacOS/dicom_to_excel"
# Bundle versions are numeric only: drop a pre-release suffix such as -rc.1.
sed "s/@VERSION@/${version%%-*}/g" "$root/packaging/macos/Info.plist" \
    >"$app/Contents/Info.plist"
cp "$root/assets/AppIcon.icns" "$app/Contents/Resources/AppIcon.icns"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE"
printf 'APPL????' >"$app/Contents/PkgInfo"
plutil -lint "$app/Contents/Info.plist"

# Each download holds exactly one architecture: no universal binaries.
actual=$(lipo -archs "$app/Contents/MacOS/dicom_to_excel")
if [ "$actual" != "$arch" ]; then
    echo "expected a $arch binary, found: $actual" >&2
    exit 1
fi

codesign --force --sign - "$app"
codesign --verify --strict --verbose=2 "$app"

mkdir -p "$(dirname "$output")"
ditto -c -k --sequesterRsrc --keepParent "$app" "$output"
