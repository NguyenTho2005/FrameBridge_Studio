# FrameBridge Editorial Upgrade Implementation Plan

**Goal** Bring the existing studio's production tools into a high-contrast editorial shell and reduce unnecessary startup and project-switch work.

**Architecture** Extend the current CSS tokens and React components. Keep SQLite models, Tauri commands, media authorization and adapter interfaces. Use isolated native profiles and the same executable format for comparison.

- [x] Audit the existing feature entry points, tests and release artifacts. Capture the existing native window and sample its process tree.
- [x] Implement the production hub, theme tokens and responsive studio controls. Check both palettes, bilingual labels and keyboard access.
- [x] Test asynchronous request ownership with out-of-order responses. Apply request ownership to preview, model and project loads. Split the agent wizard and settings into lazy chunks.
- [x] Test terminal output continuity and resource bounds. Run the existing Rust and React suites after changes.
- [x] Capture responsive native windows, repeat measurements, build and verify three Linux packages, then clean reproducible staging artifacts.

See the [release report](../../EDITORIAL_RELEASE_REPORT.md) for measured results and checks that remain open.
