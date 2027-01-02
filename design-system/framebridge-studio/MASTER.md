# FrameBridge Studio Design System

Runtime tokens in [`src/styles/tokens.css`](../../src/styles/tokens.css) are the single source of truth; [`tokens.json`](tokens.json) is the reference export. The app uses a bento-grid workstation layout with ink outlines, soft rounded corners, offset shadows, category pastels and tactile motion.

## Style contract
- **Panels** use 2px outlines, 14–18px radii and 3px offset shadows. Keep the video stage and timelines opaque.
- **Buttons**: border `2px`, radius `8–12px`, shadow `3px 3px 0`. Compact toolbar icons use `2px` resting shadows for density and the same hover/press language.
- **Dialogs** use 2px outlines, 18px radii and 4px offset shadows. The translucent tint keeps form text readable.
- **Bento grid**: 12-column bento layout on the Production Hub, Script Studio, Settings and eight bento tiles across each workspace; category pastel headers and cards identify each workspace.
- **Motion** uses 145ms hover, 95ms press, 160ms release, a 200ms navigation highlight, 160ms dropdowns and 200ms dialogs. The existing motion preferences also govern the highlight.
- **Translucent controls** include the top bar, dropdowns and AI chat bubbles. Apply 7px backdrop blur to the top bar and dropdowns. Use tint alone for chat and dialogs.

## Palette
| Role | Light | Dark |
| --- | --- | --- |
| Background | `#F5F3EC` | `#222225` |
| Surface / panel | `#FFFCF7` | `#2A2A31` |
| Elevated surface | `#F0EDE4` | `#35353E` |
| Text primary | `#171717` | `#F4F3EE` |
| Text secondary | `#39362F` | `#B8B8C2` |
| Outline / shadow | `#171717` | `#080809` |
| Primary | `#D4F58B` | `#D4F58B` |
| Video category | `#E0D9F2` | `#E0D9F2` |
| Audio category | `#BDEEE8` | `#BDEEE8` |
| Script category | `#FFD581` | `#FFD581` |
| Media category | `#BDD4FF` | `#BDD4FF` |
| Effects category | `#F4C4DB` | `#F4C4DB` |

Pastel blocks always carry `#171717` ink text. Dark mode is a deliberately layered graphite surface system (lighter raised surfaces, near-black outlines and hard shadows, subtle inner highlight) — not an inversion of light mode.

## Category mapping
- **Dashboard**: primary lime hero, lavender recent-output cards, media-blue workspace shortcuts, script-amber engines card.
- **Video Studio (HyperFrames + RAEA)**: lavender panel headers, preview bar, timeline header and video clips; blue Media panel; teal compact voice bar.
- **Script Studio**: amber header bento tile and script cards; pastel scene/storyboard cards.
- **NLE Video Editor**: pink/effects active rail & timeline tools, lavender preview header, pastel timeline clips (video lavender, scene script amber, text/effects pink, audio teal).
- **Audio Studio**: teal rail header/active controls, teal active voice cards and drop feedback, lime primary CTA, audio transport panel.

Reuse shared components (tooltip layer, dropdowns, dialogs, toasts, badges, empty/loading states) instead of one-off styles. Preserve Vietnamese and English label fitting via ellipsis/wrapping and the compact topbar breakpoint at `<=1120px`.
