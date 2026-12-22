# FrameBridge Studio — UI Design System (`v1.5.0` Final Stabilization)

Style: **Refined Neo-Brutalism + AURA Clash UI** (zero blur, crisp hard-offset shadows, Japanese editorial paper depth).
Single source of truth: [`src/styles/tokens.css`](../src/styles/tokens.css), [`src/styles/studio.css`](../src/styles/studio.css).

## 4-Layer Depth System
| Layer | Role | Border / Radius | Shadow Token |
| --- | --- | --- | --- |
| **Layer 0** | Workspace background (`#EDEAE1` light / `#171817` dark) | none | none |
| **Layer 1** | Main panels (Sidebar, Agent, Preview, Timeline, Terminal, Audio panels, NLE panels, Modals) | `2px solid var(--editorial-outline)`, `12px` | `--shadow-panel` (`4px 4px 0` + subtle dark inner top highlight) |
| **Layer 2** | Cards (Project cards, Recent Outputs, Quick Starters, Model/Voice cards, Script scenes) | `1.5px solid var(--item-outline)`, `9px` | `--shadow-card` (`2px 2px 0`) |
| **Layer 3** | Primary/action controls & unified active workspace tab | `1.5px solid var(--editorial-ink)`, `7px` | `--shadow-control` (`2px 2px 0`), collapses to `0` on `:active` |

## Themes
- **Light (Washi)**: Root `#EDEAE1`, Panel `#FAF8F0`, Elevated `#F0EDE4`, Hover `#E7E2D6`, Ink `#20201E`, Outline/Shadow `#171717`, Lime `#D5FF49`, Lavender `#B19AF3`, Coral `#FF7C72`.
- **Dark (Sumi)**: Root `#171817`, Panel `#242624`, Elevated `#30332E`, Hover `#35382F`, Input `#1B1D1B`, Border `#4D5048`, Strong `#73766C`, Panel Outline `#A3A597`, Shadow `#080908`, inner edge highlight `inset 0 1px 0 rgba(255,255,255,0.06)`, Lime `#D5FF49`, Lavender `#B19AF3`, Coral `#FF7C72`.

## Unified Navigation & Motion
- All 5 workspace tabs (`Dashboard`, `Video Studio`, `Script Studio`, `Video Editor`, `Audio Studio`) share one identical `.workspace-tab.active` pill style (removed legacy `.workspace-tab.audio-active`).
- Responsive breakpoints (`<= 1240px`, `<= 1080px`) collapse topbar Theme/Terminal labels to icons with tooltips and keep all 5 tabs visible at `1024x768` and `GDK_SCALE=2`.
- Motion uses compositor-friendly `translate`, `opacity`, `background-color`, `border-color`, `box-shadow`: press `75ms`, hover `115ms`, tab `140ms`, menu `145ms`, modal `180ms`, panel `185ms`. No global `transition: all`. Full `prefers-reduced-motion` and `.reduced-motion` support.
