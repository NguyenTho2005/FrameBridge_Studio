import { describe, expect, test } from "vitest";
import { formatFbmediaUrl } from "./ipc";

describe("formatFbmediaUrl", () => {
  test("encodes Unix and macOS paths with spaces and Vietnamese characters", () => {
    expect(formatFbmediaUrl("/home/user/Dự án 1/video việt.mp4", 3, false)).toBe(
      "fbmedia://localhost/home/user/D%E1%BB%B1%20%C3%A1n%201/video%20vi%E1%BB%87t.mp4?v=3"
    );
  });

  test("formats Windows drive paths using http://fbmedia.localhost for WebView2", () => {
    expect(
      formatFbmediaUrl("C:\\Users\\Tho\\Dự án\\video việt.mp4", 7, true)
    ).toBe(
      "http://fbmedia.localhost/C:/Users/Tho/D%E1%BB%B1%20%C3%A1n/video%20vi%E1%BB%87t.mp4?v=7"
    );
  });
});
