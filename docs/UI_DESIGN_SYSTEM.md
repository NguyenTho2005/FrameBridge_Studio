# FrameBridge Studio — UI Design System (v1.5.3 Soft Neo-Brutalism Redesign)

Style: **Soft Neo-Brutalism · Bento Grid · Soft Tactile Motion**.
Single source of truth: [`src/styles/tokens.css`](../src/styles/tokens.css), [`src/styles/studio.css`](../src/styles/studio.css), [`audio-studio.css`](../src/features/audio-studio/audio-studio.css), [`video-editor.css`](../src/features/video-editor/components/video-editor.css), [`attachments.css`](../src/components/attachments/attachments.css).

Reference export: [`design-system/framebridge-studio/MASTER.md`](../design-system/framebridge-studio/MASTER.md) and [`tokens.json`](../design-system/framebridge-studio/tokens.json).

## Depth & shape contract
| Layer | Border | Radius | Shadow |
| --- | --- | --- | --- |
| Panel / workspace surface | `3px` | `16px` | `5px 5px 0` |
| Bento card / modal card | `2px` border inside panels | `12–14px` | `3px 3px 0` |
| Button (normal) | `2px` | `10px` | `3px 3px 0` |
| Compact icon/ghost button | `2px` (or transparent until hover) | `8–10px` | `2px 2px 0` |
| Modal / dialog | `3px` | `18px` | `7px 7px 0` |

## Themes
- **Light — Warm Paper Bento**: background `#F8EFDF`, surface `#FFFCF7`, text `#171717`, outline/shadow `#171717`; primary `#D5F68A`, video `#D8CAFF`, audio `#BDEEE8`, script `#FFD581`, media `#BDD4FF`, effects `#F7AFD3`.
- **Dark — Graphite Bento**: background `#19191F`, surface `#26262F`, elevated surface `#34333E`, text `#F6F5F1`, secondary `#B8B8C2`, outline/shadow `#080809` with an inner top highlight; pastel category blocks retain `#171717` ink text.

## Motion (Soft Tactile)
- Hover `145ms` lift `-1px`, shadow grows `+1px`; press `95ms` sink `2px`, shadow collapses to `0–1px`; release `160ms` returns smoothly without bounce.
- Workspace switch `150ms`, dropdown `160ms`, dialog `190ms`, panel collapse `210ms`; easing `cubic-bezier(0.2, 0.8, 0.2, 1)`.
- Motion modes persisted in layout preferences: `full`, `reduced`, `off` (plus OS `prefers-reduced-motion` fallback). Drag/drop overlays animate opacity/scale only and never delay timeline/playhead edits.
- CSS transform/opacity-first; no animation framework added.

## Responsive & overflow
- Compact topbar breakpoint `<=1120px` keeps all five workspace tabs and utility buttons visible at `1024x768`; tab icons hide at `<=1040px`.
- Long filenames, model IDs, URLs, logs and paths use ellipsis or `overflow-wrap:anywhere`; panel shadows receive reserved padding so they are never clipped.
- Verified at `1024×768`, `1280×720`, `1366×768`, `1440×900`, `1600×900`, `1920×1080`, `2560×1440` and GTK scaling.
