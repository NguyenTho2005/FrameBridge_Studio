# Final Disk Cleanup Report (`v1.5.3` Stable — Verified Core, Post-ACP/Loopback-MCP Rebuild)

| Scope | Before Cleanup (peak w/ `target/` + `node_modules/`) | After Safe Cleanup (all rollback packages preserved) | After Authorized Rollback Removal (not done) |
| --- | --- | --- | --- |
| Workspace root (`FrameBridge_studio`) | `~6.9 GiB` | **`718M`** | `~407M` if both `1.5.1` + `1.5.2` rollback sets are removed |
| Task-owned `/tmp/fb-*`, `/tmp/framebridge-*` | `~130M` | **`0B`** | `0B` |

## Removed (Reproducible & Task-Owned)
- `node scripts/clean.mjs build` removed `src-tauri/target/` (`6.12 GiB / 6,572,899,113 B`), `dist/` (`1.13 MiB / 1,189,297 B`), and `node_modules/.vite` (`1.32 KiB / 1,356 B`).
- `node_modules/` (`152M`, restorable via `pnpm install --frozen-lockfile` from the preserved `pnpm-lock.yaml`).
- Task-owned scratch outputs under `/tmp/fb-153-*`, `/tmp/framebridge-*` (`~130M`, including isolated E2E XDG roots, extracted RPM tooling, logs, and the temporary package-audit extraction directory). `/tmp` as a whole was not cleared.
- No new stray files (`review/goal.json` absent).

## Preserved Rollback Artifacts (Pending Explicit User Authorization)
| Set | Files | Size |
| --- | --- | ---: |
| `v1.5.1` | `framebridge-rust-studio_1.5.1_amd64.AppImage`, `..._1.5.1_amd64.deb`, `...-1.5.1-1.x86_64.rpm` | `163,212,323 B` (`~156 MiB`) |
| `v1.5.2` | `framebridge-rust-studio_1.5.2_amd64.AppImage`, `..._1.5.2_amd64.deb`, `...-1.5.2-1.x86_64.rpm` | `163,696,544 B` (`~156 MiB`) |

Both rollback sets remain in `dist-packages/`; nothing was deleted without explicit confirmation.

## Final Breakdown (`718M` Total)
| Path | Size | Purpose |
| --- | ---: | --- |
| `dist-packages/` | `469M` | Final `v1.5.3` packages (`AppImage` `151,599,608 B`, `DEB` `6,163,804 B`, `RPM` `6,202,254 B`, `SHA256SUMS`) + preserved `v1.5.2` and `v1.5.1` rollback packages |
| `.git/` | `108M` | Repository history |
| `test-artifacts/` | `100M` | Historical native test drivers/fixtures |
| `docs/` | `24M` | Docs & verification JSON/MP4/PNG evidence (including `docs/verification/v1.5.3/` at `1.2M`) |
| `.sysroot/` | `14M` | Preserved build sysroot required by `scripts/build-env.sh` (`usr/` only; no `/debs/`) |
| `src-tauri/`, `src/`, `scripts/`, `design-system/` | `~5.5M` | Source code, scripts, design tokens |

## Post-Cleanup Verification (Zero Rebuild)
- `(cd dist-packages && sha256sum -c SHA256SUMS)`: **OK** for all 3 `v1.5.3` artifacts.
- `bash scripts/verify-release.sh`: **`release 1.5.3 verified`** (`repository version: 1.5.3`, version metadata/identity OK, SHA256SUMS OK, DEB/AppImage/RPM executables report `framebridge-rust-studio 1.5.3`, RPM archive contains `1.5.3` payload, desktop entry + AppStream metadata canonical).
- `python3 scripts/audit-linux-packages.py docs/verification/v1.5.3/package-audit-1.5.3.json`: all 5 checks **`true`** (`noUserDataOrCredentialFiles`, `noBuildHostRuntimeDependency`, `canonicalDesktopAndAppStreamMetadata`, `requiredCodecPluginsPresentInAppImage`, `girepositoryRemoved`); `64` GStreamer plugins; `suspiciousFiles` empty for DEB/RPM/AppImage.
- User DB `~/.local/share/framebridge-rust-studio/framebridge.db` (`745,472 B`): `PRAGMA integrity_check: ok`; schema migration `6` present; ZeroTTS model row `zerotts-vi-onnx` still `ready`.
- Real user project `/home/tho/VIDEO-EDITOR/export/video1/aeri/`: untouched (`mtime 2026-12-21T22:29:03`, 4 entries).
