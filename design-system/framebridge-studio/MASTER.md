# FrameBridge Studio Design System — Soft Neo-Brutalism (v1.5.3 Redesign)

Runtime tokens in [`src/styles/tokens.css`](../../src/styles/tokens.css) are the single source of truth; [`tokens.json`](tokens.json) is the reference export. The app uses a bento-grid workstation layout with thick ink outlines, soft rounded corners, hard zero-blur offset shadows, category pastel colors and tactile micro-motion.

## Style contract
- **Panels**: border `2–3px`, radius `14–18px`, shadow `5px 5px 0` (`#171717` light / `#080809` dark) plus a subtle top edge highlight in dark mode.
- **Buttons**: border `2px`, radius `8–12px`, shadow `3px 3px 0`. Compact toolbar icons use `2px` resting shadows for density and the same hover/press language.
- **Modals / dialogs**: border `3px`, radius `16–20px` (`18px` default), shadow `7px 7px 0`.
- **Bento grid**: 12-column bento layout on the Production Hub, Script Studio, Settings and eight bento tiles across each workspace; category pastel headers and cards identify each workspace.
- **Motion**: hover `145ms`, press `95ms`, release `160ms`, workspace switch `150ms`, dropdown `160ms`, dialog `190ms`, panel collapse `210ms`, easing `cubic-bezier(0.2, 0.8, 0.2, 1)`. Motion modes: **Full Motion**, **Reduced Motion**, **Motion Off** (Settings → Appearance & Perf / `layout.motionMode`).

## Palette
| Role | Light | Dark |
| --- | --- | --- |
| Background | `#F8EFDF` | `#19191F` |
| Surface / panel | `#FFFCF7` | `#26262F` |
| Elevated surface | `#FBF2E3` | `#34333E` |
| Text primary | `#171717` | `#F6F5F1` |
| Text secondary | `#39362F` | `#B8B8C2` |
| Outline / shadow | `#171717` | `#080809` |
| Primary | `#D5F68A` | `#D5F68A` |
| Video category | `#D8CAFF` | `#D8CAFF` |
| Audio category | `#BDEEE8` | `#BDEEE8` |
| Script category | `#FFD581` | `#FFD581` |
| Media category | `#BDD4FF` | `#BDD4FF` |
| Effects category | `#F7AFD3` | `#F7AFD3` |

Pastel blocks always carry `#171717` ink text. Dark mode is a deliberately layered graphite surface system (lighter raised surfaces, near-black outlines and hard shadows, subtle inner highlight) — not an inversion of light mode.

## Category mapping
- **Dashboard**: primary lime hero, lavender recent-output cards, media-blue workspace shortcuts, script-amber engines card.
- **Video Studio (HyperFrames + RAEA)**: lavender panel headers, preview bar, timeline header and video clips; blue Media panel; teal compact voice bar.
- **Script Studio**: amber header bento tile and script cards; pastel scene/storyboard cards.
- **NLE Video Editor**: pink/effects active rail & timeline tools, lavender preview header, pastel timeline clips (video lavender, scene script amber, text/effects pink, audio teal).
- **Audio Studio**: teal rail header/active controls, teal active voice cards and drop feedback, lime primary CTA, audio transport panel.

Reuse shared components (tooltip layer, dropdowns, dialogs, toasts, badges, empty/loading states) instead of one-off styles. Preserve Vietnamese and English label fitting via ellipsis/wrapping and the compact topbar breakpoint at `<=1120px`.
