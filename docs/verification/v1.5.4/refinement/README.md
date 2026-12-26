# FrameBridge Studio 1.5.4 · kiểm tra bổ sung

**Chưa đạt Stable.** Giữ nguyên AppImage, DEB và RPM trước lần chỉnh sửa này. [Kết quả kiểm tra rollback](rollback-check.log) chỉ áp dụng cho ba gói cũ. Chưa có checksum, thử nâng cấp hoặc kết quả chạy gói cho mã mới.

## Giao diện

Chạy Tauri với WebKitGTK trong Xephyr và hồ sơ XDG riêng. Các ảnh dưới đây là ảnh cửa sổ ứng dụng thật. Bộ ảnh tiếng Anh dùng dự án có video mẫu. Bộ ảnh tiếng Việt dùng tên dự án dài và chưa có bản render.

| Khu vực | Trước | Sau tối | Sau sáng |
|---|---|---|---|
| Tổng quan | [Ảnh](before/dark-dashboard-1440x900.png) | [Ảnh](after/dark-dashboard-1440x900.png) | [Ảnh](after/light-dashboard-1440x900.png) |
| Video | [Ảnh](before/dark-video-studio-1440x900.png) | [Ảnh](after/dark-video-studio-1440x900.png) | [Ảnh](after/light-video-studio-1440x900.png) |
| Kịch bản | [Ảnh](before/dark-script-studio-1440x900.png) | [Ảnh](after/dark-script-studio-1440x900.png) | [Ảnh](after/light-script-studio-1440x900.png) |
| NLE | [Ảnh](before/dark-video-editor-1440x900.png) | [Ảnh](after/dark-video-editor-1440x900.png) | [Ảnh](after/light-video-editor-1440x900.png) |
| Âm thanh | [Ảnh](before/dark-audio-studio-1440x900.png) | [Ảnh](after/dark-audio-studio-1440x900.png) | [Ảnh](after/light-audio-studio-1440x900.png) |

- [Ma trận](matrix.json) gồm 5 khu vực × 2 giao diện × 2 ngôn ngữ × 7 kích thước từ 1024×768 đến 2560×1440. Kiểm tra kích thước thật và pixel nền. [Ảnh preview trống](vi/dark-studio-1024.png) và [OCR phần đầu](headers-ocr.json) hỗ trợ kiểm tra thủ công. Chưa có kiểm tra hình học từng nhãn và mọi popover.
- [14 kiểm tra](after/ui-e2e.json) gồm hover, nhấn, thả, lưu lựa chọn motion, đổi theme, Settings, lưu kịch bản, tạo clip NLE, hộp xuất, ZeroTTS và phát video. [Tỉ lệ hiển thị](scaling/scaling.json) được kiểm tra trước lần bổ sung nhãn lỗi. Chưa đo riêng thời lượng từng animation.
- [Media vào thùng rác](lifecycle/trashed.png), [hoàn tác](lifecycle/undo.png), [dự án thử vào thùng rác](lifecycle/project-done.png), [gỡ khỏi thư viện](library/hidden.png), [khôi phục](library/restored.png), [kéo panel](library/resized.png), [thả tệp từ GTK vào chat](library/drop.png) và [đối chiếu hash](library/drag-hashes.txt). Khôi phục dự án kiểm tra chế độ gỡ khỏi thư viện. Chưa kiểm tra khôi phục thư mục dự án từ thùng rác hệ điều hành.
- Công cụ chụp ảnh từng mở một kết nối GDK mỗi lần chụp. Đã đổi sang tái sử dụng và đóng theo vòng đời ứng dụng thử. Công cụ kiểm tra kích thước chờ WebKit vẽ xong nếu lúc resize chỉ thấy nền GTK.

## Hiệu năng

[Đo cùng workload](performance/idle-benchmark.json) trên binary tách từ DEB cũ và binary release tối ưu mới, cùng màn hình 1440×900, cùng dự án mẫu. PSS cây tiến trình sau 5 giây là 282,59 và 278,01 MiB. Sau 30 giây là 280,95 và 276,39 MiB. CPU trong 25 giây giữa hai mốc cùng là 0,16% một lõi. Mỗi lượt có 514 file descriptor ở giây 30. Với 90 mẫu requestAnimationFrame lúc mở, p95 cùng 17 ms, không ghi nhận khung bị bỏ. Có tải nền và áp lực bộ nhớ trên máy. Chỉ dùng cặp đo này để so sánh sơ bộ.

[Đo lại sau khi sửa worker](performance-final/idle-benchmark.json) với cùng workload. PSS sau 30 giây là 292,57 và 290,39 MiB. CPU một lõi lần lượt là 0,120% và 0,159%. Cả hai có 514 file descriptor, p95 17 ms và 0 khung bị bỏ. Không suy rộng kết quả idle cho các phiên chỉnh sửa kéo dài.

[Frontend](bundle.json) tăng 4.984 byte tổng cộng và 1.671 byte khi gzip từng tệp. Cả hai có 20 tệp. Không thêm thư viện animation.

## Phiên và sản xuất

- [Antigravity](production/agy.json) có 8 lượt agent hoàn thành, cùng một phiên FrameBridge và cùng ID ACP. Lượt review ban đầu bị gián đoạn khi công cụ chụp ảnh hết kết nối X11. Mở lại cùng hồ sơ, xác nhận trạng thái interrupted, render nháp bằng nút của ứng dụng, gửi lại yêu cầu review chỉ đọc và chỉnh tương phản. Lệnh xuất được Auto chuyển đến trình render. Không có tự chạy lại thao tác ghi sau sự cố.
- Đã chuyển workspace và resize ở lượt đầu. Tổng thời lượng ghi được của 8 lượt hoàn tất là 895,8 giây. Đây là quy trình nhiều lượt. Chưa chứng minh một lượt đơn liên tục dài hơn 300 giây trên bản mới.
- [MP4](production/linux.mp4) có logo SVG Wikimedia CC0 lưu cục bộ, một WAV tiếng Việt từ ZeroTTS và karaoke. Xác nhận hash tệp, đường dẫn trong HTML, [khung hình](production/frame.png), [stream](production/probe.json), [mức âm](production/volume.log) và giải mã toàn bộ bằng FFmpeg. Khi [phát lại bằng Tauri](production/play.json), playhead đi từ x=773 đến 858 rồi 1046. Chưa đo sai số căn từng từ.
- [Các agent](agents.json) gồm smoke test đăng nhập thực với Codex, Antigravity và Gemini. Custom CLI, HTTP và RPC chạy fixture. Claude yêu cầu đăng nhập. Model xKiro được thử yêu cầu gói trả phí hoặc số dư phù hợp.
- ACP chỉ thử kết nối lại trước khi gửi prompt, HTTP chỉ thử lại khi kết nối chưa thiết lập. Tôn trọng lỗi 429 bằng cách dừng và đưa Retry-After cho phía gọi. Các fixture kiểm tra mất kết nối, từ chối load, timeout sau khi nhận POST, SSE bị cắt, ngừng tiến trình và khôi phục SQLite. Ghi lại nội dung và log có giới hạn. Chưa có nhật ký giao dịch bảo đảm mọi job có thể tiếp tục chính xác từng bước sau crash. Chưa kiểm chứng đầy đủ sự cố riêng của từng render worker và TTS worker.
- Auto chọn theo các mẫu câu và danh sách skill khả dụng. Với provider không hỗ trợ resume, lịch sử giới hạn giúp truyền ngữ cảnh. Chưa có bằng chứng cho toàn bộ tổ hợp adapter, model và engine hoặc mọi kịch bản live trong master prompt.

## Dữ liệu

Một lần chạy thử MCP trước đó đã dùng nhầm hồ sơ thật và nâng SQLite lên schema v7. Đã sửa môi trường kiểm thử để tách XDG. [Đối chiếu bản sao trước nâng cấp](../user-data-migration-check.json) không phát hiện thiếu khóa ở 10 bảng đã kiểm tra. Không tự hạ schema hoặc ghi đè dữ liệu hiện tại.

## OpenCode

[Phiên OpenCode](production/opencode.json) giữ ID FrameBridge và ID ACP qua các lần mở lại. Lượt đầu đã tạo index.html nhưng bị công cụ thử đóng trước khi hoàn tất. Lượt sửa tiêu đề thành công. Lượt tìm ảnh đã dừng sau nhiều URL không dùng được. Khi thử với URL CC0 cụ thể, model trả lỗi `OpenAI Chat tool call delta is missing id or name`. Không lưu ảnh thay thế. Lỗi này cũng xuất hiện khi làm karaoke, chỉnh motion và tinh chỉnh tiêu đề. Một số lần ghi index.html đã diễn ra trước khi gặp lỗi. Tiếp tục từ tệp hiện có, không phát lại các lần ghi đó.

Lượt voice đã tạo và chèn đúng một WAV. [MP4 một phần](production/opencode-partial.mp4) được xuất riêng từ trạng thái lưu cuối cùng bằng Auto trong Tauri. Có [karaoke](production/opencode-frame.png), [âm thanh](production/opencode-volume.log), [phát lại native](production/opencode-play/play.json) và giải mã FFmpeg. Không đạt yêu cầu về ảnh, motion hoặc review hoàn chỉnh.

Lượt review chỉ trả về dấu phẩy và thẻ mở think. Trạng thái lịch sử completed của lượt này là sai. [Kiểm thử hồi quy](fb-review-green) xác nhận điều kiện mới bác bỏ review chỉ có thẻ hoặc ghi chú suy luận. Chưa chạy lại toàn bộ chuỗi đăng nhập trên binary sau thay đổi này.

## Điều kiện còn mở

- Xác nhận lại chuỗi OpenCode khi model hỗ trợ trả kết quả tool hợp lệ. Thử nhiều bản nháp, phục hồi giữa các bước công cụ dài và kiểm chứng lại trên các engine còn lại.
- [Kiểm tra lỗi kết nối](fb-extra-faults) có ngắt ACP sau khi nhận prompt và timeout HTTP sau khi nhận POST. Các ca này xác nhận không gửi lại khi chưa rõ trạng thái. Kiểm tra fixture chưa thay thế được thử mạng có kiểm soát trên mỗi provider.
- Các số liệu GUI, benchmark và phiên sản xuất được lấy trước hai bản sửa Rust cuối về review rỗng và dọn worker. Không dùng chúng để xác nhận Stable cho binary cuối.
