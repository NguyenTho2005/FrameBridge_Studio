# FrameBridge Studio `v1.3.0` Release Notes — AI Creative Suite (Release Candidate, stabilized)

Release date: 2026-12-21  
Application ID: `io.framebridge.ruststudio`  
Executable: `framebridge-rust-studio`  
Status: **Release Candidate** — HyperFrames live E2E, multimedia regression and desktop metadata are
now PASS; external-account-dependent agent flows and root system installation limits remain as
documented in `RELEASE_VERIFICATION.md`.

## Final stabilization highlights

- **HyperFrames headless CLI recovery**: auto-detects the official desktop-bundled CLI wrapper
  (`~/.config/HyperFrames/agent-cli/bin/hyperframes`, v0.10.28) without touching the GUI launcher
  `/usr/bin/hyperframes`; supports PATH, project-local and `FRAMEBRIDGE_HYPERFRAMES_CLI` precedence.
  Live Codex E2E PASS: AI generation → validation → draft render → preview → multimodal review →
  autonomous source refinement → revised render → before/after comparison → final MP4 export →
  revert (saturation 0.9553→0.7061; 91.8% pixels changed).
- **Multimedia regression fixed**: first AppImage pruning removed HEVC/AV1/ProRes decoders. Restored
  `libgstde265`, `libgstaom`, `libgstlibav` + libav closure and `libgstdebugutilsbad`
  (`fakevideosink`). Final native AppImage matrix PASS for all 13 requested video formats/containers,
  5 audio-only formats, preview, audio playback (live PulseAudio streams) and native seek; restored
  codecs are in the 64-plugin curated GStreamer set.
- **Desktop integration fixed**: canonical `io.framebridge.ruststudio.desktop` in DEB, RPM and
  AppImage (legacy `FrameBridge Studio.desktop` removed; AppImage now includes AppStream metainfo).
  `desktop-file-validate` clean, `appstreamcli validate` successful, `gtk-launch
  io.framebridge.ruststudio` verified for DEB/RPM, isolated-root 1.2.0→1.3.0 upgrades verified.
- **Live agent matrix**: Codex verified across NLE/RAEA/HyperFrames review, refinement, export and
  advanced keyframes; OpenCode 2.6.5 chat/resume + valid HyperFrames generation/lint/draft render
  (agent kept 10 s starter duration vs requested 5 s); Antigravity chat/resume + valid 5 s
  generation/lint/draft render; Gemini chat/model catalog; xKCode blocked by paid-plan entitlement;
  Claude Code signed out; OpenRouter-direct quota not retested.
- **Packaging/size preserved**: AppImage 150,813,176 B (still 12% smaller than 171 MB full bundle),
  DEB 5,297,662 B, RPM 5,330,849 B, binary 11,664,376 B; FUSE direct launch verified (272 ms mapped);
  `verify-release.sh` and package content audit PASS.

## Original v1.3.0 feature highlights (preserved)

- **NLE AI Visual Review & Self-Refinement**: real timeline render observations (revision+digest
  cache), 29 `review.*` tools, `QualityReport` 1.0, technical visual/audio/motion/typography
  inspection, honest multimodal reviewer adapter, validated refinement plans through the existing
  `EditorTransaction` engine, re-render verification, checkpoints, revert/accept/compare, lazy-loaded
  AI Review panel EN/VI.
- **Video Studio (HyperFrames / RAEA) Review & Source Refinement**: automatic render artifact
  registry tied to lightweight source-only snapshots, scene-aware frames/contact sheets/segments
  from real renders, 32 `studio.*` tools, engine-aware coding-agent refinement with source diff,
  existing engine validation/GSAP integrity, draft render, verification, bounded controller,
  conflict detection, undo/accept, lazy-loaded AI Review & Auto-Refine panel.
- **Multimodal capability detection**: conservative model-family hints + actual adapter transport,
  `model-capabilities.json` overrides, text-only honesty.
- **NLE editing ops**: `update_text`, `update_subtitle`, `crop`, `freeze_frame`, `reverse_clip`,
  `apply_lut`, extended transforms; hardware NVENC export verified on this host.
- **Release profile optimization**: Rust `opt-level="z"` (−8.85% binary); curated AppImage
  GStreamer subset + zstd-22; canonical DEB/RPM metadata repack.

## Live verification summary

- Live Codex `gpt-6.2-sol` on final source:
  - NLE: randomized visual fixture review → refinement → export → revert **PASS** (16.28 s).
  - RAEA: multimodal review → coding-agent edit (`#FF00FF`→`#C64CC6`) → validation → draft/final MP4
    → saturation 0.9439→0.6825, all targets resolved → revert **PASS** (142.16 s).
  - HyperFrames: AI generation → lint validation → draft render → preview → multimodal review →
    refinement (`#FF00FF`→`#D651D6`, saturation 0.9553→0.7061) → revised render → comparison
    (37.258 mean abs diff, 91.8% pixels changed) → final MP4 → revert **PASS** (154.92 s).
- Packaged AppImage `--studio-exec` auto-detected HyperFrames CLI, lint-validated and draft-rendered;
  FUSE direct launch + HyperFrames preview playback/seek PASS.
- Automated: Rust **91 passed / 0 failed / 7 ignored** (default); frontend **29 passed**;
  typecheck/build PASS.

## Release Artifacts (`dist-packages/`)

| Artifact | Size | SHA256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.3.0_amd64.AppImage` | 150,813,176 B (143.83 MiB) | `bbe4247e1bea9d27de82b03ac44f865b978a7897ec29d86586408166312741be` |
| `framebridge-rust-studio_1.3.0_amd64.deb` | 5,297,662 B (5.05 MiB) | `de245b11f55e0c10f54990e0a48848cc9564780282e438ec9858d0a9fd2c75d4` |
| `framebridge-rust-studio-1.3.0-1.x86_64.rpm` | 5,330,849 B (5.08 MiB) | `ca93bfb73e5066f838be3f1fb420cd849d5305adc9a2938360ee9b638e7b9823` |

Checksums: `dist-packages/SHA256SUMS`, `SHA256SUMS.1.3.0`. Prior v1.0.0–v1.2.0 packages preserved.

**GitHub Release:** https://github.com/NguyenTho2005/FrameBridge_Studio/releases/tag/v1.3.0
— the AppImage, DEB, RPM and `SHA256SUMS` are attached as release assets (`v1.3.0`, marked
pre-release because the build remains Release Candidate). GitHub blocks files larger than 100 MB in
normal git history, so the 150.8 MB AppImage is distributed via the GitHub Release asset rather than
committed into the repository; checksum files are tracked in `dist-packages/`.
Installed sizes: AppImage extracted 421,380,083 B; DEB `Installed-Size` 11,706 KiB (payload
11,909,319 B); RPM extracted regular files 11,909,319 B.

## Reports

`PACKAGE_SIZE_OPTIMIZATION.md`, `RELEASE_VERIFICATION.md`, `PERFORMANCE_BENCHMARKS.md`,
`FULL_APPLICATION_E2E_REPORT.md`, `FULL_APPLICATION_REGRESSION.md`,
`AI_VISUAL_REVIEW_VERIFICATION.md`, `SELF_REFINEMENT_VERIFICATION.md`, `STUDIO_VISUAL_REVIEW_E2E.md`,
`HYPERFRAMES_SELF_REFINEMENT.md`, `RAEA_SELF_REFINEMENT.md`, `MULTIMODAL_AGENT_VERIFICATION.md`,
`SOURCE_REVISION_VERIFICATION.md`, `WORKSPACE_REGRESSION_REPORT.md`, `PREVIEW_RENDER_PARITY.md`,
`DISK_CLEANUP_REPORT.md`, `REVIEW_SYSTEM.md`; raw evidence in `docs/verification/final/` and
`docs/verification/v1.3.0/`.
