# Studio production handoff

- Slug — studio-production-handoff
- Created — 2026-12-30
- Source — pasted report and local session diagnostics
- Verdict — valid (fixed in `v1.8.1`)
- Severity — high. The editor could display a finished task while the active movie remained unchanged.

## Report and symptom

“vậy làm đi , tạo 36 cảnh đó đi” and “tôi muốn bạn làm video hoàn chỉnh” both reached chat mode without engine skills. A read-only planning brief (“Lập kế hoạch 36 cảnh ... chưa sửa tệp.”) also dropped to chat mode because the no-edit guard ran before `plan`, and in Safe Mode (`agent_full_access=false`) `agy` hit `permission_denied` after trying `run_command: ls -la`. A successful Codex test scene previously left the main composition showing numbered cards.

## Root causes found

1. **Intent routing order & conversational prefixes** (`src/lib/studioIntent.ts`, `src-tauri/src/commands/agents.rs`):
   - Missing conversational prefixes (`"vậy làm đi ,"`, `"tôi muốn bạn làm video hoàn chỉnh"`) and scene-count imperatives (`"tạo 36 cảnh..."`).
   - Read-only/no-edit checks (`"chưa sửa tệp"`, `"without editing"`) ran before `plan`, misrouting read-only planning turns to `chat` and skipping engine skills.
   - `"đừng sửa tệp"` / `"đừng sửa file"` were not in `prompt_forbids_edits`.
2. **Prior-brief & skill propagation** (`src-tauri/src/commands/agents.rs`, `src-tauri/src/db/mod.rs`, `src-tauri/src/skills/mod.rs`):
   - `chat` mode emitted `[skill] ... (chat mode: ...)` which previously counted as production history in `has_production_history`, and follow-ups did not retain the originating video brief.
   - `is_video_brief` excluded `Plan` and scene-count prompts, preventing Turn 2 from inheriting Turn 1's brief and skills.
   - Saved project skill selections filled the three-skill budget before an explicitly requested skill (`skill <name>`, `skill: <name>`, `<name> skill`).
3. **Active-composition evidence & honest completion** (`src-tauri/src/agents/production.rs`, `src-tauri/src/agents/runner.rs`, `src-tauri/src/agents/tool_broker.rs`, `src-tauri/src/agents/adapters/codex_rpc.rs`, `src/components/agent/AgentPanel.tsx`, `src/lib/agentRuns.ts`):
   - Runner treated any changed file as sufficient production completion even when the active entry kept starter/storyboard placeholders (`BẢN DỰNG SƠ BỘ · CẢNH`, starter templates).
   - Added `MovieCheck` validation, bounded single corrective turn in `codex_rpc.rs` (scoped to source edits + inspection/validation), `incomplete` ("Video unfinished" / "Chưa xong video") status with a `"Continue editing"` / `"Dựng tiếp"` action (using a validated effort level and clean flex spacing), and separated turn reply status (`Replied` / `Đã trả lời`) from export status.
4. **Safe-Mode `Plan`/`Review` prompt** (`src-tauri/src/commands/agents.rs`):
   - `TaskMode::Plan` and `TaskMode::Review` did not instruct providers to avoid shell commands and still return text if a tool call is declined, causing `agy acp` to abort with `permission_denied` after attempting `ls -la` with `agent_full_access=false`.

## Verification (`v1.8.1`)

- Frontend: `tsc --noEmit` 0 errors, Vitest **20 files / 78 passed**, `vite build` OK.
- Rust: `cargo test` **213 passed; 0 failed; 7 ignored** (`commands::agents` re-verified after `Plan`/`Review` instruction update: 3/3 passed).
- Live desktop E2E (isolated XDG profiles, `FRAMEBRIDGE_NO_NOTIFY=1`, sequential per display):
  - **E2E A (`agy` + RAEA, extracted `v1.8.1` DEB, `agent_full_access=true`, `:223`)**: Turn 0 (`Plan`) kept `compositions/main.tsx` untouched with `raea,bang-motion,bevy` loaded (`52.65s`); Turn 1 (`"vậy làm đi , tạo 36 cảnh đó đi"`) wired 6 modular stage files (`144.57s`, `hasPlaceholder: false`, `raea check` passed, 0 renders); Turn 2 (`"xuất video"`) exported `360x640`, `30 fps`, `1080` frames (`36.00s`), visually verified via 7-frame contact sheet.
  - **E2E A-Safe (`agy` + RAEA, extracted `v1.8.1` DEB, `agent_full_access=false`, `:224`)**: Turn 0 (`Plan`) completed cleanly (`87.26s`, `raea,bang-motion,bevy` loaded, 0 edits, 0 renders) instead of `permission_denied`.
  - **E2E B (`agy` + HyperFrames, optimized `v1.8.1` AppImage, `--full-access`, `:225`)**: Turn 1 (`80.77s`) + Turn 2 (`34.59s`, red flashing lighthouse added) + Turn 3 export (`360x640`, `30 fps`, `150` frames, `5.00s`), `0` approvals, visually verified via 5-frame contact sheet.
  - **E2E D1/D2 (`v1.8.1` DEB, `:226`–`:227`)**: `custom_cli`, `custom_rpc`, `custom_http` 3/3 PASS; `custom_cli` sandbox filesystem & credential isolation PASS.
- Earlier Codex verification on RC DEB confirmed RAEA and HyperFrames production/edit/export before Codex's workspace ran out of credits (`Your workspace is out of credits`). On `v1.8.1`, Turn 0 with Codex still confirmed `[skill] engine=raea loaded=raea,bang-motion,bevy` before the credit error.

## Risks and considerations

- Permissions were not widened; `acp.rs` keeps Safe-Mode read/execute auto-deny rules intact for `Plan`/`Review`.
- Human creative review remains necessary for visual quality, and Codex live re-testing waits on workspace credit refill.
- `verify-native-tool-broker.py` keeps `agent_full_access=false` by default for Codex; `--full-access` is opt-in for ACP providers like `agy`.
