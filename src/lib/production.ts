import type { RenderStreamEvent, RenderJobRecord } from "../types";

export function renderPercent(status: string, progress?: number | null) {
  if (status === "completed") return 100;
  if (status !== "running" || progress == null || !Number.isFinite(progress)) return null;
  return Math.max(0, Math.min(99, Math.floor(progress * 100)));
}

export function measuredProgress(line: string) {
  const clean = line.replace(/\x1b\[[0-9;]*m/g, "");
  if (clean.trimStart().startsWith("@hf-progress ")) {
    try {
      const { pct } = JSON.parse(clean.slice(clean.indexOf("{")));
      return Number.isFinite(pct) && pct >= 0 && pct <= 100 ? pct / 100 : undefined;
    } catch { return undefined; }
  }
  const frames = clean.match(/(?:frames?|render(?:ing|ed)?)\s*[:=]?\s*(\d+)\s*\/\s*(\d+)/i);
  if (frames && +frames[2] > 0 && +frames[1] <= +frames[2]) return +frames[1] / +frames[2];
  const percent = clean.match(/(?:render(?:ing|ed)?|progress|encoding)\b[^%\n]*?\b(\d+(?:\.\d+)?)\s*%/i);
  if (percent && +percent[1] <= 100) return +percent[1] / 100;
}

export type LiveRender = RenderJobRecord & { logs: string[]; updatedAt: string };
export function applyRender(previous: LiveRender | undefined, e: RenderStreamEvent): LiveRender {
  const time = e.updatedAt ?? new Date().toISOString();
  const same = previous?.id === e.jobId ? previous : undefined;
  if (previous && (time < previous.updatedAt || (same && !["running","queued"].includes(same.status)))) return previous;
  const logs = same?.logs ?? [];
  return {
    projectId: e.projectId, id: e.jobId, engineId: e.engineId ?? "", quality: e.quality ?? "draft",
    startedAt: same?.startedAt ?? time, updatedAt: time, entryFile: null,
    finishedAt: ["running","queued"].includes(e.status) ? null : time,
    status: e.status, error: e.error, outputPath: e.outputPath,
    progress: measuredProgress(e.logLine ?? "") ?? same?.progress,
    logs: e.logLine ? [...logs.slice(-79), e.logLine.slice(-2048)] : logs,
  };
}
