# Custom agent adapters

Open **Agent Settings → Add / Setup → Import Adapter**. Review the JSON before authorizing the import. Saved adapters appear in the project agent picker and use the same Chat, Plan, Generate, Edit, and Review modes as built-in agents, subject to their declared capabilities.

Use the version 1 [manifest reference](AGENT_INTEGRATION.md#json-manifest-version-1) and a template:

- [CLI text](adapter-templates/cli.json)
- [CLI JSON](adapter-templates/json.json)
- [CLI NDJSON](adapter-templates/ndjson.json)
- [Stdio JSON-RPC](adapter-templates/rpc.json)
- [HTTP with streaming](adapter-templates/http.json)
- [Interactive PTY](adapter-templates/pty.json)

The local CLI templates use `printf` to demonstrate transport and parsing. They are useful for testing integration without an account. Replace the executable and argument array for an actual agent. RPC method names in the template are placeholders. Use the methods and field paths documented by your agent.

For HTTP inference, configure an OpenAI-compatible request endpoint. Use `completionPath` and `modelsPath` to override the relative paths and an optional `response` object to map JSON or SSE response fields. Set the API key in the saved profile. CLI and RPC profiles can map child environment variable names to environment variable names available to FrameBridge.

Export an existing custom profile from its setup dialog to share its reviewed configuration. Recipients authorize imported manifests on their own machines.
