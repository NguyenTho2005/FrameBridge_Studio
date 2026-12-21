# Disk Cleanup Report (`v1.3.0` final stabilization pass)

Executed after all final builds, package verification, live tests, benchmarks and source/package
checksum collection. No rebuild was performed after cleanup; post-cleanup checksums and
`verify-release.sh` were re-run successfully.

## Repository before / after cleanup

| Stage | Size |
| --- | ---: |
| Final build/test peak before cleanup (`du -sb .`) | **6,925,132,524 B (~6.45 GiB; `du -sh` 6.6G)** |
| Final project after cleanup (`du -sb .`) | **1,118,135,832 B (~1.04 GiB; `du -sh` 1.1G)** |
| Reclaimed inside project this pass | **5,806,996,692 B (~5.41 GiB)** |
| `pnpm clean:cache` logical reclaim | **5,827,025,689 B (5.43 GiB)** (script block-size accounting; exact du delta differs slightly) |
| External scratch removed (`~/.hermes/cache/scratch/opencode`) | **1,897,300,074 B (~1.77 GiB)** |
| Temporary AppImage/test dirs removed (`/tmp/appimage_extracted_*`, `/tmp/fb-*`, `/tmp/fb_live_*`) | **2,147,974,083 B (~2.00 GiB)** |
| **Total disk space reclaimed this pass** | **~9,852,270,855 B (~9.18 GiB / 9.85 GB)** |
| Previous optimization cleanup pass (recorded earlier) | 5,975,421,267 B logical (5.74 GB du delta) |

## Final project breakdown (apparent bytes, `du -sb`)

| Component | Size | Notes |
| --- | ---: | --- |
| `dist-packages/` | 879,473,083 B | final 1.3.0 packages 161,441,687 B + rollback v1.0.0–v1.2.0 539,477,758 B + `stabilization/` v1.0.0 candidate packages 178,552,986 B + checksum files 1,630 B |
| `test-artifacts/` | 102,867,033 B | historical verification screenshots/videos referenced by docs; preserved |
| `.git/` | 90,117,238 B | full user history; preserved |
| `docs/` | ~16.4 MB | includes final/evidence screenshots/reports and prior docs; preserved |
| `.sysroot/` | ~13.2 MB apparent (`du -sb`) | local WebKitGTK dev headers used by `scripts/build-env.sh`; preserved |
| `src-tauri/target/` | 11,687,126 B | release binary only (11,664,376 B) after cleanup |
| `src/` + `src-tauri/src/` + `scripts/` + `dist/` + design-system | ~3.6 MB | source + production frontend bundle (1,007,681 B `dist/`); preserved |
| `node_modules/` | **removed** (was 136,663,207 B apparent / ~152 MiB on disk) | safely reproducible with `pnpm install --frozen-lockfile` from `pnpm-lock.yaml` |

## Removed safely this pass

- `src-tauri/target/debug` (3.53 GiB), `target/release/build` (1.21 GiB),
  `target/release/bundle` staging (698.11 MiB), `target/release/incremental`, examples, tmp,
  `node_modules/.vite` via `pnpm clean:cache`; release binary retained.
- `node_modules/` (reproducible from lockfile; needed no runtime dependency).
- Stale/duplicate evidence under `docs/verification/final/`: old 90 MB AppImage playback evidence,
  old `performance-optimized.json` / `workspace-pss` duplicate pass-1 files, disposable native-smoke
  `profile/` + `fixture-project/` directories (reports/screenshots kept), stale finalize-result
  paths, untracked script `__pycache__` (tracked `benchmark-linux.cpython-312.pyc` preserved).
- External scratch directory `~/.hermes/cache/scratch/opencode` created by this project's
  optimization/verification workflow: extracted AppDirs (`mm-audit` 1.7 GiB), package extraction
  trees, local rpm tools downloaded for DEB/RPM metadata repack, benchmark/soak profiles, agent/test
  logs (evidence copied into `docs/verification/final/` first), temporary scripts.
- Temporary `/tmp/appimage_extracted_*` (~1.5 GiB), `/tmp/fb-nx-*`, `/tmp/fb_live_*`, `/tmp/fb-*`
  project test leftovers, `/tmp/fb-release-check.*` temp dirs.

## Preserved intentionally (ask before deleting rollback packages/candidates)

- **Final release artifacts** in `dist-packages/` (checksums `SHA256SUMS`, `SHA256SUMS.1.3.0`):
  AppImage 150,813,176 B, DEB 5,297,662 B, RPM 5,330,849 B.
- **Rollback packages v1.0.0–v1.2.0** in `dist-packages/` (~539 MB total) and the older
  `dist-packages/stabilization/` v1.0.0 candidate packages (~179 MB, different hashes from the
  v1.0.0 rollback files). These are usable rollback artifacts; **not deleted** pending user
  confirmation. Deleting them would reduce the project from ~1.04 GiB to ~0.36 GiB.
- Source, lockfiles (`pnpm-lock.yaml`, `Cargo.lock`, `package.json`, `src-tauri/Cargo.toml`),
  runtime/vendor assets (pinned GSAP), migrations, adapters, skills references, design system,
  docs/reports, `.git`, `test-artifacts/` historical evidence, `.sysroot/` dev headers, `dist/`
  production frontend bundle, compiled release binary.
- User/system caches and data untouched: `~/.local/share/framebridge-rust-studio` (~0.7 MB),
  `~/.config/framebridge-rust-studio`, `~/.cache/framebridge-rust-studio` (~0.2 MB),
  `~/.cache/tauri` (~35 MB tool cache), HyperFrames/Codex/OpenCode/other agent caches and
  credentials, `~/.cache/hyperframes` etc. No `~/VIDEO-EDITOR/.framebridge-backups` existed.

## Post-cleanup verification

- `sha256sum -c dist-packages/SHA256SUMS` and `SHA256SUMS.1.3.0`: **OK** for all 3 final packages.
- `bash scripts/verify-release.sh`: **PASS** (version metadata/identity, checksums, DEB/RPM/AppImage
  `--version` 1.3.0, RPM payload, canonical desktop entry + AppStream metadata).
- `python3 scripts/audit-linux-packages.py`: **all checks true** (no user data/credentials, no
  build-host runtime dependency, canonical metadata, required codec plugins present, GIR removed).
- No tracked source files deleted (`git status` shows no `D` changes); tracked
  `scripts/__pycache__/benchmark-linux.cpython-312.pyc` preserved.
- No rebuild was performed after cleanup.
