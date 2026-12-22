import React, { useEffect, useState } from "react";
import { AudioLines, Play, RefreshCw, Scissors, User } from "lucide-react";
import { useI18n } from "../../../i18n/I18nContext";
import { ipc } from "../../../lib/ipc";
import type { AudioCatalogModel, AudioVoiceProfile, TtsVoice } from "../../../types";

interface TtsViewProps {
  models: AudioCatalogModel[];
  savedVoices: AudioVoiceProfile[];
  initialText?: string;
  onAudioReady: (path: string, label: string, peaks?: number[]) => void;
  onOpenModels: () => void;
  onSendToTimeline?: (path: string) => void;
}

export const TtsView: React.FC<TtsViewProps> = ({
  models,
  savedVoices,
  initialText,
  onAudioReady,
  onOpenModels,
  onSendToTimeline,
}) => {
  const { t, lang } = useI18n();
  const ttsModels = models.filter((m) => m.capabilities.tts || m.modelType === "tts");
  const readyModels = ttsModels.filter((m) => ["ready", "idle", "active"].includes(m.status));

  const [selectedModelId, setSelectedModelId] = useState<string>("");
  const [voices, setVoices] = useState<TtsVoice[]>([]);
  const [selectedVoice, setSelectedVoice] = useState<string>("vi-VN-HoaiMyNeural");
  const [text, setText] = useState<string>(initialText || "");
  const [speed, setSpeed] = useState<number>(1.0);
  const [pitch, setPitch] = useState<number>(0);
  const [format, setFormat] = useState<string>("wav");
  const [busy, setBusy] = useState(false);
  const [refreshingVoices, setRefreshingVoices] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [lastPath, setLastPath] = useState<string | null>(null);

  useEffect(() => {
    if (initialText) setText(initialText);
  }, [initialText]);

  useEffect(() => {
    if (!selectedModelId) {
      const def = readyModels.find((m) => m.isDefault) ?? readyModels[0] ?? ttsModels[0];
      if (def) setSelectedModelId(def.id);
    }
  }, [readyModels, ttsModels, selectedModelId]);

  const activeModel = ttsModels.find((m) => m.id === selectedModelId) ?? null;

  useEffect(() => {
    if (!activeModel) return;
    let alive = true;
    if (activeModel.engineId === "edge_tts" && activeModel.status === "ready") {
      void ipc.ttsListVoices("builtin-edge-tts").then((list) => {
        if (!alive) return;
        const viFirst = list.filter((v) => v.language.startsWith("vi")).slice(0, 6);
        const en = list.filter((v) => v.language.startsWith("en-US")).slice(0, 2);
        const picked = [...viFirst, ...en];
        setVoices(picked);
        if (picked[0]) setSelectedVoice(picked[0].id);
      }).catch(() => {});
    } else if (activeModel.engineId === "zerotts" && ["ready", "idle", "active"].includes(activeModel.status)) {
      void ipc.audioZeroTtsListVoices(activeModel.id).then((list) => {
        if (!alive) return;
        const mapped: TtsVoice[] = list.map((id) => ({
          id,
          name: id,
          language: "vi-VN",
          gender: null,
          style: null,
          local: true,
        }));
        setVoices(mapped);
        if (mapped[0]) setSelectedVoice(mapped[0].id);
      }).catch(() => {});
    } else {
      setVoices([]);
    }
    return () => { alive = false; };
  }, [activeModel?.id, activeModel?.status, activeModel?.engineId]);

  const handleRefreshVoices = async () => {
    if (!activeModel || refreshingVoices) return;
    setRefreshingVoices(true);
    try {
      if (activeModel.engineId === "edge_tts" && activeModel.status === "ready") {
        const list = await ipc.ttsListVoices("builtin-edge-tts", true);
        const viFirst = list.filter((v) => v.language.startsWith("vi")).slice(0, 6);
        const en = list.filter((v) => v.language.startsWith("en-US")).slice(0, 2);
        const picked = [...viFirst, ...en];
        setVoices(picked);
        if (picked[0] && !picked.some((v) => v.id === selectedVoice)) setSelectedVoice(picked[0].id);
      } else if (activeModel.engineId === "zerotts" && ["ready", "idle", "active"].includes(activeModel.status)) {
        const list = await ipc.audioZeroTtsListVoices(activeModel.id);
        const mapped: TtsVoice[] = list.map((id) => ({
          id, name: id, language: "vi-VN", gender: null, style: null, local: true,
        }));
        setVoices(mapped);
        if (mapped[0] && !mapped.some((v) => v.id === selectedVoice)) setSelectedVoice(mapped[0].id);
      }
    } catch (e) {
      setStatus(String(e));
    } finally {
      setRefreshingVoices(false);
    }
  };

  const handleGenerate = async () => {
    if (!activeModel || !text.trim()) return;
    if (!["ready", "idle", "active"].includes(activeModel.status)) {
      setStatus(lang === "vi" ? "Model chưa cài đặt. Vui lòng tải trong Quản lý model." : "Model not installed. Download it in Model Manager.");
      return;
    }
    setBusy(true);
    setStatus(lang === "vi" ? "Đang tạo giọng nói..." : "Generating speech...");
    try {
      let outPath = "";
      if (activeModel.engineId === "zerotts") {
        const asset = await ipc.audioZeroTtsSynthesize({
          modelId: activeModel.id,
          text: text.trim(),
          voice: selectedVoice || "maichi",
          speed,
        });
        outPath = asset.filePath;
      } else {
        const res = await ipc.ttsPreviewVoice({
          providerId: "builtin-edge-tts",
          voiceId: selectedVoice,
          language: lang === "vi" ? "vi-VN" : "en-US",
          text: text.trim(),
          speed,
          pitch,
          volume: 1.0,
        });
        outPath = res.audioPath;
        await ipc.audioRegisterAsset({
          filePath: outPath,
          name: `${activeModel.name} · ${selectedVoice}`,
          kind: "generated",
          engineId: activeModel.engineId,
          modelId: activeModel.id,
          voiceId: selectedVoice,
        });
      }
      setLastPath(outPath);
      const analysis = await ipc.audioAnalyze(outPath, 120).catch(() => null);
      onAudioReady(outPath, `${activeModel.name} · ${selectedVoice}`, analysis?.waveformPeaks ?? []);
      setStatus(lang === "vi" ? "Đã tạo âm thanh thành công!" : "Speech generated successfully!");
    } catch (e) {
      setStatus(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setDragOver(false);
    const file = e.dataTransfer.files?.[0];
    if (!file) return;
    void file.text().then((content) => setText(content));
  };

  const voiceCards = [
    ...voices.slice(0, 4),
    ...savedVoices.filter((v) => !activeModel || v.engineId === activeModel.engineId).map((sv) => ({
      id: sv.id,
      name: sv.name,
      language: sv.language,
      gender: null,
      style: sv.voiceType,
      local: true,
    })),
  ];

  const modelReady = !!activeModel && ["ready", "idle", "active"].includes(activeModel.status);
  const disabledReason = busy
    ? t("audioDisabledBusy")
    : !modelReady
    ? t("audioDisabledModelMissing")
    : !text.trim()
    ? t("audioDisabledEmptyScript")
    : null;

  return (
    <div className="audio-center-scroll">
      <div className="audio-view-header">
        <div>
          <h2 className="audio-view-title">{t("audioNavTts")}</h2>
        </div>
        {!readyModels.length && (
          <button className="audio-sec-btn" onClick={onOpenModels}>
            {t("audioNavModels")}
          </button>
        )}
      </div>

      {/* Engine selector */}
      <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
        <label style={{ fontSize: 12.5, fontWeight: 600, color: "var(--text-secondary)" }}>{t("audioEngineLabel")}</label>
        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <select
            className="audio-input"
            value={selectedModelId}
            onChange={(e) => setSelectedModelId(e.target.value)}
            aria-label={t("audioEngineLabel")}
            title={activeModel ? `${activeModel.name} (${activeModel.id})` : undefined}
          >
            {ttsModels.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name} {["ready", "idle", "active"].includes(m.status) ? "✓" : `(${t("audioNotInstalled")})`}
              </option>
            ))}
          </select>
          {activeModel && (
            <span className={`audio-pill ${activeModel.capabilities.offline ? "ok" : "warn"}`}>
              {activeModel.capabilities.offline ? "Local" : "Online"}
            </span>
          )}
        </div>
      </div>

      {/* Voice selector cards */}
      <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
          <label style={{ fontSize: 12.5, fontWeight: 600, color: "var(--text-secondary)" }}>
            {t("audioVoiceLabel")}
          </label>
          <button
            type="button"
            className="icon-btn ghost-btn"
            style={{ minHeight: 24, minWidth: 24, padding: 3 }}
            title={t("audioRefreshVoices")}
            aria-label={t("audioRefreshVoices")}
            disabled={!activeModel || !modelReady || refreshingVoices}
            onClick={() => void handleRefreshVoices()}
          >
            <RefreshCw size={12} />
          </button>
        </div>
        <div className="audio-voice-grid">
          {voiceCards.length > 0 ? (
            voiceCards.map((v) => (
              <button
                key={v.id}
                className={`audio-voice-card ${selectedVoice === v.id ? "active" : ""}`}
                onClick={() => setSelectedVoice(v.id)}
                title={`${v.name} (${v.id})`}
              >
                <span style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                  <User size={15} style={{ flexShrink: 0 }} />
                  <span className="ellipsis" style={{ fontSize: 13, fontWeight: 600 }}>
                    {v.name.replace("Neural", "").replace("vi-VN-", "")}
                  </span>
                </span>
                <Play size={13} style={{ opacity: 0.7, flexShrink: 0 }} />
              </button>
            ))
          ) : (
            <button
              className="audio-voice-card"
              onClick={onOpenModels}
              title={t("audioCustomVoice")}
            >
              <span style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                <User size={15} style={{ flexShrink: 0 }} />
                <span className="ellipsis" style={{ fontSize: 13, whiteSpace: "nowrap" }}>{t("audioCustomVoice")}</span>
              </span>
              <span className="audio-pill">{t("audioNotInstalled")}</span>
            </button>
          )}
        </div>
      </div>

      {/* Script editor with drag-and-drop */}
      <div
        className={`audio-dropzone ${dragOver ? "dragover" : ""}`}
        onDragOver={(e) => { e.preventDefault(); setDragOver(true); }}
        onDragLeave={() => setDragOver(false)}
        onDrop={handleDrop}
        style={{ display: "flex", flexDirection: "column", gap: 6 }}
      >
        <label style={{ fontSize: 12.5, fontWeight: 600, color: "var(--text-secondary)" }}>
          {t("audioScriptLabel")}
        </label>
        <textarea
          className="audio-textarea"
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={t("audioScriptPlaceholder")}
        />
      </div>

      {/* Controls row: only show parameters supported by the active engine */}
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}>
        <div style={{ display: "flex", alignItems: "center", gap: 14, flexWrap: "wrap" }}>
          <label style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 12.5 }}>
            <span>{t("voiceSpeedLabel")}: {speed.toFixed(1)}x</span>
            <input type="range" min={0.6} max={1.8} step={0.1} value={speed} onChange={(e) => setSpeed(Number(e.target.value))} style={{ width: 90 }} />
          </label>
          {activeModel?.capabilities.pitchControl && (
            <label style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 12.5 }}>
              <span>{t("voicePitchLabel")}: {pitch}Hz</span>
              <input type="range" min={-20} max={20} step={2} value={pitch} onChange={(e) => setPitch(Number(e.target.value))} style={{ width: 80 }} />
            </label>
          )}
          <select className="audio-input" style={{ width: 82 }} value={format} onChange={(e) => setFormat(e.target.value)}>
            <option value="wav">WAV</option>
            <option value="mp3">MP3</option>
            <option value="flac">FLAC</option>
          </select>
        </div>

        <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 4 }}>
          <button
            className="audio-cta-btn"
            disabled={busy || !text.trim() || !modelReady}
            title={disabledReason ?? undefined}
            onClick={() => void handleGenerate()}
          >
            <AudioLines size={15} /> {busy ? "..." : t("audioGenerateBtn")}
          </button>
          {disabledReason && (
            <span className="audio-disabled-reason">{disabledReason}</span>
          )}
        </div>
      </div>

      {status && (
        <div className="audio-card" style={{ fontSize: 12.5, padding: "9px 12px" }}>{status}</div>
      )}

      {lastPath && onSendToTimeline && (
        <button className="audio-sec-btn" style={{ width: "100%", padding: "12px" }} onClick={() => onSendToTimeline(lastPath)}>
          <Scissors size={14} /> {t("audioSendTimeline")}
        </button>
      )}
    </div>
  );
};
