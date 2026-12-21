# Video Editor Workspace Design Override

Extends [MASTER.md](../MASTER.md) and `src/styles/tokens.css` for the independent **Video Editor / Chỉnh sửa Video** workspace.

## Visual Direction
- **Identity**: FrameBridge Soft Neo-Brutalism (2px outlines, 12px outer panel radius, 4px zero-blur offset shadows, tactile hover/press states, Acid Lime primary actions, Lavender selection accents, Coral destructive/playhead accents).
- **Zero CapCut Copying**: Original FrameBridge icons, typography, SVG stickers, and templates.
- **Timeline Palette** (inspired by the project reference SVG):
  | Element | Light | Dark |
  | --- | --- | --- |
  | Timeline Canvas | `#E7E2D7` | `#1A1917` |
  | Gridlines | `#C5BEB0` | `#3A3732` |
  | Text Clip | `#D5B6F4` | `#5B4478` |
  | Video Track 1 Clip A | `#B7A5EF` | `#4C3F78` |
  | Video Track 1 Clip B | `#ECA08D` | `#7A473B` |
  | Video Track 2 / Overlay Clip | `#D2DEA7` | `#4E5A31` |
  | Audio Clip | `#A4D8C0` | `#2D5948` |
  | Waveform Bars | `#346D58` | `#8FE0BC` |
  | Clip Outline | `#222222` | `#D8D4CA` |
  | Playhead | `#C84435` | `#FF6E5C` |

## Layout Structure
- **Top Toolbar**: Project name/switcher, save/recovery indicator, Undo/Redo, Performance Mode chip, Settings, Export primary CTA.
- **Left Resource Rail**: Media, Audio, Text, Captions, Stickers, Transitions, Effects, Filters, Templates, AI Tools.
- **Center Preview Stage**: Aspect-matched neutral canvas (`#111111` / `#1A1B1E`), interactive transform gizmo, optional before/after color split & scopes overlay, playback transport, timecode (`tabular-nums`), aspect ratio, preview quality (`Full`/`Half`/`Quarter`), snapshot, fullscreen.
- **Right Contextual Inspector**: Shows only relevant tabs for selected clip/track (Video, Speed, Color, Mask, Effects, Keyframes, Audio, Text, Subtitles).
- **Bottom Multi-Track Timeline**: Virtualized track headers with Mute/Solo/Hide/Lock/Reorder/Delete buttons, Canvas 2D ruler, clip thumbnails & waveforms, snapping, zoom controls, markers, keyframe diamonds, and full keyboard/button editing alternatives (WCAG 2.2 AA).

## Accessibility & Performance
- Every drag/trim/reorder action has a keyboard shortcut or explicit button alternative.
- Visible focus rings (`--focus-ring`) kept unobscured by sticky headers/rulers.
- All icon-only controls have localized `aria-label` and `title`.
- Respects both OS `prefers-reduced-motion` and app `reducedMotion`.
- All animations use compositor-friendly `transform` and `opacity` only.
