# Disk Cleanup Report (`v1.5.3` Soft Neo-Brutalism Redesign + Release)

## Scope
- Workspace: `/home/tho/VIDEO-EDITOR/FrameBridge_studio`
- Task-owned scratch: `/tmp/fb-redesign`, `/tmp/fb-xvfb`, `/tmp/fb-rpm-tools`, `/tmp/fb-softneo-*`, `/tmp/fb-nx-*`, `/tmp/nle-tts`, `/tmp/edge-test.mp3`

## Before / After

| Scope | Before Cleanup (peak) | After Cleanup |
| --- | ---: | ---: |
| Workspace root (`FrameBridge_studio`) | `~7.5 GiB` (`src-tauri/target` `6.98 GiB`, `node_modules` `152 MiB`, `dist` `1.19 MiB`, evidence/docs/packages) | **`438 MiB`** |
| Task-owned `/tmp` scratch | `/tmp/fb-redesign`, `/tmp/fb-rpm-tools`, `/tmp/fb-softneo-soak-*`, `/tmp/fb-xvfb`, `/tmp/fb-nx-*` | removed |

## Removed (reproducible / temporary only)
- `node scripts/clean.mjs build` removed `src-tauri/target` (`7,498,808,186 B`), `dist` (`1,251,325 B`), `node_modules/.vite` (`1,363 B`) — freed ~`6.98 GiB`.
- `node_modules/` removed manually after all frontend checks (restorable with `pnpm install --frozen-lockfile`; `pnpm-lock.yaml` preserved).
- Restored tracked `scripts/__pycache__/benchmark-linux.cpython-312.pyc` (was not deleted; history/source preserved).
- Removed task-owned temporary directories and `scripts/__pycache__` created during verification.
- No rebuild was run after cleanup (only `scripts/verify-release.sh`, `sha256sum -c`, and metadata/payload inspection).

## Final Breakdown (`438 MiB`)
| Path | Size | Purpose |
| --- | ---: | --- |
| `dist-packages/` | `157M` | Final v1.5.3 Soft Neo-Brutalism packages (`AppImage` `151,611,896 B`, `DEB` `6,171,512 B`, `RPM` `6,209,269 B`, `SHA256SUMS`) |
| `.git/` | `109M` | Git history |
| `test-artifacts/` | `100M` | Historical test drivers/fixtures |
| `docs/` | `55M` | Docs + `docs/verification/v1.5.3-soft-neo/` evidence (screenshots, JSON, MP4s) |
| `.sysroot/` | `14M` | Preserved build sysroot (`usr/` only; no `/debs/`) |
| `src-tauri/`, `src/`, `scripts/`, `design-system/` | `~5.4M` | Source, scripts, design tokens |
| Root files | `<1M` | package.json, lockfiles, config, changelog/readme |

## Preserved
- Source code, `Cargo.lock`, `pnpm-lock.yaml`, `.sysroot/usr/`, Git history, `dist-packages/` final packages + `SHA256SUMS`, `docs/` and redesign evidence, `test-artifacts/`.
- User production data untouched: `~/.local/share/framebridge-rust-studio` (projects, DB, ZeroTTS model weights, Voice Library), `~/.config/framebridge-rust-studio` (agent profiles, skills), user project `/home/tho/VIDEO-EDITOR/export/video1/aeri/`, and the pre-existing old AppImage at `/home/tho/VIDEO-EDITOR/framebridge-rust-studio_1.5.3_amd64.AppImage`.
- No AI model weights are bundled in packages.

## Post-Cleanup Verification (zero rebuild)
- `(cd dist-packages && sha256sum -c SHA256SUMS)`: **OK** for AppImage, DEB, RPM.
- `bash scripts/verify-release.sh`: **`release 1.5.3 verified`** (version metadata/identity, SHA256SUMS, DEB/AppImage/RPM `--version`, RPM payload, canonical desktop/AppStream metadata).
- No build command was executed after cleanup.
