#!/usr/bin/env bash
# Disposable native package manager tests. Mount only the two installers read-only.
set -euo pipefail
cd "$(dirname "$0")/../dist-packages"
case "${1:-}" in
 deb) base=ubuntu:24.04; old=v1.6.0/framebridge-rust-studio_1.6.0_amd64.deb; new=framebridge-rust-studio_1.6.1_amd64.deb ;;
 rpm) base=fedora:44; old=v1.6.0/framebridge-rust-studio-1.6.0-1.x86_64.rpm; new=framebridge-rust-studio-1.6.1-1.x86_64.rpm ;;
 *) echo "usage: $0 deb|rpm"; exit 2 ;;
esac
(cd v1.6.0 && sha256sum -c SHA256SUMS)
sha256sum -c SHA256SUMS
docker run --rm -i -v "$PWD/$old:/old.$1:ro" -v "$PWD/$new:/new.$1:ro" "$base" bash -seu <<'GUEST'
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
 if [ "$1" = 1.6.1 ]; then ffmpeg -version >/dev/null; ffprobe -version >/dev/null; fi
 test -s /usr/share/applications/io.framebridge.ruststudio.desktop
 framebridge-rust-studio --version | grep -F "$1"
}
install_pkg /old
verify 1.6.0
install_pkg /new
verify 1.6.1
install_pkg /new reinstall
verify 1.6.1
remove_pkg
test ! -e /usr/bin/framebridge-rust-studio
install_pkg /new
verify 1.6.1
echo "Package install, upgrade, reinstall, removal and fresh install passed"
GUEST
