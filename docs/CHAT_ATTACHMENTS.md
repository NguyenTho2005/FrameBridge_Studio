# Chat attachments

Focus a conversation composer and press **Ctrl+V** to attach a screenshot or copied image. Paste from a file manager also works when the clipboard exposes local file references. Ordinary text pastes into the prompt. Drop files from a file manager anywhere inside the composer, or use its paperclip. In Video Studio, the Media & Assets pin and Import Assets controls remain available.

The composer shows imports, progress when bytes are copied, and failed files. Open a card for a larger thumbnail and metadata. The name you set in the preview is a draft display name. Removing a card or clearing the tray leaves its project asset available for the timeline, existing messages, and other drafts. A failed attachment must be removed or retried before submitting.

Video Studio and Script Studio use the active engine project’s `assets/attachments` folder for imported copies. The media browser refreshes after import. Video Editor registers supported media as linked assets and persists clipboard images inside the NLE project. A linked asset must remain accessible at its original location. NLE documents and code remain project-local references for agents. Any project-relative reference shown to an agent is rooted in the selected project. Engine validation and NLE transaction permissions remain in effect.

Drafts are scoped to the project and surface. The Video Studio agent, model, and skills use the existing project settings. Video Studio and NLE retain a draft during execution and clear the submitted files on a completed run. Failed runs leave the attachments available for retry. Script Studio uses the idea field and AI Draft action. AI Review has a separate attachment draft for the reviewer request.

## Delivery

| Integration | Attachment delivery |
|---|---|
| Codex | Project references for all supported files. Compatible models use App Server local images or CLI image arguments. |
| OpenCode | Project references plus file arguments for supported raster images on a compatible model. |
| Gemini CLI | Project references and headless file mentions for supported project-local raster images with safe relative paths. |
| xKCode | Project references and the installed CLI’s attachment argument for compatible image models. |
| Claude Code and Antigravity | Local project references. The adapter does not advertise direct image input here. |
| Custom CLI | Local project references. Define `attachmentArgs` in the portable adapter manifest for image-capable CLI adapters. |
| Custom JSON-RPC | Local project references. Use the `{attachments}` placeholder as a whole value in a manifest RPC parameter to receive the selected canonical paths as a JSON array. |
| Custom HTTP | Manifest metadata by default. Explicitly set `httpImageInput: true` on an OpenAI-compatible adapter manifest to send eligible raster images as `image_url` parts. The limit is 12 MiB of raw images per request. |
| MCP integrations | The existing project and timeline tool permissions apply. Where an agent uses an adapter above, it receives the same selected references. |
| NLE local planner | Timeline operations only. Choose a configured agent to submit attachments. |

A configured image transport and an image-capable model are both necessary for visual input. Video, audio, source, and document files are normally delivered through authorized local references. The manifest includes the attachment ID, original name, reference, media type, bytes, available media metadata, purpose, and availability. It describes only the current message’s selection.

## Native behavior and limits

FrameBridge requests clipboard contents only when the composer receives a paste action. On Linux, Ctrl+V chooses GTK file references first, then an encoded image, then plain text. A file manager’s plain-text paths do not get added to the prompt when the matching file selection is attached. If WebKitGTK exposes an image directly, FrameBridge can send up to 32 MiB through binary IPC as a fallback. Only native Tauri external file-drop events can import file-manager drops. Their receiving coordinates are checked against the composer. Existing editor controls retain their internal drag behavior.

The default limit is 24 attachments per message and 16 GiB per source file. Set `FRAMEBRIDGE_ATTACHMENT_MAX_BYTES` to change the per-file limit or `FRAMEBRIDGE_ATTACHMENT_CONTEXT_BYTES` to change the 32 KiB manifest limit. The selected provider may have lower image limits. FFmpeg and ffprobe provide bounded preview generation and media metadata. SVG, HTML, PDF and source files use file cards. The composer does not embed or execute their contents.

## Verification commands

- `pnpm test`
- `source scripts/build-env.sh && cargo test --offline --manifest-path src-tauri/Cargo.toml`
- `/usr/bin/python3 scripts/verify-native-attachments.py /path/to/binary /tmp/new-evidence-dir`
- Add `--codex /path/to/codex` to check a randomized image through an authenticated Codex account. The default test uses a disposable local CLI fixture and verifies the manifest’s actual files on disk.
- Add `--stress` for native large-file import, draft removal, and cancellation.
- Add `--generate hyperframes` or `--generate raea` with Codex to verify the attached image in a rendered frame. Add `--nle` with Codex to test linked media and a confirmed timeline edit. Add `--script-studio` to check that the agent can read a document dropped into Script Studio.

See the [1.3.1 verification report](verification/v1.3.1/README.md) for package results and coverage.

The desktop harness uses an isolated Xephyr display, temporary XDG roots, real GTK clipboard ownership, real key events and the Nemo file manager. It saves screenshots and per-scenario results. With `FRAMEBRIDGE_BENCH_RAF=1`, FrameBridge records frame timing during the first attachment interaction in a sampling window. CPU and PSS in the harness are process-tree samples, and scenario latency includes automation and verification time.

Transport references are available in [Tauri configuration](https://v2.tauri.app/reference/config/), [GTK clipboard documentation](https://docs.gtk.org/gtk3/class.Clipboard.html), [OpenCode CLI documentation](https://opencode.ai/docs/cli/commands/), and [Gemini CLI file references](https://google-gemini.github.io/gemini-cli/docs/cli/commands.html#at-commands-).
