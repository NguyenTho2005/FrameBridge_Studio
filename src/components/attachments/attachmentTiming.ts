import { ipc } from "../../lib/ipc";

let enabled = false;
let measuring = false;

export function enableAttachmentTiming() {
  enabled = true;
}

export function measureAttachmentFrames(phase: string) {
  if (!enabled || measuring) return;
  measuring = true;
  let previous = performance.now();
  const deltas: number[] = [];
  const measure = (timestamp: number) => {
    deltas.push(Math.max(0, timestamp - previous));
    previous = timestamp;
    if (deltas.length < 24) {
      requestAnimationFrame(measure);
      return;
    }
    measuring = false;
    const sorted = [...deltas].sort((a, b) => a - b);
    const avgMs = deltas.reduce((sum, value) => sum + value, 0) / deltas.length;
    void ipc.reportFrameMetrics({
      phase, avgMs, p95Ms: sorted[Math.floor(sorted.length * .95)], maxMs: sorted.at(-1) ?? 0,
      fps: avgMs > 0 ? 1000 / avgMs : 0, dropped: deltas.filter((value) => value > 20).length, samples: deltas.length,
    }).catch(() => {});
  };
  requestAnimationFrame(measure);
}
