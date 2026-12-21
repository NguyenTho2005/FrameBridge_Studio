#!/usr/bin/env bash
# Lightweight release metadata and artifact verification for FrameBridge Studio.
# Verifies version consistency, SHA256SUMS, and executable versions without rebuilding.
set -euo pipefail
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="$(python3 -c 'import json; print(json.load(open("package.json"))["version"])')"
echo "[verify-release] repository version: $VERSION"

python3 - "$VERSION" <<'PY'
import json, pathlib, re, sys
version = sys.argv[1]
package = json.load(open("package.json"))
tauri = json.load(open("src-tauri/tauri.conf.json"))
cargo = pathlib.Path("src-tauri/Cargo.toml").read_text()
lock = pathlib.Path("src-tauri/Cargo.lock").read_text()
meta = pathlib.Path("src-tauri/packaging/io.framebridge.ruststudio.metainfo.xml").read_text()
assert package["version"] == version
assert tauri["version"] == version
assert tauri["identifier"] == "io.framebridge.ruststudio"
assert tauri["mainBinaryName"] == "framebridge-rust-studio"
assert re.search(rf'^version = "{re.escape(version)}"$', cargo, re.M)
assert re.search(rf'name = "framebridge-rust-studio"\nversion = "{re.escape(version)}"', lock)
assert f'<release version="{version}"' in meta
assert '<id>io.framebridge.ruststudio</id>' in meta
assert '<launchable type="desktop-id">io.framebridge.ruststudio.desktop</launchable>' in meta
desktop = pathlib.Path("src-tauri/packaging/io.framebridge.ruststudio.desktop").read_text()
assert "Exec=framebridge-rust-studio %U" in desktop
assert "Icon=framebridge-rust-studio" in desktop
assert "StartupWMClass=framebridge-rust-studio" in desktop
print("[verify-release] version metadata and application identity: OK")
PY

cd "$ROOT_DIR/dist-packages"
APPIMAGE="framebridge-rust-studio_${VERSION}_amd64.AppImage"
DEB="framebridge-rust-studio_${VERSION}_amd64.deb"
RPM="framebridge-rust-studio-${VERSION}-1.x86_64.rpm"
for artifact in "$APPIMAGE" "$DEB" "$RPM" SHA256SUMS; do
  test -f "$artifact" || { echo "[verify-release] missing $artifact" >&2; exit 1; }
done
sha256sum -c SHA256SUMS
echo "[verify-release] SHA256SUMS: OK"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/fb-release-check.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
dpkg-deb -x "$DEB" "$TMP/deb"
DEB_VERSION="$("$TMP/deb/usr/bin/framebridge-rust-studio" --version)"
APPIMAGE_VERSION="$(APPIMAGE_EXTRACT_AND_RUN=1 "./$APPIMAGE" --version)"
test "$DEB_VERSION" = "framebridge-rust-studio $VERSION"
test "$APPIMAGE_VERSION" = "framebridge-rust-studio $VERSION"
if command -v 7z >/dev/null 2>&1; then
  7z l "$RPM" 2>/dev/null | grep -q "frame-bridge-studio-${VERSION}-1.x86_64.cpio.gz"
  7z x -y "$RPM" -o"$TMP/rpmraw" >/dev/null
  mkdir -p "$TMP/rpm"
  (cd "$TMP/rpm" && cpio -idm --quiet < "$TMP/rpmraw/frame-bridge-studio-${VERSION}-1.x86_64.cpio")
  chmod +x "$TMP/rpm/usr/bin/framebridge-rust-studio"
  RPM_VERSION="$("$TMP/rpm/usr/bin/framebridge-rust-studio" --version)"
  test "$RPM_VERSION" = "framebridge-rust-studio $VERSION"
fi
mkdir -p "$TMP/ai"
(cd "$TMP/ai" && "$(cd "$ROOT_DIR/dist-packages" && pwd)/$APPIMAGE" --appimage-extract >/dev/null)
for root in "$TMP/deb" "$TMP/rpm" "$TMP/ai/squashfs-root"; do
  test -f "$root/usr/share/applications/io.framebridge.ruststudio.desktop"
  test ! -e "$root/usr/share/applications/FrameBridge Studio.desktop"
  test -f "$root/usr/share/icons/hicolor/512x512/apps/framebridge-rust-studio.png"
  test -f "$root/usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml"
  grep -q '^Exec=framebridge-rust-studio %U$' "$root/usr/share/applications/io.framebridge.ruststudio.desktop"
done
test -L "$TMP/ai/squashfs-root/io.framebridge.ruststudio.desktop"
test ! -e "$TMP/ai/squashfs-root/FrameBridge Studio.desktop"
if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$TMP/deb/usr/share/applications/io.framebridge.ruststudio.desktop"
  desktop-file-validate "$TMP/rpm/usr/share/applications/io.framebridge.ruststudio.desktop"
  desktop-file-validate "$TMP/ai/squashfs-root/usr/share/applications/io.framebridge.ruststudio.desktop"
fi
if command -v appstreamcli >/dev/null 2>&1; then
  appstreamcli validate --no-net "$TMP/deb/usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml" >/dev/null
  appstreamcli validate --no-net "$TMP/rpm/usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml" >/dev/null
  appstreamcli validate --no-net "$TMP/ai/squashfs-root/usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml" >/dev/null
fi
echo "[verify-release] DEB executable: $DEB_VERSION"
echo "[verify-release] AppImage executable: $APPIMAGE_VERSION"
if command -v 7z >/dev/null 2>&1; then
  echo "[verify-release] RPM executable: $RPM_VERSION"
fi
echo "[verify-release] RPM archive contains ${VERSION} payload: OK"
echo "[verify-release] desktop entry and AppStream metadata canonical identity: OK"
echo "[verify-release] release $VERSION verified"
