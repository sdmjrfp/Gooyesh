#!/bin/bash
# Builds a universal (Apple Silicon + Intel) Gooyesh.app and packs it into a DMG.
# Usage: scripts/build-dmg.sh [version]
set -euo pipefail

cd "$(dirname "$0")/.."
VERSION="${1:-1.0.0}"
BUILD="$(date +%Y%m%d%H%M)"
APP="build/Gooyesh.app"
DMG="build/Gooyesh-${VERSION}.dmg"

echo "› Building release binary (arm64 + x86_64)…"
swift build -c release --arch arm64 --arch x86_64
BIN="$(swift build -c release --arch arm64 --arch x86_64 --show-bin-path)/Gooyesh"

echo "› Assembling ${APP}…"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/Gooyesh"
cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
sed -e "s/__VERSION__/${VERSION}/" -e "s/__BUILD__/${BUILD}/" Resources/Info.plist > "$APP/Contents/Info.plist"
printf "APPL????" > "$APP/Contents/PkgInfo"

echo "› Signing (ad-hoc)…"
codesign --force --deep --sign - --identifier io.github.sdmjrfp.gooyesh "$APP"
codesign --verify --verbose=1 "$APP"

echo "› Creating ${DMG}…"
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "Gooyesh ${VERSION}" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"

echo "✓ ${DMG}"
shasum -a 256 "$DMG"
