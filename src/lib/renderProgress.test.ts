import { expect, test } from "vitest";
import { formatClock, parseRenderProgress } from "./renderProgress";

test("parses RAEA, x264 chunk, HyperFrames, and FFmpeg render progress with ETA", () => {
  const start = "2026-12-30T10:00:00Z";
  const now = Date.parse(start) + 60_000;

  const raea = parseRenderProgress(["frame 500/2000 rendering"], undefined, start, now);
  expect(raea.currentFrame).toBe(500);
  expect(raea.totalFrames).toBe(2000);
  expect(raea.percent).toBe(25);
  expect(raea.etaSecs).toBe(180);
  expect(raea.label).toBe("25% · 500/2000 · ~3m00s");

  const chunk = parseRenderProgress(["[raea] x264 chunk frames 750/1500"], undefined, start, now);
  expect(chunk.percent).toBe(50);
  expect(chunk.label).toBe("50% · 750/1500 · ~1m00s");

  const hf = parseRenderProgress(["Rendered 150/300"], undefined, start, now);
  expect(hf.percent).toBe(50);

  const ff = parseRenderProgress(["frame= 120 fps=30"], 480, start, now);
  expect(ff.percent).toBe(25);
  expect(ff.currentFrame).toBe(120);

  const pct = parseRenderProgress(["Encoding 42%"], undefined, start, now);
  expect(pct.percent).toBe(42);
  expect(pct.currentFrame).toBeNull();

  const applied = parseRenderProgress(["APPLIED  2194 frames rendered to out/v.mp4"], undefined, start, now);
  expect(applied.percent).toBe(100);
  expect(applied.currentFrame).toBe(2194);
});

test("falls back cleanly to elapsed clock when no frame count is present", () => {
  const start = "2026-12-30T10:00:00Z";
  const now = Date.parse(start) + 102_000;
  const fallback = parseRenderProgress(["starting raea..."], undefined, start, now);
  expect(fallback.percent).toBeNull();
  expect(fallback.label).toBe("01:42");
  expect(formatClock(3665)).toBe("1:01:05");
});
