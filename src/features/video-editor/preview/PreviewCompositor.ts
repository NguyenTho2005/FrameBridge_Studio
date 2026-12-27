import { NleAudioEngine } from "../audio/audioEngine";
import { evaluateKeyframeTrack, timelineUsToSourceUs } from "../keyframes/interpolation";
import { applyMasksToContext } from "../masking/maskRenderer";
import type { NleClip, NleMediaAsset, NleTimeline, TimeUs } from "../types";
import { US_PER_SEC } from "../types";

const MAX_POOL_SIZE = 12;

function buildCssFilterForClip(clip: NleClip): string {
  const parts: string[] = [];
  if (clip.color.enabled) {
    const b = Math.max(0.1, 1 + clip.color.brightness + clip.color.exposure * 0.35);
    const c = Math.max(0.1, 1 + clip.color.contrast);
    const s = Math.max(0, clip.color.saturation);
    if (Math.abs(b - 1) > 0.01) parts.push(`brightness(${b.toFixed(2)})`);
    if (Math.abs(c - 1) > 0.01) parts.push(`contrast(${c.toFixed(2)})`);
    if (Math.abs(s - 1) > 0.01) parts.push(`saturate(${s.toFixed(2)})`);
    if (Math.abs(clip.color.hueShiftDeg) > 0.5) parts.push(`hue-rotate(${clip.color.hueShiftDeg.toFixed(1)}deg)`);
    if (clip.color.temperature > 0.02) parts.push(`sepia(${(clip.color.temperature * 0.45).toFixed(2)})`);
  }
  for (const fx of clip.effects) {
    if (!fx.enabled || fx.intensity <= 0.01) continue;
    const k = fx.intensity;
    if (fx.effectId === "gaussianBlur" || fx.effectId === "radialBlur" || fx.effectId === "motionBlur") {
      parts.push(`blur(${(k * 12).toFixed(1)}px)`);
    } else if (fx.effectId === "vintage") {
      parts.push(`sepia(${(0.75 * k).toFixed(2)}) contrast(${(1 + 0.1 * k).toFixed(2)})`);
    } else if (fx.effectId === "comic") {
      parts.push(`contrast(${(1 + 0.5 * k).toFixed(2)}) saturate(${(1 + 0.4 * k).toFixed(2)})`);
    } else if (fx.effectId === "glow" || fx.effectId === "bloom") {
      parts.push(`brightness(${(1 + 0.18 * k).toFixed(2)}) contrast(${(1 + 0.12 * k).toFixed(2)})`);
    } else if (fx.effectId === "halftone") {
      parts.push(`grayscale(${Math.min(1, k * 1.1).toFixed(2)}) contrast(${(1 + 0.35 * k).toFixed(2)})`);
    }
  }
  return parts.length ? parts.join(" ") : "none";
}

function mapBlendMode(mode: NleClip["blendMode"]): GlobalCompositeOperation {
  switch (mode) {
    case "multiply":
      return "multiply";
    case "screen":
      return "screen";
    case "overlay":
      return "overlay";
    case "darken":
      return "darken";
    case "lighten":
      return "lighten";
    case "add":
      return "lighter";
    case "softLight":
      return "soft-light";
    default:
      return "source-over";
  }
}

export class PreviewCompositor {
  private videos = new Map<string, HTMLVideoElement>();
  private audios = new Map<string, HTMLAudioElement>();
  private images = new Map<string, HTMLImageElement>();
  private svgImages = new Map<string, HTMLImageElement>();
  private urlCache = new Map<string, string>();
  public readonly audio = new NleAudioEngine();
  private resolveUrl: (absPath: string) => Promise<string>;
  private pendingUrls = new Set<string>();

  constructor(resolveUrl: (absPath: string) => Promise<string>) {
    this.resolveUrl = resolveUrl;
  }

  private requestUrl(absPath: string): string | null {
    const hit = this.urlCache.get(absPath);
    if (hit) return hit;
    if (!this.pendingUrls.has(absPath)) {
      this.pendingUrls.add(absPath);
      void this.resolveUrl(absPath)
        .then((u) => {
          this.urlCache.set(absPath, u);
        })
        .catch(() => {})
        .finally(() => {
          this.pendingUrls.delete(absPath);
        });
    }
    return null;
  }

  private ensureVideo(key: string, absPath: string): HTMLVideoElement | null {
    const existing = this.videos.get(key);
    if (existing) return existing;
    const url = this.requestUrl(absPath);
    if (!url) return null;
    if (this.videos.size >= MAX_POOL_SIZE) {
      const firstKey = this.videos.keys().next().value;
      if (firstKey) {
        const old = this.videos.get(firstKey);
        if (old) {
          old.pause();
          old.removeAttribute("src");
          old.load();
        }
        this.videos.delete(firstKey);
      }
    }
    const el = document.createElement("video");
    el.crossOrigin = "anonymous";
    el.preload = "auto";
    el.playsInline = true;
    el.src = url;
    this.videos.set(key, el);
    return el;
  }

  private ensureAudio(key: string, absPath: string): HTMLAudioElement | null {
    const existing = this.audios.get(key);
    if (existing) return existing;
    const url = this.requestUrl(absPath);
    if (!url) return null;
    const el = document.createElement("audio");
    el.crossOrigin = "anonymous";
    el.preload = "auto";
    el.src = url;
    this.audios.set(key, el);
    return el;
  }

  private static readonly MAX_IMAGES = 64;
  private static readonly MAX_SVG_IMAGES = 32;

  private ensureImage(absPath: string): HTMLImageElement | null {
    const existing = this.images.get(absPath);
    if (existing) {
      // Refresh LRU insertion order.
      this.images.delete(absPath);
      this.images.set(absPath, existing);
      return existing;
    }
    const url = this.requestUrl(absPath);
    if (!url) return null;
    while (this.images.size >= PreviewCompositor.MAX_IMAGES) {
      const oldestKey = this.images.keys().next().value;
      if (oldestKey === undefined) break;
      const oldest = this.images.get(oldestKey);
      this.images.delete(oldestKey);
      if (oldest) oldest.src = "";
    }
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.src = url;
    this.images.set(absPath, img);
    return img;
  }

  private ensureSvgGraphic(id: string, markup: string): HTMLImageElement {
    const existing = this.svgImages.get(id);
    if (existing) {
      this.svgImages.delete(id);
      this.svgImages.set(id, existing);
      return existing;
    }
    while (this.svgImages.size >= PreviewCompositor.MAX_SVG_IMAGES) {
      const oldestKey = this.svgImages.keys().next().value;
      if (oldestKey === undefined) break;
      const oldest = this.svgImages.get(oldestKey);
      this.svgImages.delete(oldestKey);
      if (oldest) {
        if (oldest.src.startsWith("blob:")) URL.revokeObjectURL(oldest.src);
        oldest.src = "";
      }
    }
    const img = new Image();
    const blob = new Blob([markup], { type: "image/svg+xml" });
    img.src = URL.createObjectURL(blob);
    this.svgImages.set(id, img);
    return img;
  }

  public pauseAll(): void {
    for (const v of this.videos.values()) {
      if (!v.paused) v.pause();
    }
    for (const a of this.audios.values()) {
      if (!a.paused) a.pause();
    }
  }

  public renderFrame(
    canvas: HTMLCanvasElement,
    timeline: NleTimeline,
    assetsById: Map<string, NleMediaAsset>,
    timeUs: TimeUs,
    playing: boolean,
    playbackRate: number,
    qualityScale: number,
    masterVolume: number,
    beforeAfterSplit: number | null
  ): void {
    const cw = Math.max(160, Math.round(timeline.width * qualityScale));
    const ch = Math.max(90, Math.round(timeline.height * qualityScale));
    if (canvas.width !== cw || canvas.height !== ch) {
      canvas.width = cw;
      canvas.height = ch;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    this.audio.setMasterVolume(masterVolume);
    ctx.save();
    ctx.fillStyle = timeline.backgroundColor || "#111111";
    ctx.fillRect(0, 0, cw, ch);

    const anyAudioSolo = timeline.tracks.some((t) => t.solo && (t.kind === "audio" || t.kind === "video"));
    const anyVideoSolo = timeline.tracks.some((t) => t.solo && (t.kind === "video" || t.kind === "overlay"));
    const activeMediaKeys = new Set<string>();

    const tracks = [...timeline.tracks].sort((a, b) => b.order - a.order);

    for (const tr of tracks) {
      const trackVisible = tr.visible && (!anyVideoSolo || tr.solo);
      const trackAudible = !tr.muted && (!anyAudioSolo || tr.solo);

      for (const clip of tr.clips) {
        if (!clip.enabled) continue;
        const relUs = timeUs - clip.startUs;
        if (relUs < 0 || relUs >= clip.durationUs) continue;

        const srcOffsetUs = clip.freezeFrameUs !== null
          ? clip.freezeFrameUs
          : clip.reverse
            ? Math.max(0, clip.sourceOutUs - timelineUsToSourceUs(relUs, clip.durationUs, clip.speedRamp, clip.speed))
            : clip.sourceInUs + timelineUsToSourceUs(relUs, clip.durationUs, clip.speedRamp, clip.speed);
        const targetSecs = Math.max(0, srcOffsetUs / US_PER_SEC);

        // Keyframed transforms / opacity / volume
        let tx = clip.transform.x;
        let ty = clip.transform.y;
        let sx = clip.transform.scaleX;
        let sy = clip.transform.scaleY;
        let rot = clip.transform.rotationDeg;
        let opacity = clip.opacity;
        let clipVol = clip.audio.volume;

        for (const kt of clip.keyframes) {
          switch (kt.property) {
            case "x":
            case "positionX":
              tx = evaluateKeyframeTrack(kt, relUs, tx);
              break;
            case "y":
            case "positionY":
              ty = evaluateKeyframeTrack(kt, relUs, ty);
              break;
            case "scale": {
              const sv = evaluateKeyframeTrack(kt, relUs, sx);
              sx = sv;
              sy = sv;
              break;
            }
            case "rotation":
            case "rotationDeg":
              rot = evaluateKeyframeTrack(kt, relUs, rot);
              break;
            case "opacity":
              opacity = Math.max(0, Math.min(1, evaluateKeyframeTrack(kt, relUs, opacity)));
              break;
            case "volume":
              clipVol = Math.max(0, Math.min(4, evaluateKeyframeTrack(kt, relUs, clipVol)));
              break;
          }
        }

        // Transition fade approximation on canvas
        if (clip.transitionIn && relUs < clip.transitionIn.durationUs) {
          opacity *= Math.max(0, Math.min(1, relUs / clip.transitionIn.durationUs));
        }
        if (clip.transitionOut && clip.durationUs - relUs < clip.transitionOut.durationUs) {
          opacity *= Math.max(0, Math.min(1, (clip.durationUs - relUs) / clip.transitionOut.durationUs));
        }

        // Fade multiplier for audio
        let fadeMul = 1;
        if (clip.audio.fadeInUs > 10_000 && relUs < clip.audio.fadeInUs) {
          fadeMul *= Math.max(0, relUs / clip.audio.fadeInUs);
        }
        if (clip.audio.fadeOutUs > 10_000 && clip.durationUs - relUs < clip.audio.fadeOutUs) {
          fadeMul *= Math.max(0, (clip.durationUs - relUs) / clip.audio.fadeOutUs);
        }

        const asset = clip.assetId ? assetsById.get(clip.assetId) : undefined;

        if (clip.kind === "audio" && asset) {
          const el = this.ensureAudio(clip.id, asset.sourcePath);
          if (el) {
            activeMediaKeys.add(clip.id);
            el.playbackRate = Math.max(0.25, Math.min(4, playbackRate * clip.speed));
            if (Math.abs(el.currentTime - targetSecs) > (playing ? 0.22 : 0.04)) {
              try {
                el.currentTime = targetSecs;
              } catch {
                // ignore seek before metadata
              }
            }
            this.audio.syncElement(
              el,
              { ...clip.audio, volume: clipVol },
              tr.volume,
              tr.pan,
              trackAudible && playing,
              fadeMul
            );
            if (playing && el.paused) void el.play().catch(() => {});
            if (!playing && !el.paused) el.pause();
          }
          continue;
        }

        if (!trackVisible) continue;

        if ((clip.kind === "video" || clip.kind === "gif") && asset) {
          const pathToPlay = asset.proxyPath && qualityScale < 0.9 ? asset.proxyPath : asset.sourcePath;
          const el = this.ensureVideo(clip.id, pathToPlay);
          if (el) {
            activeMediaKeys.add(clip.id);
            el.playbackRate = Math.max(0.25, Math.min(4, playbackRate * clip.speed));
            if (Math.abs(el.currentTime - targetSecs) > (playing ? 0.24 : 0.04)) {
              try {
                el.currentTime = targetSecs;
              } catch {
                // ignore
              }
            }
            this.audio.syncElement(
              el,
              { ...clip.audio, volume: clipVol },
              tr.volume,
              tr.pan,
              trackAudible && playing && !clip.reverse,
              fadeMul
            );
            if (playing && el.paused && !clip.reverse) void el.play().catch(() => {});
            if ((!playing || clip.reverse) && !el.paused) el.pause();

            if (el.readyState >= 2 && el.videoWidth > 0) {
              this.drawVisualElement(
                ctx,
                el,
                el.videoWidth,
                el.videoHeight,
                clip,
                cw,
                ch,
                tx,
                ty,
                sx,
                sy,
                rot,
                opacity,
                beforeAfterSplit
              );
            }
          }
        } else if (clip.kind === "image" && asset) {
          const img = this.ensureImage(asset.sourcePath);
          if (img && img.complete && img.naturalWidth > 0) {
            this.drawVisualElement(
              ctx,
              img,
              img.naturalWidth,
              img.naturalHeight,
              clip,
              cw,
              ch,
              tx,
              ty,
              sx,
              sy,
              rot,
              opacity,
              beforeAfterSplit
            );
          }
        } else if ((clip.kind === "sticker" || clip.kind === "graphic") && clip.graphic?.svgMarkup) {
          const gImg = this.ensureSvgGraphic(clip.graphic.graphicId, clip.graphic.svgMarkup);
          if (gImg.complete && gImg.naturalWidth > 0) {
            this.drawVisualElement(
              ctx,
              gImg,
              gImg.naturalWidth,
              gImg.naturalHeight,
              clip,
              cw,
              ch,
              tx,
              ty,
              sx * 0.45,
              sy * 0.45,
              rot,
              opacity,
              null
            );
          }
        } else if (clip.kind === "text" && clip.text) {
          this.drawTextClip(ctx, clip, relUs, cw, ch, tx, ty, sx, sy, rot, opacity);
        } else if (clip.kind === "subtitle") {
          const activeCue = clip.subtitles.find((c) => relUs >= c.startUs && relUs <= c.endUs);
          if (activeCue) {
            this.drawSubtitleCue(
              ctx,
              clip,
              activeCue.text,
              cw,
              ch,
              relUs - activeCue.startUs,
              activeCue.words
            );
          }
        }
      }
    }

    // Pause inactive media pool items so they don't bleed audio
    for (const [key, v] of this.videos.entries()) {
      if (!activeMediaKeys.has(key) && !v.paused) v.pause();
    }
    for (const [key, a] of this.audios.entries()) {
      if (!activeMediaKeys.has(key) && !a.paused) a.pause();
    }

    // Before / After divider line
    if (beforeAfterSplit !== null) {
      const splitX = cw * Math.max(0.05, Math.min(0.95, beforeAfterSplit));
      ctx.strokeStyle = "#D5F68A";
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(splitX, 0);
      ctx.lineTo(splitX, ch);
      ctx.stroke();
    }

    ctx.restore();
  }

  private drawVisualElement(
    ctx: CanvasRenderingContext2D,
    src: CanvasImageSource,
    sw: number,
    sh: number,
    clip: NleClip,
    cw: number,
    ch: number,
    tx: number,
    ty: number,
    sx: number,
    sy: number,
    rot: number,
    opacity: number,
    beforeAfterSplit: number | null
  ): void {
    const drawPass = (applyGrade: boolean) => {
      ctx.save();
      ctx.globalAlpha = opacity;
      ctx.globalCompositeOperation = mapBlendMode(clip.blendMode);
      if (applyGrade) {
        ctx.filter = buildCssFilterForClip(clip);
      }

      const cropL = Math.max(0, Math.min(0.45, clip.crop.left));
      const cropR = Math.max(0, Math.min(0.45, clip.crop.right));
      const cropT = Math.max(0, Math.min(0.45, clip.crop.top));
      const cropB = Math.max(0, Math.min(0.45, clip.crop.bottom));
      const srcX = sw * cropL;
      const srcY = sh * cropT;
      const srcW = sw * Math.max(0.1, 1 - cropL - cropR);
      const srcH = sh * Math.max(0.1, 1 - cropT - cropB);

      const fitScale = Math.min(cw / srcW, ch / srcH);
      const dw = srcW * fitScale * sx;
      const dh = srcH * fitScale * sy;

      ctx.translate(cw * (0.5 + tx), ch * (0.5 + ty));
      if (Math.abs(rot) > 0.05) ctx.rotate((rot * Math.PI) / 180);
      ctx.scale(clip.flipH ? -1 : 1, clip.flipV ? -1 : 1);
      if (clip.masks.length) {
        ctx.translate(-dw / 2, -dh / 2);
        applyMasksToContext(ctx, clip.masks, dw, dh);
        ctx.translate(dw / 2, dh / 2);
      }
      ctx.drawImage(src, srcX, srcY, srcW, srcH, -dw / 2, -dh / 2, dw, dh);
      ctx.restore();

      // Overlay letterbox / vignette
      if (applyGrade) {
        const vig = clip.color.vignette + (clip.effects.find((e) => e.effectId === "vignette" && e.enabled)?.intensity ?? 0) * 0.6;
        if (vig > 0.02) {
          ctx.save();
          const grad = ctx.createRadialGradient(cw / 2, ch / 2, Math.min(cw, ch) * 0.25, cw / 2, ch / 2, Math.max(cw, ch) * 0.72);
          grad.addColorStop(0, "rgba(0,0,0,0)");
          grad.addColorStop(1, `rgba(0,0,0,${Math.min(0.85, vig * 0.85).toFixed(2)})`);
          ctx.fillStyle = grad;
          ctx.fillRect(0, 0, cw, ch);
          ctx.restore();
        }
        const lb = clip.effects.find((e) => e.effectId === "letterbox" && e.enabled);
        if (lb && lb.intensity > 0.01) {
          const barH = ch * Math.min(0.22, 0.12 * lb.intensity);
          ctx.fillStyle = "#000000";
          ctx.fillRect(0, 0, cw, barH);
          ctx.fillRect(0, ch - barH, cw, barH);
        }
      }
    };

    if (beforeAfterSplit !== null) {
      const splitX = cw * Math.max(0.05, Math.min(0.95, beforeAfterSplit));
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, 0, splitX, ch);
      ctx.clip();
      drawPass(false);
      ctx.restore();

      ctx.save();
      ctx.beginPath();
      ctx.rect(splitX, 0, cw - splitX, ch);
      ctx.clip();
      drawPass(true);
      ctx.restore();
    } else {
      drawPass(true);
    }
  }

  private drawTextClip(
    ctx: CanvasRenderingContext2D,
    clip: NleClip,
    relUs: TimeUs,
    cw: number,
    ch: number,
    tx: number,
    ty: number,
    sx: number,
    sy: number,
    rot: number,
    opacity: number
  ): void {
    const ts = clip.text!;
    let content = ts.content;
    let alpha = opacity;
    let animScale = 1;
    let offsetY = 0;

    if (ts.animationPreset === "typewriter") {
      const progress = Math.min(1, relUs / Math.min(clip.durationUs, 1_500_000));
      content = ts.content.slice(0, Math.max(1, Math.ceil(ts.content.length * progress)));
    } else if (ts.animationPreset === "fade") {
      alpha *= Math.min(1, relUs / 350_000);
    } else if (ts.animationPreset === "pop") {
      const p = Math.min(1, relUs / 260_000);
      animScale = 0.65 + 0.35 * (1 - Math.pow(1 - p, 3));
    } else if (ts.animationPreset === "bounce") {
      const p = Math.min(1, relUs / 380_000);
      animScale = p < 0.6 ? 0.8 + 0.5 * p : 1.1 - 0.1 * ((p - 0.6) / 0.4);
    } else if (ts.animationPreset === "slide") {
      const p = Math.min(1, relUs / 320_000);
      offsetY = (1 - Math.pow(1 - p, 3)) * ch * 0.08;
    }

    const scaleRatio = ch / 1080;
    const fontPx = Math.max(14, ts.fontSize * scaleRatio);
    ctx.save();
    ctx.globalAlpha = Math.max(0, Math.min(1, alpha));
    ctx.translate(cw * (0.5 + tx), ch * (0.5 + ty) + offsetY);
    ctx.scale(sx * animScale, sy * animScale);
    if (Math.abs(rot) > 0.05) ctx.rotate((rot * Math.PI) / 180);

    ctx.font = `${ts.fontWeight} ${fontPx}px "${ts.fontFamily}", "Noto Sans", "DejaVu Sans", sans-serif`;
    ctx.textAlign = (ts.align === "left" || ts.align === "right" ? ts.align : "center") as CanvasTextAlign;
    ctx.textBaseline = "middle";

    const lines = content.split("\n");
    const lh = fontPx * ts.lineHeight;
    const totalH = lines.length * lh;

    if (ts.backgroundColor) {
      const maxW = Math.max(...lines.map((l) => ctx.measureText(l).width));
      const pad = ts.backgroundPadding * scaleRatio;
      ctx.save();
      ctx.globalAlpha *= ts.backgroundOpacity;
      ctx.fillStyle = ts.backgroundColor;
      ctx.fillRect(-maxW / 2 - pad, -totalH / 2 - pad, maxW + pad * 2, totalH + pad * 2);
      ctx.restore();
    }

    lines.forEach((line, i) => {
      const y = -totalH / 2 + (i + 0.5) * lh;
      if (ts.strokeWidth > 0) {
        ctx.strokeStyle = ts.strokeColor;
        ctx.lineWidth = ts.strokeWidth * 2 * scaleRatio;
        ctx.lineJoin = "round";
        ctx.strokeText(line, 0, y);
      }
      ctx.fillStyle = ts.color;
      ctx.fillText(line, 0, y);
    });
    ctx.restore();
  }

  private drawSubtitleCue(
    ctx: CanvasRenderingContext2D,
    clip: NleClip,
    text: string,
    cw: number,
    ch: number,
    relCueUs?: TimeUs,
    words?: Array<{ text: string; startUs: TimeUs; endUs: TimeUs }>
  ): void {
    const scaleRatio = ch / 1080;
    const fontPx = Math.max(14, (clip.text?.fontSize ?? 44) * scaleRatio);
    ctx.save();
    ctx.font = `700 ${fontPx}px "${clip.text?.fontFamily ?? "Noto Sans"}", "Noto Sans", "DejaVu Sans", sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "bottom";
    const lines = text.split("\n");
    const lh = fontPx * 1.25;
    const baseY = ch - ch * 0.08;
    const maxW = Math.max(...lines.map((l) => ctx.measureText(l).width));
    const padX = 16 * scaleRatio;
    const padY = 8 * scaleRatio;

    ctx.fillStyle = "rgba(17,17,17,0.72)";
    ctx.fillRect(cw / 2 - maxW / 2 - padX, baseY - lines.length * lh - padY, maxW + padX * 2, lines.length * lh + padY * 2);

    // Real word-level karaoke highlighting when verified word timestamps exist
    if (words && words.length > 0 && relCueUs !== undefined && clip.text?.animationPreset === "karaoke") {
      const joinedWidth = words.reduce((acc, w, idx) => acc + ctx.measureText(w.text + (idx < words.length - 1 ? " " : "")).width, 0);
      let cursorX = cw / 2 - joinedWidth / 2;
      ctx.textAlign = "left";
      for (let i = 0; i < words.length; i++) {
        const w = words[i];
        const seg = w.text + (i < words.length - 1 ? " " : "");
        const active = relCueUs >= w.startUs && relCueUs <= w.endUs;
        const spoken = relCueUs > w.endUs;
        ctx.strokeStyle = "#171717";
        ctx.lineWidth = 3 * scaleRatio;
        ctx.strokeText(seg, cursorX, baseY);
        ctx.fillStyle = active ? "#D5F68A" : spoken ? "#E8FBC0" : clip.text?.color ?? "#FFFCF7";
        ctx.fillText(seg, cursorX, baseY);
        cursorX += ctx.measureText(seg).width;
      }
      ctx.restore();
      return;
    }

    ctx.fillStyle = clip.text?.color ?? "#FFFCF7";
    ctx.strokeStyle = "#171717";
    ctx.lineWidth = 3 * scaleRatio;
    lines.forEach((line, i) => {
      const y = baseY - (lines.length - 1 - i) * lh;
      ctx.strokeText(line, cw / 2, y);
      ctx.fillText(line, cw / 2, y);
    });
    ctx.restore();
  }

  public clearCacheAndDispose(): void {
    this.pauseAll();
    for (const v of this.videos.values()) {
      v.removeAttribute("src");
      v.load();
    }
    this.videos.clear();
    for (const a of this.audios.values()) {
      a.removeAttribute("src");
      a.load();
    }
    this.audios.clear();
    for (const img of this.images.values()) {
      img.src = "";
    }
    this.images.clear();
    for (const img of this.svgImages.values()) {
      if (img.src.startsWith("blob:")) URL.revokeObjectURL(img.src);
      img.src = "";
    }
    this.svgImages.clear();
    this.urlCache.clear();
    this.pendingUrls.clear();
    this.audio.dispose();
  }
}
