import { ProgressRing } from "../ui/Production";
import { useMediaStreamUrl } from "../../hooks/useMediaStreamUrl";
import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Camera,
  ExternalLink,
  Film,
  FolderPlus,
  Maximize2,
  Pause,
  Play,
  RefreshCw,
  ScanSearch,
  ShieldCheck,
  SkipBack,
  SkipForward,
  Square,
  TerminalSquare,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { formatTimecode } from "../../lib/format";
import { fbmediaUrl, ipc } from "../../lib/ipc";
import { parseRenderProgress } from "../../lib/renderProgress";
import type { CompositionInfo, MediaMetadata, RenderJobRecord } from "../../types";
import { EmptyPreviewIllustration } from "../illustrations/StudioIllustrations";
import { attachPreview, restorePreviewSeek, seekPreview } from "../../lib/previewSource";
import { FlatSelect } from "../ui/Select";

interface VideoPreviewProps {
  projectId: string | null;
  composition: CompositionInfo | null;
  videoPath: string | null;
  mediaMeta: MediaMetadata | null;
  activeRenderJob: RenderJobRecord | null;
  renderLogs: string[];
  currentTime: number;
  isPlaying: boolean;
  previewCacheBust: number;
  onVideoRef: (el: HTMLVideoElement | null) => void;
  onTimeUpdate: (t: number) => void;
  onDurationChange: (d: number) => void;
  onPlayStateChange: (playing: boolean) => void;
  onRefreshPreview: () => void;
  onStartRender: (quality: "draft" | "final") => void;
  onCancelRender: () => void;
  onOpenRenderedFile: (path: string) => void;
  onOpenTerminal: () => void;
  onNewProject: () => void;
  reviewOpen?: boolean;
  onToggleReview?: () => void;
}

export const VideoPreview: React.FC<VideoPreviewProps> = ({
  projectId,
  composition,
  videoPath,
  mediaMeta,
  activeRenderJob,
  renderLogs,
  currentTime,
  isPlaying,
  previewCacheBust,
  onVideoRef,
  onTimeUpdate,
  onDurationChange,
  onPlayStateChange,
  onRefreshPreview,
  onStartRender,
  onCancelRender,
  onOpenRenderedFile,
  onOpenTerminal,
  onNewProject,
  reviewOpen = false,
  onToggleReview,
}) => {
  const { t } = useI18n();
  const stageContainerRef = useRef<HTMLDivElement>(null);
  const localVideoRef = useRef<HTMLVideoElement | null>(null);
  const [stageBox, setStageBox] = useState({ w: 640, h: 360 });
  const [playbackRate, setPlaybackRate] = useState("1");
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [quality, setQuality] = useState<"draft" | "final">("draft");
  const [videoError, setVideoError] = useState<string | null>(null);
  const [retryCount, setRetryCount] = useState(0);
  const [posterUrl, setPosterUrl] = useState<string | null>();
  const [showSandboxLive, setShowSandboxLive] = useState(false);
  const [stillPath, setStillPath] = useState<string | null>(null);
  const [stillTime, setStillTime] = useState(0);
  const [stillVer, setStillVer] = useState(0);
  const [renderingStill, setRenderingStill] = useState(false);
  const [stillError, setStillError] = useState<string | null>(null);
  const [renderTick, setRenderTick] = useState(0);

  const width = mediaMeta?.width ?? composition?.width ?? 1920;
  const height = mediaMeta?.height ?? composition?.height ?? 1080;
  const fps = mediaMeta?.fps ?? composition?.fps ?? 30;
  const duration = mediaMeta?.durationSecs ?? composition?.durationSecs ?? 0;

  useEffect(() => {
    const el = stageContainerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const cw = Math.max(0, entry.contentRect.width);
        const ch = Math.max(0, entry.contentRect.height);
        const targetRatio = width / Math.max(1, height);
        let fitW = cw;
        let fitH = cw / targetRatio;
        if (fitH > ch) {
          fitH = ch;
          fitW = ch * targetRatio;
        }
        const w = Math.floor(fitW);
        const h = Math.floor(fitH);
        setStageBox((previous) => previous.w === w && previous.h === h ? previous : { w, h });
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [width, height]);

  // Explicit media decoder release + poster thumbnail extraction
  useEffect(() => {
    setVideoError(null);
    let cancelled = false;
    if (!videoPath) {
      setPosterUrl(undefined);
    } else {
      setPosterUrl(undefined);
      void ipc
        .getVideoThumbnail(videoPath)
        .then((thumbPath) => {
          if (!cancelled && thumbPath) {
            setPosterUrl(fbmediaUrl(thumbPath, previewCacheBust));
          }
        })
        .catch(() => {
          if (!cancelled) setPosterUrl(null);
        });
    }
    return () => { cancelled = true; };
  }, [videoPath, previewCacheBust]);

  const setRef = useCallback((element: HTMLVideoElement | null) => {
    const previous = localVideoRef.current;
    if (previous && previous !== element) {
      previous.pause();
      if (previous.hasAttribute("poster")) previous.removeAttribute("poster");
      if (previous.hasAttribute("src")) {
        previous.removeAttribute("src");
        previous.load();
      }
    }
    localVideoRef.current = element;
    onVideoRef(element);
  }, [onVideoRef]);

  useEffect(() => {
    return () => {
      const v = localVideoRef.current;
      if (v) {
        v.pause();
        v.removeAttribute("poster");
        v.removeAttribute("src");
        v.load();
      }
    };
  }, []);

  const togglePlay = () => {
    const v = localVideoRef.current;
    if (!v) return;
    if (v.paused) {
      attachPreview(v);
      void v.play().catch((err) => setVideoError(String(err)));
    } else {
      v.pause();
    }
  };

  const stepFrame = (delta: number) => {
    const v = localVideoRef.current;
    if (!v) return;
    v.pause();
    const frameDur = 1 / Math.max(1, fps);
    const next = Math.max(
      0,
      Math.min(v.duration || duration, Number(v.dataset.pendingSeek ?? v.currentTime) + delta * frameDur)
    );
    seekPreview(v, next);
    onTimeUpdate(next);
  };

  const handleFullscreen = () => {
    const el = stageContainerRef.current;
    if (!el) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen();
    } else {
      void el.requestFullscreen();
    }
  };

  const { url: srcUrl, unavailable: streamUnavailable } = useMediaStreamUrl(videoPath, previewCacheBust + retryCount * 10000);
  const prevSrcUrlRef = useRef<string | null>(null);

  useEffect(() => {
    setVideoError(null);
    setRetryCount(0);
    setShowSandboxLive(false);
    setStillPath(null);
    setStillError(null);
  }, [projectId]);

  useEffect(() => {
    setStillPath(null);
    setStillError(null);
  }, [videoPath]);

  const isRendering = activeRenderJob?.status === "queued" || activeRenderJob?.status === "running";
  useEffect(() => {
    if (!isRendering) return;
    setRenderTick(Date.now());
    const id = window.setInterval(() => setRenderTick(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [isRendering]);

  const isRaea = composition?.engineId === "raea";
  const handleRenderStill = async () => {
    if (!projectId || !isRaea || renderingStill) return;
    setRenderingStill(true);
    setStillError(null);
    try {
      const targetTime = Math.max(0, currentTime);
      const path = await ipc.renderPreviewFrame(projectId, targetTime);
      setStillPath(path);
      setStillTime(targetTime);
      setStillVer((v) => v + 1);
    } catch (err) {
      setStillError(err instanceof Error ? err.message : String(err));
    } finally {
      setRenderingStill(false);
    }
  };

  useEffect(() => {
    const changed = prevSrcUrlRef.current !== srcUrl;
    prevSrcUrlRef.current = srcUrl;
    if (!changed) return;
    const v = localVideoRef.current;
    if (!v) return;
    v.pause();
    delete v.dataset.pendingSeek;
    if (posterUrl !== null && v.hasAttribute("src")) {
      v.removeAttribute("src");
      v.load();
    }
  }, [srcUrl, posterUrl]);
  const renderState = activeRenderJob?.status;
  const knownFrames = duration > 0 && fps > 0 ? Math.round(duration * fps) : undefined;
  const renderProgress = isRendering
    ? parseRenderProgress(renderLogs, knownFrames, activeRenderJob?.startedAt, renderTick || Date.now())
    : null;
  const renderLabel = renderState === "queued" ? t("statusQueued") : renderState === "running" ? t("statusRendering")
    : renderState === "completed" ? t("statusCompleted")
    : renderState === "cancelled" ? t("statusCancelled")
    : renderState === "failed" ? t("dashRenderFailed")
    : renderState;
  const previewKind = showSandboxLive && composition?.livePreviewUrl
    ? t("previewLiveSandbox")
    : videoPath && videoPath === activeRenderJob?.outputPath
      ? t(activeRenderJob.quality === "final" ? "previewQualityFinal" : "previewQualityDraft")
      : videoPath ? t("previewMp4Mode") : null;

  return (
    <div
      className="video-monitor"
      style={{
        flex: 1,
        minHeight: 0,
        display: "flex",
        flexDirection: "column",
        background: "var(--bg-stage)",
        overflow: "hidden",
      }}
    >
      {/* Top Preview Bar */}
      <div
        className="preview-bar"
        style={{
          minHeight: 36,
          padding: "3px 8px",
          background: "var(--bg-header)",
          color: "var(--text-primary)",
          borderBottom: "2px solid var(--editorial-outline)",
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 6,
          flexShrink: 0,
        }}
      >
        <div className="row" style={{ gap: 8, minWidth: 0, overflow: "hidden" }}>
          <span
            className="muted mono"
            title={`Aspect: ${
              mediaMeta?.aspectRatio ??
              (width === height ? "1:1" : width > height ? "16:9" : "9:16")
            }${mediaMeta?.videoCodec ? ` · Codec: ${mediaMeta.videoCodec}` : ""}`}
            style={{ fontSize: 11.5, whiteSpace: "nowrap", flexShrink: 0 }}
          >
            {width}×{height} · {fps.toFixed(2).replace(/\.00$/, "")}fps
            {!activeRenderJob && (
              <span className="preview-meta-secondary">
                {" "}· {mediaMeta?.aspectRatio ??
                  (width === height ? "1:1" : width > height ? "16:9" : "9:16")}
              </span>
            )}
          </span>
          {previewKind && <span className="badge info preview-kind">{previewKind}</span>}
          {activeRenderJob && (
            <span
              className={
                activeRenderJob.status === "completed"
                  ? "preview-meta-secondary"
                  : `badge ${
                      isRendering
                        ? "info"
                        : activeRenderJob.status === "cancelled"
                        ? "warn"
                        : "err"
                    }`
              }
              title={`${t("previewRenderStatus")}: ${renderLabel}`}
              style={
                activeRenderJob.status === "completed"
                  ? {
                      fontSize: 11,
                      fontWeight: 500,
                      color: "var(--sage-text)",
                      whiteSpace: "nowrap",
                    }
                  : { fontSize: 10.5, padding: "1px 6px" }
              }
            >
              <ProgressRing {...activeRenderJob} />{" "}
              {activeRenderJob.status === "completed"
                ? `✓ ${renderLabel}`
                : isRendering && renderProgress
                ? `${renderLabel} ${renderProgress.label}`
                : renderLabel}
            </span>
          )}
        </div>

        <div className="row preview-actions" style={{ gap: 5 }}>
          {composition?.livePreviewUrl && (
            <button
              className="secondary"
              style={{ padding: "3px 8px", fontSize: 12 }}
              onClick={() => setShowSandboxLive((v) => !v)}
              aria-pressed={showSandboxLive}
              title={showSandboxLive ? t("previewMp4Mode") : t("previewLiveSandbox")}
              aria-label={showSandboxLive ? t("previewMp4Mode") : t("previewLiveSandbox")}
            >
              <ShieldCheck size={13} />
              <span className="preview-compact-label">{showSandboxLive ? t("previewMp4Mode") : t("previewLiveSandbox")}</span>
            </button>
          )}
          <button
            className="secondary"
            style={{ padding: "3px 7px", fontSize: 12 }}
            disabled={!projectId}
            onClick={onRefreshPreview}
            title={t("previewRefreshBtn")}
            aria-label={t("previewRefreshBtn")}
          >
            <RefreshCw size={12} /> <span className="preview-compact-label">{t("previewRefreshBtn")}</span>
          </button>
          {onToggleReview && (
            <button
              className="secondary"
              style={{ padding: "3px 7px", fontSize: 12 }}
              disabled={!projectId}
              onClick={onToggleReview}
              title={t("aiReviewTitle")}
              aria-label={t("aiReviewTitle")}
              aria-pressed={reviewOpen}
              data-testid="studio-review-toggle"
            >
              <ScanSearch size={12} /> <span className="preview-compact-label">{t("aiReviewBtn")}</span>
            </button>
          )}

          <div style={{ width: 98, flexShrink: 0 }}>
            <FlatSelect
              compact
              disabled={!projectId || isRendering}
              value={quality}
              onChange={(v) => setQuality(v as "draft" | "final")}
              alignRight
              ariaLabel={t("previewQualityLabel")}
              options={[
                { value: "draft", label: t("previewQualityDraft") },
                { value: "final", label: t("previewQualityFinal") },
              ]}
            />
          </div>

          {isRendering ? (
            <button
              className="danger"
              style={{ padding: "3px 9px", fontSize: 12 }}
              onClick={onCancelRender}
            >
              <Square size={12} /> {t("previewCancelRenderBtn")}
            </button>
          ) : (
            <button
              className="primary"
              style={{ padding: "3px 7px", fontSize: 12 }}
              disabled={!projectId}
              onClick={() => onStartRender(quality)}
            >
              <Film size={12} />
              <span>
                {quality === "final"
                  ? t("previewExportFinalBtn")
                  : t("previewRenderDraftBtn")}
              </span>
            </button>
          )}
          {videoPath && (
            <button
              className="secondary icon-btn"
              onClick={() => onOpenRenderedFile(videoPath)}
              title={t("previewOpenFileTip")}
              aria-label={t("previewOpenFileTip")}
            >
              <ExternalLink size={12} />
            </button>
          )}
        </div>
      </div>

      {/* Stage Area */}
      <div
        ref={stageContainerRef}
        className="preview-canvas"
        style={{
          flex: 1,
          minHeight: 0,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          position: "relative",
        }}
      >
        {stillPath ? (
          <div
            style={{
              width: stageBox.w,
              height: stageBox.h,
              position: "relative",
              background: "#000",
              borderRadius: 10,
              overflow: "hidden",
              boxShadow: "3px 3px 0 var(--shadow-ink)",
              border: "2px solid var(--editorial-outline)",
            }}
          >
            <img
              src={fbmediaUrl(stillPath, stillVer)}
              alt={t("previewStillBadge")}
              style={{ width: "100%", height: "100%", objectFit: "contain", display: "block" }}
            />
            <div
              className="row"
              style={{
                position: "absolute",
                top: 8,
                right: 8,
                gap: 4,
                background: "rgba(18, 18, 24, 0.82)",
                border: "1.5px solid var(--editorial-outline)",
                borderRadius: 999,
                padding: "2px 6px 2px 10px",
                fontSize: 11,
                color: "#fff",
              }}
            >
              <span className="mono">{t("previewStillBadge")} @ {formatTimecode(stillTime, fps)}</span>
              <button
                type="button"
                className="icon-btn ghost-btn"
                style={{ width: 18, height: 18, minHeight: 18, color: "#fff" }}
                onClick={() => setStillPath(null)}
                aria-label={t("previewStillClose")}
                title={t("previewStillClose")}
              >
                <X size={11} />
              </button>
            </div>
          </div>
        ) : showSandboxLive && composition?.livePreviewUrl ? (
          <iframe
            src={composition.livePreviewUrl}
            sandbox="allow-scripts"
            referrerPolicy="no-referrer"
            title={t("previewLiveTitle")}
            style={{
              width: stageBox.w,
              height: stageBox.h,
              border: "2px solid var(--editorial-outline)",
              borderRadius: 10,
              background: "#000",
            }}
          />
        ) : srcUrl ? (
          <div
            style={{
              width: stageBox.w,
              height: stageBox.h,
              position: "relative",
              background: "#000",
              borderRadius: 10,
              overflow: "hidden",
              boxShadow: "3px 3px 0 var(--shadow-ink)",
              border: "2px solid var(--editorial-outline)",
            }}
          >
            <video
              ref={setRef}
              data-preview-src={srcUrl}
              src={posterUrl === null ? (srcUrl ?? undefined) : undefined}
              poster={posterUrl ?? undefined}
              playsInline
              preload="metadata"
              style={{ width: "100%", height: "100%", objectFit: "contain" }}
              onLoadedMetadata={(e) => {
                const v = e.currentTarget;
                restorePreviewSeek(v);
                v.playbackRate = Number(playbackRate);
                v.volume = volume;
                v.muted = muted;
                if (Number.isFinite(v.duration)) {
                  onDurationChange(v.duration);
                }
              }}
              onTimeUpdate={(e) => onTimeUpdate(e.currentTarget.currentTime)}
              onPlay={() => {
                setStillPath(null);
                onPlayStateChange(true);
              }}
              onPause={() => onPlayStateChange(false)}
              onEnded={() => onPlayStateChange(false)}
              onError={(e) => {
                const err = e.currentTarget.error;
                const codeLabel = err
                  ? ` (code ${err.code}${err.message ? `: ${err.message}` : ""})`
                  : "";
                console.error("VideoPreview playback error", { srcUrl, code: err?.code, message: err?.message });
                setVideoError(`${t("previewCodecError")}${codeLabel}`);
              }}
            />

          </div>
        ) : (
          <div className="preview-empty">
            <EmptyPreviewIllustration />
            <div className="empty-state-title">{t("previewEmptyTitle")}</div>
            <div className={isRendering || activeRenderJob?.error || stillError ? "muted render-detail" : "muted"}>
              {isRendering
                ? renderLogs[renderLogs.length - 1] ?? t("statusRendering")
                : stillError
                ? stillError
                : activeRenderJob?.error
                ? activeRenderJob.error
                : t("previewEmptyDesc")}
            </div>
            <div className="row">
              {projectId ? (
                <>
                  {isRaea && (
                    <button
                      type="button"
                      className="secondary"
                      disabled={renderingStill}
                      onClick={() => void handleRenderStill()}
                    >
                      <Camera size={13} />{" "}
                      {renderingStill ? t("previewStillRendering") : t("previewStillBtn")}
                    </button>
                  )}
                  <button
                    className="primary"
                    disabled={isRendering}
                    onClick={() => onStartRender(quality)}
                  >
                    <Film size={13} /> {t("previewRenderDraftBtn")}
                  </button>
                  <button className="secondary" onClick={onOpenTerminal}>
                    <TerminalSquare size={13} /> {t("openTerminalBtn")}
                  </button>
                </>
              ) : (
                <button className="primary" onClick={onNewProject}>
                  <FolderPlus size={13} /> {t("emptyProjectsCta")}
                </button>
              )}
            </div>
          </div>
        )}
      </div>

      {(videoError || streamUnavailable) && !showSandboxLive && (
        <div className="preview-error" role="status">
          <span>{videoError ?? t("previewCodecError")}</span>
          <div className="row" style={{ gap: 6 }}>
            <button
              className="secondary"
              onClick={() => {
                setVideoError(null);
                setRetryCount((n) => n + 1);
                onRefreshPreview();
              }}
            >
              <RefreshCw size={13} /> {t("previewRefreshBtn")}
            </button>
            {videoPath && <button className="secondary" onClick={() => onOpenRenderedFile(videoPath)}
              aria-label={t("previewOpenSystemPlayer")} title={t("previewOpenSystemPlayer")}>
              <ExternalLink size={13} /> <span className="preview-error-action">{t("previewOpenSystemPlayer")}</span>
            </button>}
          </div>
        </div>
      )}

      {/* Transport */}
      <div className="preview-transport"
        style={{
          minHeight: 38,
          padding: "4px 8px",

          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          flexWrap: "wrap",
          rowGap: 4,
          gap: 8,
        }}
      >
        <div className="row transport-play" style={{ gap: 6, flexShrink: 0 }}>
          <button
            className="icon-btn secondary"
            disabled={!srcUrl}
            onClick={() => stepFrame(-1)}
            title={t("previewPrevFrameTip")}
            aria-label={t("previewPrevFrameTip")}
          >
            <SkipBack size={13} />
          </button>
          <button
            className="icon-btn primary"
            disabled={!srcUrl}
            onClick={togglePlay}
            title={isPlaying ? t("previewPauseTip") : t("previewPlayTip")}
            aria-label={isPlaying ? t("previewPauseTip") : t("previewPlayTip")}
          >
            {isPlaying ? <Pause size={13} /> : <Play size={13} />}
          </button>
          <button
            className="icon-btn secondary"
            disabled={!srcUrl}
            onClick={() => stepFrame(1)}
            title={t("previewNextFrameTip")}
            aria-label={t("previewNextFrameTip")}
          >
            <SkipForward size={13} />
          </button>
          <span
            className="mono"
            style={{
              fontSize: 12,
              marginLeft: 4,
              whiteSpace: "nowrap",
              flexShrink: 0,
              color: "var(--text-primary)",
            }}
          >
            {formatTimecode(currentTime, fps)} / {formatTimecode(duration, fps)}
          </span>
          {isRaea && projectId && (
            <button
              type="button"
              className="icon-btn secondary"
              disabled={renderingStill}
              onClick={() => void handleRenderStill()}
              title={renderingStill ? t("previewStillRendering") : t("previewStillBtn")}
              aria-label={t("previewStillBtn")}
            >
              <Camera size={13} />
            </button>
          )}
        </div>

        <input
          type="range"
          min={0}
          max={Math.max(0.1, duration)}
          step={1 / Math.max(1, fps)}
          value={Math.min(currentTime, Math.max(0.1, duration))}
          disabled={!srcUrl}
          className="preview-seek"
          aria-label={t("previewSeekLabel")}
          onChange={(e) => {
            const val = Number(e.target.value);
            if (localVideoRef.current) seekPreview(localVideoRef.current, val);
            onTimeUpdate(val);
          }}
          style={{ flex: 1, minWidth: 60, accentColor: "var(--accent)" }}
        />

        <div className="row" style={{ gap: 6, flexShrink: 0 }}>
          <div style={{ width: 66 }}>
            <FlatSelect
              compact
              value={playbackRate}
              onChange={(val) => {
                setPlaybackRate(val);
                if (localVideoRef.current) {
                  localVideoRef.current.playbackRate = Number(val);
                }
              }}
              alignRight
              title={t("previewSpeedTip")}
              ariaLabel={t("previewSpeedTip")}
              options={[
                { value: "0.25", label: "0.25x" },
                { value: "0.5", label: "0.5x" },
                { value: "1", label: "1x" },
                { value: "1.5", label: "1.5x" },
                { value: "2", label: "2x" },
              ]}
            />
          </div>

          <button
            className="icon-btn"
            onClick={() => {
              const next = !muted;
              setMuted(next);
              if (localVideoRef.current) localVideoRef.current.muted = next;
            }}
            title={muted ? t("previewUnmuteTip") : t("previewMuteTip")}
            aria-label={muted ? t("previewUnmuteTip") : t("previewMuteTip")}
          >
            {muted ? <VolumeX size={14} /> : <Volume2 size={14} />}
          </button>
          <input
            type="range"
            min={0}
            max={1}
            step={0.05}
            value={muted ? 0 : volume}
            aria-label={t("previewVolumeLabel")}
            onChange={(e) => {
              const vol = Number(e.target.value);
              setVolume(vol);
              setMuted(vol === 0);
              if (localVideoRef.current) {
                localVideoRef.current.volume = vol;
                localVideoRef.current.muted = vol === 0;
              }
            }}
            style={{ width: 58, accentColor: "var(--accent)" }}
          />
          <button
            className="icon-btn"
            onClick={handleFullscreen}
            title={t("previewFullscreenTip")}
            aria-label={t("previewFullscreenTip")}
          >
            <Maximize2 size={14} />
          </button>
        </div>
      </div>
    </div>
  );
};
