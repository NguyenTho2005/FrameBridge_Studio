# Preview / Render / Review Parity (`v1.3.0`)

## Existing export parity (preserved)

- `build_ffmpeg_command_args` remains the single timeline compiler used by preview observations, multi-format export, and export verification; `verify_exported_file` validates video/audio streams via `ffprobe` before atomic publishing; cancellation removes staging output.
- Existing v1.2 export matrix tests (`e2e_export_format_matrix_and_local_analysis`, `e2e_scenario_b_precise_operations_and_mp4_validation`, live Codex export, review fixture export) pass unchanged.

## v1.3 review additions

- `build_ffmpeg_command_args` now applies `range_start_us`/`range_end_us` as a final trim/setpts (video) and atrim/asetpts (audio) stage, and applies `-t total_secs` for audio-only outputs; full-timeline exports are unaffected (range flags are `None` in existing export paths).
- NLE review previews are rendered by that same compiler at low resolution (CRF 32, capped FPS/edge by budget) and cached by `sha256(project id + revision + timeline JSON + sorted asset paths/sizes/mtimes + max edge)`. Every observation records preview key, cache hit, rendering status and source.
- Audio quality analysis uses the same timeline graph rendered to lossless WAV (`pcm_s16le`); if speed-ramp audio is unsupported the video observation is still produced and audio limitation is recorded explicitly.
- Studio observations extract frames/contact sheets/segments directly from registered render artifact MP4s (output of the existing HyperFrames/RAEA render pipeline); stale source revision is flagged by comparing current source digest with artifact source digest.
- No placeholder image path exists in either review module; tests assert JPEG magic bytes, non-empty files, actual attachment paths delivered to reviewer CLI, and distinct timestamps/revisions.
- Live NLE export `docs/verification/v1.3.0/nle-live-refined-export.mp4` validated with `verify_exported_file` (video+audio). Live RAEA refined final render `raea-live-refined-final.mp4` validated by `probe_video_meta` (duration >1 s, codec/size recorded).
- Before/after comparison uses decoded RGB pixel difference between real rendered frames; tests confirm changed pixels after text/mask/colour refinement and zero difference comparing identical artifacts.

## Limitations

- Observations are deliberately low-resolution (default max edge 480) for cost bounds; pixel-exact parity between low-res observation and full-resolution final export is not claimed. Export parity for effects/masks/speed/color is covered by existing export tests and live exports, not every effect individually in v1.3.
- No partial render is claimed for Studio engines; draft renders are full engine renders.
