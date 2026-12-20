# FrameBridge Studio Architecture

FrameBridge Studio is a Tauri 2 Linux application. The React and TypeScript production shell runs in a single WebKitGTK webview. Rust owns the SQLite database, the credential store, registered project directories, rendering adapters, agent subprocesses and PTY sessions.

## Application boundaries

| Area | Implementation |
| --- | --- |
| Startup and settings | `src/App.tsx` loads the persisted layout and essential project data. Script Studio, Production Hub, Settings, Agent Manager and the terminal load on demand. Preferences retain their existing SQLite key with default values for newly added fields. |
| UI and themes | `src/styles/tokens.css` defines surface and interaction roles for both themes. The OS theme and reduced-motion preference apply through CSS and the existing layout preferences. The English and Vietnamese dictionaries share a checked key set. |
| Agent conversations | Rust dispatches discovered or configured adapters. The frontend groups incremental events by message and applies each group once per animation frame under normal load. The displayed execution log retains the most recent 150 lines per streamed message. Session history continues to live in SQLite. |
| Preview and timeline | Image assets and posters use the registered project-path checks in the `fbmedia` protocol. Native WebKitGTK video and audio use a Rust loopback HTTP server with the same canonical path checks, a per-process access token, and byte ranges. The preview displays live, draft and final modes based on the current source. Project data and preview probes use request ownership so late results cannot overwrite a newer selection. |
| Media work | Asset enumeration, probe and waveform reads and timeline construction execute on blocking workers off the webview command path. Waveform decoding streams mono PCM from FFmpeg into bounded peak buckets, retaining up to 48 waveform results in memory and invalidating by file identity, size and modification time. |
| Terminal | `portable-pty` owns real shells. A bounded 128 KiB read queue applies backpressure, and the backend batches outbound bytes. xterm.js retains 1,500 lines of scrollback and stays mounted while the drawer is collapsed. Closing a tab tears down the terminal and its native PTY. |
| Rendering | The renderer returns a cancellable job ID immediately. Each job writes to a private staging directory and publishes a unique MP4 only after FFprobe confirms a video stream. |
| Persistence and isolation | The `framebridge-rust-studio` XDG directories retain the existing SQLite schema, project roots and credentials. Packaged launchers use the independent `framebridge-rust-studio` executable. Installed engine studios remain separate. |

## Call flow

```mermaid
flowchart LR
  UI["React workspaces"] -->|"Tauri commands"| Rust["Rust commands"]
  Rust --> DB["SQLite and credential store"]
  Rust --> Workers["Media workers"]
  Workers --> FFmpeg["FFmpeg and FFprobe"]
  Rust --> Adapters["Engine and agent adapters"]
  Rust --> PTY["Native PTY sessions"]
  PTY -->|"Batched bytes"| UI
  Adapters -->|"Project and render events"| UI
  UI -->|"Range requests"| Media["Private loopback media server"]
  Media --> Files["Authorized project media"]
```

## Release validation

Run `pnpm test` and `pnpm build`. For Rust tests, load the local build sysroot if needed, then run `cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets`. Use the [Linux benchmark script](../scripts/benchmark-linux.py) on a running X11 desktop for window mapping, process-tree memory and a native screenshot. Timings in that script distinguish the window manager's first mapped-window observation from Rust initialization and settled WebKit frame callbacks.
