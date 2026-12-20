# FrameBridge Studio Design System

The Production Hub uses a Swiss grid with Neo-Brutalist outlines, rounded cards, offset ink shadows and an original static editorial illustration. Lime identifies primary actions, lavender gives the dashboard a focal point and coral marks exceptions. The editor uses the same independent panel frames and keeps the video canvas neutral.

[Runtime tokens](../../src/styles/tokens.css) are the source of truth. They include surface and text roles, spacing, typography, outlines, radii, component dimensions, shadow offsets, motion and light/dark overrides. System mode follows the desktop color scheme.

| Role | Light | Dark |
| --- | --- | --- |
| Canvas | `#EDE9DE` | `#141414` |
| Panel | `#FFFCF4` | `#252525` |
| Raised surface | `#F5F1E8` | `#303030` |
| Panel outline | `#171717` | `#8C877D` |
| Main text | `#171717` | `#F5F1E8` |
| Muted text | `#666159` | `#ACA69C` |
| Primary action | Lime with ink text | Lime with ink text |
| Accent text and focus | Olive | Soft lime |
| Wisteria track text | Deep violet | Pale violet |

- Pair selection color with an outline, a checkmark or an accessibility state. Use Acid Lime for primary actions and lavender for selected projects and assets.
- Use the display stack for headings, the sans stack for the interface and monospace with tabular numerals for timecode. The installed Noto Sans and DejaVu Linux fonts cover Vietnamese.
- Use 12px radii, 2px outlines and a 4px zero-blur shadow on major panels. Use smaller shadows on the composer, transport controls and item cards. Dark mode uses a muted outline and an extra shadow edge.
- Keep graphics static. Buttons rise by 1px on hover and translate 2px toward their shadow on press. Button, menu and panel timings are 105, 145 and 175 ms. OS and app reduced-motion settings take precedence.
- Use both keyboard and pointer resizing. Preserve Vietnamese labels at compact widths with wrapping and accessible names on icon-only commands.
- Provide file-derived project thumbnails and render states. The clapperboard icon identifies a project without a completed video.
