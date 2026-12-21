import type { SubtitleCue, TimeUs } from "../types";

export function parseSubTimestampUs(raw: string): TimeUs | null {
  const cleaned = raw.trim().replace(",", ".");
  const parts = cleaned.split(":");
  if (parts.length < 2 || parts.length > 3) return null;
  const [h, m, sPart] = parts.length === 3 ? parts : ["0", parts[0], parts[1]];
  const [secS, fracS = "0"] = sPart.split(".");
  const micros = Number.parseInt(fracS.padEnd(6, "0").slice(0, 6), 10);
  const total = (Number(h) * 3600 + Number(m) * 60 + Number(secS)) * 1_000_000 + micros;
  return Number.isFinite(total) ? total : null;
}

export function formatSrtTime(us: TimeUs): string {
  const msTotal = Math.max(0, Math.floor(us / 1000));
  const h = Math.floor(msTotal / 3_600_000);
  const m = Math.floor((msTotal % 3_600_000) / 60_000);
  const s = Math.floor((msTotal % 60_000) / 1000);
  const ms = msTotal % 1000;
  const p = (n: number, len = 2) => String(n).padStart(len, "0");
  return `${p(h)}:${p(m)}:${p(s)},${p(ms, 3)}`;
}

export function parseSrtClient(raw: string): SubtitleCue[] {
  const blocks = raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split(/\n{2,}/);
  const cues: SubtitleCue[] = [];
  for (const block of blocks) {
    const lines = block.split("\n").map((l) => l.trim()).filter(Boolean);
    const arrowIdx = lines.findIndex((l) => l.includes("-->"));
    if (arrowIdx === -1) continue;
    const [a, bRaw] = lines[arrowIdx].split("-->");
    const b = (bRaw ?? "").trim().split(/\s+/)[0];
    const startUs = parseSubTimestampUs(a);
    const endUs = parseSubTimestampUs(b);
    if (startUs === null || endUs === null) continue;
    const text = lines.slice(arrowIdx + 1).join("\n").trim();
    if (!text) continue;
    cues.push({
      id: crypto.randomUUID(),
      startUs,
      endUs: Math.max(endUs, startUs + 100_000),
      text,
      speaker: null,
      words: [],
    });
  }
  return cues;
}

export function exportSrtClient(cues: SubtitleCue[]): string {
  return cues
    .map((c, i) => `${i + 1}\n${formatSrtTime(c.startUs)} --> ${formatSrtTime(c.endUs)}\n${c.text}\n`)
    .join("\n");
}

export function exportVttClient(cues: SubtitleCue[]): string {
  return (
    "WEBVTT\n\n" +
    cues
      .map(
        (c) =>
          `${formatSrtTime(c.startUs).replace(",", ".")} --> ${formatSrtTime(c.endUs).replace(",", ".")}\n${c.text}\n`
      )
      .join("\n")
  );
}
