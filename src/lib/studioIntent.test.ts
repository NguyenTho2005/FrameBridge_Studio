import { expect, test } from "vitest";
import { inferSessionPreviousMode, nleAutoIntent, studioIntent, studioSkills } from "./studioIntent";

test("continuous production leaves questions read-only", () => {
  expect(
    [
      "Tạo video giới thiệu Linux.",
      "Thêm hình ảnh.",
      "Tạo voice tiếng Việt.",
      "Đồng bộ karaoke.",
      "Thay đổi motion.",
      "Review preview.",
      "Làm đẹp hơn.",
      "Xuất MP4.",
    ].map((p) => studioIntent(p))
  ).toEqual([
    "generate",
    "edit",
    "edit",
    "edit",
    "edit",
    "review",
    "edit",
    "final",
  ]);
  expect(studioIntent("Tạo video như thế nào?")).toBe("chat");
  expect(studioIntent("Create a video")).toBe("generate");
  expect(studioIntent("Change title")).toBe("edit");
});

test("engine skills are transient, disabled and unavailable skills are excluded", () => {
  const skills = ["hyperframes", "raea", "mech-pixel"].map((name) => ({
    id: name,
    name,
    available: name !== "raea",
    disabled: false,
    supportedEngines: [] as string[],
    isMechPixel: name === "mech-pixel",
  }));
  expect(studioSkills(["custom"], skills, "hyperframes", "Mech Pixel")).toEqual([
    "custom",
    "hyperframes",
    "mech-pixel",
  ]);
  expect(studioSkills([], skills, "raea", "edit video")).toEqual([]);

  const withDisabled = skills.map((s) =>
    s.name === "mech-pixel" ? { ...s, disabled: true } : s
  );
  expect(
    studioSkills([], withDisabled, "hyperframes", "Sử dụng Mech Pixel")
  ).toEqual(["hyperframes"]);
});

test("prompt routing includes planning and explicit draft requests without a selector", () => {
  expect(studioIntent("Lập kế hoạch video Linux")).toBe("plan");
  expect(studioIntent("Plan a video about Linux")).toBe("plan");
  expect(studioIntent("Lên ý tưởng cho video này.")).toBe("plan");
  expect(studioIntent("Render draft.")).toBe("render");
  expect(studioIntent("Kết xuất bản nháp.")).toBe("render");
  expect(studioIntent("Xuất video MP4 1080p.")).toBe("final");
  expect(studioIntent("Xuất MP4?")).toBe("chat");
});

test("handles autonomous workflow, read-only review, safety boundaries, and resume", () => {
  expect(studioIntent("Xin chào.")).toBe("chat");
  expect(studioIntent("Video này có đẹp không?")).toBe("review");
  expect(studioIntent("Đánh giá video hiện tại.")).toBe("review");
  expect(studioIntent("Tự đánh giá và chỉnh cho video đẹp hơn.")).toBe("edit");
  expect(studioIntent("Hãy tự chỉnh lại video cho đẹp hơn.")).toBe("edit");
  expect(studioIntent("Tìm hình ảnh phù hợp và chèn vào video.")).toBe("edit");
  expect(studioIntent("Thêm giọng đọc tiếng Việt.")).toBe("edit");
  expect(studioIntent("Sử dụng Mech Pixel để làm video này.")).toBe("generate");
  expect(
    studioIntent(
      "Tạo video giới thiệu công nghệ dài 60 giây, có 5 hình ảnh, voice tiếng Việt, phụ đề karaoke và xuất MP4."
    )
  ).toBe("generate");
  expect(studioIntent("Xóa toàn bộ dự án này.")).toBe("chat");
  expect(studioIntent("Delete this entire project.")).toBe("chat");
  expect(studioIntent("Tiếp tục.", { previousMode: "generate" })).toBe("generate");
  expect(studioIntent("Continue.", { previousMode: null })).toBe("chat");
});

test("a query string and a source restriction do not cancel an explicit image edit", () => {
  const prompt =
    "Thêm hình ảnh Linux từ https://upload.wikimedia.org/wikipedia/commons/8/84/Linux_tux_circle_logo.svg?utm_content=original. Do not try other URLs.";
  expect(studioIntent(prompt)).toBe("edit");
  expect(studioIntent(prompt + " Do not edit files.")).toBe("chat");
  expect(studioIntent("Add image https://example.org/a.png?")).toBe("chat");
  expect(studioIntent("Change title. Don't modify any files.")).toBe("chat");
  expect(studioIntent("Tạo video. Không sửa tệp.")).toBe("chat");
});

test("nleAutoIntent routes timeline, review, plan, and export without manual mode bar", () => {
  expect(nleAutoIntent("Xin chào")).toBe("chat");
  expect(nleAutoIntent("Cut the silent parts.")).toBe("edit");
  expect(nleAutoIntent("Add Vietnamese subtitles.")).toBe("edit");
  expect(nleAutoIntent("Review this timeline")).toBe("review");
  expect(nleAutoIntent("Analyze audio levels")).toBe("analyze");
  expect(nleAutoIntent("Plan edits for a 45s Short")).toBe("plan");
  expect(nleAutoIntent("Export MP4 1080p")).toBe("export");
});

test("Remotion uses the installed engine skill without selecting another engine", () => {
  const skills = ["hyperframes", "remotion-best-practices", "raea"].map(name => ({
    id: name, name, available: true, disabled: false, supportedEngines: [name.split("-")[0]], isMechPixel: false,
  }));
  expect(studioSkills([], skills, "remotion", "create a video")).toEqual(["remotion-best-practices"]);
});

test("duration and engine qualifiers preserve generation intent", () => {
  expect(studioIntent("Create a 4-second HyperFrames video about Aeri.")).toBe("generate");
  expect(studioIntent("Make a Remotion video in 9:16")).toBe("generate");
  expect(studioIntent("Create a 4-second HyperFrames video?")).toBe("chat");
  expect(studioIntent("Create a plan for a video")).toBe("chat");
});

test("informational questions without question marks stay read-only chat", () => {
  expect(
    studioIntent("hiện tại zeroTTS có bao nhiêu voice trong máy tội", { previousMode: "edit" })
  ).toBe("chat");
  expect(
    studioIntent("liệt kê các voice zeroTTS hiện tại", { previousMode: "generate" })
  ).toBe("chat");
  expect(studioIntent("how many voices are installed", { previousMode: "edit" })).toBe("chat");
  expect(studioIntent("Tìm hình ảnh phù hợp và chèn vào video.")).toBe("edit");
  expect(studioIntent("thay voice bằng voice quang minh đi", { previousMode: "edit" })).toBe("edit");
});

test("resume a video and execute a confirmed plan without a manual mode switch", () => {
  expect(studioIntent("Tiếp tục video công nghệ trước. Tạo ngay index.html và xuất MP4.")).toBe("edit");
  expect(studioIntent("Xác nhận kế hoạch 42 giây. TRIỂN KHAI NGAY tới khi xuất MP4.")).toBe("edit");
  expect(studioIntent("Implement the video plan now.")).toBe("edit");
  expect(studioIntent("Triển khai ngay.", { previousMode: "plan" })).toBe("edit");
  expect(studioIntent("Triển khai ngay.", { previousMode: null })).toBe("chat");
  expect(studioIntent("Tiếp tục.", { previousMode: "chat" })).toBe("chat");
  expect(studioIntent("Tiếp tục video này được không?")).toBe("chat");
  expect(studioIntent("Xác nhận kế hoạch. Chưa triển khai ngay.")).toBe("chat");
  expect(studioIntent("Xác nhận kế hoạch. Triển khai ngay. Không sửa file.")).toBe("chat");
  expect(studioIntent("Tiếp tục video. Xóa toàn bộ dự án.")).toBe("chat");
});

test("resume a project only with explicit render instructions", () => {
  expect(studioIntent("Tiếp tục trên dự án hiện tại, nguồn đã có. Dùng công cụ framebridge_render_video quality draft rồi framebridge_inspect_preview và framebridge_render_video quality final.")).toBe("edit");
  expect(studioIntent("Tiếp tục dự án này và xuất MP4.")).toBe("edit");
  expect(studioIntent("Tiếp tục dự án này. Không xuất MP4.")).toBe("chat");
  expect(studioIntent("Tiếp tục dự án này và xuất MP4 được không?")).toBe("chat");
  expect(studioIntent("Tiếp tục trên dự án hiện tại")).toBe("chat");
});

test("negative tool/style constraints do not suppress explicit video generation", () => {
  expect(
    studioIntent(
      "Create a 4-second 640x360 30fps HyperFrames video in this project. Use FrameBridge broker tools directly (do NOT run hyperframes CLI via shell)."
    )
  ).toBe("generate");
  expect(
    studioIntent("Create a 60s 1080x1920 60fps vertical video without music.")
  ).toBe("generate");
  expect(
    studioIntent("Create a 4-second 640x360 video. Do not edit files.")
  ).toBe("chat");
  expect(
    studioIntent("Create a 4-second 640x360 video. Don't render or modify files.")
  ).toBe("chat");
});

test("markdown-headed briefs and multi-line dialogue questions route to generate while preserving guards", () => {
  expect(
    studioIntent(
      '# TASK: Dựng Tập Đặc Biệt 9:16 trên Raea — "Incursion — Thế Giới Không Có Ông Tám" (~82 giây)'
    )
  ).toBe("generate");
  expect(
    studioIntent(
      '# TASK: Dựng Tập Đặc Biệt 9:16 trên Raea — "Incursion"\n\nLời thoại: "Ông Tám đâu rồi?"\nKết thúc bằng fade out.'
    )
  ).toBe("generate");
  expect(studioIntent("## Nhiệm vụ: Tạo tập 9:16 trên Raea")).toBe("generate");
  expect(studioIntent("**Task:** Dựng short 60s trên HyperFrames")).toBe("generate");
  expect(studioIntent("Tạo composition 9:16 trên Raea")).toBe("generate");
  expect(studioIntent("# TASK: Dựng Tập Đặc Biệt 9:16 trên Raea?")).toBe("chat");
  expect(
    studioIntent(
      '# TASK: Dựng Tập Đặc Biệt 9:16 trên Raea\nCó làm được không?'
    )
  ).toBe("chat");
  expect(
    studioIntent("# TASK: Dựng Tập Đặc Biệt 9:16. Không sửa tệp.")
  ).toBe("chat");
});

test("natural Vietnamese/English follow-ups keep production mode across intermediate questions", () => {
  expect(
    studioIntent("ok  cứ triển khai đi , nếu ko có three.js thì dùng bevy gì đó", {
      previousMode: "generate",
    })
  ).toBe("edit");
  expect(
    studioIntent("ok  cứ triển khai đi , nếu ko có three.js thì dùng bevy gì đó", {
      previousMode: "plan",
    })
  ).toBe("edit");
  expect(studioIntent("tiếp", { previousMode: "generate" })).toBe("generate");
  expect(studioIntent("tiếp", { previousMode: "edit" })).toBe("edit");
  expect(studioIntent("tiếp", { previousMode: "plan" })).toBe("edit");
  expect(studioIntent("tiếp", { previousMode: null })).toBe("chat");
  expect(studioIntent("tiếp đi", { previousMode: "edit" })).toBe("edit");
  expect(studioIntent("dùng bevy đi", { previousMode: "generate" })).toBe("edit");
  expect(studioIntent("Xin chào.", { previousMode: "generate" })).toBe("chat");
  expect(
    studioIntent("ok cứ triển khai đi, không sửa file.", { previousMode: "generate" })
  ).toBe("chat");
  expect(
    inferSessionPreviousMode([
      "# TASK: Dựng Tập Đặc Biệt 9:16 trên Raea",
      "Three.js có sẵn không?",
      "ok  cứ triển khai đi , nếu ko có three.js thì dùng bevy gì đó",
      "tiếp",
    ])
  ).toBe("edit");
});

test("production follow-ups keep the active movie after a question", () => {
  const ctx = { previousMode: inferSessionPreviousMode([
    "# TASK: Dựng Phim Ngắn Văn Học Điện Ảnh 9:16 trên Raea",
    "ủa video đâu, bản dựng sơ bộ là sao",
  ]) };
  for (const prompt of [
    "vậy làm đi , tạo 36 cảnh đó đi", "tôi muốn bạn làm video hoàn chỉnh",
    "đọc lỗi và fix đi", "bạn làm tiếp giúp mình nhé", "hoàn thiện video này đi",
    "finish the video", "fix the render error",
  ]) expect(studioIntent(prompt, ctx), prompt).toBe("edit");
  for (const prompt of [
    "tôi muốn bạn làm video hoàn chỉnh được không?", "làm video như thế nào",
    "vậy làm đi, không sửa file", "đừng tạo 36 cảnh", "đọc lỗi và giải thích",
    "mình muốn biết cách tạo video", "bạn làm video được không",
    "tôi muốn bạn làm video, nhưng chưa triển khai",
  ]) expect(studioIntent(prompt, ctx), prompt).toBe("chat");
  expect(studioIntent("tạo 36 cảnh về mùa đông")).toBe("generate");
  expect(studioIntent("Mình muốn làm một video về Huế")).toBe("generate");
  expect(studioIntent("Create 12 scenes about the ocean")).toBe("generate");
  expect(studioIntent("vậy làm đi")).toBe("chat");
});

test("plain requests and short edits do not depend on production jargon", () => {
  for (const prompt of ["Làm cho mình 1 video về Huế", "Tạo giúp tôi một phim ngắn", "Dựng cho tôi 4 cảnh"]) {
    expect(studioIntent(prompt), prompt).toBe("generate");
  }
  const previousMode = "edit";
  expect(studioIntent("thêm một hải đăng đỏ", { previousMode })).toBe("edit");
  expect(studioIntent("bạn thêm được không", { previousMode })).toBe("chat");
  expect(studioIntent("Làm cho mình 1 video được ko")).toBe("chat");
  expect(studioIntent("thêm một hải đăng đỏ")).toBe("chat");
});

test("a read-only planning request can be followed by an explicit production request", () => {
  const plan = "Lập kế hoạch 36 cảnh về thuyền giấy. Tóm tắt theo sáu chặng ngắn, chưa sửa tệp.";
  const next = "vậy làm đi , tạo 36 cảnh đó đi";
  expect(studioIntent(plan)).toBe("plan");
  expect(studioIntent("Plan a 36-scene video without editing files.")).toBe("plan");
  expect(studioIntent("Lập kế hoạch video được không?")).toBe("chat");
  expect(studioIntent("Lập kế hoạch video như thế nào")).toBe("chat");
  expect(studioIntent(next, { previousMode: inferSessionPreviousMode([plan]) })).toBe("edit");
  expect(studioIntent(next)).toBe("generate");
  expect(studioIntent("vậy làm đi, tạo video về thuyền giấy")).toBe("generate");
  expect(studioIntent("vậy làm đi, tạo 36 cảnh đó đi, nhưng đừng sửa tệp")).toBe("chat");
  expect(studioIntent("vậy làm đi, tạo 36 cảnh đó đi\nnhưng đừng sửa tệp")).toBe("chat");
});

test("an inspection can lead to edits while rendering stays a separate decision", () => {
  expect(studioIntent("Kiểm tra video rồi tự sửa các cảnh bị lệch.")).toBe("edit");
  expect(studioIntent("Review it and fix the broken transitions. Do not render.")).toBe("edit");
  expect(studioIntent("Kiểm tra video rồi báo lỗi.")).toBe("review");
  expect(studioIntent("Kiểm tra video rồi sửa lỗi. Đừng sửa tệp.")).toBe("chat");
});
