import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Bot,
  Check,
  Film,
  Layers,
  Music,
  Type,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { formatTimecode } from "../../lib/format";
import type { TimelineClip, TimelineData } from "../../types";

interface TimelinePanelProps {
  timeline: TimelineData | null;
  resolvedTheme: "light" | "dark";
  currentTime: number;
  isPlaying: boolean;
  videoEl: HTMLVideoElement | null;
  onSeek: (timeSecs: number) => void;
  onApplyClipTiming: (
    clip: TimelineClip,
    newStart: number,
    newDuration: number
  ) => Promise<void>;
  onSendEditToAgent: (instruction: string) => void;
}

const CLIP_COLORS: Record<string, { bg: string; border: string; accent: string }> = {
  video: { bg: "var(--clip-video)", border: "var(--editorial-outline)", accent: "var(--primary)" },
  scene: { bg: "var(--clip-effects)", border: "var(--editorial-outline)", accent: "var(--video)" },
  text: { bg: "var(--clip-subtitle)", border: "var(--editorial-outline)", accent: "var(--primary)" },
  audio: { bg: "var(--clip-audio)", border: "var(--editorial-outline)", accent: "var(--audio)" },
};

const TRACK_H = 30;

export const TimelinePanel: React.FC<TimelinePanelProps> = ({
  timeline,
  resolvedTheme,
  currentTime,
  isPlaying,
  videoEl,
  onSeek,
  onApplyClipTiming,
  onSendEditToAgent,
}) => {
  const { t } = useI18n();
  const [zoomPxPerSec, setZoomPxPerSec] = useState(72);
  const [scrollLeft, setScrollLeft] = useState(0);
  const [viewportWidth, setViewportWidth] = useState(800);
  const [selectedClip, setSelectedClip] = useState<TimelineClip | null>(null);
  const [editStart, setEditStart] = useState(0);
  const [editDuration, setEditDuration] = useState(1);
  const [editError, setEditError] = useState<string | null>(null);
  const [savingEdit, setSavingEdit] = useState(false);

  useEffect(() => {
    setSelectedClip(null);
    setEditError(null);
  }, [timeline]);

  const playheadRef = useRef<HTMLDivElement>(null);
  const timecodeRef = useRef<HTMLSpanElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const labelsScrollRef = useRef<HTMLDivElement>(null);
  const waveformCanvasRef = useRef<HTMLCanvasElement>(null);

  const duration = Math.max(0.5, timeline?.durationSecs ?? 10);
  const fps = timeline?.fps ?? 30;
  const totalWidth = Math.max(600, Math.ceil(duration * zoomPxPerSec));

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        setViewportWidth(Math.max(300, entry.contentRect.width));
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Independent rAF playhead + live timecode + auto-follow scroll (0 React re-renders per frame)
  useEffect(() => {
    if (!isPlaying || !videoEl) {
      if (playheadRef.current) {
        playheadRef.current.style.transform = `translateX(${currentTime * zoomPxPerSec}px)`;
      }
      if (timecodeRef.current) {
        timecodeRef.current.textContent = formatTimecode(currentTime, fps);
      }
      return;
    }
    let rafId = 0;
    const tick = () => {
      if (playheadRef.current && videoEl) {
        const x = videoEl.currentTime * zoomPxPerSec;
        playheadRef.current.style.transform = `translateX(${x}px)`;
        if (timecodeRef.current) {
          timecodeRef.current.textContent = formatTimecode(videoEl.currentTime, fps);
        }
        const sc = scrollRef.current;
        if (sc && x > sc.scrollLeft + sc.clientWidth - 48) {
          sc.scrollLeft = Math.max(0, x - 80);
        }
      }
      rafId = requestAnimationFrame(tick);
    };
    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, [isPlaying, videoEl, zoomPxPerSec, currentTime, fps]);

  // HiDPI theme-aware waveform canvas
  useEffect(() => {
    const canvas = waveformCanvasRef.current;
    const peaks = timeline?.audioPeaks ?? [];
    if (!canvas) return;
    if (peaks.length === 0) {
      canvas.width = 0;
      canvas.height = 0;
      return;
    }

    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const drawH = TRACK_H - 6;
    canvas.width = Math.max(1, Math.floor(totalWidth * dpr));
    canvas.height = Math.max(1, Math.floor(drawH * dpr));
    canvas.style.width = `${totalWidth}px`;
    canvas.style.height = `${drawH}px`;

    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, totalWidth, drawH);

    const cs = getComputedStyle(document.documentElement);
    const sageColor = cs.getPropertyValue("--sage").trim() || "#4FB3AE";
    const borderColor = cs.getPropertyValue("--border").trim() || "#2B303A";

    const mid = drawH / 2;
    ctx.fillStyle = borderColor;
    ctx.fillRect(0, mid - 0.5, totalWidth, 1);

    // Peak-normalize waveform bars so quiet narration & test audio remain crisp and legible
    let maxPeak = 0.01;
    for (let i = 0; i < peaks.length; i++) {
      if (peaks[i] > maxPeak) maxPeak = peaks[i];
    }

    ctx.fillStyle = sageColor;
    ctx.globalAlpha = resolvedTheme === "light" ? 0.58 : 0.72;
    const barCount = Math.max(24, Math.min(peaks.length, Math.floor(totalWidth / 3)));
    const barPitch = totalWidth / barCount;
    const barW = Math.max(1.5, barPitch - 1.2);
    for (let b = 0; b < barCount; b++) {
      const startIdx = Math.floor((b / barCount) * peaks.length);
      const endIdx = Math.max(startIdx + 1, Math.floor(((b + 1) / barCount) * peaks.length));
      let bucketMax = 0;
      for (let i = startIdx; i < endIdx && i < peaks.length; i++) {
        if (peaks[i] > bucketMax) bucketMax = peaks[i];
      }
      const norm = Math.max(0.12, Math.min(1, bucketMax / maxPeak));
      const h = norm * (drawH - 4);
      ctx.fillRect(b * barPitch, mid - h / 2, barW, h);
    }
    ctx.globalAlpha = 1;
    return () => {
      canvas.width = 0;
      canvas.height = 0;
    };
  }, [timeline?.audioPeaks, totalWidth, resolvedTheme]);

  // Visible time range for horizontal clip culling
  const visibleStartSec = Math.max(0, (scrollLeft - 120) / zoomPxPerSec);
  const visibleEndSec = (scrollLeft + viewportWidth + 120) / zoomPxPerSec;

  const rulerTicks = useMemo(() => {
    const step =
      zoomPxPerSec >= 120
        ? 0.5
        : zoomPxPerSec >= 55
        ? 1
        : zoomPxPerSec >= 25
        ? 2
        : 5;
    const ticks: number[] = [];
    for (let s = 0; s <= duration + 0.001; s += step) {
      if (s >= visibleStartSec - step && s <= visibleEndSec + step) {
        ticks.push(Number(s.toFixed(2)));
      }
    }
    return ticks;
  }, [duration, zoomPxPerSec, visibleStartSec, visibleEndSec]);

  const seekFromRuler = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = Math.max(0, Math.min(totalWidth, e.clientX - rect.left));
    onSeek(Math.min(duration, x / zoomPxPerSec));
  };

  const handleRulerPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!e.isPrimary || e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    seekFromRuler(e);
  };

  const handleSelectClip = (clip: TimelineClip) => {
    setSelectedClip(clip);
    setEditStart(Number(clip.startSecs.toFixed(2)));
    setEditDuration(Number(clip.durationSecs.toFixed(2)));
    setEditError(null);
  };

  const handleSaveClipEdit = async () => {
    if (!selectedClip) return;
    setSavingEdit(true);
    setEditError(null);
    try {
      await onApplyClipTiming(selectedClip, editStart, editDuration);
      setSelectedClip(null);
    } catch (e: unknown) {
      setEditError(e instanceof Error ? e.message : JSON.stringify(e));
    } finally {
      setSavingEdit(false);
    }
  };

  const iconForKind = (kind: string) => {
    if (kind === "audio") return <Music size={11} color="var(--sage)" />;
    if (kind === "text") return <Type size={11} color="var(--ochre)" />;
    if (kind === "video") return <Film size={11} color="var(--accent)" />;
    return <Layers size={11} color="var(--wisteria)" />;
  };

  const tracks = timeline?.tracks ?? [];

  return (
    <div
      className="timeline-panel"
      style={{
        height: "var(--timeline-h)",
        minHeight: 145,
        maxHeight: "min(420px, 45%)",
        background: "var(--bg-panel)",
        display: "flex",
        flexDirection: "column",
        overflow: "hidden",
      }}
    >
      {/* Timeline Header */}
      <div
        style={{
          minHeight: 32,
          flexShrink: 0,
          padding: "3px 8px",
          borderBottom: "2px solid var(--editorial-outline)",
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 6,
          flexWrap: "wrap",
          fontSize: 12,
          overflow: "hidden",
        }}
      >
        <div
          className="row"
          style={{ gap: 6, minWidth: 190, flex: 1 }}
        >
          <strong
            style={{
              fontFamily: "var(--font-display)",
              fontSize: 11,
              whiteSpace: "nowrap",
              color: "inherit",
            }}
          >
            {t("timelineTitle")}
          </strong>
          <span
            ref={timecodeRef}
            className="mono"
            style={{ color: "inherit", whiteSpace: "nowrap", fontWeight: 800 }}
          >
            {formatTimecode(currentTime, fps)}
          </span>
          <span className="muted mono" style={{ whiteSpace: "nowrap" }}>
            / {formatTimecode(duration, fps)}
          </span>
          {timeline && (
            <span className="muted ellipsis" style={{ fontSize: 11 }}>
              · {timeline.sourceKind === "composition"
                ? t("timelineCompSource")
                : t("timelineMediaSource")}
            </span>
          )}
        </div>

        <div className="row" style={{ gap: 4, flexShrink: 0 }}>
          <button
            className="icon-btn"
            onClick={() => setZoomPxPerSec((z) => Math.max(16, z - 15))}
            title={t("timelineZoomOutTip")}
            aria-label={t("timelineZoomOutTip")}
          >
            <ZoomOut size={13} />
          </button>
          <input
            type="range"
            min={16}
            max={220}
            value={zoomPxPerSec}
            aria-label={t("timelineZoomLabel")}
            onChange={(e) => setZoomPxPerSec(Number(e.target.value))}
            style={{ width: 64, accentColor: "var(--accent)" }}
          />
          <button
            className="icon-btn"
            onClick={() => setZoomPxPerSec((z) => Math.min(220, z + 15))}
            title={t("timelineZoomInTip")}
            aria-label={t("timelineZoomInTip")}
          >
            <ZoomIn size={13} />
          </button>
        </div>
      </div>
                {selectedClip && (
            <div className="row timeline-clip-actions">
              <span className="badge info" style={{ fontSize: 10 }}>
                {t("timelineSelectedPrefix")}: {selectedClip.label}
              </span>
              {selectedClip.editable && selectedClip.sourceFile ? (
                <>
                  <input
                    type="number"
                    step="0.1"
                    min="0"
                    aria-label={t("timelineStartLabel")}
                    value={editStart}
                    onChange={(e) => setEditStart(Number(e.target.value))}
                    style={{ width: 60, minHeight: 24, padding: "2px 4px", fontSize: 11 }}
                  />
                  <input
                    type="number"
                    step="0.1"
                    min="0.1"
                    aria-label={t("timelineDurationLabel")}
                    value={editDuration}
                    onChange={(e) => setEditDuration(Number(e.target.value))}
                    style={{ width: 60, minHeight: 24, padding: "2px 4px", fontSize: 11 }}
                  />
                  <button
                    className="primary"
                    style={{ minHeight: 24, padding: "2px 7px", fontSize: 11 }}
                    disabled={savingEdit}
                    onClick={() => void handleSaveClipEdit()}
                  >
                    <Check size={11} /> {t("timelineApplyBtn")}
                  </button>
                </>
              ) : null}
              <button
                className="secondary"
                style={{ minHeight: 24, padding: "2px 7px", fontSize: 11 }}
                onClick={() =>
                  onSendEditToAgent(
                    `Update timeline clip "${selectedClip.label}" (currently ${selectedClip.startSecs.toFixed(2)}s for ${selectedClip.durationSecs.toFixed(2)}s) to start at ${editStart.toFixed(2)}s with duration ${editDuration.toFixed(2)}s.`
                  )
                }
              >
                <Bot size={11} /> {t("timelineEditAgentBtn")}
              </button>
              {editError && <span className="badge err">{editError}</span>}
            </div>
          )}

      {/* Tracks + Ruler */}
      <div style={{ flex: 1, minHeight: 0, display: "flex", overflow: "hidden" }}>
        {/* Left Track Labels */}
        <div
          className="timeline-labels"
          style={{
            width: 132,
            minWidth: 132,
            borderRight: "1px solid var(--item-outline)",
            background: "var(--bg-elevated)",
            display: "flex",
            flexDirection: "column",
          }}
        >
          <div
            style={{
              height: 24,
              minHeight: 24,
              borderBottom: "1px solid var(--border)",
              padding: "0 8px",
              display: "flex",
              alignItems: "center",
              fontSize: 10,
              fontWeight: 600,
              color: "var(--text-muted)",
            }}
          >
            {t("timelineTracksHeader")}
          </div>
          <div
            ref={labelsScrollRef}
            style={{ flex: 1, overflow: "hidden" }}
          >
            {tracks.map((track) => (
              <div
                key={track.id}
                className="row"
                style={{
                  height: TRACK_H,
                  padding: "0 8px",
                  borderBottom: "1px solid var(--border)",
                  fontSize: 11.5,
                  gap: 6,
                }}
              >
                {iconForKind(track.kind)}
                <span className="ellipsis">{track.label}</span>
              </div>
            ))}
          </div>
        </div>

        {/* Scrollable Time Grid */}
        <div
          ref={scrollRef}
          onScroll={(e) => {
            setScrollLeft(e.currentTarget.scrollLeft);
            if (labelsScrollRef.current) {
              labelsScrollRef.current.scrollTop = e.currentTarget.scrollTop;
            }
          }}
          style={{
            flex: 1,
            overflowX: "auto",
            overflowY: "auto",
            position: "relative",
          }}
        >
          <div
            style={{
              width: tracks.length === 0 ? "100%" : totalWidth,
              minHeight: "100%",
              position: "relative",
            }}
          >
            {/* Time Ruler */}
            <div
              onPointerDown={handleRulerPointerDown}
              onPointerMove={(e) => {
                if (e.currentTarget.hasPointerCapture(e.pointerId)) seekFromRuler(e);
              }}
              style={{
                height: 24,
                borderBottom: "1px solid var(--border)",
                background: "var(--bg-elevated)",
                position: "sticky",
                top: 0,
                zIndex: 10,
                cursor: "ew-resize",
                userSelect: "none",
                touchAction: "none",
              }}
            >
              {rulerTicks.map((tick) => (
                <div
                  key={tick}
                  style={{
                    position: "absolute",
                    left: tick * zoomPxPerSec,
                    top: 0,
                    bottom: 0,
                    borderLeft: "1px solid var(--border-strong)",
                    paddingLeft: 4,
                    fontSize: 10,
                    color: "var(--text-muted)",
                    lineHeight: "24px",
                  }}
                  className="mono"
                >
                  {tick}s
                </div>
              ))}
              {(timeline?.markers ?? []).map((mk) => (
                <div
                  key={mk.id}
                  title={`${mk.label} (${mk.timeSecs}s)`}
                  style={{
                    position: "absolute",
                    left: mk.timeSecs * zoomPxPerSec,
                    bottom: 0,
                    width: 6,
                    height: 6,
                    background: "var(--ochre)",
                    transform: "translateX(-3px) rotate(45deg)",
                  }}
                />
              ))}
            </div>

            {tracks.length === 0 ? (
              <div
                className="muted"
                style={{
                  padding: "18px 16px",
                  maxWidth: "100%",
                  whiteSpace: "normal",
                }}
              >
                {timeline?.editNote ?? t("timelineEmptyNote")}
              </div>
            ) : (
              tracks.map((track) => {
                // Render only clips overlapping visible horizontal viewport
                const visibleClips = track.clips.filter(
                  (c) =>
                    c.startSecs + c.durationSecs >= visibleStartSec &&
                    c.startSecs <= visibleEndSec
                );
                return (
                  <div
                    key={track.id}
                    style={{
                      height: TRACK_H,
                      borderBottom: "1px solid var(--border)",
                      position: "relative",
                      background: "var(--bg-input)",
                    }}
                  >
                    {/* Subtle vertical tick guide lines */}
                    {rulerTicks.map((tick) => (
                      <div
                        key={`g-${tick}`}
                        style={{
                          position: "absolute",
                          left: tick * zoomPxPerSec,
                          top: 0,
                          bottom: 0,
                          width: 1,
                          background: "var(--border)",
                          opacity: 0.4,
                          pointerEvents: "none",
                        }}
                      />
                    ))}

                    {track.kind === "audio" &&
                      (timeline?.audioPeaks?.length ?? 0) > 0 && (
                        <canvas
                          ref={waveformCanvasRef}
                          style={{
                            position: "absolute",
                            left: 0,
                            top: 3,
                            pointerEvents: "none",
                          }}
                        />
                      )}

                    {visibleClips.map((clip) => {
                      const palette = CLIP_COLORS[clip.kind] ?? CLIP_COLORS.scene;
                      const isSel = selectedClip?.id === clip.id;
                      const leftPx = clip.startSecs * zoomPxPerSec;
                      const widthPx = Math.max(
                        18,
                        clip.durationSecs * zoomPxPerSec
                      );
                      return (
                        <div
                          key={clip.id}
                          className="timeline-clip"
                          data-selected={isSel}
                          onClick={() => handleSelectClip(clip)}
                          title={`${clip.label} (${clip.startSecs.toFixed(2)}s → ${(clip.startSecs + clip.durationSecs).toFixed(2)}s)`}
                          style={{
                            position: "absolute",
                            left: leftPx,
                            top: 3,
                            width: widthPx,
                            height: TRACK_H - 6,
                            background: track.kind === "audio" ? "transparent" : palette.bg,
                            color: track.kind === "audio" ? "var(--text-primary)" : "#171717",
                            border: `2px solid var(--editorial-outline)`,
                            borderLeft: `5px solid ${palette.accent}`,
                            borderRadius: 10,
                            boxShadow: "2px 2px 0 var(--shadow-ink)",
                            padding: "0 7px",
                            display: "flex",
                            alignItems: "center",
                            fontSize: 11.5,
                            fontWeight: 700,
                            cursor: "pointer",
                            overflow: "hidden",
                            boxSizing: "border-box",
                          }}
                        >
                          <span
                            className="ellipsis"
                            style={
                              track.kind === "audio"
                                ? {
                                    fontSize: 10.5,
                                    padding: "0 4px",
                                    borderRadius: 3,
                                    background: "var(--bg-panel)",
                                    opacity: 0.92,
                                  }
                                : undefined
                            }
                          >
                            {clip.label}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                );
              })
            )}

            {/* Playhead */}
            <div
              ref={playheadRef}
              style={{
                position: "absolute",
                top: 0,
                bottom: 0,
                left: 0,
                width: 2,
                background: "var(--coral)",
                pointerEvents: "none",
                zIndex: 20,
                transform: `translateX(${currentTime * zoomPxPerSec}px)`,
              }}
            >
              <div
                style={{
                  width: 10,
                  height: 10,
                  background: "var(--coral)",
                  transform: "translateX(-4px)",
                  clipPath: "polygon(0 0, 100% 0, 50% 100%)",
                }}
              />
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
