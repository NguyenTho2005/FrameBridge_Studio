#!/usr/bin/env bash
# Optional helper environment for building on Debian/Ubuntu/Mint systems
# when system -dev packages are unpacked into the local .sysroot/ directory.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="/home/tho/.cargo/bin:${ROOT_DIR}/.sysroot/usr/bin:${PATH}"
if [ -d "${ROOT_DIR}/.sysroot/usr/lib/x86_64-linux-gnu/pkgconfig" ]; then
  export PKG_CONFIG_PATH="${ROOT_DIR}/.sysroot/usr/lib/x86_64-linux-gnu/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
  export LIBRARY_PATH="${ROOT_DIR}/.sysroot/usr/lib/x86_64-linux-gnu${LIBRARY_PATH:+:$LIBRARY_PATH}"
fi
