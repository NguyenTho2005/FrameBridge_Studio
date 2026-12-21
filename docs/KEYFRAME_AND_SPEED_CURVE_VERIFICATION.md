# Keyframe and speed-curve verification

| Operation | Evidence | Result |
| --- | --- | --- |
| Add, move, update, remove | Targeted stable-ID transaction tests with persisted values and explicit revision checks. | PASS |
| Custom Bézier handles | Clip-relative points with handle validation. Export used fixed-iteration Bézier inversion and sampled the result against the Rust evaluator. | PASS for sampled properties |
| Linear, Hold, Ease In, Ease Out, Ease In-Out, Bézier | Rust and frontend interpolation tests. | PASS for evaluation |
| Position, scale, rotation, opacity | In exported frames, position was within three pixels and the red region span was within six pixels. The red region was absent at the initial zero-opacity frame. | PASS for fixture |
| Follow-up and checkpoint restore | Codex and Gemini applied the natural-language follow-up, with deep equality across all unrelated timeline fields. Restoring the checkpoint passed the full timeline equality assertion. | PASS |
| Speed ramp mutation | Strictly increasing points, speed range 0.1×–10×, and at most 128 points. An empty array clears the curve. | PASS |
| Source-time integration | The off-grid 10 ms peak at 9× maps 10 s of timeline to exactly 10.08 s in both Rust and JavaScript tests. | PASS |
| Speed ramp render | Five decoded output samples matched expected source frame with a three-frame bound for 24 fps sampling and timestamp quantization. | PASS for forward video |
| Animated volume export, audio ramp render, speed ramp with reverse or freeze, optical flow | Forward ramped video exports. Ramped audible clips and combined reverse/freeze are rejected before FFmpeg. | UNSUPPORTED |
| Keyframe graph editor, motion paths, copy/paste, persisted GUI restart, complete undo/redo | Outside the verified controls. | UNVERIFIED |

[Transform export](verification/advanced-ai-editing/bezier-position.mp4), [speed-ramp export](verification/advanced-ai-editing/speed-curve.mp4), [Codex trace](verification/advanced-ai-editing/live-keyframes-codex.json)
