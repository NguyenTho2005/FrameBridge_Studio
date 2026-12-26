# FrameBridge Studio 1.5.4 · Release Candidate

Đối chiếu checklist ngày 25/12 từ 07:50, phần hội thoại còn truy cập được, Git, mã đang sửa, log và gói thử ngày 26/12. Không thể khôi phục mọi mục lịch sử bị lược. Loại xKiro và Claude khỏi phạm vi theo yêu cầu mới nhất.

## Kết quả theo yêu cầu

**28/47 (59.6%) VERIFIED** trong phạm vi nêu từng dòng. 16 PARTIAL, 3 BLOCKED. Không cộng điểm phần làm dở. Đây là tỷ lệ theo yêu cầu, không phải tỷ lệ qua mọi tổ hợp provider, hệ điều hành và engine. Các cột kiểm thử độc lập với mức hoàn thành.

P = qua phạm vi ghi nhận trong đợt này. F = chỉ có fixture. H = bằng chứng lịch sử v1.5.4. U = chưa xác minh hoặc không áp dụng. B = bị chặn. Một ca native có thể dùng engine thật và agent fixture. Cột gói chỉ ghi thử nghiệm trên artifact, không tính chạy từ target. Đường dẫn bắt đầu bằng ../ trỏ tới bằng chứng trước đợt này, ngoại trừ packages-ui được chạy lại.

|#|Yêu cầu|Triển khai và xác minh|Tự động|Live|Gói|Bằng chứng|Phạm vi hoặc việc còn lại|
|---|---|---|---|---|---|---|---|
|1|Giới hạn 300 giây|VERIFIED|P|P|H|[live](live)|Đã vượt 300 giây. Hồ sơ QA đặt riêng 900 giây vẫn hết hạn.|
|2|Adaptive timeout|VERIFIED|P|H|H|[rust.log](rust.log)|Không bỏ trần tổng do người dùng đặt.|
|3|Kết nối lại|PARTIAL|F|U|U|[rust.log](rust.log)|Chưa chứng minh khôi phục mọi transport khi đứt mạng.|
|4|Phiên agent theo dự án|VERIFIED|P|P|U|[livepair/results.json](livepair/results.json)|Hai lượt, hai ID ổn định. Không suy ra mọi CLI đều resume native.|
|5|Khôi phục sau gián đoạn|PARTIAL|F|P|U|[live](live)|Cần gửi lượt tiếp tục. Không tự phát lại thao tác đang dang dở.|
|6|Tự nhận diện ý định|PARTIAL|P|P|U|[frontend.log](frontend.log)|Chưa đủ ma trận prompt mơ hồ và đa ngôn ngữ.|
|7|Bỏ chọn mode thủ công|VERIFIED|P|P|H|[livepair](livepair)|Không chọn mode trong GUI.|
|8|Skill HyperFrames tự động|VERIFIED|P|P|H|[live](live)|Đọc tài liệu bố cục dọc và motion. Không chọn skill thủ công.|
|9|Skill RAEA tự động|PARTIAL|P|H|U|[../unified-agent/live-raea-agy](../unified-agent/live-raea-agy)|Chưa lặp lại với cả hai provider.|
|10|Skill Remotion tự động|PARTIAL|F|U|U|[remotion](remotion)|Đã kiểm tra engine, chưa có trace skill từ provider thật.|
|11|Agent tùy chỉnh|PARTIAL|F|U|F|[adapters/agents.json](adapters/agents.json)|CLI, RPC, HTTP kiểm tra bằng fixture. Chưa đủ phiên MCP bên ngoài.|
|12|Nghiên cứu Internet|VERIFIED|P|P|H|[live](live)|Quyền đọc GitHub giới hạn theo phiên.|
|13|Tìm ảnh không cần khóa bổ sung|VERIFIED|P|P|H|[live](live)|Chỉ nguồn công khai trong lượt kiểm tra.|
|14|Tải ảnh thật|VERIFIED|P|P|H|[broker/verified.json](broker/verified.json)|Metadata do agent cung cấp chưa phải bằng chứng bản quyền.|
|15|Chèn ảnh vào video|VERIFIED|P|P|P|[live/final-review.png](live/final-review.png)|Năm ảnh Twemoji đã có mặt trong video và được phát lại.|
|16|ZeroTTS|VERIFIED|P|P|H|[final-ui/ui-e2e.json](final-ui/ui-e2e.json)|WAV 48 kHz. Chưa định chuẩn mọi độ dài.|
|17|Edge TTS|VERIFIED|P|P|U|[tts/tts-subtitles-e2e.json](tts/tts-subtitles-e2e.json)|Kiểm tra tiếng Việt bằng SRT và ASS.|
|18|Faster Whisper|BLOCKED|U|B|U|[../../../../src-tauri/src/audio_studio/catalog.rs](../../../../src-tauri/src/audio_studio/catalog.rs)|Không có model và runtime được cài trong Audio Studio.|
|19|Karaoke|PARTIAL|F|P|U|[live/final-review.png](live/final-review.png)|Chưa đối chiếu timing từng từ trên hai lượt mới.|
|20|Quản lý dự án|VERIFIED|P|P|P|[deb-confirm/report.json](deb-confirm/report.json)|Hồ sơ XDG riêng.|
|21|Ba chế độ xóa|VERIFIED|P|P|P|[deb-confirm/report.json](deb-confirm/report.json)|Có hủy, khôi phục, từ chối tên sai.|
|22|Quyền thư mục ngoài|VERIFIED|P|P|P|[deb-confirm/report.json](deb-confirm/report.json)|Đã tách Missing và External, thử bật quyền riêng.|
|23|Xóa media|PARTIAL|P|U|U|[rust.log](rust.log)|Có kiểm tra reference và Trash. Thiếu đủ ba thao tác qua GUI.|
|24|Tìm và dọn media thừa|PARTIAL|P|U|U|[rust.log](rust.log)|Từ chối yêu cầu dọn trong lúc tạo video.|
|25|Nhiều dự án|VERIFIED|P|P|F|[livepair/results.json](livepair/results.json)|Có overlap live. Hai bản render đồng thời ở pair dùng agent fixture.|
|26|Hủy độc lập|VERIFIED|F|U|F|[deb-mixed/cancel.png](deb-mixed/cancel.png)|Agent CLI kiểm soát được. Chưa thử hủy giữa hai provider thật.|
|27|Chỉ báo dự án|VERIFIED|P|P|U|[livepair/overlap.png](livepair/overlap.png)|Xác minh hai thẻ đang chạy.|
|28|Vòng tiến trình|PARTIAL|P|P|U|[live/final-render.png](live/final-render.png)|Chưa kiểm tra toàn bộ lỗi và hủy cho từng engine.|
|29|Engine Manager|VERIFIED|P|P|U|[remotion](remotion)|Cài, sửa, gỡ trong hồ sơ tạm.|
|30|Remotion|VERIFIED|P|P|U|[remotion/draft.mp4](remotion/draft.mp4)|Draft 150 khung. Final có tiếng ở ../remotion của RC trước.|
|31|HyperFrames|VERIFIED|P|P|P|[live/tech-vi.mp4](live/tech-vi.mp4)|Kiểm tra render và playback riêng.|
|32|RAEA|VERIFIED|P|H|P|[deb-mixed/cap.mp4](deb-mixed/cap.mp4)|Render 6 giây không âm thanh trong bài chạy đôi.|
|33|NLE|PARTIAL|P|H|U|[final-ui/ui-e2e.json](final-ui/ui-e2e.json)|Có clip và dialog. Export thật trước đó ở ../live-nle.|
|34|Script Studio|VERIFIED|P|P|U|[final-ui/ui-e2e.json](final-ui/ui-e2e.json)|Đã lưu và đọc lại.|
|35|Audio Studio|VERIFIED|P|P|U|[final-ui/ui-e2e.json](final-ui/ui-e2e.json)|Đo trực tiếp ZeroTTS. STT tách riêng.|
|36|Soft Neo-Brutalism|VERIFIED|P|P|P|[ui](ui)|Kiểm tra token và ảnh. Chưa đo tương phản từng control.|
|37|Light và Dark|VERIFIED|P|P|U|[final-ui/ui-e2e.json](final-ui/ui-e2e.json)|70 ảnh responsive. Chưa bao phủ đủ ngôn ngữ trên mọi kích thước.|
|38|Chuyển động|VERIFIED|P|P|U|[final-ui/ui-e2e.json](final-ui/ui-e2e.json)|Hover −1 px, nhấn +2 px, thả −1 px. Full, reduced và off.|
|39|RAM|PARTIAL|P|P|U|[final-idle/idle-benchmark.json](final-idle/idle-benchmark.json)|PSS idle tăng. Còn xu hướng WebKit ở lần soak trước.|
|40|Kích thước ứng dụng|PARTIAL|P|U|P|[audit.json](audit.json)|Giữ codec. Kích thước tăng nhẹ.|
|41|Dung lượng dự án|PARTIAL|P|U|U|[storage.txt](storage.txt)|Giữ rollback và bằng chứng cần thiết.|
|42|Kiểm tra gói native|VERIFIED|P|P|P|[../packages-ui/packages-ui.json](../packages-ui/packages-ui.json)|Chạy payload giải nén. Không cài hệ thống.|
|43|Nâng cấp|PARTIAL|P|P|P|[../packages-ui/packages-ui.json](../packages-ui/packages-ui.json)|Mô phỏng v6 với WAL, chưa upgrade trên distro sạch.|
|44|Xóa gói cũ|BLOCKED|U|U|U|[previous.sha256](previous.sha256)|Chờ Stable. Giữ bản rollback.|
|45|Dọn cache|VERIFIED|P|U|P|[cleanup.log](cleanup.log)|Chỉ dữ liệu build tái tạo thuộc dự án.|
|46|An toàn|PARTIAL|P|F|P|[audit.json](audit.json)|Kiểm tra scope, SSRF và danh sách file. Chưa audit toàn diện.|
|47|Stable|BLOCKED|U|U|U|[../final-gate/soak-30m-summary.json](../final-gate/soak-30m-summary.json)|Chưa đủ bằng chứng về bộ nhớ và sản xuất tự động.|

## Những điểm đã sửa

- P0 · Broker trước đây áp 120 giây cho cả ZeroTTS chạy CPU. Hai phiên live gặp lỗi này. ZeroTTS nay được 120 giây cộng một giây mỗi ký tự, tối đa 900 giây sau khi được cấp tài nguyên. Hỗ trợ hủy theo tác vụ. Edge vẫn có 120 giây. Đây là giới hạn riêng của tool, không ghi đè giới hạn tổng của profile. Chưa chứng minh mọi đoạn dài đều hoàn tất.
- P0 · Câu xác nhận kèm lệnh triển khai từng vào Chat khiến tải ảnh bị từ chối. Test thất bại trước bản sửa, sau đó qua cùng các ca từ chối, câu hỏi, kế hoạch và tiếp tục. Giữ kiểm tra quyền tại broker.
- P0 · Không suy giấy phép từng ảnh từ SPDX cấp repo, từ khóa con như “mit” trong “limited”, hoặc cờ do agent tự gửi. Lọc commercialOnly sau khi gom kết quả. Ảnh chưa đủ bằng chứng giữ trạng thái chưa xác nhận.
- P1 · Lấy 80 tin mỗi trang và thêm một hàng để xác định còn lịch sử. SQLite dùng thời gian và rowid để phân biệt tin cùng thời điểm. Không tải lại toàn bộ tin chỉ để kiểm tra lịch sử sản xuất. Không xóa tin cũ.
- P2 · Sửa script kiểm tra gói ghim phiên bản cũ, đọc metadata dự án, kiểm tra RPM qua libarchive và thử nâng cấp có WAL trên từng gói. Tọa độ kiểm thử xóa được đặt giữa icon thay vì sát mép.

## Đối chiếu kiểm thử

[Backend](rust.log) có 171 bài qua, 0 lỗi, 7 bài live được đánh dấu ignored từ trước. [Frontend](frontend.log) có 60 bài qua trong 18 file. [Production build](build.log) chạy tsc --noEmit và Vite. Không có script lint riêng. Không cộng bài ignored vào PASS.

[Hai provider thật](livepair/results.json) trong một ứng dụng dùng E2E-Aeri và E2E-CapCraft. Cả hai ở running cùng lúc, trả lại đúng ORBIT73 và JADE52 ở lượt sau, một session ID khác nhau cho mỗi dự án, SQLite ok. Đây là kiểm tra hội thoại. [Hai job broker](broker/verified.json) dùng RPC fixture cùng ZeroTTS thật, tải PNG thật và hai MP4 H.264/AAC riêng. [Hai engine](pair/samples.jsonl) dùng CLI fixture, HyperFrames 60 giây và RAEA 6 giây. [FFprobe và giải mã toàn bộ](decoded.json) dùng FFmpeg -xerror. Loại trừ draft_fixture.mp4 được seed trước khi chạy.

[UI](final-ui/ui-e2e.json) qua 14 kiểm tra, 5 workspace × 7 kích thước × 2 theme. Lần chạy đồng thời đầu bị mất thao tác GUI, gồm NLE không tạo clip, hộp thoại xóa và chọn Draft thay cho Final. Chạy lại riêng qua. Chưa kết luận nguyên nhân treo giao diện khi tải cao. [Xóa dự án](delete3/report.json) kiểm tra hồ sơ dùng một lần. [Remotion](remotion) được cài riêng, render thật, sửa và gỡ runtime thử. [AppImage](final-media/multimedia-native-report.json) thử 13 tổ hợp video, 5 audio và seek. Clip HyperFrames tĩnh không âm thanh không vượt phép đo thay đổi pixel. [Thử lại bằng clip động có tiếng](final-media/multimedia-native-report.json) qua cả video và audio.

## Nhật ký live và giới hạn

- Hai lượt sản xuất đầu dùng DEB của RC trước với hai hồ sơ tách biệt. Các lượt đều vượt 300 giây. Antigravity bị giới hạn 900 giây do cấu hình riêng của bài thử, OpenCode bị đóng ở cuối cửa sổ quan sát và được đánh dấu interrupted khi mở lại. Cả hai tải ảnh và có WAV nhưng chưa xuất final ở lượt đầu. Các yêu cầu đưa ảnh chưa dùng vào thùng rác bị từ chối.
- Đợt tiếp tục trên bản mới được cung cấp năm mã [Twemoji v14.0.2](https://github.com/twitter/twemoji/blob/v14.0.2/README.md#license) có giấy phép đồ họa CC BY 4.0, kèm yêu cầu ghi công. Do đã hướng dẫn nguồn ảnh, không tính là hoàn thành tự động từ prompt đầu. [Antigravity](live/agy.json) đề xuất kế hoạch, sau đó bị chặn quyền do routing Chat. Sau khi sửa và gửi lại cùng câu, broker nhận lệnh hợp lệ, xin quyền và tải đủ năm tệp. [OpenCode](live/oc.json) lưu năm ảnh trong assets/media/twemoji. Việc tệp tồn tại không chứng minh chúng đã được đăng ký hoặc xuất hiện đúng trong timeline.
- [Edge TTS](tts/tts-subtitles-e2e.json) qua chế độ SRT, ASS và burn-in. Profile trống của bài CLI không phát hiện ZeroTTS. Bài GUI dùng model có sẵn qua profile riêng đã tạo WAV thật. Không tìm thấy model Faster Whisper trong Audio Studio và không tải thêm model lớn.
- Không chạy lại Claude và xKiro. Không thay cấu hình tài khoản, không mua credit. Bài [kiểm thử lỗi truyền tải trước](../refinement/fb-extra-faults) kiểm tra ngắt ACP và HTTP sau khi gửi, chưa xác minh tự động nối lại mọi provider.

## Phát hành, nâng cấp và dữ liệu

Bản 1.5.4 vẫn là RC. [Ba gói và SHA256SUMS](../../../../dist-packages/) dùng cùng App ID io.framebridge.ruststudio. Tauri tạo DEB và RPM. Linuxdeploy lỗi khi tạo AppImage. Đã đối chiếu ELF NEEDED và sử dụng lại runtime, thư viện, GStreamer cùng hook của AppImage RC cũ, thay binary và đóng gói zstd với appimagetool. Đã chuẩn hóa quyền duyệt thư mục staging, không cài thư viện hệ thống. [Mã máy .text](text-hashes.txt) trùng nhau trên ba gói và binary release. [Audit](audit.json) kiểm tra tên file, metadata, plugin và đường dẫn runtime, không thay cho kiểm toán nội dung từng byte.

[Kiểm tra upgrade](../packages-ui/packages-ui.json) dùng schema v6 mô phỏng trong XDG tạm, giữ writer mở qua WAL. Backup v6 và database v7 đều cần integrity_check ok, còn khóa test, dự án và profile. Không thử cài toàn hệ thống. Không cần reset SQLite, profile, engine, model, voice, skill, giao diện hay ngôn ngữ để áp dụng bản này. Chưa chứng minh mọi đăng nhập bên ngoài vẫn hợp lệ. Báo cáo cũ ghi nhận một lần MCP trước đây từng nâng schema hồ sơ thật, [đối chiếu 10 bảng](../user-data-migration-check.json) không thấy mất khóa. Không khôi phục đè lên database.

Giữ [rollback](../../../../dist-packages/rollback-0ea453f0/) vì chưa đạt Stable. Không xóa gói cũ hoặc model, không gỡ engine, không đổi lockfile để ép dung lượng. [Audit dung lượng trước đây](../../../DISK_CLEANUP_REPORT.md) giải thích mốc 8,1 GB. [Đo đợt này](storage.txt) tách apparent và allocated. Không tính khoảng trống tạo tạm lúc build là mức giảm ròng so với trước đợt này.

## Kết quả bản cuối

- **Antigravity** đã dùng lại session, tải đúng 5 ảnh, dùng 4 WAV, viết composition, render draft rồi gọi inspect_preview, sửa frame đầu và render final. [Video 42 giây](live/tech-vi.mp4) chứa 1.260 khung 1080×1920, H.264 và AAC. [Khung hình](live/final-review.png) và [tiến độ 25%](live/final-render.png). [Playback dọc](portrait/multimedia-native-report.json) qua AppImage. Phép đo trước lấy cả hai dải nền nên sai khác trung bình chỉ 0,474. Đo theo tỷ lệ khung thực giữ nguyên ngưỡng 0,5, đạt 1,345. Chưa đo sai số karaoke từng từ. Không tính ca có hướng dẫn bổ sung là chạy tự động một lượt.
- [Codex và Gemini](adapters/agents.json) trả lời từ DEB giải nén. Custom CLI, HTTP và JSON-RPC chạy fixture. [Các bước xác minh chọn lọc](verification.json) không thay cho toàn bộ Stable gate.
- Hai lượt chạy agent dài dùng hai XDG khác nhau. Bài cùng cửa sổ kiểm tra hội thoại. Chưa có hai video tự sản xuất đồng thời trong một cửa sổ từ Antigravity và OpenCode.
- [Đo cùng kịch bản](final-idle/idle-benchmark.json), một lần mỗi binary, cùng lúc có workload nền nên chưa chứng minh cải thiện hiệu năng. Thời gian hiện cửa sổ 171 → 127 ms, PSS 5 giây 216,65 → 219,98 MiB, PSS 30 giây 212,77 → 218,31 MiB. RSS 30 giây 573352 → 589408 KiB. CPU idle một lõi 0,12% → 0,159%. Cả hai có 114 FD, 3 tiến trình. RAF khởi động 90 mẫu 60,9 → 61,9 fps, trung bình 16,42 → 16,16 ms và p95 19 → 17 ms. Không có phép đo VRAM đáng tin cậy. Tham khảo [ảnh trước và sau](../refinement/README.md).
- [Soak trước](../final-gate/soak-30m-summary.json) dài 1.946,54 giây, 64 chu kỳ, 44 export và 22 lần hủy. Sau 120 giây nghỉ, WebKit vẫn cao hơn 94,75 MiB so với sau khởi động nóng. Không kết luận không rò RAM. Chưa lặp soak 120 phút trên binary cuối. Ưu tiên điều tra WebKit, xác minh workflow đồng thời, kiểm tra lại phục hồi khi worker bị ngắt, STT và các trường hợp chưa đủ bằng chứng.
- Binary 14.479.928 → 14.493.400 byte. Entry JS 459,00 → 460,18 kB (gzip 138,34 → 138,69 kB). AppImage 151.906.808 → 151.910.904 B, DEB 6.508.712 → 6.515.418 B, RPM 6.547.085 → 6.553.834 B. Không gỡ phụ thuộc trong đợt này. [Hash gói mới](../../../../dist-packages/SHA256SUMS) và [hash gói trước](previous.sha256).
- [DEB chạy song song](deb-mixed/samples.jsonl) lấy mẫu PSS 241 MiB lúc đầu, 257 với một agent, 269 với hai, 1.268 khi render và 281 sau khi nghỉ. Trong lúc render có 47 tiến trình và 1.783 FD, sau đó còn 3 tiến trình và 119 FD. [Ba agent fixture](deb-three2/samples.jsonl) cùng chạy, kiểm tra đúng thư mục và SQLite. Bài đầu trả 143 sau khi thu mẫu recovery, chạy lại độc lập thoát 0.

## OpenCode và quyết định phát hành

Sau khi khởi động lại DEB, cả hai lượt trước có trạng thái interrupted trong cùng phiên. Lượt ba dùng bản cuối, cung cấp đường dẫn và thời lượng từng WAV để tránh lặp bước dò audio. Provider trả **Response still truncated after two output token continuations**. [Ba mã length](live/oc-provider-status.json) và [trạng thái failed của phiên](live/oc.json) xác nhận lỗi. Không có thay đổi index.html hay render mới. Không dùng MP4 từ các lượt lịch sử để thay thế. Không tiếp tục gửi lại vô hạn. Live production của OpenCode là **FAILED**, cổng Stable là **BLOCKED**. Không thay model hoặc mua thêm quota.

[Kiểm tra xóa từ DEB](deb-confirm/report.json) qua 17 ca, SQLite ok, mã thoát 0 sau khi chạy lại riêng. [Kiểm tra sau dọn](post-cleanup.log) bao gồm checksum của gói hiện tại và rollback. Không build lại sau bước dọn. Mục tiêu 300–500 MiB không đạt vì .git khoảng 361 MiB, hai bộ gói khoảng 315 MiB, ngoài ra còn tài liệu, ảnh, video xác minh và mã nguồn. Không xóa lịch sử Git hoặc bằng chứng cần thiết để đạt con số đó.

[Kiểm tra chỉ đọc sau khi dọn](read-only-check.json) ghi nhận SQLite v7 toàn vẹn, 5 dự án, 5 phiên, 44 tin nhắn và 5 profile. Thư mục model ZeroTTS và bốn skill được đối chiếu vẫn hiện diện. Không suy ra tất cả thông tin xác thực còn hoạt động từ số lượng bản ghi.
