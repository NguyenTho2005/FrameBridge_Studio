# FrameBridge Studio 1.1.0 Release Plan

**Goal:** Ship version 1.1.0 of the existing Rust/Tauri/React FrameBridge Studio with unchanged identity, storage, features, and visual language, verified as Linux AppImage, DEB, and RPM packages.

**Constraints:** Keep `io.framebridge.ruststudio`, `framebridge-rust-studio`, XDG data/config directories, SQLite schema, adapter manifest v1, and all existing workflows. Never touch real user data during tests; use isolated XDG profiles.

## Work items

- [x] Add version visibility: `--version`/`--help` CLI introspection, Settings app version row, and an About dialog using existing modal styles and EN/VI parity.
- [x] Bump application version to 1.1.0 in package.json, Cargo.toml, Cargo.lock (local package only), tauri.conf.json, AppStream metainfo (keep 1.0.0 history), and installation docs; preserve dependency/schema/manifest versions.
- [x] Add regression tests for CLI version output, metadata consistency, and translations; run frontend (typecheck, unit, production build) and full Rust suites.
- [x] Smoke test isolated 1.0.0 -> 1.1.0 data upgrade (projects, scripts/storyboards, sessions/messages, profiles/manifests, secrets, preferences, renders).
- [x] Build release with existing vendored GSAP and Tauri media framework; stage AppImage, DEB, RPM; generate and verify SHA256SUMS.
- [x] Audit package contents, metadata, architectures, shared libraries, and absence of user data/secrets/dev artifacts.
- [x] Run native package UI matrix: AppImage (FUSE if available + extract-and-run), DEB/RPM extracted payloads; resolutions 1280x720, 1366x768, 1920x1080, 2560x1440; themes/locales/reduced motion; playback/audio/seek/terminal; project reopen and clean exit.
- [x] Run live packaged-workflow verification with available agents (OpenCode; quota-blocked agents recorded honestly; custom CLI/RPC/HTTP/PTY adapters), HyperFrames draft/final generation/edit/render, and RAEA edit/render, including ffprobe checks.
- [x] Benchmark matched v1.0.0 vs v1.1.0 startup, PSS breakdown, CPU, frame timing, bundle/binary/package sizes; run interaction/project-switch soak (time-boxed honestly if full 60 minutes cannot be completed) and audit for leaks/orphan processes.
- [x] Update CHANGELOG.md, README.md, docs/INSTALLATION.md, docs/RELEASE_1.1.0.md, docs/RELEASE_VERIFICATION.md, docs/PERFORMANCE_AND_TESTS.md.
- [x] Audit disk usage, run safe `pnpm clean:cache --yes`, re-verify checksums, perform lightweight launch smoke, and record before/after sizes.

## Completion record

- Final packages (built from `release-build-final2.log`, exit 0) are staged in
  `dist-packages/` with `SHA256SUMS`; v1.0.0 packages remain for rollback.
- Final evidence is under `test-artifacts/v1.1.0/`; summary documents are
  `docs/RELEASE_1.1.0.md`, `docs/RELEASE_VERIFICATION.md`,
  `docs/PERFORMANCE_AND_TESTS.md`.
- Cleanup reduced the workspace from 6,395,585,800 B to 806,369,972 B;
  checksums, `scripts/verify-release.sh` and post-cleanup AppImage smoke passed.
- Remaining limitations: system-wide DEB/RPM/Fedora install UNVERIFIED,
  external agent quota/auth blocks, 15-minute rather than 60-minute soak with
  observed WebKitGTK renderer PSS growth, and video-only generated HF/RAEA
  samples (audio verified separately via AAC fixture and Mech Pixel).
