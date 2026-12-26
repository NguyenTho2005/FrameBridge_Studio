import { expect, it } from "vitest";
import { attachPreview, seekPreview, restorePreviewSeek } from "./previewSource";

it("attaches a preview once and applies the latest seek after metadata arrives", () => {
  const video = {
    dataset: { previewSrc: "local.mp4" }, src: "", readyState: 0, currentTime: 0, duration: 6,
  } as unknown as HTMLVideoElement;
  seekPreview(video, 1);
  expect(video.src).toBe("local.mp4");
  seekPreview(video, 7);
  restorePreviewSeek(video);
  expect(video.currentTime).toBe(6);
  video.currentTime = 4;
  restorePreviewSeek(video);
  expect(video.currentTime).toBe(4);
  video.dataset.previewSrc = "other.mp4";
  attachPreview(video);
  expect(video.src).toBe("local.mp4");
});

it("seeks immediately on an already loaded video", () => {
  const video = { src: "local.mp4", readyState: 2, currentTime: 0 } as HTMLVideoElement;
  seekPreview(video, 1.5);
  expect(video.currentTime).toBe(1.5);
});
