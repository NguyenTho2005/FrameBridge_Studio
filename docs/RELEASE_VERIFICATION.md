# Release Verification (`v1.6.0` — Cross-Platform Edition)

Full 20-section report: [`docs/verification/v1.6.0/README.md`](verification/v1.6.0/README.md) · Memory: [`docs/MEMORY_PROFILE.md`](MEMORY_PROFILE.md) · Cleanup: [`docs/DISK_CLEANUP_REPORT.md`](DISK_CLEANUP_REPORT.md).

## Release Classification (Per OS)
- **Linux x86_64:** **`Release Candidate`** (all functional, upgrade, codec, Remotion, concurrency, UI stress, and post-cleanup suites PASS; rollback [`dist-packages/v1.5.5/`](../dist-packages/v1.5.5/) preserved).
- **Windows 10/11 x64:** **`Experimental`** (`x86_64-pc-windows-gnu --release --locked` cross-build **EXIT 0**, `13M` `.exe`; pending native Windows CI runner EXE/MSI + WebView2 live E2E).
- **macOS arm64 & x64:** **`Experimental`** (platform layer + WKWebView/VideoToolbox config + CI matrix ready; pending macOS runner DMG + live E2E).

## Linux Packages & Checksums (`dist-packages/`)
- `framebridge-rust-studio_1.6.0_amd64.AppImage` — `151,452,152 B` (`144.4 MiB`, `64` GStreamer plugins) · `aede5740b28157952b9344fde667c067b36dd382523e3d559c1043b64fd1c421`
- `framebridge-rust-studio_1.6.0_amd64.deb` — `5,004,380 B` (`4.77 MiB`, `-Zxz`) · `c7c8c2922890a0f748fa5be3d05f6300db267a35bf49aaed4eb829e83d83f22d`
- `framebridge-rust-studio-1.6.0-1.x86_64.rpm` — `6,570,658 B` (`6.27 MiB`) · `03c3f0066e9743073a430cd2c7dd6d2bb4ff5eef78597f41b381d30ce696a6e5`
- ELF `.text` parity ([`binary-parity.json`](verification/v1.6.0/binary-parity.json)): `all_equal: true` (`783385452abb651f8a1b0a5c66c2becc4c629b122a7c7e57f680d0ef13711a0b`).
- Post-cleanup `bash scripts/verify-release.sh` → **`release 1.6.0 verified`**; `verify-soft-neo-packages-ui.py` → **`appimage PASS`, `deb PASS`, `rpm PASS`**.

## Key Verification Highlights (`docs/verification/v1.6.0/`)
- **Tests**: Rust `183 passed / 0 failed / 7 ignored` ([`rust-tests.log`](verification/v1.6.0/rust-tests.log)); Frontend `19/19` files, `66/66` tests; Windows cross-build `EXIT 0` ([`windows-cross-build.log`](verification/v1.6.0/windows-cross-build.log)).
- **Upgrades (`v1.5.5 → v1.6.0`)**: **7/7 PASS** ([`upgrade-matrix.log`](verification/v1.6.0/upgrade-matrix.log)), v6 WAL→v7 **3/3 PASS** ([`packages-ui.log`](verification/v1.6.0/packages-ui.log)), active-job guard **PASS** ([`active-job-guard.log`](verification/v1.6.0/active-job-guard.log)), real user DB read-only parity **EXACT MATCH** ([`storage-before.json`](verification/v1.6.0/storage-before.json) == [`storage-after.json`](verification/v1.6.0/storage-after.json)).
- **GUI, Media, NLE, Remotion**: GUI `14/14` ([`gui.log`](verification/v1.6.0/gui.log)), deletion `17/17` ([`deletion.log`](verification/v1.6.0/deletion.log)), multimedia `13/13` video + `5/5` audio + seek ([`multimedia.log`](verification/v1.6.0/multimedia.log)), NLE export `h264`/`aac` `4.0 s` `−22.7 dB` ([`nle.log`](verification/v1.6.0/nle.log)), Remotion `install → render → repair → remove` **PASS** ([`remotion.log`](verification/v1.6.0/remotion.log)).
- **Concurrency & Soak**: `--mixed-engines` **PASS**, `--long-export` **PASS**, `--three-agents` **PASS**, parallel broker (ZeroTTS + image + 2× MP4) **PASS**, UI stress soak **PASS** (`+4.76 MiB`), 15-min production soak `idle_delta +55.16 MiB` (`slope 2.93 MiB/min`, Rust `+0.83 MiB`, FDs `124 → 123`).
- **Agents**: `custom_cli`, `custom_rpc`, `custom_http`, `codex` (smoke), `agy`, `gemini` **PASS**; `xkiro` & `claude` **BLOCKED** (paid plan / not logged in); live `codex` full-video Auto-intent run **FAIL** (`240 s` deadline; HyperFrames CLI refused `/home` browser cache; [`live-codex/report.json`](verification/v1.6.0/live-codex/report.json)).
