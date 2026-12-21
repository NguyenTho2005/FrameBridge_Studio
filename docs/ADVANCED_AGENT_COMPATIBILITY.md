# Advanced agent compatibility

| Client or protocol | Result |
| --- | --- |
| Codex CLI, native app's structured-plan adapter | PASS for natural-language animation, targeted follow-up and checkpoint restore on the same isolated project. The initial attempt failed validation because the generated schema omitted easing choices and coordinate units. |
| Gemini CLI, structured-plan adapter | PASS for live animation, targeted follow-up, checkpoint restore, and MP4 export. One earlier run failed a stricter test that accepted only motion already visible at two seconds. The final assertion also accepts a trajectory that starts at two seconds and reaches the upper right afterward. Gemini required explicit trust scoped to the disposable test process. |
| OpenCode | BLOCKED on the run using the default model after a 90-second timeout. |
| Claude Code | BLOCKED by unauthenticated discovery and absence of a usable transaction response. |
| Antigravity, xKiro, unknown live third-party AI | UNVERIFIED for advanced editing. |
| Unknown deterministic custom agent | PASS in the existing onboarding fixture. Advanced operations are covered separately by the native transaction tests. |
| MCP, CLI, HTTP, JSON-RPC | Existing protocol fixtures passed. Live advanced native function calling and live MCP reasoning remain UNVERIFIED. |

Generated skill output contains only registry-derived tool schemas filtered for the edit context. Animation and speed prompts load their respective tool categories and current selected clip data. The compact skill now includes actual enum values. Greeting and workspace routing have regression coverage. Native model identity and token usage were not returned in the captured tests. [Codex trace](verification/advanced-ai-editing/live-keyframes-codex.json), [Gemini trace](verification/advanced-ai-editing/live-keyframes-gemini.json)
