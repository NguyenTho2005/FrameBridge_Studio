# FrameBridge Studio 1.3.1 attachment verification

The release preserves the application ID `io.framebridge.ruststudio`, executable name, and XDG data directories. The Linux packages remain local release artifacts.

| Check | Status | Evidence |
|---|---|---|
| Frontend and Rust suites | PASS | 32 frontend tests and 98 Rust tests passed. Seven opt-in Rust tests were ignored by the default suite. [Rust output](rust-tests.log) |
| Packaged AppImage and X11 | PASS | Screenshot and ordinary text paste, multi-file Nemo clipboard paste, mixed document/video/audio drop, outside drop, unsupported-file rejection, and draft restoration after a workspace switch. [Native results](appimage-native.json) |
| Packaged RPM and X11 | PASS | Native attachment delivery to a local CLI verifier, 512 MiB streaming import and removal from the draft, and cancellation of a 2 GiB import with partial-file cleanup. [Stress results](rpm-native-stress.json) |
| Live Codex vision | PASS | The final AppImage sent a screenshot, Nemo-selected files, and a separate randomized reference image. Codex correctly identified two red squares without receiving their color, shape, or count in the prompt. [Native results](appimage-native.json) |
| Live HyperFrames | PASS | Codex used the pasted image’s exact asset path. Engine lint passed and the draft MP4 contained the image. [Generation and render](hyperframes-live.json), [frame](hyperframes-render-frame.png), [MP4](hyperframes-verified-draft.mp4), [AppImage playback](appimage-hyperframes-preview.json) |
| Live RAEA | PASS | Codex used the pasted image’s exact asset path. The RAEA engine check passed and the draft MP4 contained the image. [Generation and render](raea-live.json), [frame](raea-render-frame.png), [MP4](raea-verified-draft.mp4) |
| Script Studio document | PASS | Codex read the dropped file and used its randomized launch phrase in the script. The phrase was absent from the prompt. [Native results](script-studio-live.json) |
| Video Editor linked media and edit | PASS | The final DEB linked the dropped video and audio at their original paths. Codex returned a transaction with both asset IDs. The visible Apply Plan control was activated manually after the OCR driver missed it. SQLite confirmed both clips at revision 2. [Confirmation](nle-native-confirmation.json), [timeline](nle-confirmed-timeline.png) |
| AppImage audio playback | PASS | Native playback and audio streams for MP3, WAV, FLAC, AAC, and Vorbis. [Playback results](appimage-audio-playback.json) |
| Full video codec matrix | FAIL | The AppImage candidate played H.264, HEVC, AV1, VP8, VP9, and H.264 MOV. The final AppImage payload rerun decoded H.264, HEVC, and AV1. Its VP8/VP9 video checks were inconclusive, and the test driver stopped when it failed to locate the MOV play control. The remaining codec cases were not verified in that run. |
| Application metadata and checksums | PASS | The AppImage, DEB, and RPM report version 1.3.1 and install the canonical desktop entry and AppStream metadata. [Package verification](package-verification.log) |
| Wayland | BLOCKED | No Wayland session or socket was available on the test host. |
| Other live providers | UNVERIFIED | OpenCode, Antigravity, Gemini, xKCode, Claude Code, and custom network endpoints were outside the live runs recorded here. The adapter capability table is in the [attachment guide](../../CHAT_ATTACHMENTS.md). |
| Browser/image-editor clipboard, display scaling and extended accessibility matrix | UNVERIFIED | Native verification used GTK clipboard ownership and the Nemo file manager in a 1600×1000 Xephyr session with a 1440×900 FrameBridge window. |

The native AppImage samples recorded p95 of 17 ms for clipboard-ready frames, 18 ms for batch insertion, 17–20 ms for drag entry, and 19 ms for drop. These are short WebKitGTK samples from the isolated X11 session. Process-tree PSS ranged from 251 to 321 MiB across the measured scenarios. Mixed-drop scenario CPU averaged 15.5% of one CPU core. The RPM published a 512 MiB copied video about 1.05 s after mouse release. Scenario time includes GUI automation and verification. These samples provide no long-duration memory or frame-rate guarantee.

The AppImage retains the complete packaged multimedia and GObject Introspection payload. The package audit confirmed required codecs, canonical metadata, and the absence of credentials and user data. Its historical optimization assertion `girepositoryRemoved` failed because the typelib directory was deliberately retained. [Package audit](package-audit.json)

The release cleanup removed reproducible Rust and frontend output plus the disposable test projects, temporary package tools, and large attachment fixtures. Checksums were reverified after cleanup. [Cleanup log](cleanup.log)
