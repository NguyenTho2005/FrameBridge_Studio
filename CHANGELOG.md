# Changelog

All notable changes to FrameBridge Studio Rust Edition are documented here.
Application ID, executable name, SQLite schema version, custom adapter
manifest version 1, and the `framebridge-rust-studio` XDG data/config
directories remain unchanged.

## [1.1.0] - 2026-12-20

### Added

- **About dialog** in the top bar (version, application ID, executable name,
  XDG data/config directories, detected render engines, license notice).
- **Version display in Settings → Storage** (`App Version: v1.1.0`).
- **Read-only CLI introspection**: `framebridge-rust-studio --version` and
  `--help` print the package identity/version without opening a desktop window.
- **Release verification suite** under `test-artifacts/v1.1.0/` covering the
  packaged 1.0.0 → 1.1.0 data upgrade, package content/secret audit, native
  package matrix, real OpenCode → HyperFrames and RAEA workflows, live agent
  adapters, UI responsiveness/theme/locale checks, and matched performance
  benchmarks.
- **Release documentation**: `docs/RELEASE_1.1.0.md`,
  `docs/RELEASE_VERIFICATION.md`, and refreshed installation/performance docs.

### Fixed

- **Clean shutdown with active work.** Closing the main window while an agent
  run, render job, or PTY terminal was active could leave the child process
  alive. Application exit now cancels all registered agent runs, cancels active
  renders, shuts down every PTY tab, stops the project watcher, and briefly
  waits for process-group teardown before exiting. Regression tests cover the
  three manager cleanup paths.
- **AppImage child Python environment.** Tauri's AppRun launcher exports
  `PYTHONHOME`/`PYTHONPATH` pointing into the mounted AppDir, which broke
  external Python-based custom CLI and JSON-RPC agents launched from the
  AppImage. Startup now scrubs only AppImage-polluted Python variables so
  child agents and terminal processes inherit the host Python configuration;
  DEB/RPM and user-provided environments are unaffected. A regression test
  covers the scrub predicate.

### Changed

- Bumped the application version to **1.1.0** in `package.json`,
  `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` (local package entry only),
  `src-tauri/tauri.conf.json`, and the AppStream metainfo release list. The
  historical 1.0.0 AppStream release entry is preserved.
- Updated Linux installation/package documentation and package filenames to
  version 1.1.0 while keeping the independent `io.framebridge.ruststudio`
  identity, binary name `framebridge-rust-studio`, and existing XDG storage
  paths.
- Kept all existing features, UI design, themes, EN/VI dictionaries, GSAP
  integrity pinning, GStreamer media bundling, and dependency lockfiles
  intact.

### Security

- Packages were audited for databases, credentials, secrets, project files,
  development caches, debug symbols, and non-runtime artifacts. No user data,
  API keys, or private configuration are bundled. SQLite secrets remain `0600`.

## [1.0.0] - 2026-12-19

Initial public Rust/Tauri Linux edition with Production Hub, Video Studio,
Script Studio, dynamic agent/model discovery, custom CLI/JSON-RPC/HTTP/PTY
adapters, integrated PTY terminal, HyperFrames and RAEA integrations, timeline
preview, GSAP integrity pinning, and AppImage/DEB/RPM packaging. See
`docs/STABILIZATION_REPORT.md`, `docs/EDITORIAL_RELEASE_REPORT.md`, and
`docs/UNIVERSAL_AGENT_VERIFICATION.md` for the historical 1.0.0 evidence.
