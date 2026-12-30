export interface RenderProgress {
  percent: number | null;
  currentFrame: number | null;
  totalFrames: number | null;
  elapsedSecs: number;
  etaSecs: number | null;
  label: string;
}

function formatDurationCompact(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  if (s >= 3600) {
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return `${h}h${String(m).padStart(2, "0")}m`;
  }
  if (s >= 60) {
    const m = Math.floor(s / 60);
    const rem = s % 60;
    return `${m}m${String(rem).padStart(2, "0")}s`;
  }
  return `${s}s`;
}

export function formatClock(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
  }
  return `${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

export function parseRenderProgress(
  logs: string[],
  knownTotalFrames?: number,
  startedAt?: string,
  nowMs: number = Date.now()
): RenderProgress {
  const startMs = startedAt ? Date.parse(startedAt) : NaN;
  const elapsedSecs = Number.isFinite(startMs) ? Math.max(0, Math.floor((nowMs - startMs) / 1000)) : 0;

  let currentFrame: number | null = null;
  let totalFrames: number | null =
    knownTotalFrames && Number.isFinite(knownTotalFrames) && knownTotalFrames > 0
      ? Math.round(knownTotalFrames)
      : null;
  let percent: number | null = null;

  for (let i = logs.length - 1; i >= 0; i--) {
    const line = logs[i];
    // 1. x264 chunk frames 500/2194
    const chunkMatch = /x264 chunk frames\s+(\d+)\s*\/\s*(\d+)/i.exec(line);
    if (chunkMatch) {
      currentFrame = Number(chunkMatch[1]);
      totalFrames = Number(chunkMatch[2]);
      break;
    }
    // 2. APPLIED 2194 frames rendered to ...
    const appliedMatch = /^\s*APPLIED\s+(\d+)\s+frames\s+rendered/i.exec(line);
    if (appliedMatch) {
      const count = Number(appliedMatch[1]);
      currentFrame = count;
      totalFrames = count;
      percent = 100;
      break;
    }
    // 3. RAEA / HyperFrames / Remotion: "frame 120/2194", "120 / 2194 frames", "Rendered 120/300"
    const fracMatch =
      /(?:frame|rendered)\s+(\d+)\s*\/\s*(\d+)/i.exec(line) ??
      /\b(\d+)\s*\/\s*(\d+)\s*frames?\b/i.exec(line);
    if (fracMatch) {
      currentFrame = Number(fracMatch[1]);
      totalFrames = Number(fracMatch[2]);
      break;
    }
    // 4. FFmpeg: "frame= 120"
    const ffmpegMatch = /\bframe=\s*(\d+)\b/i.exec(line);
    if (ffmpegMatch) {
      currentFrame = Number(ffmpegMatch[1]);
      break;
    }
    // 5. Generic percentage: "42%" (ignore "100%" only if from unrelated noise — bounded 0..100)
    const pctMatch = /\b(\d{1,3}(?:\.\d+)?)\s*%/.exec(line);
    if (pctMatch) {
      const val = Number(pctMatch[1]);
      if (val >= 0 && val <= 100) {
        percent = Math.round(val);
        break;
      }
    }
  }

  if (percent === null && currentFrame !== null && totalFrames !== null && totalFrames > 0) {
    percent = Math.min(100, Math.max(0, Math.round((currentFrame / totalFrames) * 100)));
  }

  let etaSecs: number | null = null;
  if (percent !== null && percent > 0 && percent < 100 && elapsedSecs >= 2) {
    etaSecs = Math.max(1, Math.round((elapsedSecs * (100 - percent)) / percent));
  }

  let label: string;
  if (percent !== null && currentFrame !== null && totalFrames !== null) {
    label = etaSecs !== null
      ? `${percent}% · ${currentFrame}/${totalFrames} · ~${formatDurationCompact(etaSecs)}`
      : `${percent}% · ${currentFrame}/${totalFrames}`;
  } else if (percent !== null) {
    label = etaSecs !== null
      ? `${percent}% · ~${formatDurationCompact(etaSecs)}`
      : `${percent}%`;
  } else if (currentFrame !== null) {
    label = `f${currentFrame} · ${formatClock(elapsedSecs)}`;
  } else {
    label = formatClock(elapsedSecs);
  }

  return { percent, currentFrame, totalFrames, elapsedSecs, etaSecs, label };
}
