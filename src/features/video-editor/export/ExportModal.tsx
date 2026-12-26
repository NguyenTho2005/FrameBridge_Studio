import { ProgressRing } from "../../../components/ui/Production";
import React, { useEffect, useState } from "react";
import { X } from "lucide-react";
import { nleIpc } from "../hooks/useNleIpc";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import type { NleCapabilities, NleRenderJob, NleRenderRequest, NleTimeline } from "../types";

interface ExportModalProps {
  lang: NleLang;
  projectId: string;
  projectName: string;
  timeline: NleTimeline;
  caps: NleCapabilities | null;
  renderJobs: NleRenderJob[];
  onStartExport: (req: NleRenderRequest) => Promise<void>;
  onCancelExport: (jobId: string) => Promise<void>;
  onClose: () => void;
}

const RES_PRESETS: Record<string, [number, number]> = {
  "480p": [854, 480],
  "720p": [1280, 720],
  "1080p": [1920, 1080],
  "2K": [2560, 1440],
  "4K": [3840, 2160],
};

export const ExportModal: React.FC<ExportModalProps> = ({
  lang,
  projectId,
  projectName,
  timeline,
  caps,
  renderJobs,
  onStartExport,
  onCancelExport,
  onClose,
}) => {
  const safeSlug = projectName.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "export";
  const [format, setFormat] = useState("mp4");
  const [resKey, setResKey] = useState("1080p");
  const [fpsNum, setFpsNum] = useState(timeline.fps.num || 30);
  const [videoCodec, setVideoCodec] = useState("h264");
  const [audioCodec, setAudioCodec] = useState("aac");
  const [preset, setPreset] = useState("balanced");
  const [useHardware, setUseHardware] = useState(false);
  const [burnSubtitles, setBurnSubtitles] = useState(true);
  const [transparentAlpha, setTransparentAlpha] = useState(false);
  const [outputPath, setOutputPath] = useState(`/tmp/${safeSlug}.${format}`);
  const [estBytes, setEstBytes] = useState<number>(0);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const [width, height] = RES_PRESETS[resKey] ?? [timeline.width, timeline.height];
  const isAudioOnly = ["mp3", "wav", "aac", "opus", "flac"].includes(format);

  useEffect(() => {
    const ext = format === "png_seq" || format === "jpg_seq" ? format : format;
    setOutputPath(`/tmp/${safeSlug}.${ext}`);
    if (format === "webm" && !["vp9", "av1"].includes(videoCodec)) {
      setVideoCodec("vp9");
      setAudioCodec("opus");
    }
  }, [format, safeSlug, videoCodec]);

  const buildReq = (): NleRenderRequest => ({
    projectId,
    outputPath,
    format,
    width,
    height,
    fps: { num: fpsNum, den: 1 },
    videoCodec: isAudioOnly ? "none" : videoCodec,
    audioCodec: audioCodec === "none" ? null : audioCodec,
    preset,
    videoBitrateKbps: null,
    audioBitrateKbps: 192,
    crf: null,
    useHardware,
    burnSubtitles,
    transparentAlpha,
    rangeStartUs: null,
    rangeEndUs: null,
  });

  useEffect(() => {
    void nleIpc
      .estimateExportSize(buildReq(), timeline.durationUs)
      .then(setEstBytes)
      .catch(() => setEstBytes(0));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [format, resKey, fpsNum, videoCodec, audioCodec, preset, timeline.durationUs]);

  const handleSubmit = async () => {
    setErrorMsg(null);
    setSubmitting(true);
    try {
      await onStartExport(buildReq());
    } catch (e) {
      setErrorMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  };

  const verifiedHw = caps?.videoEncoders.some((e) => e.codec === videoCodec && e.hardware && e.verified) ?? false;

  return (
    <div className="nle-modal-backdrop" onClick={onClose}>
      <div className="nle-modal" onClick={(e) => e.stopPropagation()}>
        <div className="nle-modal-header">
          <span>{nleT(lang, "exportTitle")}</span>
          <button className="nle-icon-btn" onClick={onClose} aria-label={nleT(lang, "close")}>
            <X size={16} />
          </button>
        </div>

        <div className="nle-modal-body">
          {errorMsg && <div className="nle-chip warn">{errorMsg}</div>}

          <div className="nle-grid-2">
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "format")}</span></div>
              <select value={format} onChange={(e) => setFormat(e.target.value)}>
                <option value="mp4">MP4</option>
                <option value="mov">MOV</option>
                <option value="webm">WebM</option>
                <option value="mkv">MKV</option>
                <option value="gif">GIF</option>
                <option value="mp3">Audio MP3</option>
                <option value="wav">Audio WAV</option>
                <option value="aac">Audio AAC</option>
                <option value="opus">Audio Opus</option>
                <option value="flac">Audio FLAC</option>
                <option value="png_seq">PNG Image Sequence</option>
                <option value="jpg_seq">JPG Image Sequence</option>
              </select>
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "resolution")}</span></div>
              <select value={resKey} onChange={(e) => setResKey(e.target.value)} disabled={isAudioOnly}>
                {Object.keys(RES_PRESETS).map((k) => (
                  <option key={k} value={k}>{k} ({RES_PRESETS[k][0]}×{RES_PRESETS[k][1]})</option>
                ))}
              </select>
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "videoCodec")}</span></div>
              <select value={videoCodec} onChange={(e) => setVideoCodec(e.target.value)} disabled={isAudioOnly}>
                <option value="h264">H.264 (AVC)</option>
                <option value="h265">H.265 (HEVC)</option>
                <option value="vp9">VP9</option>
                <option value="av1">AV1</option>
                <option value="prores">ProRes (MOV/MKV)</option>
              </select>
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "audioCodec")}</span></div>
              <select value={audioCodec} onChange={(e) => setAudioCodec(e.target.value)}>
                <option value="aac">AAC</option>
                <option value="mp3">MP3</option>
                <option value="opus">Opus</option>
                <option value="flac">FLAC</option>
                <option value="pcm">WAV PCM</option>
                <option value="none">None</option>
              </select>
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "frameRate")}</span></div>
              <select value={fpsNum} onChange={(e) => setFpsNum(Number(e.target.value))}>
                {[24, 25, 30, 50, 60, 120].map((f) => (
                  <option key={f} value={f}>{f} fps</option>
                ))}
              </select>
            </div>
            <div className="nle-field">
              <div className="nle-field-row"><span>{nleT(lang, "qualityPreset")}</span></div>
              <select value={preset} onChange={(e) => setPreset(e.target.value)}>
                <option value="fast">Fast</option>
                <option value="balanced">Balanced</option>
                <option value="high">High</option>
                <option value="lossless">Lossless</option>
              </select>
            </div>
          </div>

          <div className="nle-field">
            <div className="nle-field-row"><span>{nleT(lang, "outputPath")}</span></div>
            <input type="text" value={outputPath} onChange={(e) => setOutputPath(e.target.value)} />
          </div>

          <div className="nle-grid-2">
            <label className="nle-field-row">
              <span>{nleT(lang, "burnSubs")}</span>
              <input type="checkbox" checked={burnSubtitles} onChange={(e) => setBurnSubtitles(e.target.checked)} />
            </label>
            <label className="nle-field-row">
              <span>{nleT(lang, "transparentAlpha")}</span>
              <input type="checkbox" checked={transparentAlpha} onChange={(e) => setTransparentAlpha(e.target.checked)} />
            </label>
          </div>
          <label className="nle-field-row">
            <span>{nleT(lang, "hwAccel")} {verifiedHw ? "(verified)" : "(software fallback)"}</span>
            <input type="checkbox" checked={useHardware} onChange={(e) => setUseHardware(e.target.checked)} />
          </label>

          <div className="nle-field-row">
            <span className="nle-chip">{nleT(lang, "estimatedSize")}: {(estBytes / (1024 * 1024)).toFixed(1)} MiB</span>
            <button className="nle-btn-primary" disabled={submitting} onClick={() => void handleSubmit()}>
              {nleT(lang, "startExport")}
            </button>
          </div>

          <span className="nle-section-title" style={{ marginTop: 8 }}>{nleT(lang, "renderQueue")}</span>
          {renderJobs.length === 0 ? (
            <p className="muted" style={{ fontSize: 11 }}>{nleT(lang, "noRenderJobs")}</p>
          ) : (
            renderJobs.map((j) => (
              <div key={j.id} className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch", gap: 4 }}>
                <div className="nle-field-row">
                  <strong style={{ fontSize: 11 }}><ProgressRing status={j.status} progress={j.progress} /> {j.format.toUpperCase()} · {j.width}×{j.height} · {j.status}</strong>
                  {(j.status === "queued" || j.status === "running") && (
                    <button className="nle-btn-secondary" onClick={() => void onCancelExport(j.id)}>
                      {nleT(lang, "cancelExport")}
                    </button>
                  )}
                </div>
                <div className="nle-progress-track">
                  <div className="nle-progress-fill" style={{ width: `${j.status === "completed" ? 100 : Math.min(99, Math.floor(j.progress * 100))}%` }} />
                </div>
                <span className="nle-asset-meta">{j.outputPath}{j.error ? ` — ${j.error}` : ""}</span>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
