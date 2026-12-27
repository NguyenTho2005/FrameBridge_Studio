# Disk Cleanup Report (`v1.6.0` Release Candidate)

Previous `v1.5.4` report preserved in Git history; full `v1.6.0` details in [`docs/verification/v1.6.0/README.md`](verification/v1.6.0/README.md).

## Before / After (`v1.6.0`)

| Scope | `v1.5.5` Clean Baseline | `v1.6.0` Pre-Cleanup Peak | `v1.6.0` Post-Cleanup |
| --- | ---: | ---: | ---: |
| Workspace root (`du -sb .`) | `~1.52 GB` | `8.09 GiB` (`8,684,450,490 B`) | **`1.04 GiB` (`1,113,220,390 B`)** |
| `/tmp` build/test scratch | — | `2.44 GiB` (`2,624,372,777 B`) | **`0 B`** |
| **Total reclaimed** | — | — | **`9.50 GiB` (`10,195,602,877 B`)** |

## Removed (Reproducible / Superseded / Untracked Only)
- `node scripts/clean.mjs all --yes` reclaimed **`6.74 GiB` (`7,240,328,990 B`)**: `src-tauri/target` (`6.60 GiB`), `node_modules` (`130.56 MiB`), `.sysroot` (`11.62 MiB`), `dist` (`1.26 MiB`).
- `/tmp` scratch (`2.44 GiB`): `/tmp/fb160` (MinGW cross-build target), `/tmp/fb160-pkg-deb`, `/tmp/fb-pair-*`, `/tmp/fb-softneo-*`.
- Superseded rollback packages: `dist-packages/v1.5.4/` and `dist-packages/rollback-0ea453f0/` (`~316 MiB`).
- `15` unlinked duplicate staging directories in `docs/verification/v1.5.5/` (`85,738,074 B`; **62/62** relative links in `v1.5.5/README.md` verified intact).
- `1,026` untracked media files in `docs/verification/v1.5.4/` (`240,218,839 B`; all `.md`, `.json`, `.log` reports kept).

## Post-Cleanup Workspace Breakdown (`1.04 GiB` / `1.1G` `du -sh`)

| Path | Size | Purpose |
| --- | ---: | --- |
| `.git/` | `513M` | Full Git history (untouched) |
| `dist-packages/` | `313M` | `v1.6.0` Linux packages (`AppImage` `144.4 MiB`, `DEB` `4.77 MiB`, `RPM` `6.27 MiB`, `SHA256SUMS`) + `v1.5.5/` rollback (`158M`) |
| `docs/` | `142M` | Documentation & verification evidence (`v1.6.0`: `53M`, `v1.5.5`: `32M`, `v1.5.3-soft-neo`: `31M`, `v1.5.4`: `3.2M`) |
| `test-artifacts/` | `100M` | Git-tracked test drivers & regression fixtures |
| `src-tauri/` | `4.5M` | Rust/Tauri source, tests, packaging, lockfile |
| `src/` | `1.7M` | React/TypeScript frontend source |
| `scripts/` | `476K` | Build, optimize, cleanup & verification scripts |

## Preserved & Post-Cleanup Verification
- Zero source files, lockfiles, `.git` history, `dist-packages/v1.5.5/` rollback, or user XDG data touched (`storage-before.json == storage-after.json`).
- Verified without rebuilding: `bash scripts/verify-release.sh` → `release 1.6.0 verified`; `SHA256SUMS` 3/3 OK (`v1.6.0` and `v1.5.5`); `verify-soft-neo-packages-ui.py` → `appimage PASS`, `deb PASS`, `rpm PASS`.
