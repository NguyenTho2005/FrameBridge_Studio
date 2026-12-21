# AI Editor Agent Verification Report (`v1.2.0`)

Evidence file: [`docs/verification/v1.2.0/live-agent-evidence.json`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/verification/v1.2.0/live-agent-evidence.json)

## Agent Compatibility Matrix

| Agent | Installed | Auth Probe | Protocol | Model Discovery | Skill Auto-Load | Read Probe | Edit Probe | Rollback | Multi-turn | Export Verified | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| **Codex CLI (`codex`)** | Yes | `authenticated` | `structured_json_plan` | Declared by host adapter | Auto (`Contextual`/`Minimal`) | `PASS` (14,791 ms) | `PASS` (8,202 ms) | `PASS` | `PASS` (rev 2→3→4) | `PASS` (both MP4s) | **`PASS`** |
| **OpenCode (`opencode`)** | Yes | `authenticated` | `structured_json_plan` | Declared by host adapter | Auto | `FAIL` (45,125 ms timeout) | `FAIL` (45,129 ms timeout) | `FAIL` | `UNVERIFIED` | `UNVERIFIED` | **`FAIL`** |
| **Claude Code (`claude`)** | Yes | Not probed after primary pass | `structured_json_plan` | Manual | Auto | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | **`UNVERIFIED`** |
| **Gemini CLI (`gemini`)** | Yes | Not probed after primary pass | `structured_json_plan` | Declared by host adapter | Auto | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | **`UNVERIFIED`** |
| **Antigravity (`agy`)** | Yes | Not probed after primary pass | `structured_json_plan` | Declared by host adapter | Auto | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | **`UNVERIFIED`** |
| **xKiro Code (`xkcode`)** | No | N/A | `structured_json_plan` | Unsupported | Auto | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | `UNVERIFIED` | **`UNVERIFIED`** |
| **Controlled Unknown `custom_cli`** | Test fixture | N/A | `structured_json_plan` | Unsupported | Auto | `PASS` | `PASS` | `PASS` | `PASS` | N/A | **`PASS`** (fixture) |
| **Controlled Loopback `custom_http`** | Test fixture | N/A | `http` | Supported (OpenAI-compat) | Auto | `PASS` | `PASS` | `PASS` | N/A | N/A | **`PASS`** (fixture) |
| **Stdio MCP Server (`--nle-mcp`)** | Built-in | Local | `mcp` (JSON-RPC 2.0) | N/A | `editor.get_editor_skill` | `PASS` | `PASS` (91 tools listed) | `PASS` | N/A | N/A | **`PASS`** |
| **Local NLE Planner (offline)** | Built-in | None needed | `structured_json_plan` | N/A | Built-in | `PASS` | `PASS` | `PASS` | `PASS` | `PASS` | **`PASS`** |

## Key Honest Limitations
- Only `codex` was run through full live multi-step Scenarios A + follow-up + B + MP4 exports. `opencode` timed out at 45s on both non-interactive probes and is honestly marked `FAIL`.
- Controlled test adapters (`custom_cli`, `custom_http`) prove protocol interoperability without recompilation and are clearly separated from live third-party LLM verification.
- Native function calling is not assumed for CLI wrappers; FrameBridge safely falls back to validated `schema_version: "1.0"` fenced JSON transactions.
