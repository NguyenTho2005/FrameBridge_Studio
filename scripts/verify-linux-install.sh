#!/usr/bin/env bash
# Disposable native package manager tests. Mount only the two installers read-only.
set -euo pipefail
cd "$(dirname "$0")/../dist-packages"
old_version=${2:-1.6.0}
new_version=$(python3 -c 'import json; print(json.load(open("../package.json"))["version"])')
if [[ ! "$old_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Invalid previous version" >&2
  exit 2
fi
case "${1:-}" in
 deb) base=ubuntu:24.04; old_file="framebridge-rust-studio_${old_version}_amd64.deb"; new="framebridge-rust-studio_${new_version}_amd64.deb" ;;
 rpm) base=fedora:44; old_file="framebridge-rust-studio-${old_version}-1.x86_64.rpm"; new="framebridge-rust-studio-${new_version}-1.x86_64.rpm" ;;
 *) echo "usage: $0 deb|rpm [previous-version]"; exit 2 ;;
esac
old_dir="v$old_version"
if [ ! -f "$old_dir/$old_file" ]; then
  old_dir="$old_dir/linux"
fi
(cd "$old_dir" && sha256sum -c SHA256SUMS)
sha256sum -c SHA256SUMS
docker run --rm -i \
  -v "$PWD/$old_dir/$old_file:/old.$1:ro" -v "$PWD/$new:/new.$1:ro" \
  "$base" bash -seu -- "$old_version" "$new_version" <<'GUEST'
previous=$1
candidate=$2
export DEBIAN_FRONTEND=noninteractive
if test -f /old.deb; then
 apt-get update
 install_pkg(){ apt-get install -y --no-install-recommends --reinstall "$1.deb"; }
 remove_pkg(){ apt-get remove -y "$(dpkg-deb -f /new.deb Package)"; }
else
 install_pkg(){ dnf -y "${2:-install}" "$1.rpm"; }
 remove_pkg(){ dnf -y remove "$(rpm -qp --queryformat "%{NAME}" /new.rpm)"; }
fi
verify(){
 if [ "$1" = "$candidate" ]; then ffmpeg -version >/dev/null; ffprobe -version >/dev/null; fi
 test -s /usr/share/applications/io.framebridge.ruststudio.desktop
 framebridge-rust-studio --version | grep -F "$1"
}
install_pkg /old
verify "$previous"
install_pkg /new
verify "$candidate"
install_pkg /new reinstall
verify "$candidate"
remove_pkg
test ! -e /usr/bin/framebridge-rust-studio
install_pkg /new
verify "$candidate"
echo "Package install, upgrade, reinstall, removal and fresh install passed"
GUEST
