# Agent integration

FrameBridge runs agents in the active project directory, or in the working directory explicitly set on the agent profile. The native terminal always starts in the active project. Each profile uses one of four transports with different capabilities.

| Agent | Automated transport | Authentication check | Catalog and selection | Sessions | Interactive |
|---|---|---|---|---|---|
| OpenCode | `run --format json`, canonical project CWD | Local provider configuration presence | `models`, explicit `-m` | `-s` | Yes |
| Codex | App-server over stdio by default. CLI `exec --json` for profiles with legacy arguments or when initialization fails | `login status` | App-server `model/list`, turn model selection and supported reasoning efforts | `thread/resume`, CLI `exec resume` | Yes |
| Antigravity | `-p` with `stream-json`, local embedded server | `login --status` | `models`, `--model`, `--effort` | `--conversation` | Yes |
| xKCode | `xkcode -p` with plan or edit mode | `auth list` verifies provider configuration is readable | Agent default. Use `/model` in its terminal | Per-invocation in FrameBridge. Native session controls in terminal | Yes |
| Claude Code | `-p --output-format stream-json --verbose` | `auth status` | Configured model, explicit ID or agent default | `--resume` | Yes |
| Gemini CLI | `-p -o stream-json` | Configuration presence. Project trust and inference checked by the CLI | `--list-models` and `-m` | `--resume` | Yes |
| Custom CLI | argv, stdin, or a private prompt file | Optional executable argument array | Optional discovery argument array and model argument or template | Optional session mapping | Direct executable in the project PTY |
| Custom RPC | Declarative line-delimited stdio requests and notifications | Optional executable argument array | Optional RPC catalog and mapped model parameter | Optional mapped session ID | With configured terminal arguments |
| Custom HTTP | OpenAI-compatible JSON or SSE | Configured catalog endpoint and local API key | Model endpoint or explicit ID | Six recent completed messages, each capped at 1,500 characters | — |
| PTY | Native terminal process | Agent-native | Agent-native | Agent-native | Yes |

Codex app-server accepts or declines command and file-change approval requests once per prompt. Additional permission profiles and unknown request methods are declined. Transport cancellation interrupts a live Codex turn or cancels the local CLI process group or HTTP request. Cancelled HTTP requests may still execute remotely. Custom CLI and RPC providers manage their own internal tools and permissions.

Task modes are available in the composer. Chat uses the user message directly and skips skill discovery, snapshots and file verification. Plan and Review provide compact project context and ask the agent to preserve source files. Generate and Edit take a recovery snapshot and verify changes to composition or asset files. Render starts the configured engine. It does not submit the composer text to an agent. Structured output and provider diagnostics are available under Execution Logs. Token totals there come from the agent, and FrameBridge reports its own added prompt size separately in bytes.

## Installing a custom adapter

1. Start with one of the templates. Replace illustrative RPC methods and HTTP URLs with values from your provider's documentation.
2. Open Agent Settings and select **Import Adapter**. Review the complete JSON, including the executable, arguments and endpoints. Check the authorization box and import.
3. Use **Test Agent** and **Refresh Models** as supported. For HTTP credentials, enter the API key into the profile after import. Profile export omits the saved API key and legacy literal environment overrides.
4. Run a Chat turn in a project. Choose Generate or Edit only for adapters capable of modifying local project files.

[CLI template](adapter-templates/cli.json) · [JSON template](adapter-templates/json.json) · [NDJSON template](adapter-templates/ndjson.json) · [RPC template](adapter-templates/rpc.json) · [HTTP template](adapter-templates/http.json) · [PTY template](adapter-templates/pty.json)

### JSON manifest version 1

| Field | Type and behavior |
|---|---|
| `version`, `name`, `transport` | Required. Version is `1`. Transport is `cli`, `rpc`, `http`, or `pty`. |
| `executable`, `args` | Executable path/name and an array of literal arguments. Arguments are passed directly. CLI substitutions are `{prompt}`, `{model}`, `{session}`, `{project_dir}`, and `{prompt_file}`. |
| `versionArgs`, `authArgs`, `modelsArgs` | Optional argument arrays for separate invocations of the configured executable. Authentication uses the command's exit status. Model discovery accepts newline-delimited model IDs or a JSON array of IDs or model objects. |
| `endpoint`, `modelsPath`, `completionPath` | HTTP base URL and optional relative paths. Defaults are `models` and `chat/completions`. |
| `defaultModel`, `modelArg`, `sessionArg` | Optional default model and flags for CLI model and session parameters. |
| `inputMode` | `arg`, `stdin`, or `prompt_file` for CLI. Use `sse` to ask an HTTP endpoint for streaming. Other HTTP profiles request JSON. |
| `output` | CLI parser. `text`, `json`, `ndjson`, or `sse`. Structured CLI output requires `response`. |
| `workingDirectory`, `timeoutSeconds` | Optional canonical working directory override and timeout, clamped to 15–3,600 seconds. |
| `environment` | Optional object mapping a child variable name to a variable name in FrameBridge's process environment. Store credential values outside the manifest. |
| `terminalArgs` | Optional argument array for interactive launch, independent of headless arguments. PTY uses `args` by default. |
| `modifiesFiles`, `compatibleSkills` | File-modification capability for local transports and optional compatible skill identifiers. |
| `response` | JSON pointers `text`, `delta`, `session`, `error`, `usage`, `toolCall`, `toolResult`, `progress`, `permission`, and `completion`. Completion is a boolean field. |
| `rpc` | Required for RPC. `method` and `params` describe a request. Optional `initializeMethod`, `initializeParams`, `initializedNotification`, `modelsMethod`, and `eventMethod`. Mappings point into the response's result or the notification's params. A streaming RPC adapter supplies `completion`. |

The transport provides cancellation. Native permissions and session behavior depend on the provider. FrameBridge does not interpret a declarative HTTP response as permission to write files or run tools.

## Protocol references

- [OpenCode CLI](https://opencode.ai/docs/v1/cli/)
- [Codex app-server](https://developers.openai.com/codex/app-server/)
- [Antigravity headless CLI](https://antigravity.google/docs/cli/headless/)
- [xKCode CLI commands](https://docs.xkiro.com/xkcode/commands/)
- [Claude Code CLI reference](https://code.claude.com/docs/en/cli-reference)
- [Gemini CLI headless reference](https://geminicli.com/docs/cli/headless/)
