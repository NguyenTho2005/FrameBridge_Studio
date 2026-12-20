# FrameBridge Studio Rust Edition — Redesign & Performance Specification

**Date:** 2026-12-19  
**Skills Applied:** UI UX Pro Max (`design-system/framebridge-studio/MASTER.md`), Superpowers (`brainstorming`, `writing-plans`, `systematic-debugging`, `verification-before-completion`).

## 1. Visual Identity & Design Principles

- **Direction:** Japanese Editorial Minimalism + Anime/Manga Flat Vector accents + Swiss Grid discipline + Modern Flat UI + Bento Grid (for Dashboard, Templates, Agent Manager, Skills, Settings, and Script Studio).
- **Light Mode (Washi Editorial):** Warm paper `#F7F4EE`, ivory surface `#FBF9F5`, elevated `#F1EDE4`, sumi charcoal `#1C1B19` (>= 13:1 contrast), secondary `#4E4B45` (>= 6.8:1), muted Asagi teal `#1F6E6C` (with `#FFFFFF`), Shu coral `#C84B3E`, sage `#3D7A5A`, ochre `#A66A14`, thin 1px `#DDD7CA` borders.
- **Dark Mode (Sumi Graphite):** Deep graphite `#121417`, neutral dark gray `#171A1F`, elevated `#1E2229`, warm off-white `#F1EFE9` (>= 14:1 contrast), secondary `#B3B9C5` (>= 7.5:1), muted teal `#4FB3AE` (with `#0E1314` text), soft coral `#E46B5E`, sage `#6BBF8E`, subtle 1px `#2B303A` borders.
- **Theme Persistence:** `light`, `dark`, and `system` (`prefers-color-scheme`), persisted in SQLite `app_preferences`.
- **Typography (Vietnamese Diacritic Safe):** Display `"Noto Sans Display", "Noto Sans", "DejaVu Sans", sans-serif`, Body `"Noto Sans", "Inter", "DejaVu Sans", sans-serif`, Mono `"Noto Sans Mono", "JetBrains Mono", "Liberation Mono", monospace`.
- **Workspace Boundary:** NLE Video Studio retains its 5-region multi-panel layout (Sidebar, AI Agent, Center Preview + Timeline, Media Panel, Collapsible Terminal); Bento Grid is applied to Dashboard, Templates, Agent Manager, Skill Registry, Settings, and Script Studio.

## 2. Root Causes of Baseline Bugs (`/tmp/fb_before.png`)

1. **White GTK `<select>` boxes in dark mode:** Native `<select>` on WebKitGTK inherits light GTK widget background. **Fix:** Replace every native `<select>` with custom flat `FlatSelect` and virtualized `SearchableSelect` components using semantic CSS tokens + full keyboard/ARIA support.
2. **Transport timecode wrapping into 3 clipped lines:** Missing `white-space: nowrap` and `flex-shrink: 0` around timecode readout. **Fix:** Dedicated `flex-shrink: 0; white-space: nowrap;` timecode badge.
3. **Mismatched `New` vs `Open / Import` button heights:** Text wrapped inside `Open / Import`. **Fix:** Consistent `min-height: 32px`, `white-space: nowrap`, crisp concise labels in EN & VI.
4. **Heavy 4px resize dividers:** Solid 4px bars created visual noise. **Fix:** 5px transparent pointer hit area containing a centered 1px hairline that highlights in accent teal only on hover/drag.
5. **Timeline empty state clipping & plain empty states:** Missing padding/wrap and plain text. **Fix:** Original <1.5 KB flat-vector Anime/Manga SVG illustrations and properly wrapped editorial empty states.
6. **Full-app re-renders during drag & playback:** `currentTime` and resize pixel states lived in `<App />`. **Fix:** Isolate `currentTime`/`isPlaying` in `StudioStage`, mutate CSS custom properties directly during resize drag, and memoize side panels.

## 3. Bilingual Localization (English & Vietnamese)

Complete `en` and `vi` translation dictionaries with live switching, 100% key parity enforced by Vitest, and flexible wrap-safe layouts for longer Vietnamese labels.

## 4. Performance & Memory Targets

- **Baseline (`before_dark.png`, 2026-12-19):** Cold init **178 ms**, Total Process Tree PSS **206.25 MiB** (`framebridge-rust-studio` 62.59 MiB, `WebKitNetworkProcess` 15.07 MiB, `WebKitWebProcess` 128.59 MiB), Total RSS **466.80 MiB**.
- **Targets:** Cold startup < 1s, idle PSS <= 200 MiB (or improved over baseline), zero main-thread blocking on agent discovery/streaming, zero React re-renders during panel resize or video frame ticks, virtualized 580+ model dropdown & asset/log lists, bounded terminal scrollback (`1500` lines), explicit `<video>` decoder release on unmount/source switch.
