#!/bin/bash
# Read-only DMG inspection on a native macOS runner.
set -euo pipefail
dmg=$1
arch=$2
version=$3
mount=$(mktemp -d)
hdiutil verify "$dmg"
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$dmg"
trap 'hdiutil detach "$mount"; rmdir "$mount"' EXIT
app="$mount/FrameBridge Studio.app"
plist="$app/Contents/Info.plist"
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$plist")" = io.framebridge.ruststudio
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist")" = "$version"
bin="$app/Contents/MacOS/framebridge-rust-studio"
test "$(lipo -archs "$bin")" = "$arch"
"$bin" --version | grep -F "$version"
if codesign --display "$app" 2>/dev/null; then
  codesign --verify --deep --strict "$app"
  codesign -dv --verbose=2 "$app" 2>&1
else
  echo "Unsigned"
fi
if ! xcrun stapler validate "$dmg"; then
  echo "No validated stapled notarization ticket"
fi
