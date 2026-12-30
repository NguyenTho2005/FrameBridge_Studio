# FrameBridge Studio v1.6.2

## HyperFrames MCP

Token HyperFrames Desktop được thay bằng token cục bộ mới khi ứng dụng đã tắt. File cấu hình thuộc người dùng và có quyền `0600`. Dùng cùng độ dài token và định dạng với cơ chế rotation của bản cài hiện tại. Kiểm tra trước khi thay không tìm thấy token cũ trong tệp Git đang được theo dõi hoặc bằng chứng kiểm thử đã quét. Git history, log nhà cung cấp và bản sao ngoài phạm vi vẫn chưa xác minh.

Bản Desktop khởi chạy nhưng phiên kiểm thử chưa xác nhận được phản hồi HTTP của điểm xác thực MCP. Còn thiếu kiểm tra kết nối client, token cũ bị từ chối và token mới được chấp nhận qua server. Không đưa giá trị token vào mã nguồn, báo cáo hay log.

## Bản vá

- Custom HTTP che credential của request trong lịch sử và prompt gửi đi, response, JSON metadata và lỗi do provider trả. Giữ lại tiền tố có khả năng là một phần token khi nhận SSE, nên token bị chia giữa các event vẫn được che. Test bằng credential tổng hợp.
- Giao thức preview và media streaming yêu cầu loại tệp media hoặc VTT được nhận diện. Tệp cấu hình và dữ liệu tùy ý bị chặn dù nằm trong thư mục media. Browser nhận CSP sandbox và nosniff.
- File watcher giữ tối đa 256 đường dẫn để chẩn đoán. Tín hiệu có thay đổi media vẫn được giữ khi mẫu đường dẫn đã đầy. Dòng sự kiện liên tục được gom theo khoảng thời gian hữu hạn.
- Harness có chế độ chỉ chạy agent và chuyển dự án. Mẫu Linux ghi PSS anonymous, file và shared khi kernel cung cấp. Harness bỏ mẫu PID quá hạn khỏi bộ đếm CPU.

Các bản vá không thiết lập sandbox OS cho toàn bộ agent. Chính sách provider và giới hạn của từng transport vẫn cần xác minh riêng. Chưa hoàn tất chuyển credential sang keyring Windows, macOS và Linux.

## Kết quả tự động

- Rust 191 đạt, 0 lỗi, 7 bỏ qua. [Nhật ký](rust-tests.log)
- Vitest 67 đạt trên 19 tệp. Build TypeScript và Vite thành công. [Nhật ký](frontend-tests.log)


## Đối chứng bộ nhớ ngắn

Cùng fixture và bài chuyển dự án. Hai bài nền v1.6.1 lần lượt bật và tắt export. Bài v1.6.2 chạy trong lúc còn các kiểm thử native khác, nên PSS file-backed không thể dùng để kết luận mức cải thiện.

| Phiên bản | Workload | PSS bắt đầu | PSS sau 30 giây nghỉ |
| --- | --- | --- | --- |
| v1.6.1 | Agent và chuyển dự án | 281,83 MiB | 280,39 MiB |
| v1.6.1 | Agent, chuyển dự án và export | 279,60 MiB | 303,56 MiB |
| v1.6.2 | Agent và chuyển dự án | 279,61 MiB | 226,07 MiB |
| v1.6.2 | Agent, chuyển dự án và export | 532,15 MiB | 233,62 MiB |

Số tiến trình sau nghỉ đều trở về 3. Mẫu tại lần hồi phục cuối của bài có export cho thấy WebKit anonymous PSS 129,3 MiB ở v1.6.1 và 125,4 MiB ở v1.6.2. File-backed PSS tương ứng 71,8 và 22,4 MiB. Phần lớn chênh lệch tổng nằm ở file-backed PSS. Điều này không xác nhận đã giải quyết xu hướng tăng RAM trong 120 phút.

Mẫu thô [v1.6.1 agent](base-agents-only/samples.jsonl), [v1.6.1 render](base-mixed/samples.jsonl), [v1.6.2 agent](rc-agents-only/samples.jsonl) và [v1.6.2 render](rc-mixed/samples.jsonl).

## Live và nâng cấp

OpenCode `opencode/deepseek-v4.1-flash-free` hoàn tất sau 504,06 giây gồm thời gian chờ duyệt. Agent tải ảnh NASA, sinh giọng Việt qua ZeroTTS, chỉnh composition và xuất video. Phiên chạy trong Bubblewrap. Người kiểm thử duyệt thêm bước kiểm tra nguồn và render draft. MP4 640×360 dài 4 giây, H.264/AAC, mức âm trung bình −17,0 dB và FFmpeg giải mã hết không lỗi. [Kết quả](opencode/live-opencode.json) · [MP4](opencode/opencode-hyperframes-final.mp4).

Đã qua 7 đường nâng cấp từ v1.6.1, 13 mẫu video, 5 mẫu audio và seek trên AppImage. DEB cài, nâng cấp, cài lại và gỡ trên Ubuntu 24.04 trong container. [Nâng cấp](upgrade.log) · [Codec](multimedia-native-report.json) · [DEB](install-deb.log).

RPM đã qua cài, nâng cấp, cài lại và gỡ trên Fedora 44 trong container. Dọn cache giảm dung lượng biểu kiến workspace 6.840.048.592 byte, khoảng 6,37 GiB. Giữ rollback v1.6.0 và v1.6.1. [RPM](install-rpm.log) · [Dọn cache](cleanup.log) · [Xác minh sau dọn](post-cleanup.log).

Chưa có môi trường Windows/macOS được liên kết để chạy native. Chưa tạo EXE, MSI hoặc DMG cho v1.6.2. Bài soak 120 phút chạy bằng agent CLI kiểm thử và export thật. Nó không thay thế ma trận live nhiều provider và engine.

Stress giao diện đạt 500 lượt chuyển workspace, 200 lượt chuyển dự án được xác nhận qua SQLite, 100 lượt mở Audio Studio, 50 lượt đổi theme, ba lượt TTS, ba lượt hủy agent và hai lượt render. Không có lỗi ghi nhận. PSS core tăng 42,41 MiB trong phần theo dõi cuối. [Stress](ui-stress/soak-report.json).

HyperFrames và RAEA hoàn tất hai export trên hai dự án. Remotion cài, render, sửa và gỡ trong hồ sơ thử nghiệm. Video Remotion dài 5 giây và giải mã hết không lỗi. [Render hai engine](hyperframes-raea.log) · [Video Remotion](remotion/draft.mp4) · [Sau khi gỡ](remotion/removed.png).

Lượt production đầu được khởi chạy trong dịch vụ người dùng `fb162-long.service` với 120 phút sản xuất, 15 phút hồi phục và 60 phút idle theo kế hoạch. [Tiến độ](production-120.log) · [Kết quả khi kết thúc](long-checks.log).

## Checkpoint tiếp theo

- MCP local đã trả HTTP 200 và `serverInfo` cho token mới. Bearer thử sai trả HTTP 401. Token cũ đã bị loại bỏ và chưa replay chính giá trị cũ. [Xác thực](mcp-auth-resume.log)
- Canary trong workspace được đọc từ Bubblewrap. Canary ngoài workspace và biến môi trường của host đều bị ẩn trong cấu hình launcher thử nghiệm. Điều này xác minh OpenCode fixture, còn sandbox cho các adapter khác chưa xác minh. [Kết quả](sandbox-canary.log)
- Bài production trước dừng sau 39 vòng, khoảng 27 phút, khi thiếu lượt export Aeri mới. Harness cũ truy vấn hai job cuối toàn cục nên kết quả lẫn job CapCraft của vòng trước. Harness đã ghi mốc rowid và kiểm tra project, chất lượng và trạng thái của job mới sau từng thao tác. Lỗi job Aeri chưa được quy cho ứng dụng hay harness khi thiếu bản ghi job mới. [Log cũ](production-120.log) · [Log chạy lại](production-retry.log)
- Idle trước dừng sau 225 giây khi tiến trình desktop biến mất. Từ log cũ chưa xác định được nguyên nhân. Harness hiện ghi thời điểm và mã thoát nếu lỗi lặp lại. [Log cũ](idle-60.log) · [Log chạy lại](idle-retry.log)
- PSS trung vị tại tám lần recovery đầu và cuối của bài production bị dừng tăng từ 240,75 lên 315,86 MiB. Trong WebKit, phần file-backed tăng từ 24,27 lên 71,43 MiB và anonymous từ 129,48 lên 147,50 MiB. Các mẫu chưa có giai đoạn nghỉ cuối và thời gian chạy các bài khác chồng nhau. Chưa đủ bằng chứng về nguyên nhân rò RAM hoặc khả năng hồi phục.
- Đã giữ kết quả nâng cấp, GUI, codec, cài đặt và kiểm thử sau dọn của bộ cài v1.6.2 hiện tại. Chưa có Windows hoặc macOS runner được liên kết. Giữ rollback v1.6.1 và v1.6.0 tới khi bản thay thế đạt gate.

- Smoke qua composer native v1.6.2 đạt với Codex, Antigravity, Gemini, Custom CLI, Custom RPC và Custom HTTP. Bài sản xuất video live của OpenCode được giữ từ checkpoint. Smoke xác nhận kết nối và trả lời, phần sản xuất video của các provider còn lại chưa xác minh. [Ma trận](agents-resume/agents.json)
- Bài canary trên chính gói v1.6.2 cho thấy Custom CLI thừa hưởng biến môi trường host khi chạy ngoài Bubblewrap. Canary chỉ chứa giá trị tổng hợp. Đây là gate FAIL cho cách ly toàn adapter. Việc thay chính sách biến môi trường phải giữ được thông tin xác thực mà adapter thực sự cần và cần gói kiểm tra hồi quy mới. [Log](custom-cli-isolation.log)

## Bản vá môi trường Custom CLI trong v1.6.2

Bộ cài đã đóng gói lại cùng phiên bản. Luồng Custom CLI cho Studio, NLE, review và các probe khởi tạo môi trường tối thiểu rồi chuyển các biến được khai báo rõ ràng trong profile. Bài canary trên DEB mới xác nhận biến môi trường ngoài profile bị loại và biến map rõ ràng vẫn hoạt động. Giới hạn này áp dụng cho môi trường tiến trình và chưa giới hạn quyền filesystem của executable. [Canary](custom-cli-hardened.log)

Cùng mã máy ELF trong cả ba gói. Các gói đã qua kiểm tra version, SHA-256 và khởi động GUI. Thay DEB cùng phiên bản trong hồ sơ thử nghiệm bảo toàn snapshot dữ liệu. [ELF](custom-cli-package-parity.log) · [GUI](custom-cli-package-ui.log) · [Dữ liệu](custom-cli-data-regression.json)

Hai bài soak từ checkpoint trước dùng binary lưu ở `dist-packages/v1.6.2/pre-custom-cli-env/`. Không chuyển kết quả soak sang SHA mới. Các bài Rust, frontend, upgrade và codec trước bản vá áp dụng cho SHA trước. Bản Linux vẫn là Release Candidate.

### Soak sau khi đối chiếu checkpoint

Idle đã hoàn tất 3.600 giây trên gói trước bản vá, kết thúc ở 231,73 MiB PSS với 117 FD. PSS trung vị của 8 mẫu đầu sau warm-up và 8 mẫu cuối lần lượt là 235,63 và 233,60 MiB. Production đang chạy. Tại mốc 88 vòng và 3.600 giây, PSS recovery trung vị của 8 vòng đầu và 8 vòng gần nhất lần lượt là 310,22 và 386,91 MiB, FD trung vị giữ 127. Chưa có kết quả hồi phục cuối workload. [Idle](idle-retry/samples.jsonl) · [Production](production-retry/samples.jsonl)

## Sandbox filesystem Custom CLI trên Linux

Custom CLI chạy qua Bubblewrap ở Studio, NLE, AI review và các probe. Chế độ tạo và sửa được ghi vào workspace, còn Chat, Plan và Review được đọc. Prompt và cấu hình MCP sang sandbox qua bind chỉ đọc. Home và thư mục tạm riêng. Probe chạy với thư mục tạm riêng và runtime hệ thống. Kết nối mạng vẫn khả dụng cho provider và broker. Phạm vi này áp dụng cho các luồng Custom CLI không tương tác trên Linux. Windows, macOS và terminal tương tác cần cơ chế bảo vệ riêng.

Canary trên DEB xác nhận truy cập workspace, chặn tệp tổng hợp ngoài workspace và symlink trỏ tới tệp đó, chặn ghi ở Chat, giữ thư mục tạm ghi được và giữ map biến môi trường được cấp. Chế độ đọc và ghi cũng được thử với Bubblewrap. DEB và RPM khai báo phụ thuộc Bubblewrap. AppImage dùng Bubblewrap đã cài trên host. Ba gói khởi động GUI và có cùng mã máy ELF. [Canary](custom-cli-fs.log) · [GUI](custom-cli-fs-package-ui.log) · [ELF](custom-cli-fs-package-parity.log) · [SHA-256](custom-cli-fs-release.log)

Tại checkpoint của lượt production trên bộ cài trước bản vá, đã ghi 105 mẫu recovery tới 4290,72 giây. PSS tiến trình cây trung vị của tám lần hồi phục đầu và tám lần gần nhất lần lượt là 310,22 và 447,05 MiB. WebKit anonymous PSS tăng từ 167,09 lên 245,44 MiB. FD trung vị giữ 127. Bài soak chưa đạt mốc 120 phút sản xuất và chưa có 15 phút hồi phục cuối, nên xu hướng này chưa xác định mức bộ nhớ sau workload. [Mẫu production](production-retry/samples.jsonl)

Mốc Linux là Release Candidate. Các bộ cài v1.6.2 trước thay đổi được lưu trong `dist-packages/v1.6.2/pre-custom-cli-env/` và `dist-packages/v1.6.2/pre-custom-cli-filesystem/`.

Smoke trên DEB có sandbox hoàn tất một vòng production với hai project thử nghiệm. Hủy một Custom CLI không làm dừng project còn lại. Hai MP4 xuất đúng thư mục và FFmpeg giải mã hết không lỗi. SQLite trả `integrity_check=ok`. Workspace giảm từ 3.327.657.291 xuống 1.728.093.986 byte dung lượng biểu kiến sau khi dọn cache build, chênh 1.599.563.305 byte. Đã kiểm tra lại SHA-256, version và payload cả ba bộ cài sau khi dọn. [Smoke](custom-cli-fs-production-smoke.log) · [Cleanup](custom-cli-fs-cleanup.log) · [Xác minh sau dọn](custom-cli-fs-post-cleanup.log)

### Production soak chạy lại trên DEB có sandbox

Lượt chạy trước kết thúc ở khoảng 73 phút, sau 107 vòng. Harness tìm được chữ E2E-Aeri nhưng bốn lần bấm không cập nhật dự án đã mở trong SQLite. Ảnh lỗi vẫn hiển thị CapCraft đang chọn và Aeri còn trong thư viện. Fixture có 73 export hoàn tất và SQLite trả `integrity_check=ok`. Chưa xác định nguyên nhân thao tác UI bị bỏ qua. Harness mới bấm ngay giữa nhãn OCR và chờ xác nhận recency sau từng lần bấm trước khi đi tiếp. [Ảnh lỗi](production-retry/failure.png) · [Nhật ký trước](production-retry.log)

Lượt chạy mới dùng DEB có sandbox với 7.200 giây sản xuất và 900 giây nghỉ. Một bài agent và chuyển dự án riêng giúp tách ảnh hưởng của export tới PSS, đặc biệt là vùng anonymous của WebKit. [Log production mới](production-fs.log) · [Chẩn đoán agent](agent-memory-diagnostic.log)

Idle chạy đủ 3.600 giây trên DEB có sandbox và thoát thành công. PSS trung vị của tám mẫu sau warm-up và tám mẫu cuối lần lượt là 206,59 và 226,08 MiB. RSS tương ứng giảm từ 560,42 xuống 542,04 MiB. Cả hai cửa sổ đo có 117 FD và ba tiến trình. PSS chịu ảnh hưởng của tỷ lệ chia sẻ các trang thư viện. [Idle DEB](idle-fs/samples.jsonl)

Bài đối chứng 50 vòng agent chạy cả hai biến thể. Sau 5 phút nghỉ, WebKit anonymous PSS trung vị của tám mẫu cuối là 160,07 MiB cho DEB và 162,72 MiB cho thử nghiệm memo Markdown. Memo không chứng minh giảm bộ nhớ giữ lại và đã được gỡ khỏi cây mã nguồn. [DEB](agent-memory-diagnostic/samples.jsonl) · [Memo](memo-memory-diagnostic/samples.jsonl)

Hai đối chứng tiếp theo dùng cùng bài agent. Một giữ bản DEB và nhập prompt bằng bàn phím để loại đường paste. Một bỏ lệnh xóa cache WebKit định kỳ trong bản test, giữ dọn SQLite và allocator. Hai biến thể được đo riêng để tránh trộn nguyên nhân. [Bàn phím](typed-memory-diagnostic.log) · [Cache WebKit](cache-memory-diagnostic.log)

WebKitGTK áp dụng cấu hình `WebsiteDataManager::set_memory_pressure_settings` cho tiến trình mạng. Tiến trình dựng trang nhận cấu hình khi khởi tạo `WebContext`. Một bản chẩn đoán Wry cục bộ dùng điểm cấu hình này, poll 20 giây và không đặt ngưỡng kill. Bản chẩn đoán được build tách với các gói phát hành. [WebKitGTK](https://webkitgtk.org/reference/webkit2gtk/2.42.3/struct.MemoryPressureSettings.html) · [Đối chứng WebContext](pressure-memory-diagnostic.log)

### Kết quả production 120 phút

DEB có sandbox chạy 7.221,38 giây sản xuất và 900,07 giây nghỉ trong cùng tiến trình. Hoàn tất 179 vòng và 120 final export, chia đều cho Aeri và CapCraft. Mỗi MP4 được FFmpeg giải mã hết. SQLite trả `integrity_check=ok` và dịch vụ kết thúc với mã 0. Bài dùng Custom CLI fixture và HyperFrames thật. [Log](production-fs.log) · [Mẫu thô](production-fs/samples.jsonl)

| Giai đoạn | PSS cả cây | Anonymous PSS WebKit | FD | Tiến trình |
| --- | ---: | ---: | ---: | ---: |
| 10 phút đầu, trung vị các mẫu giữa vòng | 257,72 MiB | 138,06 MiB | 127 | 3 |
| 10 phút cuối, trung vị các mẫu giữa vòng | 329,11 MiB | 237,28 MiB | 127 | 3 |
| 8 mẫu nghỉ cuối | 355,88 MiB | 233,68 MiB | 126 | 3 |

Anonymous PSS gần như đi ngang từ khoảng phút 90 và chỉ giảm nhẹ khi nghỉ. Chênh lệch PSS tổng trong lúc nghỉ chịu ảnh hưởng của trang file-backed. Mức giữ lại trong WebKit vẫn cần xử lý. Gate thời lượng và export đạt. Linux v1.6.2 tiếp tục ở trạng thái Release Candidate.

### Kết quả đối chứng RAM

Nhập prompt bằng bàn phím, bỏ xóa cache WebKit định kỳ và giảm motion đều giữ xu hướng tăng trong workload agent. Anonymous PSS WebKit trung vị sau nghỉ lần lượt là 164,23, 161,07 và 189,42 MiB. Mẫu đối chứng gốc là 160,07 MiB. [Bàn phím](typed-memory-diagnostic/samples.jsonl) · [Cache](cache-memory-diagnostic/samples.jsonl) · [Motion](motion-memory-diagnostic/samples.jsonl)

Bản thử WebContext hoàn tất 31 vòng, 22 final export và 5 phút nghỉ. Anonymous PSS WebKit trung vị tăng từ 132,04 MiB ở 10 phút đầu lên 155,49 MiB ở 10 phút tiếp theo và còn 165,20 MiB sau nghỉ. Bản thử chưa chứng minh loại bỏ xu hướng tăng hoặc bộ nhớ giữ lại. Các biến thể chẩn đoán không được đưa vào bộ cài. Chưa xác định được nhóm cấp phát giữ RAM trong WebKit. [Mẫu WebContext](pressure-memory-diagnostic/samples.jsonl) · [Mẫu swap](webkit-swap-samples.jsonl)

Harness xác nhận chuyển dự án qua SQLite theo từng lần bấm và báo lỗi nếu desktop thoát khi đang lấy mẫu hoặc trả mã lỗi khi đóng. Smoke native của harness đạt. [Nhật ký smoke](soak-harness-smoke.log)

### WebKit trên X11 thiếu DRI3

Profiling WebKitGTK cho thấy JS heap của bài agent trở về khoảng 8 MiB sau nghỉ, trong khi anonymous PSS còn khoảng 125 MiB. Trong bài thử WebKit độc lập, 12.000 lần chạy script với chuỗi khác nhau giữ thêm khoảng 6 MiB anonymous PSS so với cùng script. Khi tắt riêng DMA-BUF hoặc compositing trong hai bài agent chẩn đoán trên Xephyr, anonymous PSS sau nghỉ giảm còn khoảng 81 MiB. Chỉ chuyển Skia sang CPU vẫn giữ khoảng 120 MiB. Các kết quả khoanh vùng phần chênh lớn vào đường đồ họa WebKit của phiên X11 thử nghiệm thiếu DRI3. [Mẫu gốc](webkit-sample/samples.jsonl) · [DMA-BUF](webkit-dmabuf/samples.jsonl) · [Compositing](webkit-compositing/samples.jsonl) · [Skia](webkit-skia/samples.jsonl)

Bản vá kiểm tra extension DRI3 trên kết nối X11 mà GTK thực sự sử dụng. Nếu thiếu extension, WebKit dùng software compositing qua `HardwareAccelerationPolicy::Never`. X11 có DRI3 và các backend khác tiếp tục theo policy của hệ thống. [API WebKitGTK](https://webkitgtk.org/reference/webkit2gtk/stable/property.Settings.hardware-acceleration-policy.html)

| Hai bài 10 phút production và 2 phút nghỉ | DEB hiện tại | Binary v1.6.2 có bản vá |
| --- | ---: | ---: |
| WebKit anonymous PSS, 4 mẫu recovery đầu | 123,61 MiB | 82,92 MiB |
| WebKit anonymous PSS, 4 mẫu recovery cuối | 143,25 MiB | 94,93 MiB |
| WebKit anonymous PSS, 4 mẫu nghỉ cuối | 139,68 MiB | 94,05 MiB |
| PSS cả cây, 4 mẫu nghỉ cuối | 311,14 MiB | 231,02 MiB |
| Vòng / final export | 14 / 10 | 14 / 10 |

Cả hai bài dùng Custom CLI fixture và HyperFrames thật. Mỗi export được FFmpeg giải mã hết. Harness xác nhận SQLite và mã thoát ứng dụng. Tổng PSS có phần biến thiên do trang thư viện chia sẻ. Anonymous PSS vẫn tăng trong tải trên bản vá, dù thấp hơn ở cả ba giai đoạn. [DEB](webkit-fallback-baseline/samples.jsonl) · [Bản vá](webkit-fallback-candidate/samples.jsonl)

AppDir dùng binary có bản vá đạt 13 mẫu video, 5 audio và seek. AV1 phát được với codec trong AppDir. Phép thử chạy thẳng binary không phát AV1 trên cả baseline lẫn bản vá. Soak 120 phút chưa chạy lại trên binary này. Bộ cài hiện tại vẫn là v1.6.2 Release Candidate. [Codec và seek](webkit-fallback-appdir-multimedia/multimedia-native-report.json) · [AV1 baseline trực tiếp](webkit-av1-baseline/multimedia-native-report.json) · [AV1 bản vá trực tiếp](webkit-av1-candidate/multimedia-native-report.json)

## Đóng gói lại bản vá xuất RAEA

Final gọi preset Master. Khi RAEA đã ghi video nhưng trả lỗi, FrameBridge vẫn báo lỗi và giữ MP4 có luồng hình, thời lượng hợp lệ cùng tệp manifest nếu có. Bản xem thử nằm trong `out/.raea-review-<job-id>/`.

Kiểm thử nút Export Final trên DEB đã xuất MP4 6 giây, 180 frame, H.264 và Opus từ WAV ZeroTTS cục bộ. FFmpeg giải mã toàn bộ. Âm lượng trung bình đo được là −16,7 dB. Các bài Rust cho engine đạt 14 và Vitest đạt 67. [MP4 kiểm thử](raea-export-repackage-av-verified/raea-final.mp4)

AppImage và payload của DEB, RPM khởi động được trong GUI thử nghiệm. Cả ba giữ dữ liệu mẫu khi chuyển schema SQLite 6 lên 7, gồm marker trong WAL, dự án và hồ sơ agent. Ba gói khớp SHA-256 và version 1.6.2 sau khi dọn khoảng 1,72 GiB cache có thể tái tạo. [GUI và nâng cấp](raea-export-repackage-ui/packages-ui.json) · [Manifest](RELEASE_VERIFICATION.json)

Bản Linux vẫn là Release Candidate. Kết quả soak trước thuộc các binary đã ghi trong từng checkpoint. Bộ cài trước bản vá RAEA được giữ trong `dist-packages/v1.6.2/pre-raea-export-fix/`.

Bài thử 73 giây qua nút Export Final trên DEB ghi đủ 2.194 frame. RAEA báo 0 lỗi dựng hình và so khớp frame, rồi trả mã 1 ở hậu kiểm vì đỉnh âm thanh và khối nén vùng tối. FrameBridge giữ MP4 và manifest đúng đường dẫn xem thử, đồng thời SQLite trả `integrity_check=ok`. Bản xem thử sau đó dùng bản trộn RAEA mới và giữ nguyên bitstream hình. FFmpeg giải mã hết H.264/AAC. Âm thanh đạt −14,1 LUFS và −2,2 dBTP. Kiểm tra RAEA trên MP4 xem thử còn báo khối nén vùng tối.

Trên mẫu 60 frame từ giây thứ 10, preset Master và bitrate yêu cầu 50.000 kbit/s cho hai MP4 giống hệt theo SHA-256. Cả hai có bitrate hình khoảng 13,24 Mbit/s và bị hậu kiểm đánh lỗi khối nén vùng tối. Thử 10 bit trên RAEA Linux dừng ở frame đầu.
