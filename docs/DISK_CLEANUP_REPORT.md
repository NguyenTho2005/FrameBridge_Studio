# Final Disk Cleanup Report (`v1.5.1` Stable)

| Scope | Before (Peak w/ `target/`) | After `target/` clean | Final After Old Releases + `node_modules` |
| --- | --- | --- | --- |
| Workspace root (`FrameBridge_studio`) | `5.7G` | `859M` | **`396M`** |

## Removed (Authorized & Reproducible)
- `src-tauri/target/` (`4.8G`), `dist/` (`1.2M`), `/tmp/fb-*` scratch dirs.
- `node_modules/` (`153M`, restorable via `pnpm install --frozen-lockfile` from preserved `pnpm-lock.yaml`).
- Obsolete release packages in `dist-packages/` (user-authorized after `v1.5.1` passed all gates):
  - `framebridge-rust-studio_1.4.0_amd64.AppImage`, `.deb`, `framebridge-rust-studio-1.4.0-1.x86_64.rpm` (`~156M`).
  - `framebridge-rust-studio_1.5.0_amd64.AppImage`, `.deb`, `framebridge-rust-studio-1.5.0-1.x86_64.rpm` (`~156M`).

## Final Breakdown (`396M` Total)
| Path | Size | Purpose |
| --- | --- | --- |
| `dist-packages/` | `156M` | Final `v1.5.1` AppImage (`145M`), DEB (`5.7M`), RPM (`5.7M`), `SHA256SUMS` |
| `.git/` | `103M` | Repository history |
| `test-artifacts/` | `100M` | Historical native test scripts/drivers |
| `docs/` | `20M` | Docs & verification JSON evidence |
| `.sysroot/` | `14M` | Preserved build sysroot required by `scripts/build-env.sh` |
| `src-tauri/` + `src/` + `scripts/` | `5.1M` | Source code & scripts |

## Post-Cleanup Verification (No Rebuild)
- `(cd dist-packages && sha256sum -c SHA256SUMS)`: **OK** (all 3 `v1.5.1` artifacts).
- `bash scripts/verify-release.sh`: **`release 1.5.1 verified`**.
- Zero user projects, databases, AI models, voice profiles, credentials, or skills were touched.
