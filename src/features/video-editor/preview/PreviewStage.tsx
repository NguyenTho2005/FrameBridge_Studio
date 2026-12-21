import React, { useEffect, useRef, useState } from "react";
import {
  Activity,
  Camera,
  Columns2,
  Maximize2,
  Pause,
  Play,
  Repeat,
  SkipBack,
  SkipForward,
  Square,
  Volume2,
  VolumeX,
} from "lucide-react";
import { renderVideoScopes } from "../color/scopes";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import { formatTimecode } from "../timeline/timelineMath";
import type { NleMediaAsset, NleTimeline, TimeUs } from "../types";
import type { PreviewCompositor } from "./PreviewCompositor";

interface PreviewStageProps {
  lang: NleLang;
  timeline: NleTimeline;
  assetsById: Map<string, NleMediaAsset>;
  compositor: PreviewCompositor;
  playheadUs: TimeUs;
  playing: boolean;
  loop: boolean;
  playbackRate: number;
  previewQuality: "full" | "half" | "quarter";
  masterVolume: number;
  onTogglePlay: () => void;
  onStop: () => void;
  onStepFrame: (deltaFrames: number) => void;
  onToggleLoop: () => void;
  onChangeRate: (rate: number) => void;
  onChangeQuality: (q: "full" | "half" | "quarter") => void;
  onChangeAspect: (aspect: string) => void;
  onChangeVolume: (vol: number) => void;
}

const QUALITY_SCALE = { full: 1, half: 0.5, quarter: 0.25 };

export const PreviewStage: React.FC<PreviewStageProps> = ({
  lang,
  timeline,
  assetsById,
  compositor,
  playheadUs,
  playing,
  loop,
  playbackRate,
  previewQuality,
  masterVolume,
  onTogglePlay,
  onStop,
  onStepFrame,
  onToggleLoop,
  onChangeRate,
  onChangeQuality,
  onChangeAspect,
  onChangeVolume,
}) => {
  const stageRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const scopeCanvasRef = useRef<HTMLCanvasElement>(null);
  const [showScopes, setShowScopes] = useState(false);
  const [scopeMode, setScopeMode] = useState<"histogram" | "waveform" | "vectorscope">("histogram");
  const [beforeAfter, setBeforeAfter] = useState(false);
  const [vuLevel, setVuLevel] = useState(0);

  const hasVisualClips = timeline.tracks.some((t) => t.clips.length > 0);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    compositor.renderFrame(
      canvas,
      timeline,
      assetsById,
      playheadUs,
      playing,
      playbackRate,
      QUALITY_SCALE[previewQuality],
      masterVolume,
      beforeAfter ? 0.5 : null
    );
    if (showScopes && scopeCanvasRef.current) {
      renderVideoScopes(canvas, scopeCanvasRef.current, scopeMode);
    }
    if (playing) {
      setVuLevel(compositor.audio.sampleMasterLevel());
    } else {
      setVuLevel(0);
    }
  }, [
    compositor,
    timeline,
    assetsById,
    playheadUs,
    playing,
    playbackRate,
    previewQuality,
    masterVolume,
    beforeAfter,
    showScopes,
    scopeMode,
  ]);

  const handleSnapshot = () => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const link = document.createElement("a");
    link.download = `framebridge-snapshot-${Math.round(playheadUs / 1000)}ms.png`;
    link.href = canvas.toDataURL("image/png");
    link.click();
  };

  const handleFullscreen = () => {
    const el = stageRef.current;
    if (!el) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen();
    } else {
      void el.requestFullscreen?.();
    }
  };

  const aspectRatioCss = `${timeline.width} / ${timeline.height}`;

  return (
    <section className="nle-panel nle-preview-panel" ref={stageRef}>
      <div className="nle-preview-top">
        <div className="nle-preview-meta">
          <span className="nle-chip">{timeline.width}×{timeline.height}</span>
          <select
            className="nle-select-compact"
            aria-label={nleT(lang, "aspectRatio")}
            value={timeline.aspectPreset}
            onChange={(e) => onChangeAspect(e.target.value)}
          >
            <option value="16:9">16:9</option>
            <option value="9:16">9:16</option>
            <option value="1:1">1:1</option>
            <option value="4:5">4:5</option>
            <option value="4:3">4:3</option>
          </select>
          <select
            className="nle-select-compact"
            aria-label={nleT(lang, "previewQuality")}
            value={previewQuality}
            onChange={(e) => onChangeQuality(e.target.value as "full" | "half" | "quarter")}
          >
            <option value="full">{nleT(lang, "qualityFull")}</option>
            <option value="half">{nleT(lang, "qualityHalf")}</option>
            <option value="quarter">{nleT(lang, "qualityQuarter")}</option>
          </select>
        </div>
        <div className="nle-preview-meta">
          <button
            className={`nle-btn-ghost ${beforeAfter ? "active" : ""}`}
            onClick={() => setBeforeAfter((v) => !v)}
            title={nleT(lang, "beforeAfter")}
            aria-pressed={beforeAfter}
          >
            <Columns2 size={13} />
          </button>
          <button
            className={`nle-btn-ghost ${showScopes ? "active" : ""}`}
            onClick={() => setShowScopes((v) => !v)}
            title={nleT(lang, "scopes")}
            aria-pressed={showScopes}
          >
            <Activity size={13} />
          </button>
          <button
            className="nle-btn-ghost"
            onClick={handleSnapshot}
            title={nleT(lang, "snapshot")}
            aria-label={nleT(lang, "snapshot")}
          >
            <Camera size={13} />
          </button>
          <button
            className="nle-btn-ghost"
            onClick={handleFullscreen}
            title={nleT(lang, "fullscreen")}
            aria-label={nleT(lang, "fullscreen")}
          >
            <Maximize2 size={13} />
          </button>
        </div>
      </div>

      <div className="nle-preview-viewport">
        <div className="nle-canvas-frame" style={{ aspectRatio: aspectRatioCss }}>
          <canvas ref={canvasRef} className="nle-preview-canvas" />
          {!hasVisualClips && (
            <div className="nle-preview-empty">{nleT(lang, "noClipPreview")}</div>
          )}
        </div>

        {showScopes && (
          <div className="nle-scopes-overlay">
            <div className="nle-scopes-tabs">
              {(["histogram", "waveform", "vectorscope"] as const).map((m) => (
                <button
                  key={m}
                  className={scopeMode === m ? "active" : ""}
                  onClick={() => setScopeMode(m)}
                >
                  {m}
                </button>
              ))}
            </div>
            <canvas ref={scopeCanvasRef} width={220} height={110} />
          </div>
        )}
      </div>

      <div className="nle-transport">
        <span className="nle-timecode">
          {formatTimecode(playheadUs, timeline.fps)}
          <span className="nle-timecode-total"> / {formatTimecode(timeline.durationUs, timeline.fps)}</span>
        </span>

        <div className="nle-transport-btns">
          <button
            className="nle-icon-btn"
            onClick={onStop}
            title={nleT(lang, "stop")}
            aria-label={nleT(lang, "stop")}
          >
            <Square size={12} />
          </button>
          <button
            className="nle-icon-btn"
            onClick={() => onStepFrame(-1)}
            title={nleT(lang, "stepBack")}
            aria-label={nleT(lang, "stepBack")}
          >
            <SkipBack size={13} />
          </button>
          <button
            className="nle-play-btn"
            onClick={onTogglePlay}
            title={nleT(lang, playing ? "pause" : "play")}
            aria-label={nleT(lang, playing ? "pause" : "play")}
          >
            {playing ? <Pause size={15} /> : <Play size={15} />}
          </button>
          <button
            className="nle-icon-btn"
            onClick={() => onStepFrame(1)}
            title={nleT(lang, "stepForward")}
            aria-label={nleT(lang, "stepForward")}
          >
            <SkipForward size={13} />
          </button>
          <button
            className={`nle-icon-btn ${loop ? "active" : ""}`}
            onClick={onToggleLoop}
            title={nleT(lang, "loop")}
            aria-label={nleT(lang, "loop")}
            aria-pressed={loop}
          >
            <Repeat size={13} />
          </button>
        </div>

        <div className="nle-transport-right">
          <select
            className="nle-select-compact"
            aria-label={nleT(lang, "speed")}
            value={playbackRate}
            onChange={(e) => onChangeRate(Number(e.target.value))}
          >
            <option value={0.5}>0.5×</option>
            <option value={1}>1×</option>
            <option value={1.5}>1.5×</option>
            <option value={2}>2×</option>
          </select>
          <div className="nle-vu-bar" title="Master VU">
            <div className="nle-vu-fill" style={{ width: `${Math.min(100, Math.round(vuLevel * 120))}%` }} />
          </div>
          <button
            className="nle-icon-btn"
            onClick={() => onChangeVolume(masterVolume > 0 ? 0 : 1)}
            aria-label={nleT(lang, "volume")}
          >
            {masterVolume > 0 ? <Volume2 size={13} /> : <VolumeX size={13} />}
          </button>
          <input
            type="range"
            min={0}
            max={1.5}
            step={0.05}
            value={masterVolume}
            onChange={(e) => onChangeVolume(Number(e.target.value))}
            aria-label={nleT(lang, "volume")}
            className="nle-vol-slider"
          />
        </div>
      </div>
    </section>
  );
};
