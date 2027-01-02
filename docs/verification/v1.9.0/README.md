# FrameBridge Studio 1.9.0 · Tiền kỳ

**Phân loại** · Release Candidate trên Linux x86_64. Windows và macOS chưa có kết quả native trong đợt này.

## Luồng đã triển khai

- Brief, dàn ý, hook, CTA, hồ sơ phong cách viết và nguồn tham khảo lưu theo dự án. Tài liệu đính kèm dùng cùng hệ thống với Xưởng Video.
- Agent hiện tại trả đề xuất soạn thảo, viết lại, nghiên cứu, đánh giá và phân cảnh ngay trong Script Studio. Người dùng xem đề xuất và chủ động áp dụng.
- Autosave có debounce, khôi phục bản nháp cục bộ và kiểm soát revision. SQLite lưu snapshot trước khi áp dụng đề xuất, nhập văn bản, xóa cảnh và khôi phục.
- Phân cảnh có ID cố định, sắp xếp bằng chuột hoặc bàn phím, thời lượng, ghi chú, nguồn và tài nguyên liên kết. Storyboard dùng ảnh đã nhập khi có.
- Giọng đọc dùng bộ điều khiển TTS chung. Scene lưu tham chiếu audio, thời lượng thực và phát hiện thay đổi lời thoại. SRT/ASS ghi loại mốc thời gian. Karaoke ASS dùng mốc từ hợp lệ khi TTS cung cấp.
- Manifest JSON có phiên bản, revision, thông số composition hiện có, mốc cảnh và đường dẫn tương đối. Bàn giao điền sẵn yêu cầu trong Xưởng Video để người dùng duyệt trước khi gửi.

## Xác minh

| Hạng mục | Kết quả |
| --- | --- |
| Frontend | 82 kiểm thử qua. TypeScript và Vite build qua. |
| Rust | 216 kiểm thử qua, 7 bài opt-in được bỏ qua. Gồm kiểm tra broker, SQLite, định dạng phụ đề, Audio Studio và FFmpeg/NLE. |
| Nâng cấp | AppImage, DEB và RPM khởi chạy từ gói trên Linux trong hồ sơ cô lập. SQLite v7 → v8 giữ kịch bản tiếng Việt, project, cấu hình agent và dữ liệu đã commit trong WAL. Có bản sao nâng cấp. |
| Tiền kỳ native | AppImage kiểm tra duyệt và áp dụng đề xuất, phân cảnh, snapshot, manifest và handoff. Dùng Custom HTTP fixture để kiểm tra dữ liệu và UI. |
| Antigravity CLI 1.6.7 | `gemini-4-neon-low` qua ACP trả JSON lời thoại và hai cảnh từ bản AppImage. Lượt có yêu cầu đọc README chưa hoàn tất trong thời gian kiểm thử. |
| OpenCode 2.6.5 | `opencode/mimo-v2.6-flash-free` qua ACP đã gọi công cụ tìm và tải ảnh, sinh ZeroTTS WAV 3,200 giây. FFmpeg giải mã được, âm lượng trung bình −18,1 dB. Ảnh mang nhãn BY-NC và chưa xác minh quyền sử dụng. Lượt dừng trước khi agent sửa xong composition và xuất MP4. |
| Phụ đề | AppImage tạo SRT tiếng Việt từ WAV ZeroTTS đo được 3,200 giây. UI và SQLite ghi rõ mốc ước tính khi thiếu timestamp theo từ. |
| Gói Linux | Đã kiểm tra phiên bản, SHA-256, application ID, AppStream, tập codec AppImage và danh sách tệp. DEB/RPM chạy từ payload giải nén. Các gói chưa ký. |

Không có kết quả live cho Codex, Claude Code, Gemini CLI, xKiro, Custom JSON-RPC và Custom MCP trong luồng tiền kỳ mới. HyperFrames, RAEA và Remotion chưa có kiểm chứng live từ manifest đến MP4 trong đợt này.

## Mẫu đo desktop

Cùng người dùng thử nghiệm cô lập, cùng cửa sổ 1440×900. So sánh DEB 1.8.1 giải nén và AppImage 1.9.0. Thời gian mở cửa sổ chịu ảnh hưởng của việc giải nén AppImage. Phiên đo ngắn, không dùng để kết luận về RAM idle, tải cao hoặc xu hướng bộ nhớ.

| Mẫu | 1.8.1 | 1.9.0 |
| --- | ---: | ---: |
| Mở cửa sổ | 125 ms | 549 ms |
| Script Studio PSS | 231,46 MiB | 259,44 MiB |
| Script Studio RSS | 502,42 MiB | 508,01 MiB |
| RAF khởi động | 54,6 FPS | 60,9 FPS |
| Frame time p95 khởi động | 34 ms | 24 ms |

AppImage giảm từ 172.300.792 xuống 151.624.184 byte sau tối ưu đóng gói, vẫn chứa 64 plugin GStreamer. Kích thước gói so với 1.8.1 tăng nhẹ khi tính thêm tính năng.

| Gói | 1.8.1 (byte) | 1.9.0 (byte) |
| --- | ---: | ---: |
| AppImage | 151.566.840 | 151.624.184 |
| DEB | 5.081.224 | 5.130.180 |
| RPM | 6.722.919 | 6.784.817 |

## Phần còn mở

- Đồng bộ hai chiều sâu giữa timeline, storyboard, audio và Video Studio. Bàn giao theo từng scene revision và hợp nhất xung đột.
- Capability Script Studio có schema trong Universal Tool Broker và pipeline tự thực thi nhiều bước. Hiện agent đưa đề xuất để người dùng áp dụng.
- Source Manager xác minh theo chứng cứ, xuất gói chọn từng asset, Style Kit đầy đủ, template tiền kỳ, chỉnh sửa nâng cao và phục hồi từng đoạn.
- Phụ đề và voice nâng cao. Căn chỉnh bằng Whisper từ Script Studio, bộ chọn giọng per-scene, kiểm chứng karaoke render.
- Live đầy đủ trên ba engine, soak tải dài, phép đo CPU/GPU và toàn bộ ma trận độ phân giải, scale, ngôn ngữ. Kiểm thử cài đặt vào hệ điều hành và rollback trên dữ liệu đã dùng v1.9.0 chưa thực hiện.
- Windows và macOS thiếu runner native trong phiên này. Chưa có bộ cài cho hai nền tảng.

Các gói 1.8.1 được giữ làm bản rollback. Cơ sở dữ liệu v8 có backup v7 trước nâng cấp.
## Dọn cache và rollback

Dọn target Rust, dist và cache Vite trong repository. Dung lượng cấp phát giảm từ 6,80 xuống 1,91 GiB ngay sau cleanup, thu hồi 4,89 GiB. Gói 1.9.0 và gói rollback 1.8.1 đều qua kiểm tra SHA-256 sau cleanup.

Sau cleanup, AppImage, DEB và RPM tiếp tục khởi chạy native và vượt qua kiểm tra nâng cấp trong hồ sơ cô lập.
