# Installation Guide — FrameBridge Studio Rust Edition

## Supported Target

- **Architecture**: `x86_64` Linux (`amd64` / `x86_64`)
- **Application ID**: `io.framebridge.ruststudio`
- **Binary**: `/usr/bin/framebridge-rust-studio`
- **Desktop Entry**: `/usr/share/applications/io.framebridge.ruststudio.desktop`

Installing FrameBridge Studio Rust Edition does **not** touch `/usr/share/applications/dev.hyperframes.desktop.desktop`, `/usr/bin/hyperframes`, `~/.local/bin/raea`, or any previous FrameBridge installation.

Application ID, binary name, and data directories are unchanged from v1.0.0:

- Application ID: `io.framebridge.ruststudio`
- Binary: `framebridge-rust-studio`
- Data: `$XDG_DATA_HOME/framebridge-rust-studio/` (`~/.local/share/framebridge-rust-studio/`)
- Config/secrets: `$XDG_CONFIG_HOME/framebridge-rust-studio/` (`~/.config/framebridge-rust-studio/`)

Upgrading in place from 1.0.0 keeps projects, scripts/storyboards, SQLite data (schema version 2), agent profiles, custom adapters, credentials, chat history, rendered outputs, theme/language preferences, and window/panel layout. No schema migration or data reset is performed for 1.1.0. Back up `framebridge.db` from Settings → Storage or by copying the data directory before upgrading if you want an extra rollback copy.

---

## Verify Release Checksums

```bash
cd dist-packages
sha256sum -c SHA256SUMS
./framebridge-rust-studio_1.1.0_amd64.AppImage --appimage-extract-and-run --version
# or, after installing the DEB/RPM:
framebridge-rust-studio --version   # framebridge-rust-studio 1.1.0
```

SHA-256 values for the 1.1.0 artifacts are recorded in `dist-packages/SHA256SUMS` and [RELEASE_1.1.0.md](RELEASE_1.1.0.md). Historical v1.0.0 packages are kept in `dist-packages/` for rollback; see the release notes.

---

## Option 1: DEB Package (Linux Mint / Ubuntu / Debian)

```bash
sudo apt update
sudo apt install ./dist-packages/framebridge-rust-studio_1.1.0_amd64.deb
```

Runtime dependencies declared in the DEB package:
- `libwebkit2gtk-4.1-0`
- `libgtk-3-0`
- `librsvg2-2`
- `libayatana-appindicator3-1`
- `ffmpeg` (provides `ffmpeg` and `ffprobe` for waveform & media probing)

For H.264/AAC MP4 playback inside WebKitGTK, ensure GStreamer plugins are installed:

```bash
sudo apt install gstreamer1.0-libav gstreamer1.0-plugins-good gstreamer1.0-plugins-bad
```

---

## Option 2: RPM Package (Fedora / RHEL / openSUSE)

```bash
sudo dnf install ./dist-packages/framebridge-rust-studio-1.1.0-1.x86_64.rpm
```

Recommended multimedia codecs on Fedora (RPM Fusion):

```bash
sudo dnf install ffmpeg gstreamer1-libav gstreamer1-plugins-good gstreamer1-plugins-bad-free
```

---

## Option 3: AppImage (Universal Linux)

```bash
chmod +x ./dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage
./dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage
```

Verify checksums before running:

```bash
cd dist-packages && sha256sum -c SHA256SUMS
```

To upgrade an existing 1.0.0 DEB installation, install the 1.1.0 package over it (`sudo apt install ./dist-packages/framebridge-rust-studio_1.1.0_amd64.deb`). User data is not removed by upgrade or uninstall.

---

## Data & Configuration Locations

- **Local SQLite DB & Projects**: `$XDG_DATA_HOME/framebridge-rust-studio/` (`~/.local/share/framebridge-rust-studio/`)
- **Config, Custom Engines & `0600` Secrets**: `$XDG_CONFIG_HOME/framebridge-rust-studio/` (`~/.config/framebridge-rust-studio/`)

---

## Building from Source & Build Hygiene

```bash
pnpm install
pnpm typecheck && pnpm test
# If using the local .sysroot/ for WebKitGTK development headers:
source scripts/build-env.sh
pnpm tauri build --bundles deb,rpm,appimage
```

CLI introspection without opening the desktop window:

```bash
framebridge-rust-studio --version
framebridge-rust-studio --help
```

Safe cleanup commands (all support `--dry-run`, preserve source code, lockfiles, `docs/`, `dist-packages/`, and the compiled release binary):

```bash
pnpm clean:cache --dry-run   # Preview debug/release build intermediates, bundle, Vite caches
pnpm clean:cache             # Keep compiled release binary & packages
pnpm clean:build             # Remove src-tauri/target/, dist/, .sysroot/debs/
pnpm clean:all               # Also remove node_modules/ & .sysroot/ (prompts or --yes)
```
