import React, { useState } from "react";
import { Download, FileText, Upload } from "lucide-react";
import { useI18n } from "../../../i18n/I18nContext";
import { ipc } from "../../../lib/ipc";
import type { AudioCatalogModel, SttTranscriptionResult } from "../../../types";

interface SttViewProps {
  models: AudioCatalogModel[];
  onOpenModels: () => void;
}

export const SttView: React.FC<SttViewProps> = ({ models, onOpenModels }) => {
  const { t } = useI18n();
  const sttModels = models.filter((m) => m.capabilities.stt);
  const readyStt = sttModels.filter((m) => ["ready", "idle", "active"].includes(m.status));
  const [modelId, setModelId] = useState(readyStt[0]?.id ?? "whisper-tiny-ct2");
  const [sourcePath, setSourcePath] = useState("");
  const [language, setLanguage] = useState("vi");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<SttTranscriptionResult | null>(null);
  const [exported, setExported] = useState<string>("");
  const [msg, setMsg] = useState<string | null>(null);

  const handleTranscribe = async () => {
    if (!sourcePath.trim()) return;
    setBusy(true);
    setMsg("Transcribing…");
    try {
      const res = await ipc.audioTranscribe({
        sourcePath: sourcePath.trim(),
        modelId,
        language: language === "auto" ? null : language,
        wordTimestamps: true,
      });
      setResult(res);
      setMsg(`Transcribed ${res.segments.length} segments in ${res.elapsedMs} ms (${res.timingSource}).`);
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleExport = async (format: string) => {
    if (!result) return;
    const text = await ipc.audioExportSubtitles({ result, format });
    setExported(text);
    setMsg(`Exported ${format.toUpperCase()} preview (${text.length} chars).`);
  };

  return (
    <div className="audio-center-scroll">
      <div className="audio-view-header">
        <div>
          <h2 className="audio-view-title">{t("audioSttHeading")}</h2>
          <p className="audio-view-sub">{t("audioSttSub")}</p>
        </div>
        {readyStt.length === 0 && (
          <button className="audio-sec-btn" onClick={onOpenModels}>{t("audioDownloadWhisperBtn")}</button>
        )}
      </div>

      <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <div style={{ display: "flex", gap: 8 }}>
          <input className="audio-input" placeholder="/path/to/audio-or-video.mp4" value={sourcePath} onChange={(e) => setSourcePath(e.target.value)} />
          <button className="audio-sec-btn" onClick={() => void ipc.pickLocalPaths(false).then((p) => { if (p[0]) setSourcePath(p[0]); })}>
            <Upload size={13} /> Browse
          </button>
        </div>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
          <select className="audio-input" style={{ width: 200 }} value={modelId} onChange={(e) => setModelId(e.target.value)}>
            {sttModels.map((m) => (
              <option key={m.id} value={m.id}>{m.name} ({m.status})</option>
            ))}
          </select>
          <select className="audio-input" style={{ width: 110 }} value={language} onChange={(e) => setLanguage(e.target.value)}>
            <option value="vi">Vietnamese</option>
            <option value="en">English</option>
            <option value="auto">Auto detect</option>
          </select>
          <button className="audio-cta-btn" disabled={busy || !sourcePath.trim()} onClick={() => void handleTranscribe()}>
            <FileText size={14} /> {busy ? t("audioTranscribingBtn") : t("audioTranscribeBtn")}
          </button>
        </div>
      </div>

      {msg && <div className="audio-card" style={{ padding: "8px 12px", fontSize: 12.5 }}>{msg}</div>}

      {result && (
        <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 6 }}>
            <span className="audio-pill ok">{result.timingSource} · {result.language}</span>
            <div style={{ display: "flex", gap: 6 }}>
              {["srt", "ass", "vtt", "txt"].map((fmt) => (
                <button key={fmt} className="audio-sec-btn" onClick={() => void handleExport(fmt)}>
                  <Download size={12} /> {fmt.toUpperCase()}
                </button>
              ))}
            </div>
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 6, maxHeight: 260, overflowY: "auto" }}>
            {result.segments.map((seg, i) => (
              <div key={seg.id} style={{ display: "flex", gap: 8, alignItems: "center", fontSize: 12.5 }}>
                <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: "var(--text-muted)", minWidth: 96 }}>
                  {seg.startSecs.toFixed(2)}s – {seg.endSecs.toFixed(2)}s
                </span>
                <input
                  className="audio-input"
                  value={seg.text}
                  onChange={(e) => {
                    const next = [...result.segments];
                    next[i] = { ...seg, text: e.target.value };
                    setResult({ ...result, segments: next });
                  }}
                />
              </div>
            ))}
          </div>
          {exported && (
            <textarea className="audio-textarea" readOnly value={exported} style={{ fontFamily: "var(--font-mono)", fontSize: 11.5 }} />
          )}
        </div>
      )}
    </div>
  );
};
