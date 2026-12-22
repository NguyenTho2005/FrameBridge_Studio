# Release Verification (`v1.5.1` Stable)

## Packages & Checksums (`dist-packages/`)
- `framebridge-rust-studio_1.5.1_amd64.AppImage` — `151,362,040 B` · `db4bb680e19d796024318dd961d09426b041718b828ab239fc217aaedc323c4a`
- `framebridge-rust-studio_1.5.1_amd64.deb` — `5,907,432 B` · `2d91f7807f15c9a25bd6391a85fd337f0daf8a78031e828ff37f607f1e2142aa`
- `framebridge-rust-studio-1.5.1-1.x86_64.rpm` — `5,942,851 B` · `943905e23fc296316375391ac9df286540406846eb202f736a4f2c0a7e46fdf2`

## Native Package & Upgrade E2E ([`package-upgrade-native-e2e.json`](verification/v1.5.1/package-upgrade-native-e2e.json))
- **AppImage direct FUSE launch**: **PASS** (`mode: "fuse"`, `framebridge-rust-studio 1.5.1`).
- **DEB `1.5.0 → 1.5.1` upgrade (extracted payload on seeded `v1.5.0` DB)**: **PASS** (`mapped_ms: 110`, `exit_code: 0`, `no_panic`, `project_preserved`, `setting_preserved`, `voice_preserved`).
- **RPM `1.5.0 → 1.5.1` upgrade (extracted payload on seeded `v1.5.0` DB)**: **PASS** (`mapped_ms: 111`, `exit_code: 0`, `no_panic`, `project_preserved`, `setting_preserved`, `voice_preserved`).
- **System-wide `sudo` DEB/RPM install**: **UNVERIFIED** (no root used by policy).

## Audit, Multimedia & GUI Gates
- **Package Audit ([`package-audit-1.5.1.json`](verification/v1.5.1/package-audit-1.5.1.json))**: all 5 checks `true`; **64** GStreamer plugins preserved; `girepositoryRemoved: true`; zero weights/venvs/CUDA/credentials bundled.
- **Native Multimedia & Seek ([`multimedia-summary.json`](verification/v1.5.1/multimedia-summary.json), [`playback-1.5.1.json`](verification/v1.5.1/playback-1.5.1.json))**: **19/19 PASS** (`13/13` video codecs/containers, `5/5` audio formats with PulseAudio, timeline seek `diff=20.621`), **`0` `GST_PLUGIN_SCANNER` warnings**.
- **Native GUI Matrix ([`gui-matrix.json`](verification/v1.5.1/gui-matrix.json))**: `1024x768`, `1280x720`, `1366x768`, `1440x900`, `1920x1080`, `2560x1440`, `GDK_DPI_SCALE=1.25/1.5`, `GDK_SCALE=2` — **PASS**.
- **Automated Suites**: `vitest` `15/15` (`33/33`), `tsc`/`vite build` PASS, `cargo test --lib` `81/81`, all 8 Rust integration suites PASS (`0` failures).
