/** Lightweight Histogram / Waveform / Vectorscope renderer from preview canvas pixels. */
export function renderVideoScopes(
  sourceCanvas: HTMLCanvasElement,
  targetCanvas: HTMLCanvasElement,
  mode: "histogram" | "waveform" | "vectorscope"
): void {
  const ctx = targetCanvas.getContext("2d");
  if (!ctx) return;
  const tw = targetCanvas.width;
  const th = targetCanvas.height;
  ctx.fillStyle = "#111111";
  ctx.fillRect(0, 0, tw, th);

  // Downsample source to keep scope rendering under 2 ms on CPU
  const sw = 96;
  const sh = 54;
  const tmp = document.createElement("canvas");
  tmp.width = sw;
  tmp.height = sh;
  const tctx = tmp.getContext("2d");
  if (!tctx) return;
  try {
    tctx.drawImage(sourceCanvas, 0, 0, sw, sh);
  } catch {
    return;
  }
  const { data } = tctx.getImageData(0, 0, sw, sh);

  if (mode === "histogram") {
    const rBins = new Uint32Array(64);
    const gBins = new Uint32Array(64);
    const bBins = new Uint32Array(64);
    for (let i = 0; i < data.length; i += 4) {
      rBins[data[i] >> 2]++;
      gBins[data[i + 1] >> 2]++;
      bBins[data[i + 2] >> 2]++;
    }
    const maxV = Math.max(1, ...rBins, ...gBins, ...bBins);
    const drawChannel = (bins: Uint32Array, color: string) => {
      ctx.fillStyle = color;
      ctx.beginPath();
      ctx.moveTo(0, th);
      for (let i = 0; i < 64; i++) {
        const x = (i / 63) * tw;
        const y = th - (bins[i] / maxV) * (th - 6);
        ctx.lineTo(x, y);
      }
      ctx.lineTo(tw, th);
      ctx.closePath();
      ctx.fill();
    };
    ctx.globalCompositeOperation = "screen";
    drawChannel(rBins, "rgba(255,110,92,0.65)");
    drawChannel(gBins, "rgba(164,216,192,0.65)");
    drawChannel(bBins, "rgba(180,160,255,0.65)");
    ctx.globalCompositeOperation = "source-over";
  } else if (mode === "waveform") {
    ctx.fillStyle = "rgba(194,213,139,0.28)";
    for (let x = 0; x < sw; x++) {
      const px = (x / sw) * tw;
      for (let y = 0; y < sh; y += 2) {
        const idx = (y * sw + x) * 4;
        const luma = 0.299 * data[idx] + 0.587 * data[idx + 1] + 0.114 * data[idx + 2];
        const py = th - (luma / 255) * th;
        ctx.fillRect(px, py, Math.max(1, tw / sw), 1.5);
      }
    }
  } else {
    const cx = tw / 2;
    const cy = th / 2;
    const rad = Math.min(cx, cy) - 6;
    ctx.strokeStyle = "rgba(255,255,255,0.18)";
    ctx.beginPath();
    ctx.arc(cx, cy, rad, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillStyle = "rgba(213,255,73,0.45)";
    for (let i = 0; i < data.length; i += 8) {
      const r = data[i] / 255;
      const g = data[i + 1] / 255;
      const b = data[i + 2] / 255;
      const cb = -0.1687 * r - 0.3313 * g + 0.5 * b;
      const cr = 0.5 * r - 0.4187 * g - 0.0813 * b;
      ctx.fillRect(cx + cb * rad * 1.8, cy - cr * rad * 1.8, 1.5, 1.5);
    }
  }
}
