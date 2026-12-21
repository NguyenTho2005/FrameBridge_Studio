import type { ClipMask } from "../types";

export function applyMasksToContext(
  ctx: CanvasRenderingContext2D,
  masks: ClipMask[],
  width: number,
  height: number
): void {
  const active = masks.filter((m) => m.enabled);
  if (!active.length) return;

  for (const m of active) {
    ctx.beginPath();
    const cx = m.x * width;
    const cy = m.y * height;
    const w = Math.max(4, (m.width + m.expansion * 0.2) * width);
    const h = Math.max(4, (m.height + m.expansion * 0.2) * height);

    if (m.invert) {
      ctx.rect(0, 0, width, height);
    }

    if (m.shape === "circle") {
      ctx.moveTo(cx + w / 2, cy);
      ctx.ellipse(cx, cy, w / 2, h / 2, (m.rotationDeg * Math.PI) / 180, 0, Math.PI * 2, m.invert);
    } else if (m.shape === "linear") {
      ctx.rect(0, 0, cx, height);
    } else if ((m.shape === "polygon" || m.shape === "bezier") && m.points.length >= 3) {
      ctx.moveTo(m.points[0].x * width, m.points[0].y * height);
      for (let i = 1; i < m.points.length; i++) {
        const pt = m.points[i];
        if (m.shape === "bezier" && pt.cp1X !== null && pt.cp1Y !== null && pt.cp2X !== null && pt.cp2Y !== null) {
          ctx.bezierCurveTo(pt.cp1X * width, pt.cp1Y * height, pt.cp2X * width, pt.cp2Y * height, pt.x * width, pt.y * height);
        } else {
          ctx.lineTo(pt.x * width, pt.y * height);
        }
      }
      ctx.closePath();
    } else {
      ctx.rect(cx - w / 2, cy - h / 2, w, h);
    }
    ctx.clip("evenodd");
  }
}
