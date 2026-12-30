# FrameBridge Studio v1.8.1 Verification Report

Date: 2026-12-30  
Platform: Linux x86_64  
Version: `1.8.1` (application ID: `io.framebridge.ruststudio`)

## Summary of Fixes (`studio-production-handoff`)

1. **Intent routing order & conversational follow-ups** (`src/lib/studioIntent.ts`, `src-tauri/src/commands/agents.rs`, `src-tauri/src/agents/runner.rs`):
   - Moved `plan` checks after question detection and before no-edit guards so read-only planning prompts (e.g., `"Lập kế hoạch 36 cảnh ... chưa sửa tệp."`, `"Plan a 36-scene video without editing files."`) route to `Plan` and load engine skills instead of dropping to `chat`.
   - Supported conversational lead-ins (`"vậy làm đi , tạo 36 cảnh đó đi"`, `"tôi muốn bạn làm video hoàn chỉnh"`) in both TS and Rust classifiers, while preserving read-only/negated guards (`"đừng sửa tệp"`, `"đừng sửa file"`, `"không sửa"`, trailing `"được không"` / `"như thế nào"`).
2. **Prior-brief & skill priority propagation** (`src-tauri/src/commands/agents.rs`, `src-tauri/src/db/mod.rs`, `src-tauri/src/skills/mod.rs`):
   - Expanded `is_video_brief()` to include `Plan` and scene-count briefs so Turn 2 inherits the originating brief excerpt and skills.
   - Excluded `(chat mode:` `[skill]` log lines from `has_production_history()`.
   - Prioritized explicitly named skills (`skill <name>`, `skill: <name>`, `<name> skill`) ahead of saved project defaults.
3. **Active-composition evidence & honest completion** (`src-tauri/src/agents/production.rs`, `src-tauri/src/agents/runner.rs`, `src-tauri/src/agents/tool_broker.rs`, `src-tauri/src/agents/adapters/codex_rpc.rs`, `src/components/agent/AgentPanel.tsx`, `src/lib/agentRuns.ts`):
   - Added `MovieCheck` to reject untouched starter/storyboard cards (`BẢN DỰNG SƠ BỘ · CẢNH`, starter templates) and detached demo-only edits as unfinished (`incomplete` / `"Chưa xong video"` / `"Video unfinished"`).
   - Added bounded single corrective turn in `codex_rpc.rs` scoped to source edits and composition inspection/validation only.
   - Separated turn status (`Replied` / `Đã trả lời`) from export completion; added validated effort and flex spacing on the `Continue editing` / `Dựng tiếp` action in `AgentPanel.tsx`.
4. **Safe-Mode `Plan`/`Review` instruction fix** (`src-tauri/src/commands/agents.rs`):
   - Updated `TaskMode::Plan` and `TaskMode::Review` instructions so providers avoid shell commands, rely on provided context and already-loaded skills, and still return text if a tool call is declined — eliminating `permission_denied` aborts in Safe Mode (`agent_full_access=false`) without weakening `acp.rs` guardrails.
5. **E2E harness update** (`scripts/verify-native-tool-broker.py`):
   - Raised `production_turns` per-turn timeout to `360s` and added opt-in `--full-access` (leaving `false` default unchanged for Codex).

## Automated Tests & Build Checks

| Check | Result |
| --- | --- |
| `tsc --noEmit` | 0 errors |
| Vitest (`pnpm test`) | 20 files / 78 passed |
| `vite build` | OK (`2.42s` standalone; `1.79s` in Tauri build) |
| `cargo test --manifest-path src-tauri/Cargo.toml` | **213 passed; 0 failed; 7 ignored** (6 pre-existing compiler warnings) |
| `cargo test --lib commands::agents` (after `Plan`/`Review` fix) | **3 passed; 0 failed** |
| Release binary `ldd` check | `LDD_CLEAN` (no `.sysroot` or `not found`) |
| Release binary `readelf -d` check | `NO_RPATH` |
| `bash scripts/verify-release.sh` | `[verify-release] release 1.8.1 verified` |

## Release Packages (`dist-packages/v1.8.1/linux/`)

| Artifact | Size | SHA-256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.8.1_amd64.AppImage` | 151,566,840 B (145M) | `89c461697b6a5e46bc7e606dec95fba9c464bb62db8039482023a36925aa98df` |
| `framebridge-rust-studio_1.8.1_amd64.deb` | 5,081,224 B (4.9M) | `0f519a014530e14b4a913da5c4744f02f2e48f010622175ccd8f5306e01a510e` |
| `framebridge-rust-studio-1.8.1-1.x86_64.rpm` | 6,722,919 B (6.5M) | `56d7a4fe5796457932666a5f175d3138ce0dfb931a23442d4c42d0a5776fb24d` |

AppImage optimization (`scripts/optimize-appimage.py`): 172,239,352 B → 151,566,840 B (**−12.0%**, 64 GStreamer plugins kept, 211 removed, 117 unneeded libs removed, 13 duplicate libs symlinked, canonical `io.framebridge.ruststudio.desktop` symlink verified).

Note: `dist-packages/v1.8.0/linux/` was preserved untouched. `dist-packages/` top-level hardlinks and `dist-packages/SHA256SUMS` point to `v1.8.1`.

## Live Desktop E2E Verification (`FRAMEBRIDGE_NO_NOTIFY=1`, sequential Xephyr `:223`–`:227`)

| Suite | Binary / Display | Result | Notes |
| --- | --- | --- | --- |
| **E2E A** (36-scene Plan → `"vậy làm đi , tạo 36 cảnh đó đi"` → `"xuất video"`, `agy`, `agent_full_access=true`) | Extracted `v1.8.1` DEB / `:223` | **PASS** (visually verified) | Turn 0 (`Plan`, `52.65s`): `completed`, `[skill] engine=raea loaded=raea,bang-motion,bevy`, `entryChanged: false`, `renders: []`. Turn 1 (`144.57s`): `completed`, same skills, 11 modular files (`brief.ts`, `main.tsx`, `math.ts`, `palette.ts`, `shapes.tsx`, `stage1–6.tsx`), `hasPlaceholder: false`, `raea check` passed (`valid: true`), `renders: []`, single session reused. Turn 2 export: `360x640`, `30/1`, `1080` frames (`36.00s`), `ffmpeg -xerror` clean. 7-frame contact sheet (`1s`–`35s`) verified: red paper boat across stream, canyon, night sea, storm, sweeping beam, and red-and-white lighthouse with no placeholders or broken glyphs. |
| **E2E A-Safe** (Plan mode, `agy`, `agent_full_access=false`) | Extracted `v1.8.1` DEB / `:224` | **PASS** | Turn 0 (`Plan`, `87.26s`): `completed` (previously `permission_denied`), `[skill] engine=raea loaded=raea,bang-motion,bevy`, `entryChanged: false`, `renders: []`, `hasPlaceholder: true`. |
| **E2E B** (HyperFrames 3-scene generate → add red lighthouse → export, `agy`, `--full-access`) | Optimized `v1.8.1` AppImage / `:225` | **PASS** (visually verified) | Turn 1 (`80.77s`, `0` approvals) + Turn 2 (`34.59s`, `0` approvals), both loaded `hyperframes,bang-motion,diorama-cartoon-shorts` and passed `framebridge_validate_composition`. Turn 3 export: `360x640`, `30/1`, `150` frames (`5.00s`), `ffmpeg -xerror` clean. 5-frame contact sheet (`0.5s`–`4.5s`) verified: sunrise, sailboat, palm island, birds, pulsing red lighthouse with twin beams, and clean Vietnamese text. |
| **E2E D1** (`custom_cli`, `custom_rpc`, `custom_http` matrix) | Extracted `v1.8.1` DEB / `:226` | **PASS (3/3, `21s`)** | All three custom adapters streamed and completed cleanly. |
| **E2E D2** (`custom_cli` sandbox isolation) | Extracted `v1.8.1` DEB / `:227` | **PASS (`12s`)** | `ambient credential isolated explicit mapping available filesystem isolated`. |

### Codex Note
Codex could not finish a full live `v1.8.1` run because the workspace ran out of credits (`Process execution error: Your workspace is out of credits. Ask your workspace owner to refill in order to continue.`). Before that credit error, Turn 0 on the extracted `v1.8.1` DEB still confirmed `[skill] engine=raea loaded=raea,bang-motion,bevy est_tokens=1426 ms=0` (not `chat mode`). All live multi-turn generation, edit, and export runs on `v1.8.1` were executed with `agy` (`gemini-4-hydrogen-high`).

All E2E tests used isolated XDG profiles under `/tmp/fb-v181-*`; `/home/tho/.local/share/framebridge-rust-studio/`, `/home/tho/VIDEO-EDITOR/export/video1/i-gi-h`, and running user apps were untouched.
