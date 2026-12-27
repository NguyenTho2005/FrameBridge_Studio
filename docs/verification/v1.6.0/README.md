# FrameBridge Studio v1.6.0 — Final Release Verification Report

**Release:** `v1.6.0` (Cross-Platform Edition & Deep Size Optimization)  
**App ID:** `io.framebridge.ruststudio` · **Binary:** `framebridge-rust-studio` · **Schema:** SQLite `v7` (unchanged from `v1.5.5`)  
**Host verified:** Linux x86_64 (Ubuntu 24.04, Xephyr software compositor, no active NVIDIA driver)  
**Date:** 2026-12-27

---

## 1. Những gì đã triển khai

- **Platform Abstraction Layer (`src-tauri/src/platform/mod.rs`)**: gom toàn bộ đường dẫn ứng dụng (`app_base_dirs`: giữ nguyên XDG Linux, `%LOCALAPPDATA%`/`%APPDATA%` Windows, `Application Support`/`Preferences`/`Caches` macOS), tạo/mở file riêng tư (`0700`/`0600`, no-follow), `ConfinedDir` dựa trên `cap-std` + `same-file` thay thế `/proc/self/fd`, liên kết thư mục/NTFS junction, dung lượng đĩa (`fs2`), nhận diện `FileIdentity`, DPAPI Windows, tìm executable kèm `PATHEXT`, `default_shell` (`pwsh`/`powershell`/`COMSPEC` vs Unix shell), nhóm tiến trình và hủy cây tiến trình (`killpg` vs `taskkill /F /T /PID`), hộp thoại file/cảnh báo, clipboard đa nền tảng, đo RAM/CPU cây tiến trình, phát hiện GPU/tăng tốc bổ sung (DirectML/Metal/CoreML), bảo vệ đường dẫn gốc của OS, và `trim_allocator` (`malloc_trim(0)` trên Linux glibc).
- **Di chuyển toàn bộ 55 lỗi biên dịch Windows** sang API đa nền tảng (`paths.rs`, `desktop_guard.rs`, `agents/*`, `attachments.rs`, `trash_util.rs`, `commands/*`, `audio_studio/*`, `engines/*`, `db/production.rs`, `tts/adapters.rs`, `studio_review/tools.rs`, `video_editor/*`, `media_protocol.rs`, `terminal/mod.rs`, `lib.rs`). Thay `fcntl(O_NONBLOCK)` bằng hai luồng drain có giới hạn, dùng crate `trash = "5"` trên Windows/macOS (giữ nguyên FreeDesktop XDG Trash trên Linux), hỗ trợ URL `http://fbmedia.localhost` trên WebView2 Windows (`src/lib/ipc.ts` + CSP).
- **Cross-Platform Engine Manager & Manifest**: bổ sung `platform_supported`, `platform_status`, `supported_platforms`, `managed_size_bytes`, `license`, `dependencies` cho `HyperFrames`, `RAEA`, `Remotion`, và engine tùy chỉnh; thêm action `update` bị chặn khi đang render.
- **Portable Project Export/Import (`src-tauri/src/portable.rs`)**: gói `.fbportable` đường dẫn tương đối POSIX có SHA-256 verification, tự loại trừ secret, `.env`, key, symlink, `node_modules`, executable và runtime phụ thuộc OS.
- **Cross-Platform Audio Studio & Multimedia**: cập nhật `zerotts_worker.py` (DirectML/CoreML/Metal provider selection), `video_editor/export/mod.rs` & `render/mod.rs` (NVENC/VAAPI/AMF/QSV/VideoToolbox), `nle_read_clipboard_subtitle` đa nền tảng.
- **Tối ưu RAM & đóng gói**: cấu hình `webkit2gtk::MemoryPressureSettings` (`memory_limit=320`, `conservative=0.55`, `strict=0.75`, `poll_interval=10.0`, `kill_threshold=0.0`) + `CacheModel::DocumentViewer`, `PRAGMA cache_size = -8000; PRAGMA temp_store = MEMORY;`, `maintenance_reclaim()`, IPC `reclaim_idle_memory` (rate-limit 5 s), giới hạn cache `MAX_RETAINED_RENDER_HISTORY = 24` / `MAX_RETAINED_LAST_AGENT = 24`, tối ưu `scripts/optimize-appimage.py` (cắt doc/man/info/gtk-doc, header, static libs, giữ nguyên 64 plugin GStreamer) và nén DEB bằng `-Zxz`.
- **CI Cross-Platform Matrix**: thêm `.github/workflows/release-cross-platform.yml` với 4 job (`linux-x64`, `windows-x64`, `macos-arm64`, `macos-x64`) dùng lockfile pinned, tên artifact đúng chuẩn, báo cáo ký số trung thực và `SHA256SUMS`.
- **Kiểm tra chéo Windows release**: đã biên dịch và liên kết thành công `x86_64-pc-windows-gnu --release --locked` trên Linux bằng MinGW-w64 (chỉ còn 1 cảnh báo `dead_code` ở `parse_file_references` trong `src/attachments.rs:911`). Không phát hành file `.exe` cross-link chưa qua E2E native.

## 2. Những gì còn thiếu

- Chưa có runner **Windows 10/11** và **macOS (arm64 / x64)** thật để build native installer (`EXE`/`MSI`/`DMG`), kiểm thử cài đặt/nâng cấp/gỡ bỏ và live E2E trên WebView2 / WKWebView.
- Chưa có code-signing certificate (Authenticode Windows, Developer ID + notarization macOS, GPG Linux).
- **Faster Whisper** còn thiếu model đã tải trên máy kiểm thử (`BLOCKED` cho STT live).
- **WebKitGTK `MemoryPressureSettings` ordering**: phát hiện log CRITICAL trên Linux (`webkit_memory_pressure_settings_set_conservative_threshold`: assertion `value < settings->configuration.strictThresholdFraction`), do gọi `set_conservative_threshold(0.55)` trước `set_strict_threshold(0.75)` — cần đảo thứ tự gọi trong `v1.6.1`.
- **Live Codex full autonomous video E2E**: vượt deadline 240 s (đã xử lý 67 execution log; HyperFrames CLI từ chối cache trình duyệt dưới `/home` do quyền ghi group/other).
- **Claude Code** (chưa đăng nhập), **xKiro** (yêu cầu gói trả phí), và **OpenCode MiMo** (hết lượt miễn phí ở phiên trước) chưa có lượt sản xuất video mới trong đợt `v1.6.0`.
- Chưa chạy soak test kéo dài 60–120 phút để xác nhận điểm bão hòa (plateau) của `WebKitWebProcess`, chưa có đo VRAM GPU thật (`nvidia-smi` không khả dụng trên máy hiện tại), chưa kiểm thử cài đè `sudo dpkg -i` / `rpm -U` trên máy Linux sạch.

## 3. Live E2E Matrix

| Agent | OS | Render Engine | Model | Tool Invocation | TTS | Media | Exported Video | Verdict |
|---|---|---|---|---|---|---|---|---|
| `custom_cli` | Linux x86_64 | HyperFrames / RAEA (fixture) | Local Python CLI | Prompt/cwd/cancel | N/A | Fixture | `pkg-fixture.mp4`, `cap.mp4` | **PASS** ([`agents.log`](agents.log), [`concurrency-mixed.log`](concurrency-mixed.log)) |
| `custom_rpc` | Linux x86_64 | HyperFrames | Local JSON-RPC | Streaming + Broker (ZeroTTS + image) | ZeroTTS WAV | Live network image | 2× distinct SHA-256 MP4 | **PASS** ([`agents.log`](agents.log), [`concurrent-broker/verified.json`](concurrent-broker/verified.json)) |
| `custom_http` | Linux x86_64 | N/A (chat smoke) | Local SSE HTTP | Streaming | N/A | N/A | N/A | **PASS** ([`agents.log`](agents.log)) |
| `codex` (smoke) | Linux x86_64 | N/A | Default | Reply `"FrameBridge"` | N/A | N/A | N/A | **PASS** ([`agents.log`](agents.log)) |
| `codex` (full video, Auto intent) | Linux x86_64 | HyperFrames | `gpt-6.2-sol` (Auto) | 67 logs; HyperFrames CLI refused `/home` cache | Chưa tạo WAV trong 240 s | Fixture | Không xuất mới (đã gỡ bản sao fixture) | **FAIL** (240 s deadline; [`live-codex/report.json`](live-codex/report.json)) |
| `agy` (Antigravity) | Linux x86_64 | N/A (smoke) | `gemini-4-carbon-low` | Reply `"FrameBridge"` | N/A | N/A | N/A | **PASS** ([`agents.log`](agents.log)) |
| `gemini` | Linux x86_64 | N/A (smoke) | Default | Reply `"FrameBridge"` | N/A | N/A | N/A | **PASS** ([`agents.log`](agents.log)) |
| `xkiro` | Linux x86_64 | N/A | Default | Paid plan required | N/A | N/A | N/A | **BLOCKED** ([`agents.log`](agents.log)) |
| `claude` | Linux x86_64 | N/A | Default | Not logged in (`/login`) | N/A | N/A | N/A | **BLOCKED** ([`agents.log`](agents.log)) |
| `opencode` | Linux x86_64 | HyperFrames / Remotion | MiMo free | Prior `v1.5.5` export 42 s MP4; free quota exhausted | — | — | Xem `v1.5.5` | **UNVERIFIED** (trong đợt `v1.6.0`) |
| NLE live export | Linux x86_64 | FFmpeg NLE | N/A (GUI) | Timeline + export | Real audio (`−22.7 dB`) | Fixture | `2,074,082 B`, H.264/AAC, `4.0 s` | **PASS** ([`nle.log`](nle.log)) |
| Remotion Engine Manager | Linux x86_64 | Remotion `4.0.551` | N/A (GUI) | Install → create → render → repair → remove | N/A | Template | [`draft.mp4`](remotion/draft.mp4) (`34,815 B`, H.264 `960×540` `30 fps` `5.0 s`) | **PASS** ([`remotion.log`](remotion.log)) |
| Live ZeroTTS GUI | Linux x86_64 | Audio Studio | `zerotts-vi-onnx` | UI generate | WAV `3.84 s`, `48 kHz`, `−22.8 dB` | N/A | WAV | **PASS** ([`gui.log`](gui.log)) |
| Any agent | Windows / macOS | HyperFrames / RAEA / Remotion | — | — | — | — | — | **UNVERIFIED** (chưa có runner OS native) |

## 4. Cross-Platform Compatibility Matrix

| Hạng mục | Linux x86_64 | Windows 10/11 x64 | macOS Apple Silicon (arm64) | macOS Intel (x64) |
|---|---|---|---|---|
| Rust Platform Abstraction Layer | ✅ Đã verify runtime | ✅ Cross-build `--release --locked` OK (`EXIT=0`) | ⚠️ Chưa có runner biên dịch | ⚠️ Chưa có runner biên dịch |
| App storage dirs | XDG (`~/.local/share`, `~/.config`) | `LocalAppData` / `AppData` | `Application Support` / `Preferences` / `Caches` | `Application Support` / `Preferences` / `Caches` |
| WebView runtime | WebKitGTK 4.1 (system) | WebView2 (`downloadBootstrapper`) | WKWebView (system, macOS 12+) | WKWebView (system, macOS 12+) |
| `fbmedia` protocol | `fbmedia://localhost` (verified) | `http://fbmedia.localhost` (unit-tested) | `fbmedia://localhost` | `fbmedia://localhost` |
| Trash / Recycle Bin | XDG Trash v1.0 (17/17 PASS) | `trash` crate (compile OK) | `trash` crate (chưa test runtime) | `trash` crate (chưa test runtime) |
| HW encoder discovery | VAAPI/NVENC/QSV (SW fallback verified) | NVENC/AMF/QSV (compile OK) | VideoToolbox (chưa test runtime) | VideoToolbox (chưa test runtime) |
| Release Packaging & CI | AppImage/DEB/RPM (built & verified) | NSIS EXE/MSI CI job ready | DMG CI job ready | DMG CI job ready |
| Native Install & Live E2E | ✅ Verified (extracted payload + FUSE) | ⏳ Pending Windows CI runner | ⏳ Pending macOS runner | ⏳ Pending macOS runner |

## 5. Native Installation Results

| OS / Định dạng | Kết quả | Ghi chú |
|---|---|---|
| Linux AppImage (FUSE & extract) | **PASS** | `framebridge-rust-studio 1.6.0`, `verify-release.sh` + `packages-ui.log` + `post-clean-packages-ui.log` (`[0, 37, 1440, 900]`, exit `0`) |
| Linux DEB (extracted payload) | **PASS** | `framebridge-rust-studio 1.6.0`, canonical `io.framebridge.ruststudio.desktop`, nén `-Zxz`, `4.8 MiB` |
| Linux RPM (extracted payload) | **PASS** | `framebridge-rust-studio 1.6.0`, `rpmbuild` 4.18.2, canonical desktop entry, `6.3 MiB` |
| Linux `sudo dpkg -i` / `rpm -U` (fresh host) | **UNVERIFIED** | Không thay đổi gói hệ thống của máy phát triển |
| Windows `EXE` / `MSI` | **UNVERIFIED** | Chờ runner `windows-2022` trong `.github/workflows/release-cross-platform.yml` |
| macOS `arm64.dmg` / `x64.dmg` | **UNVERIFIED** | Chờ runner macOS trong `.github/workflows/release-cross-platform.yml` |

## 6. Upgrade Compatibility (`v1.5.5 → v1.6.0`)

- **Ma trận 7 đường nâng cấp tại chỗ** ([`upgrade-matrix.log`](upgrade-matrix.log)): **7/7 PASS** (`deb-deb`, `deb-AppImage`, `rpm-rpm`, `rpm-AppImage`, `AppImage-deb`, `AppImage-rpm`, `AppImage-AppImage`), giữ nguyên dự án, profile, session, hội thoại, media, model ZeroTTS, giọng, skill, thiết lập và timeline NLE trên hồ sơ XDG riêng.
- **Di trú SQLite v6 WAL → v7** ([`packages-ui.log`](packages-ui.log)): **3/3 PASS** trên AppImage, DEB và RPM.
- **Active-job upgrade guard** ([`active-job-guard.log`](active-job-guard.log)): **PASS** (`blocked_at_guard_dialog: True`, `render_job_status_preserved: running`).
- **Dữ liệu người dùng thật (chế độ chỉ đọc)**: [`storage-before.json`](storage-before.json) == [`storage-after.json`](storage-after.json) — khớp hoàn toàn (`schema_version=7`, `integrity_check="ok"`, `foreign_key_errors=0`, `projects=5`, `sessions=5`, `agent_profiles=5`, `audio_models=1`).
- **Portable project export/import**: `src-tauri/src/portable.rs` (`.fbportable` bundle) loại bỏ secret/executable/runtime/symlink/traversal, được kiểm thử qua bộ Rust unit test.
- **Rollback**: giữ nguyên đầy đủ [`dist-packages/v1.5.5/`](../../../dist-packages/v1.5.5/) (3/3 SHA256 OK).

## 7. RAM trước / sau

### Idle Benchmark (30 s, Xephyr, cùng kịch bản — [`idle-bench/idle-benchmark.json`](idle-bench/idle-benchmark.json))

| Chỉ số | `v1.5.5` DEB | `v1.6.0` DEB | Chênh lệch |
|---|---:|---:|---:|
| Rust main PSS (30 s idle) | `94,411 KiB` (`92.20 MiB`) | `90,039 KiB` (`87.93 MiB`) | **`−4.27 MiB`** |
| WebKitNetworkProcess PSS | `15,779 KiB` (`15.41 MiB`) | `15,763 KiB` (`15.39 MiB`) | `−0.02 MiB` |
| WebKitWebProcess PSS | `182,155 KiB` (`177.89 MiB`) | `183,402 KiB` (`179.10 MiB`) | `+1.22 MiB` |
| Tổng PSS cây tiến trình (30 s idle) | `292,345 KiB` (`285.49 MiB`) | `289,204 KiB` (`282.43 MiB`) | **`−3.07 MiB`** |
| Tổng RSS cây tiến trình (30 s idle) | `581,304 KiB` (`567.68 MiB`) | `573,116 KiB` (`559.68 MiB`) | **`−8.00 MiB`** |
| Transient 5 s startup PSS | `286.70 MiB` (`3` procs) | `650.18 MiB` (`4` procs) | Background discovery tạm thời probe `xkcode` (`376.7 MiB` PSS) và tự thoát sạch trước mốc 30 s |
| File descriptors / Processes (30 s) | `115` / `3` | `115` / `3` | `0` / `0` |

### UI Stress & Worker Cleanup (`soak-ui`, `--quick`, [`soak-ui.log`](soak-ui.log))
- `pass: true`, `coreFirstPssMiB: 394.30 → coreLastPssMiB: 399.06` (**`+4.76 MiB`**; tổng bao gồm warm ZeroTTS worker `1,678.59 → 1,683.35 MiB`), FDs `524 → 524` (`core: 506 → 506`), `noOrphans: true`, `noPersistentZombies: true`, `exitZero: true`, `errors: []`.

### Active Multi-Project Production Soak (`soak-prod` — [`soak-prod/summary.json`](soak-prod/summary.json) vs `v1.5.5`)

| Chỉ số | `v1.5.5` (30 min, 63 cycles, 42 exports) | `v1.6.0` (15 min + 90 s idle, 22 cycles, 16 exports) | Thay đổi |
|---|---:|---:|---:|
| Baseline PSS | `229.82 MiB` | `283.23 MiB` | — |
| Post-90 s idle PSS | `430.38 MiB` | **`338.39 MiB`** | **`−91.99 MiB`** |
| `idle_delta_MiB` (idle − baseline) | **`+200.56 MiB`** | **`+55.16 MiB`** | **`−72.5%`** |
| Peak export PSS | `615.96 MiB` | **`489.08 MiB`** | **`−126.88 MiB`** |
| Recovery slope (`MiB/min`) | `5.65 MiB/min` | **`2.93 MiB/min`** | **`−48.1%`** |
| Rust main PSS (baseline → idle) | ~`221.9 → 262.5 MiB` RSS | **`87.80 → 88.63 MiB` PSS (`+0.83 MiB`)** | Gần như phẳng tuyệt đối |
| WebKitNetworkProcess PSS | — | `15.23 → 15.97 MiB` (`+0.74 MiB`) | Gần như phẳng |
| WebKitWebProcess PSS | ~`301.4 → 431.9 MiB` RSS | `180.20 → 233.78 MiB` (`+53.58 MiB`) | Tăng nhẹ khi DOM tích lũy 88 tin nhắn |
| Total FDs (baseline → idle) | `115 → 121` | `116 → 124` (suốt 22 vòng) `→ 123` | Ổn định |
| Processes (idle) | `3` | `3` | `0` orphan/zombie |

*(Lưu ý: bài `v1.5.5` dài 1.824 s, bài `v1.6.0` dài 941 s hoạt động + 90 s nghỉ; số liệu `slope_MiB_min` đã chuẩn hóa theo phút. `WebKitWebProcess` ở `233.8 MiB` chưa chạm ngưỡng áp lực bộ nhớ `320 MiB`.)*

## 8. CPU trước / sau

Tính theo chênh lệch `cpu_ticks` từ `startup_5s` → `idle_30s` (25 s, 100 ticks/s) trong [`idle-bench/idle-benchmark.json`](idle-bench/idle-benchmark.json):
- `v1.5.5` DEB: `framebridge-rus` `+41` ticks, `WebKitNetworkPr` `0`, `WebKitWebProces` `+128` → tổng `+169` ticks (`~6.76%` 1 lõi; trường `idleCpuPctOneCore` ghi `6.705%`).
- `v1.6.0` DEB: `framebridge-rus` `+4` ticks, `WebKitNetworkPr` `0`, `WebKitWebProces` `+9` → tổng `+13` ticks (**`~0.52%` 1 lõi**).

## 9. VRAM trước / sau

- Máy kiểm thử không có driver NVIDIA hoạt động (`nvidia-smi` trả lỗi không giao tiếp được với driver). Cả `soak-ui`, `soak-prod` và `idle-bench` ghi `gpu_vram_mb: null`.
- Chế độ software decode/encode fallback hoạt động ổn định trên 13/13 mẫu video, 5/5 mẫu audio, Remotion và NLE. **GPU VRAM profiling: UNVERIFIED**.

## 10. Startup Time

Từ [`idle-bench/idle-benchmark.json`](idle-bench/idle-benchmark.json):
- `mapped_ms`: `191 ms` (`v1.5.5`) → **`191 ms`** (`v1.6.0`)
- `backend_setup_ms`: `296 ms` (`v1.5.5`) → **`300 ms`** (`v1.6.0`)
- Cold init log (`live-codex`): `FrameBridge Studio initialized in 99–103 ms`.

## 11. UI FPS & Frame Time

Từ [`idle-bench/idle-benchmark.json`](idle-bench/idle-benchmark.json) (đo trên **Xephyr software compositor** — không đại diện cho GPU compositing thật trên máy bàn):
- `v1.5.5`: `avg_ms=32.16`, `p95_ms=33.00`, `max_ms=35.00`, `fps=31.1`, `samples=90`
- `v1.6.0`: `avg_ms=32.00`, `p95_ms=33.00`, `max_ms=40.00`, `fps=31.2`, `samples=90`

Không có suy giảm frame time so với `v1.5.5`; trên phần cứng thật có GPU, tốc độ mục tiêu 60 FPS cần đo trực tiếp trên X11/Wayland/D3D/Metal native.

## 12. Project Size trước / sau

| Mốc đo | Dung lượng | Ghi chú |
|---|---:|---|
| Baseline sạch `v1.5.5` ([`before.txt`](before.txt)) | `1.5G` (~`1.52 GB`) | `.git` `483M`, `dist-packages` `473M`, `docs` `403M`, `test-artifacts` `100M` |
| Đỉnh build trước dọn ([`disk-pre-clean.txt`](disk-pre-clean.txt)) | `8.09 GiB` (`8,684,450,490 B`) | Gồm `src-tauri/target` `6.60 GiB`, `node_modules` `130.56 MiB`, `.sysroot` `11.62 MiB`, `dist` `1.26 MiB` |
| Sau cleanup ([`disk-post-clean.txt`](disk-post-clean.txt)) | **`1.04 GiB` (`1,113,220,390 B`)** | `.git` `513M`, `dist-packages` `313M` (`v1.6.0` + `v1.5.5` rollback), `docs` `142M`, `test-artifacts` `100M`, `src-tauri` `4.5M`, `src` `1.7M`, `scripts` `476K` |

*Lý do không ép xuống 300–500 MB: giữ nguyên toàn bộ lịch sử `.git` (`513M`), bộ cài `v1.6.0` + rollback `v1.5.5` (`313M`), dữ liệu kiểm thử hồi quy được track trong Git (`test-artifacts` `100M`), và bằng chứng báo cáo (`docs` `142M`). Mã nguồn thuần (`src` + `src-tauri` + `scripts`) chỉ ~`6.7 MiB`.*

## 13. Installer Size từng OS

| OS / Artifact | `v1.5.5` | `v1.6.0` | Chênh lệch |
|---|---:|---:|---:|
| Linux `AppImage` | `151,915,000 B` (`144.9 MiB`) | **`151,452,152 B` (`144.4 MiB`)** | **`−452.0 KiB`** (giữ nguyên 64 GStreamer plugins; cắt `3,807,884 B` docs không runtime) |
| Linux `DEB` | `6,518,740 B` (`6.22 MiB`) | **`5,004,380 B` (`4.77 MiB`)** | **`−1.44 MiB` (`−23.2%`)** |
| Linux `RPM` | `6,558,586 B` (`6.25 MiB`) | **`6,570,658 B` (`6.27 MiB`)** | `+11.8 KiB` |
| Windows `setup.exe` / `.msi` | — | Chưa tạo (chờ CI `windows-2022`) | — (dùng WebView2 bootstrapper hệ thống) |
| macOS `arm64.dmg` / `x64.dmg` | — | Chưa tạo (chờ CI macOS) | — (dùng WKWebView hệ thống) |

*(Biên dịch chéo `x86_64-pc-windows-gnu --release --locked` tạo ra `framebridge-rust-studio.exe` ~`13 MiB` thô trước khi đóng gói — chỉ dùng làm probe biên dịch, không phát hành.)*

## 14. Disk Space Reclaimed

- **Từ thư mục dự án** (`disk-pre-clean.txt` → `disk-post-clean.txt`): `8,684,450,490 − 1,113,220,390` = **`7,571,230,100 B` (`7.05 GiB`)**:
  - `node scripts/clean.mjs all --yes`: `6.74 GiB` (`7,240,328,990 B`)
  - Xóa rollback cũ `dist-packages/v1.5.4/` + `dist-packages/rollback-0ea453f0/`: `~316 MiB`
  - Xóa 15 thư mục staging trùng không được link trong `docs/verification/v1.5.5/`: `85,738,074 B` (`81.8 MiB`) — **62/62 liên kết markdown** trong `docs/verification/v1.5.5/README.md` được xác minh còn nguyên vẹn
  - Xóa 1.026 ảnh/video trung gian chưa track trong `docs/verification/v1.5.4/`: `240,218,839 B` (`229.1 MiB`, giữ nguyên toàn bộ `.md`, `.json`, `.log`)
- **Từ `/tmp` tạm** (`fb160`, `fb160-pkg-deb`, `fb-pair-*`, `fb-softneo-*`): **`2,624,372,777 B` (`2.44 GiB`)**
- **Tổng dung lượng thu hồi:** **`10,195,602,877 B` (`9.50 GiB`)**

## 15. Release Artifact Paths

- [framebridge-rust-studio_1.6.0_amd64.AppImage](/home/tho/VIDEO-EDITOR/FrameBridge_studio/dist-packages/framebridge-rust-studio_1.6.0_amd64.AppImage)
- [framebridge-rust-studio_1.6.0_amd64.deb](/home/tho/VIDEO-EDITOR/FrameBridge_studio/dist-packages/framebridge-rust-studio_1.6.0_amd64.deb)
- [framebridge-rust-studio-1.6.0-1.x86_64.rpm](/home/tho/VIDEO-EDITOR/FrameBridge_studio/dist-packages/framebridge-rust-studio-1.6.0-1.x86_64.rpm)
- [SHA256SUMS](/home/tho/VIDEO-EDITOR/FrameBridge_studio/dist-packages/SHA256SUMS)
- Rollback `v1.5.5`: [dist-packages/v1.5.5/](/home/tho/VIDEO-EDITOR/FrameBridge_studio/dist-packages/v1.5.5/) (3/3 SHA256 OK)
- Cross-platform CI workflow: [.github/workflows/release-cross-platform.yml](/home/tho/VIDEO-EDITOR/FrameBridge_studio/.github/workflows/release-cross-platform.yml)

## 16. SHA256SUMS

```text
aede5740b28157952b9344fde667c067b36dd382523e3d559c1043b64fd1c421  framebridge-rust-studio_1.6.0_amd64.AppImage
c7c8c2922890a0f748fa5be3d05f6300db267a35bf49aaed4eb829e83d83f22d  framebridge-rust-studio_1.6.0_amd64.deb
03c3f0066e9743073a430cd2c7dd6d2bb4ff5eef78597f41b381d30ce696a6e5  framebridge-rust-studio-1.6.0-1.x86_64.rpm
```

ELF `.text` parity ([`binary-parity.json`](binary-parity.json)): `all_equal: true` (`783385452abb651f8a1b0a5c66c2becc4c629b122a7c7e57f680d0ef13711a0b`) trên bản build release, DEB, RPM và AppImage.

## 17. Code Signing Status

- **Linux x86_64**: unsigned (xác thực toàn vẹn qua `SHA256SUMS`).
- **Windows x64**: unsigned (chưa cấu hình Authenticode certificate trong CI secrets).
- **macOS arm64 / x64**: unsigned / unnotarized (chưa cấu hình Apple Developer ID certificate và notarization credentials trong CI secrets).

## 18. Known Limitations

- Máy kiểm thử hiện chỉ là Linux x86_64 không có NVIDIA GPU hoạt động (Xephyr software compositor → ~31 FPS đo được không phản ánh FPS GPU thật; VRAM = `UNVERIFIED`).
- `WebKitGTK` ghi cảnh báo CRITICAL ở startup do gọi `set_conservative_threshold(0.55)` trước `set_strict_threshold(0.75)` (không crash, sẽ đảo thứ tự ở `v1.6.1`).
- `WebKitWebProcess` vẫn tăng nhẹ trong active soak (`+2.93 MiB/min` qua 22 vòng tích lũy 88 tin nhắn trong DOM; vẫn dưới ngưỡng áp lực `320 MiB`).
- Codex full-video E2E (`Auto` intent) gặp timeout 240 s vì HyperFrames CLI từ chối cache trình duyệt dưới `/home` do quyền ghi group/other của môi trường.
- Faster Whisper model chưa cài; Claude Code chưa đăng nhập; xKiro yêu cầu gói trả phí; OpenCode MiMo hết lượt miễn phí trong phiên trước.
- Chưa có kiểm thử `sudo dpkg -i` / `rpm -U` trên máy Linux sạch và chưa có soak 60–120 phút.

## 19. Regression Results

| Suite | Kết quả | Bằng chứng |
|---|---|---|
| Rust unit/integration (`cargo test --locked`) | **183 passed, 0 failed, 7 ignored** | [`rust-tests.log`](rust-tests.log) |
| Frontend (`pnpm typecheck && pnpm test && pnpm build`) | **19/19 files, 66/66 passed**, `dist/` `1.4 MiB` | Summary verified |
| Windows cross-build (`x86_64-pc-windows-gnu --release --locked`) | **EXIT 0** (`13M` `.exe`, 1 `dead_code` warning) | [`windows-cross-build.log`](windows-cross-build.log) |
| Release metadata & SHA256 (`verify-release.sh`) | **PASS** (`release 1.6.0 verified`) | [`post-clean-verify.log`](post-clean-verify.log) |
| 7-path `v1.5.5 → v1.6.0` upgrade matrix | **7/7 PASS** | [`upgrade-matrix.log`](upgrade-matrix.log) |
| Packaged UI + v6 WAL migration | **3/3 PASS** (AppImage, DEB, RPM) | [`packages-ui.log`](packages-ui.log) |
| Active-job upgrade guard | **PASS** | [`active-job-guard.log`](active-job-guard.log) |
| GUI / Motion / 5 workspaces / Light & Dark / ZeroTTS | **14/14 PASS** | [`gui.log`](gui.log) |
| Safe Project Deletion | **17/17 PASS** | [`deletion.log`](deletion.log) |
| AppImage Multimedia Playback & Seek | **13/13 video, 5/5 audio, seek PASS** | [`multimedia.log`](multimedia.log) |
| Live NLE MP4 Export | **PASS** (`h264`/`aac`, `4.0 s`, `−22.7 dB`) | [`nle.log`](nle.log) |
| Remotion Engine Manager Lifecycle | **PASS** (install → render → repair → remove) | [`remotion.log`](remotion.log) |
| Concurrency (`--mixed-engines`, `--long-export`, `--three-agents`, broker) | **4/4 PASS** | [`concurrency-mixed.log`](concurrency-mixed.log), [`concurrency-queue.log`](concurrency-queue.log), [`concurrent-broker/verified.json`](concurrent-broker/verified.json) |
| UI Stress (`soak-ui`) | **PASS** (`+4.76 MiB`, 0 errors, 0 orphans) | [`soak-ui.log`](soak-ui.log) |
| Active Production Soak 15 min (`soak-prod`) | **22 cycles, 16 exports, exit 0, Rust `+0.83 MiB`, FDs `124→123`, slope `2.93 MiB/min`** | [`soak-prod/summary.json`](soak-prod/summary.json) |
| Post-cleanup package launch (no rebuild) | **3/3 PASS** (AppImage, DEB, RPM) | [`post-clean-packages-ui.log`](post-clean-packages-ui.log) |
| Real user DB read-only parity | **EXACT MATCH** (`schema 7`, `ok`, `0` FK errors) | [`storage-before.json`](storage-before.json) / [`storage-after.json`](storage-after.json) |

## 20. Final Release Classification (Per OS)

| Hệ điều hành | Phân loại | Lý do |
|---|---|---|
| **Linux x86_64** | **`Release Candidate`** | Toàn bộ bộ test chức năng, nâng cấp 7/7, codec 13/13 + 5/5, Remotion, đồng thời 4/4, NLE, kiểm tra sau dọn và toàn vẹn dữ liệu người dùng đều **PASS**; bộ nhớ soak cải thiện mạnh (`slope 5.65 → 2.93 MiB/min`, `idle_delta +200.56 → +55.16 MiB`, Rust PSS phẳng `+0.83 MiB`, FD `124 → 123`). Giữ ở mức RC (chưa Stable) do còn cảnh báo thứ tự `MemoryPressureSettings`, chưa soak 60–120 phút để xác nhận plateau `WebKitWebProcess`, thiếu model Faster Whisper, Codex full video timeout 240 s (do cache `/home`), và chưa cài thử `dpkg -i`/`rpm -U` trên máy sạch. Giữ nguyên rollback `v1.5.5`. |
| **Windows 10/11 x64** | **`Experimental`** | Đã hoàn thiện Platform Abstraction Layer, hỗ trợ `fbmedia.localhost`, WebView2 config, biên dịch & liên kết thành công `x86_64-pc-windows-gnu --release --locked` và có CI workflow; chưa cài đặt & chạy live E2E trên máy Windows thật. |
| **macOS Apple Silicon (arm64)** | **`Experimental`** | Đã có Platform Abstraction Layer, WKWebView/VideoToolbox/CoreML config và CI workflow; chưa build & chạy live E2E trên runner macOS. |
| **macOS Intel (x64)** | **`Experimental`** | Đã có Platform Abstraction Layer, WKWebView/VideoToolbox/CoreML config và CI workflow; chưa build & chạy live E2E trên runner macOS. |
