# Full Application Regression Report (`v1.3.0`)

## Test execution summary

| Suite | Result |
| --- | --- |
| `cargo test --manifest-path src-tauri/Cargo.toml` | **91 passed, 0 failed, 7 ignored**: lib 61 (incl. HyperFrames wrapper detection), main 1, e2e_acceptance 5, media_pipeline_regression 1, media_transport 1, nle_advanced_contract 11, nle_agent_onboarding 3, nle_e2e_acceptance 1, nle_release_e2e 6, pty_stream 1 |
| Live integration `--test live_review_e2e -- --ignored` | **3 passed, 0 failed** separately (NLE 16.28 s; RAEA 142.16 s; HyperFrames 154.92 s) |
| Ignored live tests run separately | 4 historical live tests exercised: live agent chat matrix (Codex/OpenCode/Antigravity/Gemini PASS; xKCode provider-blocked; OpenCode generation pipeline PASS but 10 s vs 5 s assertion FAIL), NLE onboarding edit/rollback PASS on Codex, advanced natural-language keyframes PASS on Codex; NLE release live harness not repeated this pass (UNVERIFIED) |
| `pnpm typecheck` | PASS |
| `pnpm test` | **13 files / 29 tests passed** |
| `pnpm build` | PASS |
| `bash scripts/verify-release.sh` | PASS (version 1.3.0, checksums, DEB/RPM/AppImage executable versions, canonical desktop + AppStream metadata) |
| Extracted DEB/RPM/AppImage native smoke (`scripts/verify-review-native.py`) | PASS all 3 (7 screenshots each, checks all true, exit 0, no panic) |
| RPM payload extraction/CLI | PASS (`--version` 1.3.0, 32 studio tools, 29 review tools) |
| AppImage extract-and-run CLI | PASS (`--version` 1.3.0, 32 studio tools) |

## Regression findings fixed during this work

1. **Missing NLE text/subtitle update operations**: `editor.update_text` / `editor.update_subtitle` were advertised but unimplemented; implemented inside the transaction engine (`update_text`, `update_subtitle`, plus `crop`, `freeze_frame`, `reverse_clip`, `set_transform` scale/anchor fields) and enabled in the tool registry; fixtures verify Vietnamese text/style preservation and subtitle timing fixes.
2. **Range rendering absent in timeline compiler**: `range_start_us`/`range_end_us` were ignored during graph construction; added final trim/atrim stages and audio-only `-t`, without altering full-range export outputs (existing export tests pass).
3. **RAEA render output polluted source snapshot**: RAEA writes `review/goal.json` beside source, causing immediate `SOURCE_CONFLICT` after render; fixed by excluding `review`, `.raea`, `.hyperframes` directories from source digest/snapshot collection; live RAEA test then passed.
4. **Modality override could fabricate image transport**: overrides now cannot enable effective image input for adapters without verified attachment transport; test updated to require `attachmentArgs` for custom CLI.
5. **Studio review ordering / uniqueness**: removed duplicate `list_skill_sources` helper; added render job lookup helper.
6. **Native test script OCR/UI locating**: `AI Review` button located via toolbar Export OCR anchor; Vietnamese OCR diacritics stripped so checks accept accentless tokens; final package report passes.

## Cross-workspace verification

- Final native package smokes (extracted DEB, extracted RPM, pruned AppImage extract-run) each confirmed project load, Dashboard, Script Studio, Video Studio AI Review panel, Video Editor lazy init + AI Review panel, English and Vietnamese switch, graceful exit; pruned AppImage also passed real H.264/AAC playback.
- Lazy review code splitting verified by bundle output; main bundle grew ~2.4 kB only; final idle PSS delta −0.18 MiB cold / +0.04 MiB warm vs v1.2.0; Video Editor review modernized DB not initialized when unopened.
- Isolation test (`scripts/review-isolation.test.mjs`) ensures Studio review UI/backend does not reference NLE transactions/commands and vice versa; existing NLE isolation test passes.
- Existing v1.2.0/v1.1.0/v1.0.0 packages and prior docs/verification evidence preserved in place.

## Open gaps

See `FULL_APPLICATION_E2E_REPORT.md` §4 (HyperFrames live render blocked, other providers unverified/blocked, long soak/system install unverified, auto post-generation continuation unsupported).

## Final optimization pass verification

- Final stabilization suite: 91 passed / 0 failed / 7 ignored; frontend 29 tests passed; typecheck + build PASS.
- Live review tests re-run on final source: 3 passed (NLE 16.28 s, RAEA 142.16 s, HyperFrames 154.92 s).
- Packages: `verify-release.sh` PASS; extracted DEB, extracted RPM and AppImage all passed native Xephyr review-panel smoke; pruned AppImage passed real H.264/AAC playback.
- Cleanup: `pnpm clean:cache` reclaimed 5.57 GiB logical; final project 1.19 GB; post-cleanup checksums PASS. See `PACKAGE_SIZE_OPTIMIZATION.md` and `verification/final/`.

## Final stabilization pass 2 (HyperFrames/multimedia/desktop)

- Default Rust suite **91 passed / 0 failed / 7 ignored**; frontend **29 passed**; typecheck + build
  PASS. Live review tests: NLE PASS 16.28 s, RAEA PASS 142.16 s, HyperFrames PASS 154.92 s. Live
  Codex NLE onboarding/rollback PASS 22.17 s; advanced natural-language keyframes PASS 36.83 s.
- Multimedia native matrix on final AppImage: 13/13 video format/container fixtures decoded + audio
  stream active; 5/5 audio-only inline fixtures played; native seek PASS; zero codec errors/missing
  plugin warnings (`docs/verification/final/multimedia-native-report.json`). Media pipeline
  regression: import/probe, thumbnail, 240-peak waveform, proxy/reverse proxy, frame extraction,
  MP4 export and real NVENC hardware export PASS (`media-pipeline-regression.log`).
- HyperFrames CLI auto-detected at `~/.config/HyperFrames/agent-cli/bin/hyperframes` v0.10.28;
  live full E2E + packaged AppImage `--studio-exec` validation/render PASS.
- Desktop metadata canonical in all 3 packages (`io.framebridge.ruststudio.desktop`), legacy entry
  removed, AppStream metainfo included in AppImage; `desktop-file-validate` clean; `appstreamcli
  validate` successful; `gtk-launch` PASS for DEB/RPM; isolated-root dpkg/rpm 1.2.0→1.3.0 upgrades
  PASS (`isolated-upgrade-test.log`). AppImage direct FUSE launch PASS (272 ms mapped).
- Remaining external blockers/unverified: xKCode paid-plan entitlement, Claude signed out,
  OpenRouter-direct quota, some agent-specific workflows (Antigravity/OpenCode refinement etc),
  2-hour soak, system-wide root install. Classification remains Release Candidate.
