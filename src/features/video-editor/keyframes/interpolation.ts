import type { EasingKind, KeyframeTrack, SpeedPoint, TimeUs } from "../types";

export function bezierSample(u: number, p1: number, p2: number): number {
  const inv = 1 - u;
  return 3 * inv * inv * u * p1 + 3 * inv * u * u * p2 + u * u * u;
}

export function bezierDeriv(u: number, p1: number, p2: number): number {
  const inv = 1 - u;
  return 3 * inv * inv * p1 + 6 * inv * u * (p2 - p1) + 3 * u * u * (1 - p2);
}

export function solveCubicBezier(targetX: number, x1: number, y1: number, x2: number, y2: number): number {
  if (targetX <= 0) return 0;
  if (targetX >= 1) return 1;
  let lo = 0;
  let hi = 1;
  let u = targetX;
  for (let i = 0; i < 8; i++) {
    const err = bezierSample(u, x1, x2) - targetX;
    if (Math.abs(err) < 1e-6) return bezierSample(u, y1, y2);
    if (err < 0) lo = u;
    else hi = u;
    const d = bezierDeriv(u, x1, x2);
    if (Math.abs(d) < 1e-6) u = 0.5 * (lo + hi);
    else {
      const next = u - err / d;
      u = next > lo && next < hi ? next : 0.5 * (lo + hi);
    }
  }
  for (let i = 0; i < 12; i++) {
    const mid = 0.5 * (lo + hi);
    const val = bezierSample(mid, x1, x2);
    if (Math.abs(val - targetX) < 1e-6) return bezierSample(mid, y1, y2);
    if (val < targetX) lo = mid;
    else hi = mid;
  }
  return bezierSample(0.5 * (lo + hi), y1, y2);
}

export function applyEasing(
  t: number,
  easing: EasingKind,
  bezier: [number, number, number, number] | null
): number {
  const x = Math.max(0, Math.min(1, t));
  switch (easing) {
    case "linear":
      return x;
    case "hold":
      return x >= 1 ? 1 : 0;
    case "easeIn":
      return x * x * x;
    case "easeOut": {
      const inv = 1 - x;
      return 1 - inv * inv * inv;
    }
    case "easeInOut":
      return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
    case "bezier": {
      const [x1, y1, x2, y2] = bezier ?? [0.25, 0.1, 0.25, 1.0];
      return solveCubicBezier(
        x,
        Math.max(0, Math.min(1, x1)),
        y1,
        Math.max(0, Math.min(1, x2)),
        y2
      );
    }
  }
}

export function evaluateKeyframeTrack(
  track: KeyframeTrack,
  relTimeUs: TimeUs,
  defaultValue: number
): number {
  if (!track.keyframes.length) return defaultValue;
  const sorted = [...track.keyframes].sort((a, b) => a.timeUs - b.timeUs);
  if (sorted.length === 1) return sorted[0].value;
  const firstT = sorted[0].timeUs;
  const lastT = sorted[sorted.length - 1].timeUs;
  const span = Math.max(1, lastT - firstT);

  let t = relTimeUs;
  if (track.loopMode === "loop" && relTimeUs >= firstT) {
    t = firstT + ((relTimeUs - firstT) % span);
  } else if (track.loopMode === "pingPong" && relTimeUs >= firstT) {
    const cycle = span * 2;
    const phase = (relTimeUs - firstT) % cycle;
    t = phase <= span ? firstT + phase : lastT - (phase - span);
  }

  if (t <= firstT) return sorted[0].value;
  if (t >= lastT) return sorted[sorted.length - 1].value;

  for (let i = 0; i < sorted.length - 1; i++) {
    const a = sorted[i];
    const b = sorted[i + 1];
    if (t >= a.timeUs && t <= b.timeUs) {
      const norm = (t - a.timeUs) / Math.max(1, b.timeUs - a.timeUs);
      return a.value + (b.value - a.value) * applyEasing(norm, a.easing, a.bezier);
    }
  }
  return defaultValue;
}

export function evaluateSpeedAt(points: SpeedPoint[], constantSpeed: number, p: number): number {
  if (!points.length) return Math.max(0.1, Math.min(10, constantSpeed));
  const sorted = [...points].sort((a, b) => a.position - b.position);
  const x = Math.max(0, Math.min(1, p));
  if (x <= sorted[0].position) return Math.max(0.1, Math.min(10, sorted[0].speed));
  if (x >= sorted[sorted.length - 1].position)
    return Math.max(0.1, Math.min(10, sorted[sorted.length - 1].speed));
  for (let i = 0; i < sorted.length - 1; i++) {
    const a = sorted[i];
    const b = sorted[i + 1];
    if (x >= a.position && x <= b.position) {
      const frac = (x - a.position) / Math.max(1e-6, b.position - a.position);
      return Math.max(0.1, Math.min(10, a.speed + (b.speed - a.speed) * frac));
    }
  }
  return Math.max(0.1, Math.min(10, constantSpeed));
}

export function timelineUsToSourceUs(
  relTimeUs: TimeUs,
  clipDurationUs: TimeUs,
  points: SpeedPoint[],
  constantSpeed: number
): TimeUs {
  if (clipDurationUs <= 0 || relTimeUs <= 0) return 0;
  if (!points.length) return Math.round(relTimeUs * Math.max(0.1, Math.min(10, constantSpeed)));
  const sorted = [...points].sort((a, b) => a.position - b.position);
  const target = Math.min(1, relTimeUs / clipDurationUs);
  const clampSpeed = (speed: number) => Math.max(0.1, Math.min(10, speed));
  let previous = 0;
  let speed = clampSpeed(sorted[0].speed);
  let area = 0;
  for (const point of sorted) {
    const next = Math.max(0, Math.min(1, point.position));
    const nextSpeed = clampSpeed(point.speed);
    if (next > previous) {
      const span = Math.min(target, next) - previous;
      const slope = (nextSpeed - speed) / (next - previous);
      area += span * (speed + 0.5 * slope * span);
      if (target <= next) return Math.round(area * clipDurationUs);
    }
    previous = next;
    speed = nextSpeed;
  }
  return Math.round((area + (target - previous) * speed) * clipDurationUs);
}
