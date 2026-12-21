# FrameBridge Studio NLE — Media Engine & Capabilities

## 1. Probed Linux Runtime Capabilities (2026-12-21)

- **FFmpeg / FFprobe**: `6.1.1-3ubuntu5`
- **Software video encoders**: `libx264`, `libx265`, `libvpx-vp9`, `libsvtav1`, `libaom-av1`, `prores_ks`
- **Hardware encoder candidates**: `h264_nvenc`, `hevc_nvenc`, `av1_nvenc`, `h264_vaapi`, `hevc_vaapi` (probed at runtime with a tiny 1-frame encode test; automatically falls back to software if unavailable or driver refuses)
- **Audio encoders**: `aac`, `libmp3lame`, `libopus`, `flac`, `pcm_s16le`
- **Subtitle/Text engine**: `libass`, `libfreetype`, `libharfbuzz`, `libfontconfig` (full Vietnamese UTF-8 shaping with Noto Sans / DejaVu Sans fallback)
- **Audio filters**: `librubberband`, `loudnorm`, `ebur128`, `afftdn`, `acompressor`, `sidechaincompress`, `silencedetect`
- **GPU observed**: NVIDIA GeForce RTX 3050 Ti Laptop GPU + `/dev/dri/renderD128`
- **WebKitGTK**: `2.52.6` (does NOT assume WebCodecs or WebGPU support)

## 2. Preview Pipeline

- **Lazy `NleMediaTransport`**: Bound to `127.0.0.1:0` with a random UUID capability path prefix, strict `Host` header check, canonicalized authorized path verification (registered NLE assets + managed project media + NLE caches only), HTTP `206` byte-range streaming, `Access-Control-Allow-Origin: *`, and `Cross-Origin-Resource-Policy: cross-origin` so Canvas 2D / WebGL2 `drawImage` never taints.
- **Bounded `<video>` / `<audio>` / `<img>` element pool**: Never stores full decoded videos in JS memory and never sends raw video frames across Tauri IPC.
- **Canvas 2D Compositor (+ optional WebGL2 shader pass)**: Composites multi-track layers, transforms, crops, flips, blend modes, masks, color grades, LUTs, effects, transitions, subtitles, and vector graphics in real time.
- **Preview Quality**: `Full` (1.0x), `Half` (0.5x), `Quarter` (0.25x) canvas backing resolution for smooth playback on ordinary Linux hardware.
- **Web Audio Mixer**: Multi-track `GainNode`, `StereoPannerNode`, 3-band `BiquadFilterNode` EQ, `DynamicsCompressorNode`, fades, mute/solo, and master `AnalyserNode` VU meters.

## 3. Export Pipeline (Single FFmpeg Invocation)

- Compiles the entire timeline into a single FFmpeg `filter_complex` graph — never spawning one FFmpeg process per frame.
- Styled text clips and subtitle tracks compile into an ASS v4+ file (`libass`) so Vietnamese diacritics render identically in export with crisp stroke, shadow, box background, and animations.
- Every render writes into a private `.staging-<job_id>` directory, emits real-time progress via `-progress pipe:1` (`nle:render-progress`), validates the output with `ffprobe`, and atomically renames into the final destination path only after verification succeeds.
- Cancellation sends immediate kill, waits cleanly, deletes staging files, and never publishes partial outputs.

## 4. Proxy & Cache Management

- Reproducible caches live strictly under `<cache_dir>/framebridge-rust-studio/video-editor/`:
  - `thumbnails/` — JPEG thumbnails & filmstrips
  - `waveforms/` — JSON peak arrays
  - `previews/` — temporary preview artifacts & ASS scratch files
  - `proxies/` — fast-seek H.264 540p/720p (`keyint=15`) proxies & reversed clips
- Bounded LRU eviction respects the configured disk quota and never touches original source media.
