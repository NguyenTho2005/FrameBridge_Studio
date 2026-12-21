export interface ParsedCubeLut {
  title: string;
  size: number;
  data: Float32Array;
}

export function parseCubeLut(raw: string): ParsedCubeLut {
  let title = "Custom LUT";
  let size = 0;
  const values: number[] = [];
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    if (trimmed.startsWith("TITLE")) {
      title = trimmed.slice(5).trim().replace(/^"|"$/g, "") || title;
    } else if (trimmed.startsWith("LUT_3D_SIZE")) {
      size = Number.parseInt(trimmed.slice(11).trim(), 10);
    } else if (/^[-.\d]/.test(trimmed)) {
      const parts = trimmed.split(/\s+/);
      if (parts.length === 3) {
        values.push(Number(parts[0]), Number(parts[1]), Number(parts[2]));
      }
    }
  }
  if (size < 2 || size > 129) {
    throw new Error(`Invalid LUT_3D_SIZE: ${size}`);
  }
  const expected = size * size * size * 3;
  if (values.length < expected) {
    throw new Error(`Incomplete .cube LUT: expected ${expected / 3} rows, found ${values.length / 3}`);
  }
  return { title, size, data: new Float32Array(values.slice(0, expected)) };
}

export function sampleCubeLut(
  lut: ParsedCubeLut,
  r: number,
  g: number,
  b: number
): [number, number, number] {
  const n = lut.size - 1;
  const ri = Math.max(0, Math.min(n, Math.round(r * n)));
  const gi = Math.max(0, Math.min(n, Math.round(g * n)));
  const bi = Math.max(0, Math.min(n, Math.round(b * n)));
  const idx = (bi * lut.size * lut.size + gi * lut.size + ri) * 3;
  return [lut.data[idx], lut.data[idx + 1], lut.data[idx + 2]];
}
