# Advanced AI Editing Coverage (`v1.3.0`)

## 1. Editor Tool API inventory

`--nle-tools` exposes **96** `editor.*` tools plus **29** `review.*` tools = **125** NLE tools via CLI/MCP/IPC.

| Area | Tools / transaction operations | GUI | AI tool | Tests |
| --- | --- | --- | --- | --- |
| Timeline edit | split, trim, move, delete, ripple delete, duplicate, group, markers, tracks, gaps | Supported | Yes (`editor.*` + transactions) | existing + 6 review tests |
| Transform | `set_transform` extended to `scale_x/scale_y/anchor_x/anchor_y`; `crop`, `freeze_frame`, `reverse_clip` now implemented in transactions and enabled as tools | Yes (Inspector) | Yes | transaction/review tests |
| Keyframes / Bezier | add/update/remove keyframe, 6 easing kinds incl. Bezier | Yes (Inspector/Graph editor) | Yes (`editor.add_keyframe`, `update_keyframe`, `remove_keyframe`) | `keyframe_speed_curve...` test |
| Speed curves | `set_speed` + `set_speed_curve` smoothing | Yes | Yes | unit + verification test (ratio 8→≤2.01) |
| Masks / chroma | apply/update/remove mask, chroma key; mask feather/bounds auto-fix | Yes | Yes (`editor.apply_mask/update_mask/remove_mask/apply_chroma_key`) | `masking` tests + review fixture |
| Effects / transitions | 33 effects, 15 transitions, add/update/remove effect; intensity auto-fix | Yes | Yes | existing + review fixture |
| Colour / LUT | `set_color_grading`, `apply_color_filter`, `apply_lut` (validated `.cube`) | Yes | Yes | `color` tests + review fixture |
| Audio | volume, normalize, pan, fades, EQ, compressor, noise reduction, pitch, voice enhance | Yes | Yes | review fixture (clipping/loudness/envelope) |
| Text / subtitles | `add_text`, `update_text` (content/font/colour/align/stroke/background/animation/x/y), `add_subtitle`, `create_captions`, `update_subtitle` (text/timing/font/colour/x/y) | Yes | Yes | review fixtures, live NLE refinement |
| Export | existing FFmpeg queue (MP4/MOV/WebM/MKV/GIF/audio-only/alpha) | Yes | `export_video` validates only; final export via dialog (unchanged) | live export test |
| Review | 29 `review.*` tools: capabilities, frame/sequence/segment/contact sheet/final export frames, timeline/safe area/motion/audio/color/subtitles/black frames/clipping, compare frames/revisions, technical review, findings/reports, checkpoint/plan/validate/apply/verify/revert/accept/history/cancel | AI Review panel | Yes | NLE + Studio tests |

## 2. Still unavailable (honest)

`editor.generate_captions`, `remove_background`, `upscale_video`, `generate_voiceover`, `track_object`, `translate_captions`, plus `get_selected_clips`, `save_project`, `import_media`, `link_audio_video`, `perform_ducking`, `sync_to_beats`, `import_subtitles`, `apply_caption_style`, `auto_reframe`, `analyze_media`, `redo` remain marked unavailable in the tool registry where no handler exists; the tool list reports `available=false` and an explanatory note rather than simulating success. Optional AI model jobs remain not installed/unavailable.

## 3. Self-refinement corrective scope

Automatic technical plans are allowlisted to: `update_text`, `update_subtitle`, `set_transform`, `update_mask`, `update_effect`, `set_color_grading`, `update_keyframe`, `set_speed_curve`, `set_volume`, `normalize_audio`, `set_fade`, `set_pan`, `apply_chroma_key`. All apply through the existing transaction engine and remain individually editable; no flattening occurs. Studio refinements are engine-aware source edits by the configured coding agent (never NLE commands).
