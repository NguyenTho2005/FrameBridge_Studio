# Model discovery

The model picker keeps the exact provider model ID, a display name, discovery source, default designation where available, and the last refresh time. Supported reasoning efforts come from Codex's catalog. Antigravity reasoning effort follows the verified CLI flag.

| Agent | Source |
|---|---|
| OpenCode | `opencode models`, with `--refresh` for explicit refreshes, and the configured default when present |
| Codex | Paginated app-server `model/list` with config model and manual fallback |
| Antigravity | `agy models`. Custom native agents are separately available in Advanced Settings through `agy agents` |
| Gemini CLI | `gemini --list-models` |
| Claude Code | Configured default and manual IDs |
| xKCode | Agent default for headless invocations and native `/model` in the terminal |
| Custom HTTP | Configured model path and OpenAI-compatible model objects |
| Custom CLI/RPC/PTY | Manifest discovery command or RPC method when declared |

A discovered or manually entered ID identifies a model. Account entitlement is established by a successful invocation. The picker keeps catalog entries unverified, including entries on local client catalogs. The app does not derive model IDs from brand names or guess endpoints.

Model catalogs are cached per profile for five minutes with a bounded in-process cache. Explicit refresh bypasses the cache, and saving a profile or its credentials invalidates the entry. Each adapter continues to support agent-default mode where the underlying transport exposes it. OpenAI-compatible inference requires an explicit or configured model ID.

See the [adapter manifest and capabilities](AGENT_INTEGRATION.md).
