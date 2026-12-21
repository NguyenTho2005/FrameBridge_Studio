# Subtitle Clipboard, Raw Paste & Drag-and-Drop E2E (`v1.4.0`)

Tested against the release binary `framebridge-rust-studio` `1.4.0` in an isolated Xephyr X11 session (`:93`, `1440x900`) with isolated `XDG_*_HOME` directories and an isolated `dbus-run-session` `nemo` instance. No user projects were touched.

## Status Matrix

| Scenario | Status | Evidence |
| --- | --- | --- |
| Open NLE `Captions` (`SubtitleStudioPanel`) rail tab | `PASS` | `docs/verification/v1.4.0/03_subtitle_panel.png` — shows Soft Neo-Brutalist panel, drop-zone, `Edge TTS (ready)`, `vi-VN-HoaiMyNeural`, Timing Mode B, Per-cue segments |
| Real Nemo `Ctrl+C` → `Ctrl+V` `.ass` file paste (X11) | `PASS` | `docs/verification/v1.4.0/05_after_ass_file_paste.png` — `"Pasted 1 subtitle file(s) from clipboard."`, badges `ASS · 1 events · 3.0s · 1 styles`, `sample_vi.ass` clip created on `Text` track, `Hero` style & Vietnamese `"Công nghệ tuyệt vời!"` rendered |
| Real Nemo `Ctrl+C` → `Ctrl+V` `.srt` file paste (X11) | `UNVERIFIED` | Script's Nemo alphabetical row selection picked `sample_vi.ass` on both file-paste iterations (`04_after_srt_file_paste.png`); SRT file parsing itself is `PASS` via `--tts-exec subtitle.import_file` (27.0 ms, 5 cues, UTF-8) |
| Raw SRT plain-text `Ctrl+V` paste (X11) | `PASS` | `docs/verification/v1.4.0/06_after_raw_srt_paste.png` — `"Pasted raw SRT (2 events)."`, badges `SRT · 2 events · 5.2s`, `pasted.srt` clip on `Text` track, Inspector shows both Vietnamese cues intact |
| Raw ASS plain-text `Ctrl+V` paste (X11) | `PASS` | `docs/verification/v1.4.0/07_after_raw_ass_paste.png` — `"Pasted raw ASS (1 events)."`, badges `ASS · 1 events · 3.0s · 1 styles`, `pasted.ass` clip on `Text` track alongside `pasted.srt` |
| Unrelated text-input paste isolation (NLE Media search box) | `PASS` | Accidental paste into Media search input kept normal text insertion (`"ên dấu chuẩn Unicode"`) with zero unintended subtitle hijack |
| Native Wayland clipboard / drag-and-drop | `BLOCKED` | `WAYLAND_DISPLAY` is unset on this Linux host (X11 only) |
| Native file-manager XDND drag-and-drop into Subtitle drop-zone | `UNVERIFIED` | `onDragDropEvent` handler scoped strictly to `dropZoneRef` is implemented in `SubtitleStudioPanel.tsx`; automated Nemo XDND drag into the drop-zone was not separately executed in v1.4.0 |
| Invalid subtitle file rejection w/ line-level error | `PASS` | `tts-subtitles-e2e.json`: `Line 2: invalid timestamp '00:00:99,000 --> badtime'` |
| Prompt/shell injection inside subtitle text | `PASS` | `$(touch /tmp/fb_pwned_marker)` treated strictly as data; marker never created |
| FrameBridge PSS (idle Dashboard → active NLE) | `PASS` | `261,744 kB` (255.6 MiB) → `273,845 kB` (267.4 MiB), **+11.8 MiB** |

## Minor Visual Note

- In `03_subtitle_panel.png` at `1440x900`, the section label `"Generate Voice from Subtitles"` clips its last ~2 characters against the narrow left rail edge (`"Generate Voice from Subtitl"`). Non-blocking; tracked for next polish pass.
