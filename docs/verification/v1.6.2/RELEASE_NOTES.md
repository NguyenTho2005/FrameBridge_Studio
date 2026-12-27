# FrameBridge Studio v1.6.2

Linux x86_64 Release Candidate. AppImage, DEB và RPM dùng cùng mã thực thi và đã xác minh SHA-256. Windows và macOS cần runner native để tạo và kiểm tra installer.

- Che credential của hồ sơ Custom HTTP trong prompt, lịch sử và kết quả trả về, kể cả khi SSE chia token qua nhiều event.
- Giới hạn media preview ở các loại tệp hỗ trợ. File cấu hình và nội dung thực thi bị chặn qua đường dẫn preview.
- Giới hạn số đường dẫn trong bộ đệm theo dõi dự án khi tệp thay đổi liên tục.
- Đã kiểm tra bảy đường nâng cấp từ v1.6.1. Các gói v1.6.1 và v1.6.0 được giữ làm bản khôi phục.

Token HyperFrames MCP đã được thay trên máy kiểm thử. Xác thực qua server và reconnect client chưa xác minh. Bộ cài không chứa token mới. Chưa có xác nhận từ provider về dữ liệu phiên trước sự cố. Bài soak ngắn không đủ để kết luận RAM đã ổn định dài hạn.

[Xác minh và giới hạn](README.md)
