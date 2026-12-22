# FrameBridge Studio v1.5.0 — Release Notes

- **Version**: `1.5.0` (Final Stabilization — kept `1.5.0` because the RC was not externally distributed)
- **App ID**: `io.framebridge.ruststudio`
- **Binary**: `framebridge-rust-studio`
- **Classification**: **Release Candidate (Stabilized)** — ready for desktop use; full 30–120 min soak and live end-to-end authenticated AI-agent video generation across all 6 CLI agents remain outside automated CI verification.

## Artifacts (`dist-packages/`)
| File | Size | SHA-256 |
| --- | --- | --- |
| `framebridge-rust-studio_1.5.0_amd64.AppImage` | `151,357,944 B` | `bb4c1b7fe0edb9b7f69ca62f3be2aa77046cb8756dd30c411d0695954e5f1435` |
| `framebridge-rust-studio_1.5.0_amd64.deb` | `5,890,668 B` | `11f3863c9de59c7b4994df0594ba68559a563312f184a278462cace21f918945` |
| `framebridge-rust-studio-1.5.0-1.x86_64.rpm` | `5,926,726 B` | `ebcb36fba2e44d46b6f3d38d2f3042e7e99dd28d3151a7f48c8a21c601f9e429` |

Prior `1.4.0` rollback packages remain untouched in `dist-packages/`.

## Highlights
- **Refined Neo-Brutalism + AURA Clash UI** across all 5 workspaces with explicit 4-layer depth (`Washi` light & `Sumi` dark palettes, unified lime active workspace tab, responsive topbar down to `1024x768`, tactile `transform`/`opacity` press motion).
- **Audio Studio** (5th workspace): grouped Creation/Management rail, honest empty waveform state (fake sine wave removed), explicit disabled reason on Generate Speech, EN/VI localization coverage.
- **Dashboard & Script Studio**: raised Recent Output media cards with full-path tooltip, Audio Studio shortcut, grouped Script Studio toolbar & taller editor.
- **Zero-Configuration Universal Audio**: `audio.list_engines` exposes configured `defaults`; `audio.generate_speech`/`audio.regenerate_segment` auto-resolve `default_tts_model`/`default_voice_id`, map saved Voice Library profiles, and explicitly reject deleted/missing local models without auto-downloading or falling back to cloud.
- **RAEA `Noto Sans` fix** verified live (`raea check` exit `0`, 0 errors/warnings).
- **Real WebKitGTK H.264/AAC playback** verified on the packaged `v1.5.0` AppImage (`verify-appimage-playback.py`).
