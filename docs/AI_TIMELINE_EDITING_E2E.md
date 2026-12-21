# Live AI Timeline Editing E2E (`v1.2.0`)

Primary live external AI agent: **Codex CLI (`codex`, authenticated)**  
Redacted raw evidence: [`docs/verification/v1.2.0/live-agent-evidence.json`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/verification/v1.2.0/live-agent-evidence.json)

## Onboarding Probe
- **Step 4 (`read_project`)**: `PASS` (`14,791 ms`) — accurately read isolated `project_id`, `base_revision: 1`, and `clip-probe-1`.
- **Step 5 (`reversible_edit`)**: `PASS` (`8,202 ms`) — committed `add_marker` (`rev 1 → 2`) and cleanly restored pre-edit checkpoint (`rollbackVerified: true`).

## Scenario A — Automatic Vertical Short + Follow-Up on Same Project (`PASS`)
- Project ID: `ea9c65ad-d486-4785-9097-830dcb72a514` (`rev 2 → 3 → 4`)
- **Step A1 (8 ops committed, `rev 2 → 3`)**: `set_aspect_ratio("9:16")`, `trim_clip("clip-a1", 0, 4s)`, `trim_clip("clip-a2", 4s, 4s)`, `add_transition("clip-a2", "crossDissolve", 0.5s)`, `apply_color_filter("clip-a1", "cinematic")`, `apply_color_filter("clip-a2", "cinematic")`, `add_subtitle("Xin chào Việt Nam", 0, 4s)`, `set_volume("bgm-a", -12 dB)`.
- **Follow-up Step A2 (2 ops on SAME project, `rev 3 → 4`)**: `set_volume("bgm-a", -16 dB)`, `add_text("FrameBridge Short", 0, 3s)`.
- **Real Export**: [`docs/verification/v1.2.0/live-ai-short.mp4`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/verification/v1.2.0/live-ai-short.mp4) (`359,350` bytes, `720x1280` H.264/AAC, `10.000s`, 2 streams).
- **Visual Frame Check**: [`live-ai-short-frame.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/verification/v1.2.0/live-ai-short-frame.png) confirms vertical 9:16 framing, crisp centered `"FrameBridge Short"` title, and properly rendered Vietnamese diacritics `"Xin chào Việt Nam"`.

## Scenario B — Deterministic Editing with `$ref:` Chaining & Undo (`PASS`)
- Project ID: `b22832f2-3990-4c31-bf5e-5167fd03affc` (`rev 2 → 3`, undo → `rev 4`)
- **6 ops committed**: `split_clip("clip-1", 3s, output_ref="tail")` → `ripple_delete("$ref:tail")` → `move_clip("clip-2", 0s)` → `add_transition("clip-2", "crossDissolve", 1s)` → `set_volume("bgm-1", -18 dB)` → `add_text("FrameBridge Test", 0, 3s)`.
- **Real Export**: [`docs/verification/v1.2.0/live-ai-deterministic.mp4`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/verification/v1.2.0/live-ai-deterministic.mp4) (`2,566,658` bytes, `1280x720` H.264/AAC, `10.000s`, 2 streams).
- **Visual Frame Check**: [`live-ai-deterministic-frame.png`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/verification/v1.2.0/live-ai-deterministic-frame.png) confirms `clip-2` moved to `00:00:01.000` with crisp `"FrameBridge Test"` title.
- **Undo Verification**: Restoring pre-edit checkpoint cleanly restored both original video clips (`len == 2`).

## Scenario C & D (Automated Deterministic Verification, `PASS`)
- Conflict detection (`REVISION_CONFLICT` + `correction_hints` with exact `base_revision: 3`), locked track rejection, invalid effect/transition rejection, `read_only` enforcement, `TOOL_UNAVAILABLE` for missing optional AI models, path traversal block, shell-injection subtitle safety, and export cancellation all verified in `src-tauri/tests/nle_release_e2e.rs`.
