# Release Verification (`v1.6.1` — Stabilization & Production Readiness)

The current Linux candidate is v1.6.2. See the [v1.6.2 evidence](verification/v1.6.2/README.md) and [artifact manifest](verification/v1.6.2/RELEASE_VERIFICATION.json). The v1.6.1 record below covers the previous candidate.


Full 20-section Vietnamese report: [`docs/verification/v1.6.1/README.md`](verification/v1.6.1/README.md) · Memory: [`docs/MEMORY_PROFILE.md`](MEMORY_PROFILE.md) · Cleanup: [`docs/DISK_CLEANUP_REPORT.md`](DISK_CLEANUP_REPORT.md).

## Release Classification (Per OS)
- **Linux x86_64:** **`Release Candidate`** (all P0 fixes, 10/10 non-regression suites, Live Codex full-video E2E, ZeroTTS offline, Faster Whisper live STT, 15-min soak, and post-cleanup checks PASS; rollback [`dist-packages/v1.6.0/`](../dist-packages/v1.6.0/) preserved; open items: 60–120 min extended soak + GPU VRAM profiling).
- **Windows 10/11 x64:** **`Experimental`** (`x86_64-pc-windows-gnu --release --locked --features tauri/custom-protocol` cross-build **PASS**, `12,999,680 B`, `WIN_ASSETS_COUNT=22`; pending native Windows runner EXE/MSI + WebView2 E2E).
- **macOS arm64 & x64:** **`Experimental`** (CI matrix configured; pending native macOS runner DMG + WKWebView E2E).

## Linux Packages & Checksums (`dist-packages/v1.6.1/linux/`)
- `framebridge-rust-studio_1.6.1_amd64.AppImage` — `142,371,320 B` (`135.78 MiB`, `64` GStreamer plugins) · `e60d37c1b62f394e6820cb5c5120d40c696f84ec6bb7003361fd71a6f1bd11bf`
- `framebridge-rust-studio_1.6.1_amd64.deb` — `5,015,124 B` (`4.78 MiB`, `-Zxz`) · `22f87f205de08760f320e9bb0d745e7f47cffd899faeb294758f4bad0d627688`
- `framebridge-rust-studio-1.6.1-1.x86_64.rpm` — `6,614,656 B` (`6.31 MiB`) · `76ba579458a7267f9a5d878685778a255a4d60f09da372fc655416055b9619f0`
- [Đối chiếu ELF](verification/v1.6.1/binary-parity.json) cho thấy phần mã máy khớp, SHA-256 toàn tệp khác nhau do nhãn định dạng gói.
- Post-cleanup `bash scripts/verify-release.sh` → **`release 1.6.1 verified`**; AppImage launch → `closed=0`, `unique_colors=2918`, `bg=[25,25,31]`, `crit=0`.

## Key Verification Highlights (`docs/verification/v1.6.1/`)
- **Tests**: Rust `189 passed / 0 failed / 7 ignored` ([`rust-tests.log`](verification/v1.6.1/rust-tests.log)); Frontend `19/19` files, `67/67` tests; Windows cross-build `EXIT 0`, `WIN_ASSETS_COUNT=22` ([`windows-cross-build.log`](verification/v1.6.1/windows-cross-build.log)).
- **Upgrades & Startup**: `v1.5.5 → v1.6.1` **7/7 PASS**, `v1.6.0 → v1.6.1` **7/7 PASS**, v6 WAL→v7 **3/3 PASS** (`uniqueColors: 21395`), active-job guard **PASS**, `0` WebKitGTK `MemoryPressureSettings` `CRITICAL` logs across DEB/RPM/AppImage, real user DB read-only parity **EXACT MATCH**.
- **GUI, Media, NLE, Remotion, TTS/Subtitles**: GUI `14/14`, deletion `17/17`, AppImage multimedia `13/13` video + `5/5` audio + seek, NLE live export `h264`/`aac` `4.0 s` `−22.7 dB`, Remotion lifecycle **PASS**, TTS/subtitles E2E + Edge TTS + libass MP4 **PASS** (`204` MCP tools).
- **Live Agents & Audio**: `custom_cli`, `custom_rpc`, `custom_http`, `codex`, `agy`, `gemini` **PASS** (`xkiro`/`claude` **BLOCKED**); **Live Codex + HyperFrames + ZeroTTS full-video E2E PASS** (`73.16s`, `4.00s` `h264`/`aac`, `-14.9 dB`, `0` fallback, `0` WebKit CRITICAL); **ZeroTTS offline** (`unshare -r -n`, `6.08s`, `-14.7 dB`) **PASS**; **Faster Whisper live STT** (`whisper-tiny-ct2`, `428 ms`, SRT+ASS) **PASS**.
- **Concurrency & Soak**: `4/4` concurrency suites **PASS**; `idle-bench` `277.07 / 275.09 MiB` (`61.8 FPS`, `0` dropped); `soak-ui --quick` **PASS** (`+13.89 MiB`); 15-min `soak-prod` (`22` cycles, `16` exports, `idle_delta +49.28 MiB`, `slope 2.27 MiB/min`, Rust `86.05 → 84.04 MiB`, FDs `116 → 123`) **PASS**.
