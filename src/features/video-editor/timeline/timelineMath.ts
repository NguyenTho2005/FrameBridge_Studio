import { US_PER_SEC, type NleClip, type NleTimeline, type RationalFps, type TimeUs, type TrackKind } from "../types";

export function fpsAsNumber(fps: RationalFps): number {
  return fps.den > 0 ? fps.num / fps.den : 30;
}

export function frameDurationUs(fps: RationalFps): TimeUs {
  return Math.round((US_PER_SEC * (fps.den || 1)) / (fps.num || 30));
}

export function formatTimecode(timeUs: TimeUs, fps: RationalFps): string {
  const c = Math.max(0, Math.floor(timeUs));
  const totalSecs = Math.floor(c / US_PER_SEC);
  const h = Math.floor(totalSecs / 3600);
  const m = Math.floor((totalSecs % 3600) / 60);
  const s = totalSecs % 60;
  const fpsInt = Math.max(1, Math.round(fpsAsNumber(fps)));
  const remUs = c % US_PER_SEC;
  const f = Math.min(fpsInt - 1, Math.floor((remUs * (fps.num || 30)) / (US_PER_SEC * (fps.den || 1))));
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)}:${pad(f)}`;
}

export function formatRulerTime(timeUs: TimeUs): string {
  const secs = Math.max(0, Math.floor(timeUs / US_PER_SEC));
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function recomputeDuration(tl: NleTimeline): NleTimeline {
  let maxEnd = 0;
  for (const tr of tl.tracks) {
    for (const c of tr.clips) {
      maxEnd = Math.max(maxEnd, c.startUs + c.durationUs);
    }
  }
  return { ...tl, durationUs: maxEnd };
}

export function snapTimeUs(
  tl: NleTimeline,
  rawUs: TimeUs,
  thresholdUs: TimeUs,
  playheadUs: TimeUs
): TimeUs {
  let best = Math.max(0, Math.round(rawUs));
  let bestDist = thresholdUs + 1;
  const check = (cand: TimeUs) => {
    const d = Math.abs(cand - rawUs);
    if (d <= thresholdUs && d < bestDist) {
      bestDist = d;
      best = Math.max(0, Math.round(cand));
    }
  };
  check(0);
  check(playheadUs);
  for (const m of tl.markers) check(m.timeUs);
  for (const tr of tl.tracks) {
    for (const c of tr.clips) {
      check(c.startUs);
      check(c.startUs + c.durationUs);
    }
  }
  return best;
}

export function createDefaultClip(
  kind: NleClip["kind"],
  name: string,
  startUs: TimeUs,
  durationUs: TimeUs,
  assetId: string | null = null
): NleClip {
  return {
    id: crypto.randomUUID(),
    name,
    kind,
    assetId,
    startUs: Math.max(0, Math.round(startUs)),
    durationUs: Math.max(100_000, Math.round(durationUs)),
    sourceInUs: 0,
    sourceOutUs: Math.max(100_000, Math.round(durationUs)),
    speed: 1,
    speedRamp: [],
    reverse: false,
    freezeFrameUs: null,
    transform: { x: 0, y: 0, scaleX: 1, scaleY: 1, rotationDeg: 0, anchorX: 0.5, anchorY: 0.5 },
    crop: { top: 0, bottom: 0, left: 0, right: 0 },
    flipH: false,
    flipV: false,
    opacity: 1,
    blendMode: "normal",
    color: {
      enabled: true,
      exposure: 0,
      brightness: 0,
      contrast: 0,
      saturation: 1,
      temperature: 0,
      tint: 0,
      highlights: 0,
      shadows: 0,
      whites: 0,
      blacks: 0,
      sharpen: 0,
      vignette: 0,
      hueShiftDeg: 0,
      lift: { r: 0, g: 0, b: 0, luma: 0 },
      gamma: { r: 0, g: 0, b: 0, luma: 0 },
      gain: { r: 0, g: 0, b: 0, luma: 0 },
      curves: { master: [[0, 0], [1, 1]], r: [[0, 0], [1, 1]], g: [[0, 0], [1, 1]], b: [[0, 0], [1, 1]] },
      lutPath: null,
      lutIntensity: 1,
    },
    masks: [],
    chromaKey: { enabled: false, colorHex: "#00FF00", tolerance: 0.18, softness: 0.08, spillSuppression: 0.3 },
    lumaKey: { enabled: false, threshold: 0.08, tolerance: 0.12, softness: 0.05, invert: false },
    trackMatteClipId: null,
    effects: [],
    transitionIn: null,
    transitionOut: null,
    keyframes: [],
    audio: {
      volume: 1,
      pan: 0,
      muted: false,
      fadeInUs: 0,
      fadeOutUs: 0,
      eqLowDb: 0,
      eqMidDb: 0,
      eqHighDb: 0,
      compressorEnabled: false,
      noiseReduction: 0,
      voiceEnhance: false,
      normalizeLufs: null,
      pitchSemitones: 0,
      preservePitch: true,
      duckingEnabled: false,
      duckingAmountDb: -10,
    },
    text: null,
    subtitles: [],
    graphic: null,
    linkedClipId: null,
    groupId: null,
    compoundId: null,
    colorTag: null,
    enabled: true,
  };
}

export function splitClipAt(tl: NleTimeline, clipId: string, splitUs: TimeUs): NleTimeline {
  const minSlice = Math.max(16_666, frameDurationUs(tl.fps));
  const nextTracks = tl.tracks.map((tr) => {
    if (tr.locked) return tr;
    const idx = tr.clips.findIndex((c) => c.id === clipId);
    if (idx === -1) return tr;
    const clip = tr.clips[idx];
    const endUs = clip.startUs + clip.durationUs;
    if (splitUs <= clip.startUs + minSlice || splitUs >= endUs - minSlice) return tr;

    const leftDur = Math.round(splitUs - clip.startUs);
    const rightDur = Math.round(endUs - splitUs);
    const srcDelta = Math.round(leftDur * clip.speed);

    const left: NleClip = {
      ...clip,
      durationUs: leftDur,
      sourceOutUs: clip.sourceInUs + srcDelta,
      transitionOut: null,
    };
    const right: NleClip = {
      ...structuredClone(clip),
      id: crypto.randomUUID(),
      startUs: Math.round(splitUs),
      durationUs: rightDur,
      sourceInUs: left.sourceOutUs,
      transitionIn: null,
      linkedClipId: null,
    };
    const clips = [...tr.clips];
    clips.splice(idx, 1, left, right);
    return { ...tr, clips };
  });
  return recomputeDuration({ ...tl, tracks: nextTracks });
}

export function deleteClips(tl: NleTimeline, clipIds: Set<string>, ripple: boolean): NleTimeline {
  const nextTracks = tl.tracks.map((tr) => {
    if (tr.locked) return tr;
    const removed = tr.clips.filter((c) => clipIds.has(c.id));
    if (!removed.length) return tr;
    let remaining = tr.clips.filter((c) => !clipIds.has(c.id));
    if (ripple) {
      removed.sort((a, b) => b.startUs - a.startUs);
      for (const r of removed) {
        const rEnd = r.startUs + r.durationUs;
        remaining = remaining.map((c) =>
          c.startUs >= rEnd ? { ...c, startUs: Math.max(0, c.startUs - r.durationUs) } : c
        );
      }
    }
    return { ...tr, clips: remaining };
  });
  return recomputeDuration({ ...tl, tracks: nextTracks });
}

export function findPreferredTrackIndex(tl: NleTimeline, preferredKinds: TrackKind[]): number {
  for (const k of preferredKinds) {
    const idx = tl.tracks.findIndex((t) => t.kind === k);
    if (idx !== -1) return idx;
  }
  return 0;
}
