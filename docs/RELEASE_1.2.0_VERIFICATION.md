# Release `1.2.0` Verification Summary

## Packaging & Integrity

| Check | Status | Evidence |
| --- | --- | --- |
| `scripts/verify-release.sh` (pre-cleanup & post-cleanup) | `PASS` | Version `1.2.0`, app ID `io.framebridge.ruststudio`, binary `framebridge-rust-studio`, all checksums OK |
| `sha256sum -c dist-packages/SHA256SUMS` | `PASS` | AppImage, DEB, RPM all `OK` after cleanup |
| DEB metadata & contents (`dpkg-deb -I`, `dpkg-deb -c`) | `PASS` | 11.1 MB installed, zero `node_modules`/secrets/fixtures/AI weights |
| RPM archive inspection (`7z l`) | `PASS` | Contains `frame-bridge-studio-1.2.0-1.x86_64.cpio.gz` (11.3 MB uncompressed) |
| Direct AppImage FUSE launch (`--version`) | `PASS` | Exit 0 outside sandbox (`framebridge-rust-studio 1.2.0`); sandbox lacks `fusermount` |
| AppImage `APPIMAGE_EXTRACT_AND_RUN=1` CLI bridge | `PASS` | `--version`, `--nle-tools` (91), `--nle-capabilities`, `--nle-skill minimal` (2,464 chars) all exit 0 |
| AppImage native Xephyr launch | `PASS` | Mapped 380 ms, backend 157 ms, PSS 251.70 MiB |
| Extracted DEB native Xephyr launch (Dark + Light) | `PASS` | Post-fix screenshots visually verified zero clipping (`brightness 43.3 → 193.3`) |
| Extracted RPM native Xephyr launch | `PASS` | Mapped 96 ms, backend 151 ms, PSS 215.99 MiB, rAF 62.2 fps |
| System-wide `sudo` install / upgrade from `v1.1.0` | `UNVERIFIED` | Only extracted-package launches tested (no unauthorized `sudo`) |

## Screenshot Evidence
- [`docs/screenshots/v1.2.0-video-editor-dark.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/screenshots/v1.2.0-video-editor-dark.png) (post-fix rebuilt DEB, verified visually)
- [`docs/screenshots/v1.2.0-video-editor-light.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/screenshots/v1.2.0-video-editor-light.png) (post-fix rebuilt DEB, verified visually)
- [`docs/screenshots/v1.2.0-disabled-mode.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/screenshots/v1.2.0-disabled-mode.png) (`FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1`)
- [`docs/screenshots/v1.2.0-1280x720.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/screenshots/v1.2.0-1280x720.png), [`v1.2.0-1366x768.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/screenshots/v1.2.0-1366x768.png), [`v1.2.0-1920x1080.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/screenshots/v1.2.0-1920x1080.png) (captured before final `flex-wrap` CSS rebuild; `task-681` post-fix 1280x720 re-capture exited early — `UNVERIFIED` post-fix at 1280x720)
