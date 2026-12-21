import React, { useMemo, useRef, useState } from "react";
import {
  Copy,
  Eye,
  EyeOff,
  Flag,
  Lock,
  Magnet,
  Maximize2,
  MousePointer2,
  Plus,
  Scissors,
  Trash2,
  Unlock,
  Volume2,
  VolumeX,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import { formatRulerTime, frameDurationUs, snapTimeUs } from "../timeline/timelineMath";
import type {
  NleClip,
  NleEditorTool,
  NleMediaAsset,
  NleTimeline,
  NleTrack,
  TimeUs,
  TrackKind,
} from "../types";
import { US_PER_SEC } from "../types";

interface TimelinePanelProps {
  lang: NleLang;
  timeline: NleTimeline;
  assetsById: Map<string, NleMediaAsset>;
  waveformsByAsset: Map<string, number[]>;
  playheadUs: TimeUs;
  selectedClipIds: Set<string>;
  activeTool: NleEditorTool;
  snapEnabled: boolean;
  pxPerSec: number;
  onSeek: (us: TimeUs) => void;
  onSelectClip: (clipId: string, additive: boolean) => void;
  onSetTool: (tool: NleEditorTool) => void;
  onToggleSnap: () => void;
  onSetZoom: (pxPerSec: number) => void;
  onSplitAtPlayhead: () => void;
  onDeleteSelected: (ripple: boolean) => void;
  onDuplicateSelected: () => void;
  onAddMarker: () => void;
  onAddTrack: (kind: TrackKind) => void;
  onToggleTrackFlag: (trackId: string, flag: "locked" | "visible" | "muted" | "solo") => void;
  onRemoveTrack: (trackId: string) => void;
  onMoveClip: (clipId: string, newStartUs: TimeUs, targetTrackId?: string) => void;
  onTrimClip: (clipId: string, newStartUs: TimeUs, newDurationUs: TimeUs) => void;
}

const TRACK_HEADER_W = 132;
const RULER_H = 26;

function clipPaletteClass(clip: NleClip, track: NleTrack, index: number): string {
  if (clip.kind === "text" || track.kind === "text") return "nle-clip-text";
  if (clip.kind === "subtitle" || track.kind === "subtitle") return "nle-clip-sub";
  if (clip.kind === "audio" || track.kind === "audio") return "nle-clip-audio";
  if (track.kind === "overlay" || clip.kind === "image" || clip.kind === "sticker" || clip.kind === "graphic") {
    return "nle-clip-overlay";
  }
  return index % 2 === 1 ? "nle-clip-video-alt" : "nle-clip-video";
}

export const TimelinePanel: React.FC<TimelinePanelProps> = ({
  lang,
  timeline,
  waveformsByAsset,
  playheadUs,
  selectedClipIds,
  activeTool,
  snapEnabled,
  pxPerSec,
  onSeek,
  onSelectClip,
  onSetTool,
  onToggleSnap,
  onSetZoom,
  onSplitAtPlayhead,
  onDeleteSelected,
  onDuplicateSelected,
  onAddMarker,
  onAddTrack,
  onToggleTrackFlag,
  onRemoveTrack,
  onMoveClip,
  onTrimClip,
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [dragState, setDragState] = useState<{
    mode: "move" | "trim-l" | "trim-r" | "scrub";
    clipId?: string;
    startX: number;
    origStartUs: TimeUs;
    origDurUs: TimeUs;
  } | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; clipId: string } | null>(null);

  const totalWidthPx = useMemo(() => {
    const minSecs = Math.max(30, Math.ceil(timeline.durationUs / US_PER_SEC) + 12);
    return Math.round(minSecs * pxPerSec);
  }, [timeline.durationUs, pxPerSec]);

  const rulerStepSecs = pxPerSec >= 120 ? 1 : pxPerSec >= 55 ? 2 : pxPerSec >= 24 ? 5 : 10;
  const ticks = useMemo(() => {
    const maxSecs = Math.ceil(totalWidthPx / pxPerSec);
    const arr: number[] = [];
    for (let s = 0; s <= maxSecs; s += rulerStepSecs) arr.push(s);
    return arr;
  }, [totalWidthPx, pxPerSec, rulerStepSecs]);

  const snapThresholdUs = Math.round((10 / Math.max(10, pxPerSec)) * US_PER_SEC);

  const toUsFromClientX = (clientX: number): TimeUs => {
    const sc = scrollRef.current;
    if (!sc) return 0;
    const rect = sc.getBoundingClientRect();
    const x = clientX - rect.left + sc.scrollLeft;
    return Math.max(0, Math.round((x / pxPerSec) * US_PER_SEC));
  };

  const handlePointerMove = (e: React.PointerEvent) => {
    if (!dragState) return;
    if (dragState.mode === "scrub") {
      const raw = toUsFromClientX(e.clientX);
      onSeek(snapEnabled ? snapTimeUs(timeline, raw, snapThresholdUs, playheadUs) : raw);
      return;
    }
    if (!dragState.clipId) return;
    const deltaUs = Math.round(((e.clientX - dragState.startX) / pxPerSec) * US_PER_SEC);
    const minDur = Math.max(100_000, frameDurationUs(timeline.fps));

    if (dragState.mode === "move") {
      const raw = Math.max(0, dragState.origStartUs + deltaUs);
      const next = snapEnabled ? snapTimeUs(timeline, raw, snapThresholdUs, playheadUs) : raw;
      onMoveClip(dragState.clipId, next);
    } else if (dragState.mode === "trim-l") {
      const clampedDelta = Math.max(-dragState.origStartUs, Math.min(dragState.origDurUs - minDur, deltaUs));
      const newStart = dragState.origStartUs + clampedDelta;
      const newDur = dragState.origDurUs - clampedDelta;
      onTrimClip(dragState.clipId, newStart, newDur);
    } else if (dragState.mode === "trim-r") {
      const newDur = Math.max(minDur, dragState.origDurUs + deltaUs);
      onTrimClip(dragState.clipId, dragState.origStartUs, newDur);
    }
  };

  const endDrag = () => setDragState(null);

  const handleFit = () => {
    const sc = scrollRef.current;
    if (!sc || timeline.durationUs <= 0) return;
    const avail = Math.max(300, sc.clientWidth - 40);
    const secs = Math.max(5, timeline.durationUs / US_PER_SEC);
    onSetZoom(Math.max(10, Math.min(200, Math.floor(avail / secs))));
  };

  const orderedTracks = useMemo(
    () => [...timeline.tracks].sort((a, b) => a.order - b.order),
    [timeline.tracks]
  );

  const playheadPx = (playheadUs / US_PER_SEC) * pxPerSec;

  return (
    <section
      className="nle-panel nle-timeline-panel"
      onPointerMove={handlePointerMove}
      onPointerUp={endDrag}
      onPointerLeave={endDrag}
    >
      {/* Timeline Toolbar */}
      <div className="nle-tl-toolbar">
        <div className="nle-tl-tools">
          {(
            [
              ["select", nleT(lang, "toolSelect"), MousePointer2],
              ["razor", nleT(lang, "toolRazor"), Scissors],
            ] as const
          ).map(([id, label, Icon]) => (
            <button
              key={id}
              className={`nle-btn-ghost ${activeTool === id ? "active" : ""}`}
              onClick={() => onSetTool(id)}
              title={label}
              aria-pressed={activeTool === id}
            >
              <Icon size={13} /> <span>{label}</span>
            </button>
          ))}
          {(["roll", "slip", "slide"] as const).map((mode) => (
            <button
              key={mode}
              className={`nle-btn-ghost ${activeTool === mode ? "active" : ""}`}
              onClick={() => onSetTool(mode)}
              aria-pressed={activeTool === mode}
            >
              {mode.toUpperCase()}
            </button>
          ))}

          <span className="nle-divider" />

          <button className="nle-btn-ghost" onClick={onSplitAtPlayhead} disabled={selectedClipIds.size === 0}>
            <Scissors size={13} /> {nleT(lang, "splitAtPlayhead")}
          </button>
          <button className="nle-btn-ghost" onClick={onDuplicateSelected} disabled={selectedClipIds.size === 0}>
            <Copy size={13} /> {nleT(lang, "duplicateClip")}
          </button>
          <button className="nle-btn-ghost" onClick={() => onDeleteSelected(false)} disabled={selectedClipIds.size === 0}>
            <Trash2 size={13} /> {nleT(lang, "deleteClip")}
          </button>
          <button className="nle-btn-ghost" onClick={() => onDeleteSelected(true)} disabled={selectedClipIds.size === 0}>
            {nleT(lang, "rippleDelete")}
          </button>
          <button className="nle-btn-ghost" onClick={onAddMarker}>
            <Flag size={13} /> {nleT(lang, "addMarker")}
          </button>
          <button
            className={`nle-btn-ghost ${snapEnabled ? "active" : ""}`}
            onClick={onToggleSnap}
            aria-pressed={snapEnabled}
          >
            <Magnet size={13} /> {nleT(lang, snapEnabled ? "snapOn" : "snapOff")}
          </button>
        </div>

        <div className="nle-tl-zoom">
          <select
            className="nle-select-compact"
            aria-label={nleT(lang, "addTrack")}
            defaultValue=""
            onChange={(e) => {
              if (e.target.value) {
                onAddTrack(e.target.value as TrackKind);
                e.target.value = "";
              }
            }}
          >
            <option value="">{nleT(lang, "addTrack")}</option>
            <option value="video">Video</option>
            <option value="overlay">Overlay</option>
            <option value="audio">Audio</option>
            <option value="text">Text</option>
            <option value="subtitle">Subtitle</option>
            <option value="sticker">Sticker</option>
            <option value="adjustment">Adjustment</option>
          </select>
          <button className="nle-icon-btn" onClick={() => onSetZoom(Math.max(10, pxPerSec - 15))} aria-label={nleT(lang, "zoomOut")}>
            <ZoomOut size={13} />
          </button>
          <input
            type="range"
            min={10}
            max={200}
            value={pxPerSec}
            onChange={(e) => onSetZoom(Number(e.target.value))}
            aria-label="Timeline zoom"
            className="nle-zoom-slider"
          />
          <button className="nle-icon-btn" onClick={() => onSetZoom(Math.min(200, pxPerSec + 15))} aria-label={nleT(lang, "zoomIn")}>
            <ZoomIn size={13} />
          </button>
          <button className="nle-btn-ghost" onClick={handleFit}>
            <Maximize2 size={12} /> {nleT(lang, "fitTimeline")}
          </button>
        </div>
      </div>

      {/* Main Split: Track Headers | Scrollable Cream Timeline Canvas */}
      <div className="nle-tl-body">
        <div className="nle-tl-headers" style={{ width: TRACK_HEADER_W }}>
          <div className="nle-tl-corner" style={{ height: RULER_H }}>
            <span>{timeline.tracks.length} tracks</span>
          </div>
          {orderedTracks.map((tr) => (
            <div key={tr.id} className="nle-track-header">
              <div className="nle-track-name" title={tr.name}>
                {tr.name}
              </div>
              <div className="nle-track-controls">
                <button
                  className={tr.locked ? "active" : ""}
                  onClick={() => onToggleTrackFlag(tr.id, "locked")}
                  title={nleT(lang, "lockTrack")}
                  aria-label={nleT(lang, "lockTrack")}
                >
                  {tr.locked ? <Lock size={11} /> : <Unlock size={11} />}
                </button>
                {tr.kind !== "audio" ? (
                  <button
                    className={!tr.visible ? "active" : ""}
                    onClick={() => onToggleTrackFlag(tr.id, "visible")}
                    title={nleT(lang, "hideTrack")}
                    aria-label={nleT(lang, "hideTrack")}
                  >
                    {tr.visible ? <Eye size={11} /> : <EyeOff size={11} />}
                  </button>
                ) : (
                  <button
                    className={tr.muted ? "active" : ""}
                    onClick={() => onToggleTrackFlag(tr.id, "muted")}
                    title={nleT(lang, "muteTrack")}
                    aria-label={nleT(lang, "muteTrack")}
                  >
                    {tr.muted ? <VolumeX size={11} /> : <Volume2 size={11} />}
                  </button>
                )}
                <button
                  className={tr.solo ? "active" : ""}
                  onClick={() => onToggleTrackFlag(tr.id, "solo")}
                  title={nleT(lang, "soloTrack")}
                  aria-label={nleT(lang, "soloTrack")}
                >
                  S
                </button>
                {timeline.tracks.length > 1 && (
                  <button
                    onClick={() => onRemoveTrack(tr.id)}
                    title={nleT(lang, "delete")}
                    aria-label={nleT(lang, "delete")}
                  >
                    <Plus size={11} style={{ transform: "rotate(45deg)" }} />
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>

        <div className="nle-tl-scroll" ref={scrollRef}>
          <div className="nle-tl-canvas" style={{ width: totalWidthPx }}>
            {/* Ruler */}
            <div
              className="nle-tl-ruler"
              style={{ height: RULER_H }}
              onPointerDown={(e) => {
                setCtxMenu(null);
                setDragState({ mode: "scrub", startX: e.clientX, origStartUs: 0, origDurUs: 0 });
                onSeek(toUsFromClientX(e.clientX));
              }}
            >
              {timeline.inPointUs !== undefined && timeline.inPointUs !== null && timeline.outPointUs !== undefined && timeline.outPointUs !== null && timeline.outPointUs > timeline.inPointUs && (
                <div
                  className="nle-range-bar"
                  style={{
                    left: (timeline.inPointUs / US_PER_SEC) * pxPerSec,
                    width: ((timeline.outPointUs - timeline.inPointUs) / US_PER_SEC) * pxPerSec,
                  }}
                />
              )}
              {ticks.map((s) => (
                <div
                  key={s}
                  className="nle-ruler-tick"
                  style={{ left: s * pxPerSec }}
                >
                  <span>{formatRulerTime(s * US_PER_SEC)}</span>
                </div>
              ))}
              {timeline.markers.map((m) => (
                <button
                  key={m.id}
                  className="nle-marker-pin"
                  style={{ left: (m.timeUs / US_PER_SEC) * pxPerSec, background: m.color }}
                  title={m.label}
                  onClick={(e) => {
                    e.stopPropagation();
                    onSeek(m.timeUs);
                  }}
                />
              ))}
            </div>

            {/* Gridlines */}
            <div className="nle-tl-grid">
              {ticks.map((s) => (
                <div key={s} className="nle-grid-line" style={{ left: s * pxPerSec }} />
              ))}
            </div>

            {/* Track Lanes */}
            {orderedTracks.map((tr) => (
              <div
                key={tr.id}
                className={`nle-track-lane ${tr.locked ? "locked" : ""} ${!tr.visible ? "hidden-track" : ""}`}
              >
                {tr.clips.map((clip, idx) => {
                  const leftPx = (clip.startUs / US_PER_SEC) * pxPerSec;
                  const widthPx = Math.max(18, (clip.durationUs / US_PER_SEC) * pxPerSec);
                  const selected = selectedClipIds.has(clip.id);
                  const peaks = clip.assetId ? waveformsByAsset.get(clip.assetId) : undefined;
                  return (
                    <div
                      key={clip.id}
                      className={`nle-clip ${clipPaletteClass(clip, tr, idx)} ${selected ? "selected" : ""}`}
                      style={{ left: leftPx, width: widthPx }}
                      role="button"
                      tabIndex={0}
                      aria-label={`${clip.name}, ${Math.round(clip.durationUs / 1000)}ms`}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        onSelectClip(clip.id, false);
                        setCtxMenu({ x: e.clientX, y: e.clientY, clipId: clip.id });
                      }}
                      onClick={(e) => {
                        e.stopPropagation();
                        setCtxMenu(null);
                        if (activeTool === "razor") {
                          onSelectClip(clip.id, false);
                          onSeek(toUsFromClientX(e.clientX));
                          onSplitAtPlayhead();
                        } else {
                          onSelectClip(clip.id, e.shiftKey || e.ctrlKey || e.metaKey);
                        }
                      }}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          onSelectClip(clip.id, e.shiftKey);
                        } else if (e.key === "ArrowLeft" && selected) {
                          e.preventDefault();
                          onMoveClip(clip.id, Math.max(0, clip.startUs - frameDurationUs(timeline.fps)));
                        } else if (e.key === "ArrowRight" && selected) {
                          e.preventDefault();
                          onMoveClip(clip.id, clip.startUs + frameDurationUs(timeline.fps));
                        }
                      }}
                      onPointerDown={(e) => {
                        if (tr.locked || activeTool === "razor") return;
                        e.stopPropagation();
                        onSelectClip(clip.id, e.shiftKey || e.ctrlKey || e.metaKey);
                        setDragState({
                          mode: "move",
                          clipId: clip.id,
                          startX: e.clientX,
                          origStartUs: clip.startUs,
                          origDurUs: clip.durationUs,
                        });
                      }}
                    >
                      <div
                        className="nle-trim-handle left"
                        onPointerDown={(e) => {
                          if (tr.locked) return;
                          e.stopPropagation();
                          setDragState({
                            mode: "trim-l",
                            clipId: clip.id,
                            startX: e.clientX,
                            origStartUs: clip.startUs,
                            origDurUs: clip.durationUs,
                          });
                        }}
                      />

                      {peaks && peaks.length > 0 ? (
                        <div className="nle-clip-waveform" aria-hidden="true">
                          {peaks
                            .filter((_, i) => i % Math.max(1, Math.floor(peaks.length / Math.max(8, Math.floor(widthPx / 5)))) === 0)
                            .map((p, i) => (
                              <span
                                key={i}
                                style={{ height: `${Math.max(16, Math.round(p * 88))}%` }}
                              />
                            ))}
                        </div>
                      ) : (
                        <span className="nle-clip-label">{clip.text?.content || clip.name}</span>
                      )}

                      {clip.transitionIn && <span className="nle-clip-badge left">T</span>}
                      {clip.effects.some((fx) => fx.enabled) && <span className="nle-clip-badge right">FX</span>}

                      {/* Keyframe diamonds */}
                      {clip.keyframes.flatMap((kt) =>
                        kt.keyframes.map((kf) => (
                          <span
                            key={kf.id}
                            className="nle-kf-diamond"
                            style={{ left: `${(kf.timeUs / Math.max(1, clip.durationUs)) * 100}%` }}
                            title={`${kt.property}: ${kf.value.toFixed(2)}`}
                          />
                        ))
                      )}

                      <div
                        className="nle-trim-handle right"
                        onPointerDown={(e) => {
                          if (tr.locked) return;
                          e.stopPropagation();
                          setDragState({
                            mode: "trim-r",
                            clipId: clip.id,
                            startX: e.clientX,
                            origStartUs: clip.startUs,
                            origDurUs: clip.durationUs,
                          });
                        }}
                      />
                    </div>
                  );
                })}
              </div>
            ))}

            {/* Vermilion Playhead (matches reference SVG) */}
            <div className="nle-playhead" style={{ left: playheadPx }} aria-hidden="true">
              <div className="nle-playhead-head" />
            </div>
          </div>
        </div>
      </div>
      {/* Context Menu */}
      {ctxMenu && (
        <div
          className="nle-context-menu"
          style={{ left: Math.min(window.innerWidth - 180, ctxMenu.x), top: Math.min(window.innerHeight - 190, ctxMenu.y) }}
          onMouseLeave={() => setCtxMenu(null)}
        >
          <button className="nle-btn-ghost" onClick={() => { onSplitAtPlayhead(); setCtxMenu(null); }}>{nleT(lang, "splitAtPlayhead")}</button>
          <button className="nle-btn-ghost" onClick={() => { onDuplicateSelected(); setCtxMenu(null); }}>{nleT(lang, "duplicateClip")}</button>
          <button className="nle-btn-ghost" onClick={() => { onDeleteSelected(false); setCtxMenu(null); }}>{nleT(lang, "deleteClip")}</button>
          <button className="nle-btn-ghost" onClick={() => { onDeleteSelected(true); setCtxMenu(null); }}>{nleT(lang, "rippleDelete")}</button>
          <button className="nle-btn-ghost" onClick={() => setCtxMenu(null)}>{nleT(lang, "close")}</button>
        </div>
      )}
    </section>
  );
};
