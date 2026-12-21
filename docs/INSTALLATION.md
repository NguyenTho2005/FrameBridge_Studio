# Installation Guide — FrameBridge Studio Rust Edition (`v1.3.0` Release Candidate)

## Supported Target

- **Architecture**: `x86_64` Linux (`amd64` / `x86_64`)
- **Application ID**: `io.framebridge.ruststudio`
- **Binary**: `/usr/bin/framebridge-rust-studio`
- **Desktop Entry**: `/usr/share/applications/io.framebridge.ruststudio.desktop`
- **AppStream Metadata**: `/usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml`

Installing FrameBridge Studio does **not** modify or replace `/usr/bin/hyperframes`,
`/opt/hyperframes`, RAEA installations, or any previous FrameBridge installation. Application ID,
executable name and XDG directories are unchanged from v1.0.0:

- Data: `$XDG_DATA_HOME/framebridge-rust-studio/` (`~/.local/share/framebridge-rust-studio/`)
- Config/secrets: `$XDG_CONFIG_HOME/framebridge-rust-studio/` (`~/.config/framebridge-rust-studio/`)
- Cache: `$XDG_CACHE_HOME/framebridge-rust-studio/` (`~/.cache/framebridge-rust-studio/`)

Upgrading in place preserves projects, scripts/storyboards, SQLite databases (main schema v3
additive; NLE database schema v2), agent profiles, custom adapters, credentials, chat history,
rendered outputs, review/source history, theme/language preferences and layouts. A pre-v3 database
copy is created in `backups/` before the additive migration. You can also create a manual backup via
Settings → Storage.

## Verify Release Checksums (`v1.3.0`)

```bash
cd dist-packages
sha256sum -c SHA256SUMS
./framebridge-rust-studio_1.3.0_amd64.AppImage --version   # or --appimage-extract-and-run
# or after installing DEB/RPM:
framebridge-rust-studio --version   # framebridge-rust-studio 1.3.0
```

| Artifact | Size | SHA-256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.3.0_amd64.AppImage` | 150,813,176 B (143.83 MiB) | `bbe4247e1bea9d27de82b03ac44f865b978a7897ec29d86586408166312741be` |
| `framebridge-rust-studio_1.3.0_amd64.deb` | 5,297,662 B (5.05 MiB) | `de245b11f55e0c10f54990e0a48848cc9564780282e438ec9858d0a9fd2c75d4` |
| `framebridge-rust-studio-1.3.0-1.x86_64.rpm` | 5,330,849 B (5.08 MiB) | `ca93bfb73e5066f838be3f1fb420cd849d5305adc9a2938360ee9b638e7b9823` |

Checksums are in `dist-packages/SHA256SUMS` and `SHA256SUMS.1.3.0`; historical v1.0.0–v1.2.0
packages remain for rollback. AppImage installed (extracted) size is **421,380,083 B**;
DEB/RPM `Installed-Size` is **11,706 KiB** (payload files **11,909,319 B**).

## Option 1: DEB Package (Linux Mint / Ubuntu / Debian)

```bash
sudo apt update
sudo apt install ./dist-packages/framebridge-rust-studio_1.3.0_amd64.deb
```

Declared runtime dependencies: `libwebkit2gtk-4.1-0`, `libgtk-3-0`, `librsvg2-2`,
`libayatana-appindicator3-1`, `ffmpeg` (FFmpeg/FFprobe used for media probing, NLE export, AI review
analysis). For H.264/AAC/HEVC/AV1/ProRes/VP8/VP9/Opus/Vorbis/MP3/WAV/FLAC playback in WebKitGTK
ensure distro GStreamer plugins are installed (`gstreamer1.0-libav gstreamer1.0-plugins-good
gstreamer1.0-plugins-bad` or distro equivalents).

Launch from the application menu (“FrameBridge Studio”) or with the desktop id
`io.framebridge.ruststudio` (`gtk-launch io.framebridge.ruststudio`).

## Option 2: RPM Package (Fedora / RHEL / openSUSE)

```bash
sudo dnf install ./dist-packages/framebridge-rust-studio-1.3.0-1.x86_64.rpm
```

Recommended multimedia packages (RPM Fusion / distro): `ffmpeg gstreamer1-libav
gstreamer1-plugins-good gstreamer1-plugins-bad-free`.

## Option 3: AppImage (Universal Linux)

```bash
chmod +x ./dist-packages/framebridge-rust-studio_1.3.0_amd64.AppImage
./dist-packages/framebridge-rust-studio_1.3.0_amd64.AppImage
# On hosts without FUSE:
APPIMAGE_EXTRACT_AND_RUN=1 ./dist-packages/framebridge-rust-studio_1.3.0_amd64.AppImage
```

The optimized AppImage bundles a curated 64-plugin GStreamer playback subset **verified against the
original full bundle** for local preview/audio: H.264 (openh264), AAC (faad), H.265/HEVC
(de265 + libav closure), AV1 (aom + libav closure), ProRes (libgstlibav + libav closure),
VP8/VP9 (vpx), Opus, Vorbis, MP3, WAV, FLAC, Theora, plus MP4/MOV/MKV/WebM/Ogg demuxers and
`fakevideosink` for WebKit audio-only preview. NLE export still uses system `ffmpeg`. Direct FUSE
launch and extract-and-run were both verified. See `docs/PACKAGE_SIZE_OPTIMIZATION.md` and
`docs/RELEASE_VERIFICATION.md`.

## HyperFrames Headless CLI Configuration

FrameBridge automatically detects the official HyperFrames headless CLI wrapper installed by the
desktop package at `~/.config/HyperFrames/agent-cli/bin/hyperframes` (v0.10.28 in this verification),
as well as `hyperframes`/`hyperframes-cli` on the enriched PATH, project
`node_modules/.bin/hyperframes`, or an explicit `FRAMEBRIDGE_HYPERFRAMES_CLI=/absolute/path` override.
`/usr/bin/hyperframes` is the desktop GUI launcher and is never used for headless rendering; opening
the external HyperFrames desktop app still uses that GUI launcher. No HyperFrames files or launchers
are modified by FrameBridge.

## Optional External Tools

FrameBridge does not bundle AI model weights, agent CLIs or render engines. Install/use existing
OpenCode, Codex CLI, Antigravity, Gemini CLI, Claude Code, xKiro Code, custom adapters, HyperFrames,
RAEA, Mech Pixel skill, optional local AI models and `ffmpeg`/`ffprobe` separately.

## Building from Source & Packaging

```bash
pnpm install
pnpm typecheck && pnpm test
source scripts/build-env.sh
APPIMAGE_EXTRACT_AND_RUN=1 pnpm tauri build --bundles deb,rpm,appimage
# Canonicalize desktop entry in DEB/RPM (preserves package name/version/deps):
python3 scripts/finalize-linux-packages.py \
  --deb "src-tauri/target/release/bundle/deb/FrameBridge Studio_1.3.0_amd64.deb" \
  --rpm "src-tauri/target/release/bundle/rpm/FrameBridge Studio-1.3.0-1.x86_64.rpm" \
  --out-dir dist-packages
# Optimize + canonicalize AppImage (64-plugin playback subset, codecs preserved, zstd level 22):
python3 scripts/optimize-appimage.py \
  "src-tauri/target/release/bundle/appimage/FrameBridge Studio_1.3.0_amd64.AppImage" \
  dist-packages/framebridge-rust-studio_1.3.0_amd64.AppImage
# Verify:
bash scripts/verify-release.sh
python3 scripts/audit-linux-packages.py docs/verification/final/package-audit.json
```

`finalize-linux-packages.py` needs `rpm`/`rpmbuild` (Ubuntu package `rpm` or an extracted local
tool root passed via `--rpm-tool-root`). Release profile: `opt-level="z"`, fat LTO,
`codegen-units=1`, `strip="symbols"`, `panic="abort"`. Validation helpers:
`scripts/verify-review-native.py`, `scripts/verify-multimedia-native.py`,
`scripts/verify-appimage-playback.py`.

Safe cleanup commands (support `--dry-run`, preserve source, lockfiles, docs, `dist-packages/` and
the compiled release binary):

```bash
pnpm clean:cache --dry-run
pnpm clean:cache
pnpm clean:build
pnpm clean:all --yes
```

## Notes & Limitations

- Release candidate: HyperFrames live E2E, OpenCode/Codex/Antigravity/Gemini live chat and Codex
  end-to-end refinement are verified; xKCode is blocked by its paid-plan entitlement, Claude Code is
  signed out, OpenRouter-direct quota was not retested, and some agent-specific workflows remain
  unverified. See `docs/RELEASE_VERIFICATION.md`.
- Desktop entry filename is canonical `io.framebridge.ruststudio.desktop` and matches the AppStream
  launchable id in all three packages. Upgrades from v1.2.0 remove the old
  `FrameBridge Studio.desktop` (verified in isolated root installs).
- AppImage FUSE direct launch and extract-and-run passed; system-wide root installation was not
  performed (no passwordless sudo). Isolated-root DEB/RPM install/upgrade was verified.
- Screen/webcam/microphone recording is not implemented (capability probe only); reported
  UNSUPPORTED.
