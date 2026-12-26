# Release Verification (`v1.5.4` Stable)

Current release notes, full test matrix, and package hashes: [RELEASE_1.5.4.md](RELEASE_1.5.4.md).
Historical `v1.5.3` report: [RELEASE_1.5.3.md](RELEASE_1.5.3.md) · Evidence: [`docs/verification/v1.5.3/`](verification/v1.5.3/).

## Packages & Checksums (`dist-packages/`)
- `framebridge-rust-studio_1.5.4_amd64.AppImage` — `151,734,776 B` · `37d5d1769add28f59690df8b267c0fba474e76997ea35bec23cd2e40df788047`
- `framebridge-rust-studio_1.5.4_amd64.deb` — `6,306,018 B` · `594f57316d942ee54a123ba7e9a5ae0f82012822420deb1c50d949ce94242804`
- `framebridge-rust-studio-1.5.4-1.x86_64.rpm` — `6,343,294 B` · `564d8d9f2913137cae3fa4a7941a00857c7ec23abab2674a96b63c3dd5f6279a`
- ELF `.text` parity across build, DEB, RPM, and AppImage ([`binary-parity.json`](verification/v1.5.4/binary-parity.json)): `14,007,824 B`, SHA-256 `f25631f1cb1b1f455e82c02f19003ca68d482151c0d4361e97f016230c36de5d`, `sourceMatchesPackaged: true`.
- `bash scripts/verify-release.sh` → **`release 1.5.4 verified`**.
- `python3 scripts/audit-linux-packages.py` ([`package-audit.json`](verification/v1.5.4/package-audit.json)): **5/5 `true`**, **64** GStreamer plugins, `girepositoryPresent: false`.
- Direct FUSE launch: `./dist-packages/framebridge-rust-studio_1.5.4_amd64.AppImage --version` → `framebridge-rust-studio 1.5.4`.

## Key Evidence (`docs/verification/v1.5.4/`)
- **Automated suites**: `pnpm typecheck` PASS; `pnpm test` `15/15` files / `34/34` tests ([`frontend-test.log`](verification/v1.5.4/frontend-test.log)); `pnpm build` `1.72 s` ([`frontend-build.log`](verification/v1.5.4/frontend-build.log)); `cargo test --locked` (isolated XDG) **`158` passed / `0` failed / `7` ignored** ([`isolated-cargo-test.log`](verification/v1.5.4/isolated-cargo-test.log)).
- **Live >300 s production runs**:
  - Antigravity `440.27 s`, 5+ commercial-use images + Apache-2.0 SVG, 5 ZeroTTS WAVs, 30 s H.264/AAC MP4 `3,884,752 B` `−17.3 dB` ([`live-agy.json`](verification/v1.5.4/agy-production/live-agy.json), [`agy-hyperframes-final.mp4`](verification/v1.5.4/agy-production/agy-hyperframes-final.mp4)).
  - OpenCode resumed `320.96 s`, 5 commercial-use images (CC0/CC-BY-2.0), ZeroTTS WAVs, 30 s H.264/AAC MP4 `8,101,310 B` `−18.8 dB` ([`live-opencode.json`](verification/v1.5.4/opencode-resume/live-opencode.json), [`opencode-hyperframes-final.mp4`](verification/v1.5.4/opencode-resume/opencode-hyperframes-final.mp4)).
  - Decoded frames verified ([`video-output-verification.json`](verification/v1.5.4/video-output-verification.json)): `maxSceneDiff` Antigravity `19.57`, OpenCode `77.52`.
- **Targeted final-binary native probe** ([`final-targeted-checks.json`](verification/v1.5.4/final-targeted/final-targeted-checks.json)): **PASS** (`native_render_draft`, `agent_cancel_3x` `3/3` / `0` orphans, `external_remove_restore`, `managed_move_to_trash`, `sqlite_integrity: "ok"`, `bootExit: 0`, `appExit: 0`).
- **Isolated `v1.5.3 → v1.5.4` upgrades**: **3/3 PASS** — [DEB](verification/v1.5.4/deb-upgrade/native-upgrade.json), [RPM](verification/v1.5.4/rpm-upgrade/native-upgrade.json), [AppImage](verification/v1.5.4/appimage-upgrade/native-upgrade.json) (`schema 6→7`, WAL sentinel in `pre_v7_*.db`, `integrity: ok`, native Remove + Restore).
- **GUI, scaling & attachments**: `14/14` GUI checks ([`ui-e2e.json`](verification/v1.5.4/gui/ui-e2e.json)), `100/125/150/200%` scaling ([`scaling.json`](verification/v1.5.4/scaling/scaling.json)), `4/4` clipboard/attachment checks ([`attachments-e2e.json`](verification/v1.5.4/attachments/attachments-e2e.json)).
- **Multimedia playback & seek (final AppImage)**: `13/13` video codecs/containers ([`video`](verification/v1.5.4/appimage-multimedia/multimedia-native-report.json)), `5/5` audio formats re-run with OCR selector (`playback=True pulse=True err=False exit=0`, [`audio`](verification/v1.5.4/appimage-audio/multimedia-native-report.json)), seek `frameMeanDiff: 18.337` ([`seek`](verification/v1.5.4/appimage-seek/multimedia-native-report.json)).
- **NLE, TTS/subtitles, netns, long ACP & RAEA**: NLE real-media export **PASS** `397,026 B` `4.0 s` `−20.1 dB` ([`nle-live.json`](verification/v1.5.4/nle-real-media/nle-live.json)); Edge TTS + SRT/ASS + `libass` burn-in **PASS** ([`tts-subtitles-e2e.json`](verification/v1.5.4/tts-subtitles/tts-subtitles-e2e.json)); netns isolated custom JSON-RPC **PASS** ([`netns.json`](verification/v1.5.4/netns/netns.json)); `312.93 s` ACP fixture **PASS** (SIGTERM close, [`acp-long.json`](verification/v1.5.4/long-acp/acp-long.json)); RAEA engine render **PASS** (`0 errors`, [`raea-engine-final.check.json`](verification/v1.5.4/raea-local-render/raea-engine-final.check.json)) while automated native UI trigger timed out (`FAIL`, [`raea-native.json`](verification/v1.5.4/raea-local-render/raea-native.json)).
- **Memory & soak**: see [MEMORY_PROFILE.md](MEMORY_PROFILE.md).
- **Live agent final-binary smoke** ([`agents.json`](verification/v1.5.4/agent-smoke/agents.json)): **PASS** `agy`, `gemini`, `custom_cli`, `custom_rpc`, `custom_http` · **BLOCKED** `claude` (not logged in), `xkiro` (paid plan) · **FAIL** `codex` (out of credits).
- **User DB migration audit** ([`user-data-migration-check.json`](verification/v1.5.4/user-data-migration-check.json)): `integrity: ok`, `0` missing keys across 10 tables; test isolated in [`mcp-isolated-test.log`](verification/v1.5.4/mcp-isolated-test.log).

## Unverified / Blocked
- **BLOCKED**: Claude Code (not logged in); xKiro (paid plan); optional external ZeroTTS host discovery (bundled ZeroTTS passed).
- **FAIL (external / harness)**: Codex final smoke (workspace out of credits); first Antigravity `720 s` attempt (manual approvals incomplete); automated RAEA native UI trigger timeout.
- **UNVERIFIED**: 120-minute soak; GPU VRAM profiling (no active NVIDIA driver); system-wide `sudo` DEB/RPM install; autonomous multi-scene RAEA/NLE agent production.
