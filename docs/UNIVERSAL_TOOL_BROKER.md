# Native tool broker, ACP transports & Universal Media/Research Discovery (`v1.5.3`)

FrameBridge Studio runs the tool broker inside the existing application process. The broker shares the application database, Audio Studio worker pool, Media Manager metadata store, TTS/STT managers, and the active project directory. No agent receives database paths, model paths, credentials, or unrestricted shell access, and no agent sandbox is disabled.

## Broker tools (13 tools, scope-filtered)

Read-only Chat/Plan runs see **10** tools; Generate/Edit runs see all **13** (the three write tools are appended only when project writes are allowed). Every scope is re-checked in the Rust broker, not only in the UI.

| Tool | Result | Authorization |
| --- | --- | --- |
| `framebridge_audio_models` | Installed ZeroTTS/TTS/STT models, Voice Library presets, and Audio Studio defaults (no filesystem paths) | Active run |
| `framebridge_generate_speech` | Validated WAV, registered project audio asset, real timing cues; `edge-tts-online` falls back to discovered `builtin-edge-tts` when no saved provider row exists | Generate or Edit + approval per scope unless a session grant exists |
| `framebridge_web_read` | Bounded public HTTP(S) text, HTML, JSON, or PDF | Approval per call for `github_research`/web read scope unless granted for the session |
| `framebridge_web_search` | Public no-key search across Wikipedia OpenSearch and GitHub repository search, plus optional configured SearXNG | Approval per call (`web_search` scope) |
| `framebridge_github_read` | Public metadata, README, recent releases, directory listing, or selected source file | Approval per call (`github_research` scope) |
| `framebridge_read_pdf` | Bounded text extraction from a public PDF URL (approval) or a project-local `relativePath` (read-only) | Approval for remote URLs |
| `framebridge_media_search` | Multi-provider image, icon, illustration, SVG, audio/SFX, or GitHub repo asset search with license metadata (untrusted) | Approval per call (`media_search` scope) |
| `framebridge_media_inspect` | Remote URL MIME/size inspection (requires approval) or registered local project media metadata (read-only) | Approval for remote URLs |
| `framebridge_media_download` | Streaming download, magic-byte/SVG/`ffprobe` validation, SHA-256 deduplication, registration in `assets/media/` | Generate or Edit + approval per call |
| `framebridge_media_transform` | Local `resize`, `convert` (`png`/`jpg`/`webp`), or `optimize` preserving the original and inheriting license metadata | Generate or Edit + approval per call |
| `framebridge_media_list` | Registered project media assets with source URL, resolution, SHA-256 hash, author, license, verification flag, commercial-use status | Active run |
| `framebridge_analyze_audio` | Project audio/video LUFS, peak, clipping, silence spans, codec, sample rate, and duration | Read-only project path guard |
| `framebridge_transcribe_audio` | Transcribe a project audio/video file with an installed Whisper model (`wordTimestamps` when supported); never auto-downloads models | Approval per call (`transcribe_audio` scope) |

### Shared MCP & CLI media/web contracts (18 tools)

Compatible MCP (`--nle-mcp`) and CLI (`--media-tools`, `--media-exec`, `--media-skill`) clients discover the same contracts backed by `src-tauri/src/agents/broker_media.rs` and `Database::open_for_tools`:

- **Search**: `media.search_images`, `media.search_icons`, `media.search_illustrations`, `media.search_stock_video`, `media.search_audio`
- **Inspect & metadata**: `media.inspect_url`, `media.get_metadata`, `media.get_license`, `media.insert_into_composition`
- **Write (explicit approval)**: `media.download`, `media.import_asset`, `media.resize_image`, `media.convert_image`, `media.optimize_image`, `media.insert_into_timeline`
- **Web & PDF**: `web.search`, `web.read_page`, `web.read_pdf`

*Known RAEA snippet caveat*: `media.insert_into_composition` emits `<Img src={staticFile("assets/media/...")} />` for RAEA. However, `raea render compositions/main.tsx` resolves `staticFile()` relative to `compositions/media/`. Compositions stored under `compositions/` should reference project-root files as `../assets/media/<file>` (or place assets under `compositions/media/`), as verified in the live RAEA E2E.

## Transport matrix

| Agent | Transport | How FrameBridge delivers broker tools |
| --- | --- | --- |
| Codex CLI (`codex` 0.179.0) | Codex App Server JSON-RPC (existing pipes) | `dynamicTools` on new threads; callbacks restricted to active thread/turn; Codex retains its own sandbox |
| OpenCode (`opencode` 2.6.5) | ACP stdio (`opencode acp`) | Per-run ephemeral loopback HTTP MCP server advertised in `session/new.mcpServers` |
| Antigravity (`agy` 1.6.1) | ACP stdio (`agy acp`) | Same loopback MCP server |
| Gemini CLI (`gemini` 0.72.1) | ACP stdio (`gemini --acp`) | Same loopback MCP server (folder trust policy is strictly respected; `--skip-trust`/`--yolo` are never passed) |
| X-Kiro (`xkcode`) | ACP stdio (`xkcode acp`) | Same loopback MCP server |
| Custom ACP (`custom_acp`) | ACP stdio (profile args) | Same loopback MCP server; no rebuild required (validated by `tests/security_broker_matrix.rs` + live custom ACP E2E) |
| Claude Code (`claude`) / custom CLI with `mcpConfigFlag` | CLI child process | Temporary `0600` MCP config file pointing at the per-run loopback server; deleted after the run |
| Custom JSON-RPC (`custom_rpc`, `"toolBroker": true`) | Existing JSON-RPC stdio | `framebridge/tools/list` + `framebridge/tools/call` notifications/requests |
| Other CLI/HTTP/PTY custom adapters | Existing adapter transport | No broker injection unless they opt into the contracts above |

### Ephemeral loopback HTTP MCP server (`src-tauri/src/agents/broker_mcp_http.rs`)

- Binds strictly to `127.0.0.1:0` — never a LAN/public interface or fixed port.
- Fresh 256-bit random Bearer token per run, compared in constant time (`401` otherwise).
- Rejects unexpected `Host` headers (`403`, DNS-rebinding protection); accepts only `127.0.0.1:<port>` / `localhost:<port>`.
- Caps request bodies at `512 KiB` (`413`), bounds concurrency at `16`, and shuts down immediately when the run ends (zero idle port/RAM).
- Exposes MCP `initialize`, `tools/list`, `tools/call`; broker approval callbacks are forwarded into the same FrameBridge approval UI as native tools.

### Metadata-only ACP permission handling (`src-tauri/src/agents/adapters/acp.rs`)

ACP agents may also issue their own `session/request_permission` calls for non-FrameBridge actions. FrameBridge maps those to the normal approval UI with ACP permission option selection (`allow_once`/`allow_session`/`reject_once`), rejects on decline, never auto-approves, kills the whole ACP process group on cancellation/drop, and preserves session updates and token usage when reported. ACP tool-call updates for FrameBridge MCP tools do not create a second approval — the broker's own scoped approval is authoritative.

### Parallel approvals & session grants

- **FIFO approval queue** (`src/lib/agentRuns.ts`): when a model calls several broker tools in parallel (e.g. `github_read` + `media_search` + `generate_speech`), concurrent `approval` events are queued instead of overwriting each other; the UI shows `Pending approvals (N)` and resolves them in arrival order. The queue clears the approved item and promotes the next one; a run finish/clear drops stale queue entries. Covered by `src/lib/agentRuns.test.ts`.
- **Per-scope session grants** (`AgentRunManager`, `resolve_agent_approval(..., grantSession)`): "Allow for session" records only the current approval scope (e.g. `github_research`, `media_search`, `web_search`, `local_tts`, `online_tts`, `media_download`, `transcribe_audio`) for the active run session, in memory only; it does not grant other scopes, does not persist across app restarts, and is listed/revocable via UI chips (`list_session_grants` / `revoke_session_grant`). Approvals still run before research-cache lookup, so cached results never bypass authorization.

## Media & web search provider matrix

Provider configuration is shared once in **Settings → Media Search**. Optional API keys/tokens are persisted strictly in `SecretStore` (`media_search:*`), never injected into agent prompts.

| Provider | API key required? | Rate limit | Commercial use | Live test status (`v1.5.3`) |
| --- | --- | --- | --- | --- |
| **Openverse** (`api.openverse.org/v1/images/` & `/audio/`) | No (optional Bearer token) | Anonymous IP throttle applies | Per-item CC metadata (`license_type=commercial` filter supported); never assumes free download allows commercial use | **LIVE TESTED** (prior `v1.5.2` live runs; adapter unchanged in `1.5.3`) — downloaded Flickr CC BY-SA 2.0 JPEG `1024×530` |
| **Wikimedia Commons** (`commons.wikimedia.org/w/api.php`) | No | Shared search cluster load limits | Per-item `extmetadata` license & attribution parsing | **LIVE TESTED / DEGRADED** (prior `v1.5.2`; adapter unchanged) — metadata works, search cluster returned `cirrussearch-too-busy-error` surfaced in `providerWarnings` |
| **Public GitHub Repo Assets** (`api.github.com`) | No (optional GitHub token in `SecretStore`) | `60 req/hr` anonymous per IP (`5,000/hr` with token) | Repo license checked (e.g. `Apache-2.0` → `attribution_required`); badge hosts filtered out | **LIVE TESTED** on final `1.5.3` — real live OpenCode downloaded `Astral.svg` (`3,445 B`, `Apache-2.0`, `license_verified=1`) from `astral-sh/uv` |
| **Wikipedia OpenSearch** (`en.wikipedia.org/w/api.php`) | No | Shared public API limits | Search snippets only; attribution/link required | **LIVE TESTED** on final `1.5.3` — `framebridge_web_search` via OpenCode returned Wikipedia providers (`webProviders: ["wikipedia", "github_repos"]` in custom ACP run) |
| **GitHub repository search** (`api.github.com/search/repositories`) | No (optional token) | Search API has separate stricter anonymous limit (`10 req/min`); `403` surfaces rate-limit guidance | Repository metadata only | **LIVE TESTED** on final `1.5.3` — returned `https://github.com/astral-sh/setup-uv` for `"astral uv python"` via OpenCode |
| **SearXNG** (optional self-hosted URL) | No (optional instance auth) | Depends on operator instance | Unverified per result (`commercialUse: "unknown"` until verified) | **UNVERIFIED** — adapter & loopback-hop-0 SSRF rule implemented; no live external instance tested |
| **Custom Search Provider** (optional HTTP endpoint) | Optional (configured once in `SecretStore`) | Provider-specific | Unverified per result (`commercialUse: "unknown"` until verified) | **UNVERIFIED** — adapter & credential isolation implemented; no paid/third-party endpoint live-tested |

### Web search & PDF limitations

- `framebridge_web_search` is intentionally honest: it combines public no-key APIs (Wikipedia OpenSearch, GitHub repository search) with optional configured SearXNG. It is not a general web index; direct URL reading via `framebridge_web_read` works independently.
- `framebridge_read_pdf` extracts bounded text from a public PDF URL after approval or from a project-local PDF guarded by `ensure_project_file` (rejecting traversal/absolute paths). It validates the `%PDF-` signature for local files and caps extracted text size. Local PDF reads require no network approval; remote PDF URLs require approval and go through the pinned-DNS SSRF-safe fetcher.
- Audio analysis is local-only (`analyze_audio_file`) and reports real measured duration/LUFS/peak/clipping/silence/codec metadata.
- Transcription requires an already-installed Whisper model; if none is installed the tool returns an actionable error and never auto-downloads.

## Storage, RAM, license & security controls

- **Schema v6 (`project_media_assets`)**: Stores `source_url`, `provider_id`, `original_filename`, `local_path`, `relative_path`, `mime_type`, `file_size`, `width`, `height`, `duration_secs`, `content_hash` (SHA-256), `author`, `license`, `license_url`, `attribution`, `license_verified`, `commercial_use`, and `downloaded_at` with automatic `pre_v6_<ts>.db` backup on upgrade from v5. No new migration was required in `1.5.3`; schema stays v6.
- **Conservative license classifier**: Never treats free downloads as commercial-use permission and never marks unknown or missing licenses as `licenseVerified: true`.
- **Streaming & deduplication**: Downloads stream chunks directly into a `0700` RAII staging directory (max `2` concurrent via `DOWNLOAD_JOBS`, `128 MiB` free disk reserve preflight, configurable `max_download_mb` `1..=200`, per-chunk cancellation), validate magic bytes / SVG script stripping / `ffprobe`, deduplicate by SHA-256 inside the project, and publish atomically via `/proc/self/fd` into `<project>/assets/media/`.
- **Offline renders**: Once downloaded into `assets/media/`, HyperFrames, RAEA, and Video Editor NLE compositions reference local paths only and render without remote URLs.
- **SSRF protections**: `send_pinned_get` sends credential-free GET requests with `no_proxy()`, validates up to 5 redirect hops, pins DNS results after rejecting loopback/private/link-local/CGNAT/ULA/NAT64 addresses (`allow_initial_loopback` permitted only on hop 0 for an explicitly configured local SearXNG URL), and labels external output as untrusted.
- **Project path guard**: `ensure_project_file` canonicalizes the registered project root, rejects empty/absolute/`..` segments, and confirms the target is a regular file inside the root before audio analysis, transcription, PDF reads, local media inspection, or speech output publication.

### Reliability & caching

- **Edge TTS transient retry (`src-tauri/src/tts/adapters.rs`)**: `wait_cancellable_child` captures a bounded 1 KiB `stderr` tail so transient failures (`NoAudioReceived`, connection reset, `429`/`502`/`503`/`504`, timeout) are distinguishable from permanent errors. `synth_edge_tts` runs up to `5` bounded cancellable attempts with `350 ms * attempt` backoff and `10–60 s` per-attempt timeout.
- **Zero-config online TTS resolution (`tool_broker.rs::resolve_online_tts_provider`)**: `Audio Studio`'s canonical default `edge-tts-online` is resolved from an explicitly saved provider row first, otherwise from discovered built-in `builtin-edge-tts` (`edge_tts` provider type), so switching the default model works without creating a TTS provider row. Live-verified on the final `1.5.3` AppImage: `framebridge_generate_speech` with no `model_id` produced a `3,504 ms` `edge-tts-online` WAV registered in `audio_assets`.
- **Public research cache & single-flight dedup (`src-tauri/src/agents/broker_research.rs`)**: `read` runs through an in-process bounded cache (`32` entries max, `120 s` TTL, expired-then-oldest eviction; `≤ 2 MiB` body cap) with `watch::channel` single-flight coalescing. Errors (such as HTTP `403`) are never cached and preserve their `AppError` variant (`PermissionDenied`, `Validation`, `Conflict`, `Unavailable`). Approval runs before cache lookup.

## Custom agents

A reviewed streaming JSON-RPC adapter can declare `"toolBroker": true` inside `rpc` (requiring `eventMethod` and `response.completion`) and automatically discovers all broker tools without rebuilding FrameBridge:

- Send `framebridge/tools/list` with a JSON-RPC request ID to receive `result.tools`.
- Send `framebridge/tools/call` with a request ID and `params.name` / `params.arguments`.
- Use the normal mapped completion event to end the run.

A `custom_acp` profile (`args` pointing to any ACP v1 stdio agent) needs no adapter code at all; FrameBridge performs `initialize` → `session/new` (injecting the loopback MCP server, scoped to Chat/Plan read-only or Generate/Edit write) → `session/prompt`, relays `session/update` streaming text, maps `session/request_permission` to UI approvals, and kills the process group on cancel/drop. Live-verified on the final `1.5.3` AppImage with a zero-rebuild custom ACP Python agent (10 read-only tools advertised, MCP `tools/list` + `framebridge_audio_models` + live `framebridge_web_search` passed, `exitCode: 0`).

Kernel-isolated sandboxes with zero direct Internet access (live-verified under `unshare -r -n` in prior `1.5.2` runs) remain fully sandboxed while FrameBridge executes approved research, media search/download/transform, and speech tools on the host. Legacy CLI tool flags open SQLite via `Database::open_for_tools` (skipping startup crash recovery so active desktop jobs are not marked interrupted).
