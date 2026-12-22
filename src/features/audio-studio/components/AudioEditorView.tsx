import React, { useState } from "react";
import { SlidersHorizontal, Wand2 } from "lucide-react";
import { useI18n } from "../../../i18n/I18nContext";
import { ipc } from "../../../lib/ipc";

interface AudioEditorViewProps {
  activeAudioPath: string | null;
  onAudioReady: (path: string, label: string, peaks?: number[]) => void;
}

export const AudioEditorView: React.FC<AudioEditorViewProps> = ({
  activeAudioPath,
  onAudioReady,
}) => {
  const { t } = useI18n();
  const [src, setSrc] = useState(activeAudioPath ?? "");
  const [musicPath, setMusicPath] = useState("");
  const [gainDb, setGainDb] = useState(0);
  const [speed, setSpeed] = useState(1.0);
  const [fadeIn, setFadeIn] = useState(0);
  const [fadeOut, setFadeOut] = useState(0);
  const [normalize, setNormalize] = useState(true);
  const [trimSilence, setTrimSilence] = useState(false);
  const [noiseRed, setNoiseRed] = useState(0);
  const [compressor, setCompressor] = useState(false);
  const [format, setFormat] = useState("wav");
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const effectiveSrc = src || activeAudioPath || "";

  const applyEdit = async () => {
    if (!effectiveSrc) return;
    setBusy(true);
    try {
      const outPath = effectiveSrc.replace(/\.[^.]+$/, "") + `_edit_${Date.now()}.${format}`;
      const res = await ipc.audioProcessEdit({
        sourcePath: effectiveSrc,
        outputPath: outPath,
        gainDb,
        speed,
        fadeInSecs: fadeIn > 0 ? fadeIn : null,
        fadeOutSecs: fadeOut > 0 ? fadeOut : null,
        normalizeLufs: normalize ? -16.0 : null,
        trimSilence,
        noiseReduction: noiseRed > 0 ? noiseRed : null,
        compressor,
        limiter: true,
        format,
      });
      const analysis = await ipc.audioAnalyze(res.outputPath, 120).catch(() => null);
      onAudioReady(res.outputPath, "Edited Audio", analysis?.waveformPeaks ?? []);
      setStatus(`Non-destructive edit saved (${res.durationSecs.toFixed(2)}s, filters: ${res.appliedFilters.join(", ") || "copy"}).`);
    } catch (e) {
      setStatus(String(e));
    } finally {
      setBusy(false);
    }
  };

  const applyDuckMix = async () => {
    if (!effectiveSrc || !musicPath.trim()) return;
    setBusy(true);
    try {
      const res = await ipc.audioMixTracks({
        tracks: [
          { path: effectiveSrc, startSecs: 0, volume: 1.0, muted: false, isNarration: true },
          { path: musicPath.trim(), startSecs: 0, volume: 0.5, muted: false, isNarration: false },
        ],
        duckMusic: true,
        duckRatio: 8.0,
      });
      const analysis = await ipc.audioAnalyze(res.outputPath, 120).catch(() => null);
      onAudioReady(res.outputPath, "Ducked Mix", analysis?.waveformPeaks ?? []);
      setStatus(`Mixed with sidechain music ducking (${res.durationSecs.toFixed(2)}s).`);
    } catch (e) {
      setStatus(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="audio-center-scroll">
      <h2 className="audio-view-title">{t("audioEditorHeading")}</h2>
      <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <input className="audio-input" placeholder="Source audio path" value={effectiveSrc} onChange={(e) => setSrc(e.target.value)} />
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(170px, 1fr))", gap: 10, fontSize: 12.5 }}>
          <label>Gain: {gainDb} dB<input type="range" min={-18} max={12} step={1} value={gainDb} onChange={(e) => setGainDb(Number(e.target.value))} style={{ width: "100%" }} /></label>
          <label>Speed: {speed.toFixed(2)}x<input type="range" min={0.5} max={2} step={0.05} value={speed} onChange={(e) => setSpeed(Number(e.target.value))} style={{ width: "100%" }} /></label>
          <label>Fade In: {fadeIn.toFixed(1)}s<input type="range" min={0} max={5} step={0.1} value={fadeIn} onChange={(e) => setFadeIn(Number(e.target.value))} style={{ width: "100%" }} /></label>
          <label>Fade Out: {fadeOut.toFixed(1)}s<input type="range" min={0} max={5} step={0.1} value={fadeOut} onChange={(e) => setFadeOut(Number(e.target.value))} style={{ width: "100%" }} /></label>
          <label>Noise Reduction: {Math.round(noiseRed * 100)}%<input type="range" min={0} max={1} step={0.1} value={noiseRed} onChange={(e) => setNoiseRed(Number(e.target.value))} style={{ width: "100%" }} /></label>
        </div>
        <div style={{ display: "flex", gap: 12, flexWrap: "wrap", fontSize: 12.5 }}>
          <label><input type="checkbox" checked={normalize} onChange={(e) => setNormalize(e.target.checked)} /> Loudnorm -16 LUFS</label>
          <label><input type="checkbox" checked={trimSilence} onChange={(e) => setTrimSilence(e.target.checked)} /> Trim Silence</label>
          <label><input type="checkbox" checked={compressor} onChange={(e) => setCompressor(e.target.checked)} /> Compressor</label>
          <select className="audio-input" style={{ width: 84 }} value={format} onChange={(e) => setFormat(e.target.value)}>
            <option value="wav">WAV</option>
            <option value="mp3">MP3</option>
            <option value="flac">FLAC</option>
            <option value="m4a">AAC</option>
          </select>
        </div>
        <div style={{ display: "flex", justifyContent: "flex-end" }}>
          <button className="audio-cta-btn" disabled={busy || !effectiveSrc} onClick={() => void applyEdit()}>
            <Wand2 size={14} /> {t("audioEditorApplyBtn")}
          </button>
        </div>
      </div>

      <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <h3 style={{ margin: 0, fontSize: 14, display: "flex", alignItems: "center", gap: 6 }}>
          <SlidersHorizontal size={14} /> Music Ducking (Sidechain Compress)
        </h3>
        <div style={{ display: "flex", gap: 8 }}>
          <input className="audio-input" placeholder="/path/to/background-music.mp3" value={musicPath} onChange={(e) => setMusicPath(e.target.value)} />
          <button className="audio-sec-btn" onClick={() => void ipc.pickLocalPaths(false).then((p) => { if (p[0]) setMusicPath(p[0]); })}>{t("browseBtn")}</button>
          <button className="audio-cta-btn" disabled={busy || !effectiveSrc || !musicPath.trim()} onClick={() => void applyDuckMix()}>{t("audioDuckMixBtn")}</button>
        </div>
      </div>

      {status && <div className="audio-card" style={{ padding: "8px 12px", fontSize: 12.5 }}>{status}</div>}
    </div>
  );
};
