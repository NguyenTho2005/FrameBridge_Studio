# Disk Cleanup Report (`v1.5.4` Release Candidate)

## Scope
- Workspace: `/home/tho/VIDEO-EDITOR/FrameBridge_studio`
- Task-owned scratch removed: `/tmp/fb-v1.5.4-rollback`, `/tmp/fb-rollback-bin`, `/tmp/fb-fg-*`, `/tmp/fb-pair-*`, `/tmp/fb-del-*`, `/tmp/fb-mm-*`, `/tmp/fb-up-*`, `/tmp/fb-softneo-*`, `/tmp/fb-tauri-bundle.log`, `/tmp/fb-rpm-tool`

## Before / After

| Scope | Start Audit | Pre-Cleanup Peak | After Cleanup |
| --- | ---: | ---: | ---: |
| Workspace root (allocated) | `7.6 GiB` | `12 GiB` | **`844 MiB`** |
| Workspace root (apparent) | `7.5 GiB` | `12 GiB` | **`838 MiB`** |
| Item count (`find . \| wc -l`) | `32,043` | `40,028` | **`2,742`** |
| `.git/` | `392 MiB` (4,359 loose) | `394 MiB` (4,438 loose) | **`359 MiB`** (1 pack, 4,438 objs, 0 loose) |
| `docs/verification/v1.5.4/` | `267 MiB` | `269 MiB` | **`168 MiB`** |

## Removed (Reproducible / Obsolete / Untracked Only)
- `node scripts/clean.mjs all --yes` reclaimed **`11.30 GiB` (`12,132,159,616 B`)**:
  - `src-tauri/target` (`11.16 GiB` / `11,980,759,298 B`)
  - `node_modules` (`130.57 MiB` / `136,907,465 B`)
  - `.sysroot` (`12.56 MiB` / `13,171,489 B`)
  - `dist` (`1.26 MiB` / `1,321,364 B`)
- Stray root file `./--help` (`8.0 KiB`)
- Untracked duplicate binary/scratch `test-artifacts/v1.5.4/` (`14 MiB`)
- Python/linter caches: `.ruff_cache` (`32 KiB`), `scripts/__pycache__` (`204 KiB`), `test-artifacts/v1.1.0/scripts/__pycache__` (`68 KiB`)
- Untracked redundant verification artifacts inside `docs/verification/v1.5.4/`:
  - `unified-agent/attachments/{cache,data,config}` (`~3.4 MiB`)
  - `unified-agent/multimedia/{fixtures,screens}` (`~20.7 MiB`)
  - `unified-agent/{play-hf-agy,play-raea-agy}/fixtures` (`~13.1 MiB`)
  - `concurrency/{gui,gui-recheck,broker,broker2,mixed,mixed2,queue,live}` (`~39.4 MiB`)
  - `210` redundant `responsive-*.png` screenshots across `unified-agent/gui`, `concurrency/gui-final`, `refinement/{after,vi}`
- Non-destructive `git repack -a -d --depth=50 --window=50` + `git fsck --full` (`0` errors, `35 MiB` saved, all history/tags intact).

## Final Workspace Breakdown (`844 MiB`, `2,742` items)

| Path | Size | Purpose |
| --- | ---: | --- |
| `.git/` | `359 MiB` | Full Git history (1 packfile, verified `git fsck --full`) |
| `docs/` | `222 MiB` | Docs + final verification evidence (`v1.5.4`: `168 MiB` incl. `final-gate/`, `remotion/`, JSON reports, logs, MP4s) |
| `dist-packages/` | `158 MiB` | Final `v1.5.4` RC packages (`AppImage` `151,906,808 B`, `DEB` `6,508,712 B`, `RPM` `6,547,085 B`, `SHA256SUMS`) |
| `test-artifacts/` | `100 MiB` | Git-tracked historical test drivers & regression fixtures (incl. `test-artifacts/v1.1.0/scripts/`) |
| `src-tauri/` | `4.0 MiB` | Rust/Tauri source, tests, packaging, lockfile |
| `src/` | `1.7 MiB` | React/TypeScript frontend source |
| `scripts/`, `.specify/`, `.agents/`, `design-system/`, `specs/` | `~1.1 MiB` | Build/verification scripts, skills, tokens, specs |

Note: `300–500 MiB` target is intentionally not forced further because preserving full Git history (`359 MiB`), final packages (`158 MiB`), git-tracked regression fixtures (`100 MiB`), and verification evidence (`222 MiB`) avoids destructive history rewrites or losing release artifacts/auditability.

## Preserved (Untouched)
- Source code, `Cargo.lock`, `pnpm-lock.yaml`, `.git`, `dist-packages/` final `v1.5.4` RC packages + `SHA256SUMS`, `docs/verification/v1.5.4/final-gate/`, `test-artifacts/v1.1.0/scripts/` and all git-tracked historical artifacts.
- Host user data, engines, and models untouched (`~/.local/share/framebridge-rust-studio/`, `~/.config/framebridge-rust-studio/`, `~/.config/HyperFrames/`, `/home/tho/VIDEO-EDITOR/raea/`, `/tmp/zerotts_server.pid`).
- Zero rebuild executed after cleanup.
