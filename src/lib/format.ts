import type { DiscoveredModel } from "../types";

export function formatTimecode(seconds: number, fps = 30): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "00:00.00";
  const mins = Math.floor(seconds / 60);
  const secs = Math.floor(seconds % 60);
  const frames = Math.floor((seconds - Math.floor(seconds)) * Math.max(1, fps));
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}.${String(frames).padStart(2, "0")}`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  let val = bytes;
  while (val >= 1024 && i < units.length - 1) {
    val /= 1024;
    i++;
  }
  return `${val.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

export interface ModelProviderGroup {
  provider: string;
  models: DiscoveredModel[];
}

export function groupModelsByProvider(
  models: DiscoveredModel[],
  query = ""
): ModelProviderGroup[] {
  const q = query.trim().toLowerCase();
  const filtered = q
    ? models.filter(
        (m) =>
          m.id.toLowerCase().includes(q) ||
          m.name.toLowerCase().includes(q) ||
          (m.provider ?? "").toLowerCase().includes(q)
      )
    : models;

  const map = new Map<string, DiscoveredModel[]>();
  for (const m of filtered) {
    const key = m.provider?.trim() || "default";
    const bucket = map.get(key) ?? [];
    bucket.push(m);
    map.set(key, bucket);
  }

  return Array.from(map.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([provider, items]) => ({ provider, models: items }));
}

export function computeVirtualWindow(
  totalCount: number,
  scrollTop: number,
  viewportHeight: number,
  itemHeight: number,
  overscan = 4
): { startIndex: number; endIndex: number; offsetTop: number; totalHeight: number } {
  if (totalCount <= 0 || itemHeight <= 0) {
    return { startIndex: 0, endIndex: 0, offsetTop: 0, totalHeight: 0 };
  }
  const totalHeight = totalCount * itemHeight;
  const rawStart = Math.floor(scrollTop / itemHeight) - overscan;
  const startIndex = Math.max(0, rawStart);
  const visibleCount = Math.ceil(Math.max(viewportHeight, itemHeight) / itemHeight) + overscan * 2;
  const endIndex = Math.min(totalCount, startIndex + visibleCount);
  return {
    startIndex,
    endIndex,
    offsetTop: startIndex * itemHeight,
    totalHeight,
  };
}
