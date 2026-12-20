# Rounded Studio and Tactile Motion

Video Studio and the Production Hub share the same raised cards, rounded outlines, and zero-blur shadows. Light mode uses warm paper surfaces and ink. Dark mode uses distinct charcoal surfaces, warm-gray borders, and a secondary edge behind the shadow. The video canvas stays neutral while its transport uses a shallow raised frame.

The existing Projects, AI Agent, Preview, Timeline, Media and terminal layout uses 8–10px gutters. At 1280×720 the terminal and timeline height caps give the preview more room. The playback error links to the system player outside the video. Model, skill, and transport menus can use the native popover layer to clear panel edges and viewport bounds.

Buttons use 105 ms press and release feedback. Popovers use 145 ms transitions and panels use 175 ms transitions. Closing surfaces become inert before their exit finishes. The terminal remains connected when collapsed. Both app and OS reduced-motion preferences suppress the motion. No runtime animation dependency was added.

## Native captures

| View | Screenshot |
| --- | --- |
| Video Studio baseline | [Before](screenshots/rounded-studio/before-light.png) |
| Final Video Studio | [Light](screenshots/rounded-studio/after-light.png) · [Dark](screenshots/rounded-studio/after-dark.png) |
| Agent panel and composer | [Area 1](screenshots/rounded-studio/01-agent-composer.png) · [Open model menu](screenshots/rounded-studio/agent-models.png) |
| Raised playback controls | [Area 2](screenshots/rounded-studio/02-playback.png) · [Playback speed menu](screenshots/rounded-studio/playback-speed.png) |
| Media and assets | [Area 3](screenshots/rounded-studio/03-media-assets.png) |
| Projects and Agent workspace | [Area 4](screenshots/rounded-studio/04-projects-agent.png) |
| Dark Production Hub | [Area 5](screenshots/rounded-studio/05-production-hub-dark.png) |
| Compact Video Studio | [1280×720](screenshots/rounded-studio/studio-1280x720.png) |
| Timeline clip selection | [Selected clip](screenshots/rounded-studio/timeline-selection.png) |
| Terminal restored | [Native PTY](screenshots/rounded-studio/pty-restored.png) |
| Primary button feedback | [Hover](screenshots/rounded-studio/button-hover.png) · [Press](screenshots/rounded-studio/button-pressed.png) |
| Script Studio | [Dark](screenshots/rounded-studio/script-studio-dark.png) |
| Settings and Agent Manager | [Dark dialog](screenshots/rounded-studio/settings-dark.png) |

## Regression checks

- The final native DEB opened in English with the dark theme and Vietnamese with the light theme. Model and playback menus cleared their panel borders. The Settings dialog opened and closed, and Script Studio loaded its storyboard workspace afterward. The compact workspace retained the seek and transport controls, the timeline selection tools and the terminal.
- Resizing the Projects sidebar by keyboard moved its boundary. Selecting and scrubbing a timeline clip changed the timecode. A real shell command and its output were both visible after closing and reopening the terminal drawer.
- The original and updated binaries showed the same existing WebKit playback error with the H.264/AAC test file. The poster, waveform, timeline seek state and system player action remained available. Successful in-webview playback was not established with this fixture.
- Selected palette pairs cleared text and boundary contrast checks in both themes. The dark panel frame measured 4.29:1 against its surface and selected lavender text measured 7.53:1 against its background.
- 13 frontend tests passed, including three menu placement cases. TypeScript and Vite built successfully. All 17 Rust tests passed, including engine acceptance, media and real PTY streaming.
- DEB, RPM, and AppImage extraction yielded the same ELF build ID. The staged files passed the SHA256 manifest. Native UI verification used the DEB executable on the current Linux host.

## Native performance samples

Both builds ran on the same Linux X11 host. PSS and CPU totals include the Rust application and WebKit children, plus Bash in the studio fixture. The empty scenario settled for ten seconds before a three-second sample. The studio scenario settled for 18 seconds before a four-second sample. The studio was open on the same paused video fixture with the PTY visible. CPU percentages are relative to one core.

| Second launch | PSS before → after | RSS before → after | CPU before → after | Frame callbacks before → after |
| --- | ---: | ---: | ---: | ---: |
| Empty studio | 231.41 → 236.28 MiB | 489.44 → 494.28 MiB | 0.00% → 0.00% | 61.6 → 62.0 FPS |
| Video fixture and PTY | 259.98 → 266.28 MiB | 521.75 → 528.58 MiB | 0.25% → 0.25% | 61.6 → 62.5 FPS |

The short initial run had mismatched terminal visibility and is excluded from the table. The warm samples showed higher memory and equal settled CPU. The first launch of the redesigned empty profile was still busy at the ten-second sample, at 33.34% CPU versus 1.32% before. The benchmark observes settled frame callbacks, so these results do not establish application-wide 60 FPS, startup CPU parity or a no-regression memory guarantee. See the [raw samples](benchmarks/rounded-studio-native.json).
