# FrameBridge Studio 1.5.5 · Release Candidate

## Nâng cấp từ 1.5.4

Đóng cửa sổ cũ sau khi hoàn tất công việc. Giữ nguyên tài khoản Linux và các đường dẫn XDG. Mã ứng dụng vẫn là `io.framebridge.ruststudio`, tên chương trình vẫn là `framebridge-rust-studio`. Hai bản dùng schema 7. Bản mới không cần chuyển đổi dữ liệu 1.5.4 hoặc tạo bản sao cơ sở dữ liệu cho lần mở bình thường.

[7 đường nâng cấp](upgrade-matrix.log) đều PASS với hồ sơ XDG riêng cho từng cặp. Đã mở ứng dụng cũ và mới, không nhập lại dự án hay cấu hình lại trên bản mới. DEB và RPM chạy từ nội dung giải nén. Cài đè cấp hệ thống và nâng cấp trên máy Linux sạch chưa được xác minh.

| Từ 1.5.4 | Sang AppImage | Sang DEB | Sang RPM |
|---|---|---|---|
| AppImage | [PASS](upgrade/AppImage-AppImage.json) | [PASS](upgrade/AppImage-deb.json) | [PASS](upgrade/AppImage-rpm.json) |
| DEB | [PASS](upgrade/deb-AppImage.json) | [PASS](upgrade/deb-deb.json) | Chưa thử |
| RPM | [PASS](upgrade/rpm-AppImage.json) | Chưa thử | [PASS](upgrade/rpm-rpm.json) |

Các phép so sánh bao gồm ID và nội dung bảng dự án, profile OpenCode và custom CLI, session, hội thoại, media, model ZeroTTS, giọng thử nghiệm, đường dẫn skill, thiết lập giao diện, file nguồn, video cũ và timeline NLE tạo qua giao dịch. Đã kiểm tra integrity và khóa ngoại. Một số bản ghi được tạo trực tiếp bằng SQLite. Đây là kiểm tra bảo toàn dữ liệu. Quyền đăng nhập thực, mọi engine tùy chỉnh và mọi model trên máy khác chưa được chứng minh. Giữ nguyên các thư mục model, skill và engine hiện có. Có thể phải đăng nhập lại nếu nhà cung cấp hết hạn phiên.

- [WAL từ schema 6 lên 7](packages-ui/packages-ui.json) PASS trên cả ba định dạng. Bản sao trước migration có dữ liệu WAL.
- [Chặn mở trùng](active-job-guard.log) PASS với tiến trình 1.5.4 thật và trạng thái tác vụ được đặt trong SQLite thử nghiệm. Bản cũ chưa có khóa nên kiểm tra còn phụ thuộc khả năng đọc /proc trên Linux. Nên đóng phiên bản cũ trước khi thay gói.
- [Kiểm tra metadata](verify.log), [nội dung gói](audit.json), [đối chiếu mã ELF](binary-parity.json), [SHA256](../../../dist-packages/SHA256SUMS). AppImage dùng lại nền runtime 1.5.4, thay chương trình và AppStream sau khi so sánh thư viện động cần thiết.

## Ma trận bổ sung cho 47 hạng mục cũ

Số thứ tự theo [ma trận gốc](../v1.5.4/master/README.md). Bằng chứng cũ chỉ áp dụng cho bản đã thử. Trạng thái dưới đây ghi rõ giới hạn của lần kiểm tra này.

| Mục | Kết quả và phạm vi |
|---|---|
| 1–2 | PASS với [hộp duyệt hơn 300 giây](live/wait.log), [ảnh trước khi duyệt](live/wait-over-300.png) và [kiểm thử thời hạn](rust). Bỏ nhịp giả 30 giây. Chỉ tạm dừng thời hạn nhàn rỗi khi có yêu cầu duyệt thật hoặc render desktop có giới hạn riêng. |
| 3–5 | [Hai phiên song song](livepair/results.json) có mã dự án riêng. Lần thử trước bản sửa đã ghi nhầm thông báo quota là hoàn thành. Khôi phục toàn bộ transport và tự tiếp tục mọi bước chưa xác minh. Không tự gửi lại giao dịch. |
| 6–8 | [Định tuyến](testlog) và [HyperFrames tự chọn](live/wait-start.png) PASS cho câu lệnh tiếp tục và xuất đã thử. |
| 9–11 | [Custom CLI, RPC, HTTP](adapter-final/agents.json) PASS với fixture. Custom MCP ngoài ứng dụng và tự chọn skill RAEA, Remotion bằng nhà cung cấp thật còn UNVERIFIED. |
| 12–16 | [Broker song song](dual-final/verified.json) PASS với RPC thử nghiệm, tải ảnh thật, ZeroTTS và hai MP4 khác nhau. [ZeroTTS GUI](gui-rc.log) PASS. Tìm kiếm Internet tự chủ từ đầu sau nâng cấp chưa được thử đủ. |
| 17–19 | Edge TTS có [kiểm thử retry](rust). Faster Whisper BLOCKED vì thiếu model. [Khung hình phụ đề](live/frames.png) đã xem, chưa đối chiếu từng từ. |
| 20–24 | [Xóa dự án](deletion-rc/report.json) PASS trên fixture. [Kiểm thử media](rust) có kiểm tra tham chiếu. Chưa xác minh hết ba lựa chọn xóa media qua GUI. |
| 25–28 | [Hai engine](parallel-final), [ba agent thử nghiệm](concurrency-three), [hàng đợi](concurrency-queue), [hai tác vụ broker](dual-final). Kiểm tra vòng tiến độ khi lỗi trên mọi engine còn thiếu. |
| 29–33 | [Remotion](remotion/draft.mp4), [HyperFrames](live/mimo.mp4), [RAEA và HyperFrames](parallel-final), [NLE H.264 và AAC](nle-rc.log). Remotion được thử trên ứng viên trước trong đợt 1.5.5. Chưa có ba video hoàn chỉnh cùng prompt do agent thật làm sau nâng cấp. |
| 34–38 | [GUI](gui-rc.log) PASS với 5 workspace, 2 theme, 7 kích thước và phản hồi nút. [AppImage](multimedia-final.log) phát 14 video gồm bản MiMo và 5 tệp âm thanh, có kiểm tra tua. Chưa có toàn bộ tổ hợp ngôn ngữ và tỉ lệ màn hình. |
| 39–41 | [Đo idle](idle-rc/idle-benchmark.json), [kích thước gói](binary-parity.json), [frontend](build). Chưa có đủ số đo GPU, đỉnh RAM riêng của model và render hay bài thử 120 phút. |
| 42–45 | Đã kiểm tra gói và nâng cấp như trên. Giữ các gói khôi phục trong dist-packages vì chưa đạt Stable. |
| 46–47 | [Rust](rust) 178 đạt, 7 bỏ qua từ trước. [Frontend](testlog) 64 đạt. Có kiểm tra quyền broker, sandbox và đường dẫn. Chưa xác minh đầy đủ an toàn mọi nguồn tải bên ngoài. Giữ RC. |

## Agent thật

- OpenCode dùng `opencode/mimo-v2.6-flash-free` ở hồ sơ riêng. [Các lượt và kết quả giải mã](live/opencode.json) phân biệt job render và lượt chat. Dùng lại 5 PNG và 8 WAV có sẵn. Sau một số lần dừng và mở hội thoại mới, agent đã render nháp, kiểm tra preview và xuất [MP4 dọc 42 giây](live/mimo.mp4). [Phát trên AppImage](live/playback/play-2.png). Lần đầu chat ghi source_unchanged. Lần kiểm tra sau khi sửa đã giữ được yêu cầu duyệt hơn 300 giây và hoàn thành render nhưng nhà cung cấp hết lượt miễn phí khi trả lời. Trạng thái hoàn tất chat sau sửa chỉ được xác minh bằng test tự động. Cả hai lần đều có tệp final giải mã được. Không coi đây là PASS trọn quy trình từ prompt trống.
- Antigravity kiểm tra lại video cũ trong phiên trước. [Lượt song song](livepair/results.json) bị quota. [Codex](agents.log) hết credit. Đã thêm kiểm thử nhận diện giới hạn của cả ba nhà cung cấp. Không mua lượt hoặc tự thay cấu hình mặc định.
- [Gemini](adapter-final/agents.json) PASS tin nhắn ngắn. Bỏ qua Claude và xKiro theo yêu cầu.

## Đo cùng kịch bản

[Phép đo](idle-rc.log) trên Xephyr có bài chạy dài đồng thời. Một lần đo mỗi bản. Thời gian hiện cửa sổ 113 → 115 ms. PSS cây tiến trình sau 30 giây 228,01 → 223,60 MiB. RSS 565424 → 565696 KiB. CPU nhàn rỗi 0,08% → 0,16% một lõi. 114 → 115 FD. Cả hai có 3 tiến trình và p95 khung hình 17 ms, không rớt khung trong 90 mẫu khởi động. Không suy rộng ra hiệu năng playback liên tục.

## Chạy dài và quyết định phát hành

[63 vòng, 42 bản xuất](soak-rc/log), 1.824 giây hoạt động và 90 giây nghỉ trên DEB 1.5.5 giải nén. Hai agent CLI thử nghiệm chạy chồng thời gian, đổi dự án và hủy riêng tác vụ. MP4 được giải mã bằng FFmpeg và mỗi vòng kiểm tra SQLite. Lần trước [dừng sau vòng 44](soak-final/log) do thao tác chọn dự án theo tọa độ chưa đổi sang CapCraft. Đã thêm kiểm tra tên dự án vừa mở trước khi gửi. TTS, tải ảnh và các workspace được kiểm tra riêng.

[Chuỗi đo](soak-rc/samples.jsonl) và [thống kê](soak-rc/summary.json) cho thấy PSS cây tiến trình ban đầu 229,82 MiB. Trung vị một agent 384,33 MiB, hai agent 385,81 MiB, lúc lấy mẫu xuất 544,93 MiB. Đỉnh quan sát khi xuất 615,96 MiB. Trung bình sau 5 vòng đầu 279,76 MiB, 5 vòng cuối 431,01 MiB. Sau nghỉ còn 430,38 MiB với 3 tiến trình, 121 FD, 0 render đang chạy hoặc xếp hàng. Không còn PID đã lấy mẫu sau khi đóng. RSS WebKit WebProcess tăng từ 301356 lên 431944 KiB, Rust từ 221900 lên 262512 KiB. Số tin nhắn và bản xuất trong hồ sơ cũng tăng. PSS chịu tác động của các tiến trình dùng chung thư viện. Chưa tách được bộ nhớ lưu cache, lịch sử dự án và bộ nhớ rò rỉ. Điều kiện ổn định bộ nhớ chưa đạt.

Soak dùng fixture CLI, không tính là hai nhà cung cấp thật cùng sản xuất video. Các bài trên RC trước chưa chạy lại trên bản đóng gói cuối đều giữ nguyên giới hạn bằng chứng. Thay đổi sau lần thử OpenCode gồm nhận diện thông báo hết quota, không sửa engine. [Bản cuối](../../../dist-packages/SHA256SUMS) giữ lại 1.5.4 và ứng viên rollback cũ, không xóa dữ liệu thật.

## Kiểm tra cuối

Sau thời điểm nhà cung cấp thông báo đặt lại quota, Antigravity đã tiếp tục dự án 42 giây, gọi framebridge_inspect_preview và nhận kết quả [trong GUI](live/agy-rc-result.png) với [log](live/agy-rc.log). Đây là lượt đọc và đánh giá lại video hiện hữu.

[Dọn bộ nhớ đệm](cleanup.log) bằng script dự án. Dung lượng cấp phát trong thư mục dự án từ 10.533.019.648 xuống khoảng 1.500.870.000 byte, thu hồi khoảng 8,41 GiB thực tế. Dung lượng biểu kiến sau dọn khoảng 1,488 GB với 4.277 tệp thường. Script ước tính 8,68 GiB trước khi trừ phần dùng chung. Git chiếm 451 MiB, các gói và bản khôi phục 473 MiB. Không xóa lịch sử Git hoặc gói cũ để cố đạt mục tiêu 500 MiB.

[Trước](storage-before.json) và [sau](storage-after.json) trùng khớp theo các chỉ số đã đo trên dữ liệu thật ở chế độ chỉ đọc, gồm 5 dự án, 5 phiên, 5 hồ sơ và 1 model. SQLite integrity OK và 0 lỗi khóa ngoại. [Kiểm tra sau dọn](post-clean.log) và [mở lại ba gói](post-ui.log) đều PASS. Không biên dịch lại sau khi dọn.
