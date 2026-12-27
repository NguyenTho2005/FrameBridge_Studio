# Disk Cleanup Report (`v1.6.1` Release Candidate)

Previous `v1.6.0` report preserved in Git history; full `v1.6.1` details in [`docs/verification/v1.6.1/README.md`](verification/v1.6.1/README.md).

## Before / After (`v1.6.1`)

| Scope | `v1.6.1` Pre-Cleanup Peak | `v1.6.1` Post-Cleanup |
| --- | ---: | ---: |
| Workspace root (`du -sb .`) | `7.20 GiB` (`7,732,436,152 B`) | **`1,124.20 MiB` (`1,178,805,702 B`)** |
| `/tmp` build/test scratch | `3.53 GiB` (`3,791,803,953 B`) | **`0 B`** |
| **Total reclaimed** | — | **`9.63 GiB` (`10,345,434,403 B`)** |
| Root FS free (`df -B1 /`) | `74,711,785,472 B` | **`85,042,532,352 B`** |

## Removed (Canonical Paths Verified, Reproducible / Superseded Only)
- Repo build/dev caches (**`6.10 GiB`** / `6,553,630,450 B`): `src-tauri/target` (`6,226,575,629 B`), `node_modules` (`136,663,721 B`), `.sysroot` (`23,935,185 B`), `dist` (`1,326,447 B`), superseded `dist-packages/v1.5.5/` (`164,992,652 B`).
- Temporary staging/extraction dirs (**`3.53 GiB`** / `3,791,803,953 B`): `/tmp/fb161`, `/tmp/fb161-pkg-deb`, `/tmp/fb161-pkg-rpm`, `/tmp/fb161-pkg-160`, `/tmp/fb161-whisper`, `/tmp/fbdiag-*.png`, and temporary `docs/verification/v1.6.1/embed-smoke.png`.

## Post-Cleanup Workspace Breakdown (`1,124.20 MiB`)

| Path | Size (`du -sb`) | Purpose |
| --- | ---: | --- |
| `.git/` | `537,157,675 B` (`512.3 MiB`) | Full Git history (untouched) |
| `dist-packages/v1.6.1/` | `163,066,103 B` (`155.5 MiB`) | `v1.6.1` Linux packages (hardlinked at `dist-packages/`) |
| `dist-packages/v1.6.0/` | `163,027,516 B` (`155.5 MiB`) | Active `v1.6.0` rollback (`SHA256SUMS` 3/3 OK) |
| `docs/` | `206,446,061 B` (`196.9 MiB`) | Documentation & verification evidence |
| `test-artifacts/` | `102,897,329 B` (`98.1 MiB`) | Git-tracked test drivers & regression fixtures |

## Preserved & Post-Cleanup Verification (No Rebuild)
- Zero source files, lockfiles, `.git` history, `dist-packages/v1.6.0/` rollback, or user XDG data touched (`storage-before.json == storage-after.json`).
- `bash scripts/verify-release.sh` → `release 1.6.1 verified`; `SHA256SUMS` 3/3 OK (`v1.6.0` & `v1.6.1`); AppImage launch post-cleanup → `closed=0`, `unique_colors=2918`, `bg=[25,25,31]`, `center=[15,15,19]`, `crit=0`.
