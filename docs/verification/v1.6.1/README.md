# Báo cáo phát hành & kiểm thử FrameBridge Studio v1.6.1

> **Phân loại cuối cùng:**
> - **Linux x86_64 — Release Candidate**. Chưa đạt điều kiện Stable.
> - **Windows 10/11 x64:** **Experimental** *(đã biên dịch chéo `.exe` kèm `tauri/custom-protocol`, chưa có runner Windows thật để kiểm thử EXE/MSI + WebView2 E2E)*
> - **macOS arm64 & x64:** **Experimental** *(đã có workflow CI matrix, chưa có runner macOS thật để kiểm thử DMG + WKWebView E2E)*

- **App ID:** `io.framebridge.ruststudio` (giữ nguyên)
- **Tên thực thi:** `framebridge-rust-studio` (giữ nguyên)
- **SQLite schema:** `v7` (giữ nguyên, tương thích ngược `v6 WAL → v7` kèm sao lưu `pre_v7_*.db`)
- **Trạng thái ký mã:** **Unsigned / Unnotarized** (chưa cấu hình chứng thư ký số)

---

## Kiểm thử bổ sung sau khi sửa quyền OpenCode

Trong lần chạy trước bản sửa, OpenCode dùng shell đọc ngoài dự án. Kết quả công cụ chứa token MCP HyperFrames. Đã dừng tác vụ, xóa dữ liệu phiên OpenCode thử và kiểm tra báo cáo không chứa token đó. Chưa xác định dữ liệu phía nhà cung cấp. Cần đổi token. Không đưa nhật ký thô của phiên này vào repo.

Bản sửa bổ sung chính sách OpenCode 2 từ chối shell và thư mục ngoài dự án, không tự duyệt theo tiêu đề ACP, không nâng quyền một lần lên vĩnh viễn. Đã quan sát hai yêu cầu `external_directory` bị từ chối. Bubblewrap chỉ dùng cho kiểm thử Linux. Chưa xác minh hành vi mọi phiên bản, plugin hay provider. Còn rủi ro nếu agent không thực thi chính sách. Không dùng với dữ liệu nhạy cảm khi chưa kiểm chứng sandbox thực tế.

[OpenCode 2.6.5](open-final/live-opencode.json) với `opencode/deepseek-v4.1-flash-free` hoàn tất lượt tạo video sau 337,16 giây, bao gồm thời gian chờ duyệt. Lượt trước dùng câu lệnh mơ hồ vào chế độ chỉ đọc nên thiếu công cụ tải. Lượt đạt dùng câu lệnh tạo video rõ ràng. Có duyệt từng công cụ, gồm hai lần đọc nguồn và một lần render được duyệt thủ công bên cạnh ba lần trong log tự động. Tìm ảnh, tải ảnh vào dự án, ZeroTTS tiếng Việt, chỉnh composition và xuất [MP4 cuối](open-final/opencode-hyperframes-final.mp4) qua giao diện. Đã giải mã H.264/AAC 640×360 dài 4 giây. Nguồn ảnh Matt Hecht, mã PDM 1.0 do nguồn cung cấp, chưa xác minh độc lập. Không dùng làm bằng chứng cấp phép thương mại.

Bộ cài mới qua [7 đường nâng cấp từ 1.6.0](upgrade-final.log), [multimedia](multimedia-final.log), [hai engine](mixed-final.log), [NLE](nle-final.log) và kiểm tra giao diện 3 gói. Số liệu Windows cross-build, Codex và những bài chỉ chạy trước bản sửa quyền bên dưới là kết quả của bản ứng viên trước. Chưa có bản cài Windows hay macOS.

## Kết quả cuối trên Linux

| Bài kiểm thử | Kết quả |
| --- | --- |
| [500 lượt chuyển workspace](ui-500/soak-report.json) | PASS. 50 lượt chuyển dự án có kiểm tra SQLite, 3 lượt TTS, 3 lượt hủy agent, 2 lượt render và 0 lỗi. PSS tiến trình chính và WebKit tăng 15,68 MiB trong giai đoạn theo dõi cuối. Các lần thao tác nhanh hơn từng bị mất lượt bấm khi chuyển dự án. [Bằng chứng](ui-fast-failure.json) |
| [60 phút idle](idle-final/samples.jsonl) | Chạy đủ 3.600 giây. PSS trung vị từ 205,43 MiB ở phút 5–10 lên 236,33 MiB trong 20 mẫu cuối. Kết thúc với 3 tiến trình và 118 FD. Bài chạy trùng thời gian với tải sản xuất trong một tiến trình ứng dụng riêng. |
| [120 phút sản xuất](production-final.log) | Chạy 7.206 giây, 176 vòng và 118 lượt xuất. Hai agent CLI kiểm thử tách dự án, xuất HyperFrames thật và kiểm tra toàn vẹn SQLite. PSS trung vị qua 10 vòng đầu và cuối tăng từ 244,34 lên 469,32 MiB. WebKitWebProcess tăng từ 159,41 lên 343,09 MiB. PSS đỉnh 943,27 MiB. [Mẫu đo](production-final/samples.jsonl) |
| Phục hồi sau sản xuất | PSS khoảng 466,50 MiB ở giây 30 và 90, 466,47 MiB ở phút 5 và 10. Kết thúc với 3 tiến trình và 127 FD. Mức RAM giữ lại là lý do chưa đạt Stable. |
| Bộ cài | Ubuntu 24.04 và Fedora 44 cài mới, nâng cấp, cài lại và gỡ thành công trong container. Host Linux chạy giao diện từ cả ba gói. [DEB](install-deb.log) · [RPM](install-rpm.log) · [GUI](packages-ui/packages-ui.json) |

Bài 120 phút kiểm tra độ bền của thao tác chuyển dự án, vòng đời agent và thực thi render. Ma trận sản xuất dùng provider trực tuyến, TTS, STT và các engine trong một bài hỗn hợp 120 phút vẫn chưa hoàn tất.

Dọn cache lần cuối giảm dung lượng biểu kiến của workspace từ 7.448.455.535 xuống 1.225.645.035 byte, thu hồi khoảng 5,80 GiB. [Nhật ký dọn](cleanup-final.log) · [Xác minh sau dọn](post-cleanup-final.log).

## 1. Những gì đã triển khai

- **P0-1 — Adaptive Timeout, `BrokerToolWait` & Circuit Breaker** (`src-tauri/src/agents/runner.rs`, `tool_broker.rs`, `adapters/codex_rpc.rs`):
  - `total_duration(None, cfg, production)` luôn ánh xạ về `Adaptive` (`>= 7200s` cho production, `>= 1800s` cho non-prod), loại bỏ timeout cứng `240s`/`300s`.
  - Thêm `BrokerToolWait` tạm dừng bộ đếm idle khi công cụ broker giới hạn thời gian đang chạy (`STT`, `AUDIO`, `MEDIA_DOWNLOAD`, `VALIDATE_COMP`, `INSPECT_PREVIEW`), vẫn giữ `total_deadline`.
  - Thêm circuit breaker theo profile (3 lỗi liên tiếp / 60s → cooldown 30s), tăng handshake Codex `8s → 15s` + retry có jitter, phát sự kiện `Progress` khi streaming.
- **P0-2 — Quản lý cache trình duyệt riêng tư cho HyperFrames** (`src-tauri/src/engines/hyperframes.rs`, `engines/mod.rs`, `commands/engines.rs`):
  - Không bao giờ `chmod` `/home`, `$HOME` hay `~/.cache`, không tắt sandbox Chromium.
  - Tự động phát hiện quyền ghi group/other/symlink không an toàn và chuyển sang thư mục riêng `0700` qua `HYPERFRAMES_CACHE_DIR`; thêm lệnh `hyperframes_cache_status` và `repair_hyperframes_cache`.
- **P0-3 — WebKitGTK `MemoryPressureSettings` & giới hạn cache** (`src-tauri/src/lib.rs`, `AgentPanel.tsx`, `PreviewCompositor.ts`, `TimelinePanel.tsx`):
  - Khởi tạo `MemoryPressureSettings` trước `tauri::Builder::default()` với thứ tự đúng **`set_strict_threshold(0.75)` trước `set_conservative_threshold(0.55)`** (`memory_limit=256`, `poll_interval=5.0`, `kill_threshold=0.0`), loại bỏ hoàn toàn cảnh báo `CRITICAL`.
  - Giới hạn phân trang chat (`40` tin nhắn, không xóa lịch sử DB), LRU cho `PreviewCompositor` (`MAX_IMAGES=64`, `MAX_SVG_IMAGES=32` kèm `URL.revokeObjectURL`), và giải phóng buffer canvas waveform khi rỗng/unmount.
- **Sửa lỗi định tuyến Auto Intent** (`src/lib/studioIntent.ts`, `src/lib/studioIntent.test.ts`):
  - Thu hẹp regex phủ định tiếng Anh để các ràng buộc công cụ/phong cách (ví dụ `"(do NOT run hyperframes CLI via shell)"`) không ép lệnh tạo video rõ ràng về `chat` chỉ đọc (vẫn chặn `do not edit/modify/render/export files`).
  - Mở rộng regex nhận diện độ phân giải/FPS/tỷ lệ khung hình (`640x360`, `1080x1920`, `30fps`, `60fps`, `vertical`, `9:16`, ...).
- **Sửa lỗi đóng gói `custom-protocol` & siết kiểm thử UI**:
  - Xây dựng bản phát hành Linux bằng `pnpm tauri build --no-bundle -- --locked` (và Windows cross-build với `--features tauri/custom-protocol`), nhúng đầy đủ `dist/` (`tauri.localhost|/assets/ = 22`, không còn gọi `http://localhost:1420`).
  - Bổ sung kiểm tra `uniqueColors >= 1000` và `bgPixel != [255, 255, 255]` vào [`scripts/verify-soft-neo-packages-ui.py`](../../../scripts/verify-soft-neo-packages-ui.py) để chặn hoàn toàn tình trạng cửa sổ trắng vượt qua smoke test.
  - Mở rộng dải OCR sidebar (`255..510`) trong [`scripts/verify-concurrent-production.py`](../../../scripts/verify-concurrent-production.py).

## 2. Những gì còn thiếu

- Chưa có runner Windows/macOS thật để tạo và kiểm thử bộ cài `EXE`/`MSI` (WebView2) và `DMG` (WKWebView).
- Chưa có chứng thư ký mã / notarization cho Windows và macOS.
- Chưa có GPU rời/driver NVIDIA trên máy kiểm thử (`nvidia-smi` không khả dụng), nên **VRAM chưa đo được** (`UNVERIFIED`).
- Đã chạy đủ 60 phút idle và 120 phút với hai agent CLI kiểm thử. PSS tăng qua các vòng sản xuất và chưa phục hồi về đầu kỳ sau 10 phút nghỉ.
- `xkiro` (yêu cầu gói trả phí) và `claude` (chưa đăng nhập `/login`) bị chặn bên ngoài trên máy kiểm thử.
- `src-tauri` còn 6 cảnh báo biên dịch nhỏ không chặn build (Linux) / 2 cảnh báo (Windows cross-build): `unused_assignments` ở `codex_rpc.rs:88` và `unused_mut` ở `hyperframes.rs` / `platform/mod.rs`.

## 3. Live E2E Matrix

| Hạng mục / Agent | OS | Engine | Model | Tool / Audio | Video xuất thực tế | Kết quả |
| --- | --- | --- | --- | --- | --- | --- |
| **Codex live full-video** | Linux x86_64 | HyperFrames | Codex default | Broker `framebridge_generate_speech` (ZeroTTS) + `framebridge_render_video` (2 lần duyệt, không fallback UI, không pre-seed `render_jobs`) | [`codex-hyperframes.mp4`](live-codex/codex-hyperframes.mp4) (`4.00s`, `640×360`, `30fps`, `h264`/`aac` `48kHz`, `177,913 B`, `mean -14.9 dB`, `max -1.0 dB`, `decodeExit=0`) | **PASS** (`73.16s`, `0` WebKit CRITICAL) |
| `codex` (smoke) | Linux x86_64 | — | Default | Agent matrix | — | **PASS** |
| `agy` (Antigravity) | Linux x86_64 | — | Default | Agent matrix | — | **PASS** |
| `gemini` | Linux x86_64 | — | Default | Agent matrix | — | **PASS** |
| `custom_cli` | Linux x86_64 | — | Fixture | Agent matrix | — | **PASS** |
| `custom_rpc` | Linux x86_64 | — | Fixture | Agent matrix | — | **PASS** |
| `custom_http` | Linux x86_64 | — | Fixture | Agent matrix | — | **PASS** |
| `xkiro` | Linux x86_64 | — | — | Cần gói trả phí / nạp tiền | — | **BLOCKED** |
| `claude` | Linux x86_64 | — | — | Chưa đăng nhập (`/login`) | — | **BLOCKED** |
| **ZeroTTS offline** (`unshare -r -n`) | Linux x86_64 | ZeroTTS ONNX | `zerotts-vi-onnx` (`maichi`) | `--audio-exec audio.generate_speech` (CPU, `5030 ms`, không mạng) | [`zerotts_offline_vi.wav`](zerotts-offline/zerotts_offline_vi.wav) (`6.08s`, `48kHz` `pcm_s16le`, `583,724 B`, `mean -14.7 dB`, `max -0.8 dB`) | **PASS** |
| **Faster Whisper live STT** | Linux x86_64 | `faster_whisper` 1.2.1 | `whisper-tiny-ct2` (MIT, `78.2 MB`) | `--audio-exec audio.transcribe` (`428 ms`, CPU `int8`, `24` từ) + `generate_subtitles` | [`SRT`](faster-whisper/zerotts_offline_vi.srt) (`178 B`) · [`ASS karaoke`](faster-whisper/zerotts_offline_vi.ass) (`926 B`) | **PASS** |
| **TTS + Subtitles E2E** | Linux x86_64 | Edge TTS + libass | `HoaiMyNeural` / `NamMinhNeural` | `27` CLI TTS tools, `204` MCP tools, custom CLI, shell injection blocked | [`ass_edge_narrated_final.mp4`](tts-subtitles/ass_edge_narrated_final.mp4) (`10.416s`, `1080×1920`, `h264`/`aac`, `-22.0 dB`) | **PASS** |
| **Remotion E2E** | Linux x86_64 | Remotion | Local browser | `install → render → repair → remove` | [`draft.mp4`](remotion/draft.mp4) | **PASS** |
| **NLE Live Export** | Linux x86_64 | FFmpeg | — | Lazy DB + timeline clip + export | `2,074,082 B`, `4.0s`, `h264`/`aac`, `-22.7 dB` | **PASS** |

*Ghi chú:* Trong `verify-tts-subtitles-e2e.py`, mục `zerotts_host_discovery` báo `BLOCKED`/`not_installed` theo đúng kỳ vọng trên profile XDG trống; ZeroTTS được kiểm thử riêng ngoại tuyến ở [`zerotts-offline/report.json`](zerotts-offline/report.json).

## 4. Cross-Platform Compatibility Matrix

| Nền tảng | Build / Packaging | WebView | Kiểm thử Native E2E | Phân loại |
| --- | --- | --- | --- | --- |
| **Linux x86_64** | AppImage, DEB (`-Zxz`), RPM — PASS (`verify-release.sh` OK, ELF parity `all_equal: true`) | WebKitGTK 4.1 (`MemoryPressureSettings` + `DocumentViewer`) | Đầy đủ | **Release Candidate** |
| **Windows 10/11 x64** | Cross-compile `x86_64-pc-windows-gnu --release --locked --features tauri/custom-protocol` PASS (`12,999,680 B`, `WIN_ASSETS_COUNT=22`); CI tạo EXE/MSI | Hệ thống WebView2 (ưu tiên) | Chưa có runner Windows | **Experimental** |
| **macOS Apple Silicon (arm64)** | CI workflow configured (`release-cross-platform.yml`) | Hệ thống WKWebView | Chưa có runner macOS | **Experimental** |
| **macOS Intel (x64)** | CI workflow configured (`release-cross-platform.yml`) | Hệ thống WKWebView | Chưa có runner macOS | **Experimental** |

## 5. Native Installation Results (Linux x86_64)

- [Ubuntu 24.04](install-deb.log) và [Fedora 44](install-rpm.log) trong Docker cách ly đã cài v1.6.0, nâng cấp lên v1.6.1, cài lại, gỡ và cài mới bằng APT/DNF. Đã kiểm tra phiên bản binary và desktop entry trong container. Kiểm thử GUI chạy riêng trên máy chủ với payload giải nén.
- DNF từ chối RPM đầu do yêu cầu tên gói `ffmpeg`. RPM mới yêu cầu hai tệp thực thi do `ffmpeg-free` cung cấp trên Fedora. Đối chiếu 8 tệp giải nén trước và sau bằng `diff -qr` không có thay đổi. Khả năng mã hóa H.264 với codec mặc định của Fedora chưa xác minh.


- [`packages-ui/packages-ui.json`](packages-ui/packages-ui.json): **`appimage PASS`**, **`deb PASS`**, **`rpm PASS`** (`framebridge-rust-studio 1.6.1`, `[0, 37, 1440, 900]`, `bgPixel: [25, 25, 31]`, **`uniqueColors: 21395`**, `exitStatus: 0`).
- [`webkit-startup-check.log`](webkit-startup-check.log): **0 cảnh báo `webkit_memory_pressure_settings` / `CRITICAL`** trên cả DEB, RPM và AppImage (`unique_colors=2918`, `center=[15, 15, 19]`, `closed=0`).
- Hậu dọn dẹp (không rebuild): `verify-release.sh` → **`release 1.6.1 verified`**; khởi chạy AppImage (`APPIMAGE_EXTRACT_AND_RUN=1`) → `closed=0`, `unique_colors=2918`, `bg=[25,25,31]`, `center=[15,15,19]`, `crit=0`.

## 6. Upgrade Compatibility

- **`v1.5.5 → v1.6.1`** ([`upgrade-1.5.5.log`](upgrade-1.5.5.log)): **7/7 PASS** (`deb-deb`, `deb-AppImage`, `rpm-rpm`, `rpm-AppImage`, `AppImage-deb`, `AppImage-rpm`, `AppImage-AppImage`).
- **`v1.6.0 → v1.6.1`** ([`upgrade-1.6.0.log`](upgrade-1.6.0.log)): **7/7 PASS**.
- **Di trú `v6 WAL → v7`**: **3/3 PASS** (AppImage/DEB/RPM đều tạo `pre_v7_*.db`, giữ nguyên `walMarker`, dự án và profile).
- **Bảo vệ tác vụ đang chạy (`active-job-guard`)** ([`active-job-guard.log`](active-job-guard.log)): **PASS** (`v1.6.1` hiện dialog cảnh báo `645×121`, giữ nguyên `render_jobs.status = 'running'`, `PRAGMA integrity_check = 'ok'`).
- **Dữ liệu người dùng thật (chỉ đọc `?mode=ro`)** ([`storage-before.json`](storage-before.json) == [`storage-after.json`](storage-after.json)): `schema_version=7`, `integrity_check="ok"`, `foreign_key_errors=0`, `projects=5`, `sessions=5`, `agent_profiles=5`, `audio_models=1`.

## 7. RAM trước/sau (Process Tree PSS)

| Kịch bản | `v1.5.5` | `v1.6.0` | `v1.6.1` | So với `v1.6.0` |
| --- | ---: | ---: | ---: | ---: |
| Idle benchmark startup PSS | — | `278.02 MiB` | **`277.07 MiB`** | `−0.95 MiB` |
| Idle benchmark 30s PSS | `285.49 MiB` | `276.03 MiB` | **`275.09 MiB`** | `−0.94 MiB` |
| Soak 15 phút — baseline PSS | `229.82 MiB` | `283.23 MiB` | **`278.89 MiB`** | `−4.34 MiB` |
| Soak 15 phút — recovery first 5 | — | `306.75 MiB` | **`302.05 MiB`** | `−4.70 MiB` |
| Soak 15 phút — recovery last 5 | — | `343.56 MiB` | **`328.22 MiB`** | **`−15.34 MiB`** |
| Soak 15 phút — recovery peak | — | `359.34 MiB` | **`335.59 MiB`** | **`−23.75 MiB`** |
| Soak 15 phút — recovery slope | `5.65 MiB/min` | `2.93 MiB/min` | **`2.27 MiB/min`** | **`−22.5%`** |
| Soak 15 phút — idle sau 90s | `430.38 MiB` | `338.39 MiB` | **`328.17 MiB`** | **`−10.22 MiB`** |
| Soak 15 phút — `idle_delta_MiB` | `+200.56 MiB` | `+55.16 MiB` | **`+49.28 MiB`** | **`−5.88 MiB`** |
| Rust main PSS (first → idle) | — | `87.80 → 88.63 MiB` | **`86.05 → 84.04 MiB`** | **`−2.01 MiB`** (không rò rỉ) |
| WebKitWebProcess PSS (first → idle) | — | `180.20 → 233.78 MiB` | **`177.61 → 228.18 MiB`** | `−5.60 MiB` |
| WebKitNetworkProcess PSS (first → idle) | — | `15.23 → 15.97 MiB` | **`15.24 → 15.95 MiB`** | ổn định |
| Peak export PSS | `615.96 MiB` | `489.08 MiB` | `522.77 MiB` | `+33.69 MiB` *(tạm thời trong render, về 3 proc / 123 FD)* |
| Tổng FD (baseline → idle) | `115 → 121` | `116 → 123` | **`116 → 123`** | phẳng |

*Lưu ý ổn định idle 45s–90s (`idle-3..idle-6`):* `328.17`, `328.17`, `328.16`, `328.17 MiB` — phẳng tuyệt đối.

## 8. CPU trước/sau

- `idle-bench` (`v1.6.0` vs `v1.6.1`): cùng `3` tiến trình, `115` FD; không có tiến trình treo/zombie ở `soak-ui` (`noOrphans: true`, `noPersistentZombies: true`).
- `soak-prod`: không còn tiến trình con thừa sau khi hủy agent/render (`max_processes` về `3` sau mỗi chu kỳ recovery/idle).

## 9. VRAM trước/sau

- **UNVERIFIED** — máy kiểm thử không có driver GPU (`nvidia-smi` không khả dụng); toàn bộ suy luận ZeroTTS/Faster Whisper và preview chạy trên CPU/software fallback.

## 10. Startup Time

- Thời gian khởi tạo backend (log `FrameBridge Studio initialized in ... ms`): **`103–118 ms`** (bản `v1.6.1` cuối: `113 ms` smoke, `103 ms` trong phiên `live-codex-e2e`).

## 11. UI FPS & Frame Time

- `benchmark-soft-neo-idle` (Xephyr software rendering):
  - `v1.6.0`: `avg=16.17 ms`, `p95=17.00 ms`, `max=17.00 ms`, **`61.9 FPS`**, `dropped=0` (`90` mẫu).
  - `v1.6.1`: `avg=16.18 ms`, `p95=17.00 ms`, `max=17.00 ms`, **`61.8 FPS`**, `dropped=0` (`90` mẫu).

## 12. Project Size trước/sau

- Trước cleanup ([`disk-before-cleanup.json`](disk-before-cleanup.json)): **`7.20 GiB`** (`7,732,436,152 B`).
- Sau cleanup ([`disk-after-cleanup.json`](disk-after-cleanup.json)): **`1,124.20 MiB`** (`1,178,805,702 B`) — gồm `.git` (`512.3 MiB`), `dist-packages` (`v1.6.0` rollback `155.5 MiB` + `v1.6.1` `155.5 MiB`), `docs` (`196.9 MiB`), `test-artifacts` (`98.1 MiB`), và mã nguồn/scripts.

## 13. Installer Size từng OS

| OS | Artifact | Dung lượng | So với `v1.6.0` |
| --- | --- | ---: | ---: |
| Linux x86_64 | `framebridge-rust-studio_1.6.1_amd64.AppImage` | `142,371,320 B` (`135.78 MiB`) | `-8868.0 KiB` (`64` GStreamer plugins) |
| Linux x86_64 | `framebridge-rust-studio_1.6.1_amd64.deb` (`-Zxz`) | `5,015,124 B` (`4.78 MiB`) | `+10.5 KiB` |
| Linux x86_64 | `framebridge-rust-studio-1.6.1-1.x86_64.rpm` | `6,614,656 B` (`6.31 MiB`) | `+43.0 KiB` |
| Windows x64 | `framebridge-rust-studio.exe` *(chỉ bản cross-build kiểm chứng, chưa đóng gói EXE/MSI)* | `12,999,680 B` (`12.40 MiB`) | mới (`WIN_ASSETS_COUNT=22`) |
| macOS arm64 / x64 | DMG *(chưa build do thiếu runner macOS)* | N/A | — |

## 14. Disk Space Reclaimed

- Dọn dẹp repo (`src-tauri/target`, `node_modules`, `dist`, `.sysroot`, `dist-packages/v1.5.5`): **`6.10 GiB`** (`6,553,630,450 B`).
- Dọn dẹp thư mục tạm (`/tmp/fb161*`, `/tmp/fbdiag-*.png`): **`3.53 GiB`** (`3,791,803,953 B`).
- **Tổng thu hồi thực tế:** **`9.63 GiB`** (`10,345,434,403 B`). Dung lượng trống `/` tăng lên **`85.0 GB`** (`85,042,532,352 B`).
- Giữ nguyên toàn bộ: `.git`, lockfiles, mã nguồn, dữ liệu người dùng, và bộ rollback [`dist-packages/v1.6.0/`](../../../dist-packages/v1.6.0/).

## 15. Release Artifact Paths

- [`dist-packages/v1.6.1/linux/framebridge-rust-studio_1.6.1_amd64.AppImage`](../../../dist-packages/v1.6.1/linux/framebridge-rust-studio_1.6.1_amd64.AppImage) *(hardlink tại [`dist-packages/`](../../../dist-packages/framebridge-rust-studio_1.6.1_amd64.AppImage))*
- [`dist-packages/v1.6.1/linux/framebridge-rust-studio_1.6.1_amd64.deb`](../../../dist-packages/v1.6.1/linux/framebridge-rust-studio_1.6.1_amd64.deb)
- [`dist-packages/v1.6.1/linux/framebridge-rust-studio-1.6.1-1.x86_64.rpm`](../../../dist-packages/v1.6.1/linux/framebridge-rust-studio-1.6.1-1.x86_64.rpm)
- [`dist-packages/v1.6.1/linux/SHA256SUMS`](../../../dist-packages/v1.6.1/linux/SHA256SUMS)
- Rollback `v1.6.0`: [`dist-packages/v1.6.0/`](../../../dist-packages/v1.6.0/) (`sha256sum -c` 3/3 OK)

## 16. SHA256SUMS (`dist-packages/v1.6.1/linux/SHA256SUMS`)

```text
e60d37c1b62f394e6820cb5c5120d40c696f84ec6bb7003361fd71a6f1bd11bf  framebridge-rust-studio_1.6.1_amd64.AppImage
22f87f205de08760f320e9bb0d745e7f47cffd899faeb294758f4bad0d627688  framebridge-rust-studio_1.6.1_amd64.deb
76ba579458a7267f9a5d878685778a255a4d60f09da372fc655416055b9619f0  framebridge-rust-studio-1.6.1-1.x86_64.rpm
```

Ba gói khớp phần mã máy `.text` theo [binary-parity.json](binary-parity.json). SHA-256 toàn tệp khác nhau do Tauri ghi mã loại gói.

## 17. Code Signing Status

- **Linux (AppImage / DEB / RPM):** Unsigned (chưa có GPG signing key).
- **Windows (EXE / MSI):** Unsigned (chưa có Authenticode certificate).
- **macOS (DMG / APP):** Unsigned & Unnotarized (chưa có Apple Developer ID certificate).

## 18. Known Limitations

- `WebKitWebProcess` vẫn tăng nhẹ theo lịch sử chat/DOM (`+50.57 MiB` sau 22 chu kỳ / `88` tin nhắn, độ dốc `2.27 MiB/min`, dù thấp hơn `22.5%` so với `v1.6.0` và phẳng `328.17 MiB` ở `45–90s` nghỉ cuối). Phép đo 120 phút ở phần đầu xác nhận PSS tiếp tục tăng qua các vòng.
- Chưa đo VRAM GPU do máy chủ kiểm thử không có driver GPU.
- `whisper-tiny-ct2` (39M tham số) có sai lệch ngữ âm nhẹ trên tên riêng tiếng Việt (`"frame risk studio"` thay vì `"FrameBridge Studio"`); người dùng cần độ chính xác cao có thể tải `whisper-base-ct2`.
- `xkiro` và `claude` chưa thể kiểm thử E2E thật do điều kiện tài khoản bên ngoài.

## 19. Regression Results

- **Rust (`cargo test --locked`):** `189 passed, 0 failed, 7 ignored` ([`rust-tests.log`](rust-tests.log)).
- **Frontend (`pnpm typecheck && pnpm test`):** `19/19` tệp, **`67/67` passed**.
- **GUI Soft Neo-Brutalism (`verify-soft-neo-ui.py`):** **14/14 PASS** ([`gui.log`](gui.log)).
- **Safe Project Deletion (`verify-project-deletion-native.py`):** **17/17 PASS**, `sqliteIntegrity: ok` ([`deletion.log`](deletion.log)).
- **Multimedia AppImage (`verify-multimedia-native.py`):** **13/13 video**, **5/5 audio**, **seek PASS** (`diff=18.337`) ([`multimedia.log`](multimedia.log)).
- **NLE Live Export (`verify-soft-neo-nle-live.py`):** **PASS** ([`nle.log`](nle.log)).
- **Remotion Lifecycle (`verify-remotion-native.py`):** **PASS** ([`remotion.log`](remotion.log)).
- **TTS & Subtitles (`verify-tts-subtitles-e2e.py`):** **PASS** ([`tts-subtitles.log`](tts-subtitles.log)).
- **Multi-Project Concurrency (`4/4`):** `--mixed-engines` **PASS**, `--long-export` **PASS**, `--three-agents` **PASS**, `concurrent-broker` (ZeroTTS + ảnh + 2× MP4) **PASS**.
- **UI Stress Soak (`soak-soft-neo.py --quick`):** **PASS** (`+13.89 MiB`, FD `506 → 506`, `noOrphans`, `noPersistentZombies`) ([`soak-ui.log`](soak-ui.log)).
- **15-Min Production Soak (`verify-concurrent-production.py --seconds 900 --idle-secs 90`):** **PASS** (`22` cycles, `16` exports, `idle_delta +49.28 MiB`, `slope 2.27 MiB/min`, FD `123`, `3` proc) ([`soak-prod/summary.json`](soak-prod/summary.json)).

*Ghi chú minh bạch về lỗi trung gian đã khắc phục trong quá trình kiểm thử:* (1) Bản build đầu `v1.6.1` thiếu `tauri/custom-protocol` dẫn tới cửa sổ trắng — đã rebuild bằng `pnpm tauri build --no-bundle -- --locked` và thêm kiểm tra `uniqueColors` vào `verify-soft-neo-packages-ui.py`. (2) Lần chạy đầu `live-codex-e2e` bị regex `"do NOT"` trong `studioIntent.ts` ép về `chat` — đã sửa và chạy lại **PASS**. (3) Lần chạy đầu `soak-prod` dừng ở chu kỳ 16 do OCR sidebar — đã mở rộng dải OCR và chạy lại **22/22 chu kỳ PASS**.

## 20. Final Release Classification

- **Linux x86_64:** **Release Candidate**
- **Windows 10/11 x64:** **Experimental**
- **macOS arm64:** **Experimental**
- **macOS x64:** **Experimental**
