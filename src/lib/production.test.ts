import { expect, test } from "vitest";
import { applyRender, measuredProgress, renderPercent } from "./production";

test("only a verified completion reaches 100", () => {
  expect(measuredProgress("rendering 40/80")).toBe(.5);
  expect(measuredProgress("Encoding 23%")).toBe(.23);
  expect(measuredProgress("cpu 45%")).toBeUndefined();
  expect(renderPercent("running", 1)).toBe(99);
  expect(renderPercent("failed", 1)).toBeNull();
  expect(renderPercent("completed")).toBe(100);
});
test("a replacement job does not inherit logs, progress or late completion", () => {
  const event = { projectId:"A", jobId:"1", logLine:"render 1/4", status:"running", outputPath:null, error:null,updatedAt:"1" };
  const first = applyRender(undefined, event);
  const next = applyRender(first,{...event,jobId:"2",updatedAt:"2",logLine:null});
  expect(next.logs).toEqual([]);
  expect(next.progress).toBeUndefined();
  expect(applyRender(next,{...event,status:"completed"})).toBe(next);
});

test("uses the native HyperFrames global pct instead of the stage-local counter", () => {
  expect(measuredProgress('@hf-progress {"code":"assemble","done":4,"total":4,"pct":99}')).toBe(.99);
  expect(measuredProgress('@hf-progress {"pct":"100"}')).toBeUndefined();
  expect(measuredProgress('@hf-progress {')).toBeUndefined();
});
