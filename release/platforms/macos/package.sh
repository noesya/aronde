#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 noesya
# SPDX-License-Identifier: EUPL-1.2
#
# Builds Aronde.app around a macOS binary, then the DMG to hand out:
# the app, a shortcut to Applications (drag and drop) and LISEZMOI.txt.
#
#   release/platforms/macos/package.sh <binary> <version> <file.dmg>
#
# Called by release/release.sh; can be run alone to try the app.

set -euo pipefail

BINARY="$1"
VERSION="$2"
DMG="$3"
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# Icon: every size macOS asks for, from the 1024 px app icon
# (release/assets/icone-app.png, exported from icone-app.svg).
ICONSET="$WORK/Aronde.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$ROOT/release/assets/icone-app.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$ROOT/release/assets/icone-app.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done

STAGE="$WORK/stage"
APP="$STAGE/Aronde.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BINARY" "$APP/Contents/MacOS/aronde"
chmod 755 "$APP/Contents/MacOS/aronde"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Aronde.icns"
sed "s/@VERSION@/$VERSION/g" "$ROOT/release/platforms/macos/Info.plist" >"$APP/Contents/Info.plist"
# Ad hoc signature (no Apple account): required on Apple Silicon.
codesign --force --sign - "$APP" >/dev/null 2>&1

cp "$ROOT/release/platforms/macos/LISEZMOI.txt" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Aronde" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
