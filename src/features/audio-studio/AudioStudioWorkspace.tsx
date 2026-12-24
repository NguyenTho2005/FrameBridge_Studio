import React, { useCallback, useEffect, useState } from "react";
import {
  AudioLines,
  Bot,
  Cpu,
  Database,
  FileAudio,
  Languages,
  Mic,
  Music,
  Plug,
  Settings,
  SlidersHorizontal,
  Subtitles,
  Users,
  Wand2,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { ipc } from "../../lib/ipc";
import type {
  AudioAssetRecord,
  AudioCatalogModel,
  AudioVoiceProfile,
  CustomAudioEngineManifest,
  HardwareStatus,
  Project,
  StorageBreakdown,
} from "../../types";
import "./audio-studio.css";
import { AudioEditorView } from "./components/AudioEditorView";
import { AudioSettingsView } from "./components/AudioSettingsView";
import { AudioTransportBar } from "./components/AudioTransportBar";
import { CustomEnginesView } from "./components/CustomEnginesView";
import { ModelManagerView } from "./components/ModelManagerView";
import { SttView } from "./components/SttView";
import { TtsView } from "./components/TtsView";
import { VoiceLibraryView } from "./components/VoiceLibraryView";

type AudioToolTab =
  | "tts"
  | "clone"
  | "design"
  | "stt"
  | "sub2voice"
  | "dubbing"
  | "editor"
  | "music"
  | "voices"
  | "models"
  | "custom"
  | "settings";

export interface AudioStudioWorkspaceProps {
  activeProject: Project | null;
  initialText?: string;
  onSendAudioToVideoEditor?: (audioPath: string) => void;
  onClearInitialText?: () => void;
}

export const AudioStudioWorkspace: React.FC<AudioStudioWorkspaceProps> = ({
  activeProject,
  initialText,
  onSendAudioToVideoEditor,
  onClearInitialText,
}) => {
  const { t, lang } = useI18n();
  const [tool, setTool] = useState<AudioToolTab>("tts");
  const [rightTab, setRightTab] = useState<"assets" | "models" | "agent">("assets");
  const [models, setModels] = useState<AudioCatalogModel[]>([]);
  const [voices, setVoices] = useState<AudioVoiceProfile[]>([]);
  const [assets, setAssets] = useState<AudioAssetRecord[]>([]);
  const [customEngines, setCustomEngines] = useState<CustomAudioEngineManifest[]>([]);
  const [hardware, setHardware] = useState<HardwareStatus | null>(null);
  const [storage, setStorage] = useState<StorageBreakdown | null>(null);

  const [activeAudioPath, setActiveAudioPath] = useState<string | null>(null);
  const [activeAudioLabel, setActiveAudioLabel] = useState<string>("");
  const [activePeaks, setActivePeaks] = useState<number[]>([]);
  const [agentTools, setAgentTools] = useState<Array<Record<string, unknown>>>([]);
  const [agentStatus, setAgentStatus] = useState<string | null>(null);
  const [subText, setSubText] = useState("");
  const [toast, setToast] = useState<string | null>(null);

  const refreshAll = useCallback(async () => {
    const [m, v, a, c, hw, st] = await Promise.all([
      ipc.audioListCatalog(),
      ipc.audioListVoices(),
      ipc.audioListAssets(),
      ipc.audioListCustomEngines(),
      ipc.audioHardwareStatus(),
      ipc.audioStorageBreakdown(),
    ]);
    setModels(m);
    setVoices(v);
    setAssets(a);
    setCustomEngines(c);
    setHardware(hw);
    setStorage(st);
  }, []);

  useEffect(() => {
    void refreshAll();
    void ipc.audioListAgentTools().then(setAgentTools).catch(() => {});
  }, [refreshAll]);

  useEffect(() => {
    if (initialText) {
      setTool("tts");
      onClearInitialText?.();
    }
  }, [initialText, onClearInitialText]);

  const handleAudioReady = useCallback(
    (path: string, label: string, peaks?: number[]) => {
      setActiveAudioPath(path);
      setActiveAudioLabel(label);
      setActivePeaks(peaks ?? []);
      void refreshAll();
    },
    [refreshAll]
  );

  const handleSendToProject = async (path: string) => {
    if (!activeProject) {
      setToast(lang === "vi" ? "Hãy mở dự án ở Xưởng Video trước." : "Open a Video Studio project first.");
      return;
    }
    try {
      const res = await ipc.audioSendToProject(activeProject.id, path);
      setToast(lang === "vi" ? `Đã gửi vào dự án: ${res.relPath}` : `Sent to project: ${res.relPath}`);
    } catch (e) {
      setToast(String(e));
    }
  };

  const creationItems: Array<{ id: AudioToolTab; label: string; icon: React.ReactNode }> = [
    { id: "tts", label: t("audioNavTts"), icon: <AudioLines size={15} /> },
    { id: "clone", label: t("audioNavClone"), icon: <Mic size={15} /> },
    { id: "design", label: t("audioNavDesign"), icon: <Wand2 size={15} /> },
    { id: "stt", label: t("audioNavStt"), icon: <Subtitles size={15} /> },
    { id: "sub2voice", label: t("audioNavSub2Voice"), icon: <FileAudio size={15} /> },
    { id: "dubbing", label: t("audioNavDubbing"), icon: <Languages size={15} /> },
    { id: "editor", label: t("audioNavEditor"), icon: <SlidersHorizontal size={15} /> },
    { id: "music", label: t("audioNavMusic"), icon: <Music size={15} /> },
  ];

  const managementItems: Array<{ id: AudioToolTab; label: string; icon: React.ReactNode }> = [
    { id: "voices", label: t("audioNavVoices"), icon: <Users size={15} /> },
    { id: "models", label: t("audioNavModels"), icon: <Database size={15} /> },
    { id: "custom", label: t("audioNavCustom"), icon: <Plug size={15} /> },
    { id: "settings", label: t("audioNavSettings"), icon: <Settings size={15} /> },
  ];

  const renderCenter = () => {
    switch (tool) {
      case "tts":
        return (
          <TtsView
            models={models}
            savedVoices={voices}
            initialText={initialText}
            onAudioReady={handleAudioReady}
            onOpenModels={() => setTool("models")}
            onSendToTimeline={onSendAudioToVideoEditor}
          />
        );
      case "models":
        return <ModelManagerView models={models} storage={storage} onRefresh={refreshAll} />;
      case "clone":
        return <VoiceLibraryView mode="clone" models={models} voices={voices} onRefresh={refreshAll} onAudioReady={handleAudioReady} />;
      case "design":
        return <VoiceLibraryView mode="design" models={models} voices={voices} onRefresh={refreshAll} onAudioReady={handleAudioReady} />;
      case "voices":
        return <VoiceLibraryView mode="library" models={models} voices={voices} onRefresh={refreshAll} onAudioReady={handleAudioReady} />;
      case "stt":
        return <SttView models={models} onOpenModels={() => setTool("models")} />;
      case "editor":
        return <AudioEditorView activeAudioPath={activeAudioPath} onAudioReady={handleAudioReady} />;
      case "custom":
        return <CustomEnginesView engines={customEngines} onRefresh={refreshAll} />;
      case "settings":
        return <AudioSettingsView hardware={hardware} storage={storage} onRefresh={refreshAll} />;
      case "sub2voice":
        return (
          <div className="audio-center-scroll">
            <h2 className="audio-view-title">{t("audioNavSub2Voice")}</h2>
            <p className="audio-view-sub">{t("audioSub2VoiceHint")}</p>
            <textarea
              className="audio-textarea"
              style={{ minHeight: 170, fontFamily: "var(--font-mono)", fontSize: 12 }}
              value={subText}
              onChange={(e) => setSubText(e.target.value)}
              placeholder={"1\n00:00:00,000 --> 00:00:03,000\nXin chào từ FrameBridge Studio!"}
            />
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button
                className="audio-cta-btn"
                disabled={!subText.trim()}
                onClick={async () => {
                  try {
                    const parsed = await ipc.audioInvokeAgentTool("audio.list_models", {});
                    const cleaned = subText
                      .replace(/\{[^}]*\}/g, "")
                      .split(/\r?\n/)
                      .filter((l) => !/^\d+$/.test(l.trim()) && !l.includes("-->") && l.trim().length > 0)
                      .join(" ");
                    setSubText(cleaned);
                    setToast(`${cleaned.length} chars (${Array.isArray(parsed) ? parsed.length : 0} models).`);
                    setTool("tts");
                  } catch (e) {
                    setToast(String(e));
                  }
                }}
              >
                {t("audioParseSendTts")}
              </button>
            </div>
          </div>
        );
      case "dubbing":
        return (
          <div className="audio-center-scroll">
            <h2 className="audio-view-title">{t("audioNavDubbing")}</h2>
            <div className="audio-card" style={{ fontSize: 13, lineHeight: 1.55 }}>
              <b>Pipeline:</b> Extract Audio → Whisper STT → Edit/Translate Script → TTS → Duck &amp; Mix.<br />
              <span className="muted">{t("audioDubbingNote")}</span>
            </div>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button className="audio-cta-btn" onClick={() => setTool("stt")}>{t("audioDubbingStep1")}</button>
              <button className="audio-sec-btn" onClick={() => setTool("tts")}>{t("audioDubbingStep2")}</button>
              <button className="audio-sec-btn" onClick={() => setTool("editor")}>{t("audioDubbingStep3")}</button>
            </div>
          </div>
        );
      case "music":
        return (
          <div className="audio-center-scroll">
            <h2 className="audio-view-title">{t("audioNavMusic")}</h2>
            <div className="audio-card" style={{ fontSize: 13, borderColor: "var(--ochre)", background: "var(--ochre-tint)" }}>
              {t("audioMusicNoModel")}
            </div>
            <button
              className="audio-sec-btn"
              style={{ alignSelf: "flex-start" }}
              onClick={async () => {
                const picked = await ipc.pickLocalPaths(false);
                if (!picked[0]) return;
                const asset = await ipc.audioRegisterAsset({ filePath: picked[0], kind: "music" });
                const analysis = await ipc.audioAnalyze(asset.filePath, 120).catch(() => null);
                handleAudioReady(asset.filePath, asset.name, analysis?.waveformPeaks ?? []);
              }}
            >
              {t("audioImportMusicBtn")}
            </button>
          </div>
        );
    }
  };

  return (
    <div className="audio-studio-root">
      {toast && (
        <div
          className="audio-toast"
          role="status"
          style={{
            margin: "8px 12px 0",
            padding: "9px 12px",
            background: "var(--audio)",
            color: "#171717",
            border: "2px solid var(--editorial-outline)",
            borderRadius: 12,
            boxShadow: "3px 3px 0 var(--shadow-ink)",
            fontSize: 12,
            fontWeight: 600,
            display: "flex",
            justifyContent: "space-between",
            gap: 8,
          }}
        >
          <span>{toast}</span>
          <button className="ghost-btn" style={{ padding: "0 6px" }} onClick={() => setToast(null)}>×</button>
        </div>
      )}

      <div className="audio-studio-main">
        {/* Left Tool Rail (Screenshot 2) */}
        <aside className="audio-rail">
          <div className="audio-rail-head">
            <span>{t("audioToolsTitle")}</span>
          </div>
          <nav className="audio-rail-list" aria-label={t("audioToolsTitle")}>
            <div className="audio-rail-group-label">{t("audioGroupCreation")}</div>
            {creationItems.map((item) => (
              <button
                key={item.id}
                className={`audio-rail-btn ${tool === item.id ? "active" : ""}`}
                onClick={() => setTool(item.id)}
                title={item.label}
              >
                {item.icon}
                <span className="ellipsis">{item.label}</span>
              </button>
            ))}
            <div className="audio-rail-group-label">{t("audioGroupManagement")}</div>
            {managementItems.map((item) => (
              <button
                key={item.id}
                className={`audio-rail-btn ${tool === item.id ? "active" : ""}`}
                onClick={() => setTool(item.id)}
                title={item.label}
              >
                {item.icon}
                <span className="ellipsis">{item.label}</span>
              </button>
            ))}
          </nav>
        </aside>

        {/* Center Workspace */}
        <main className="audio-center">{renderCenter()}</main>

        {/* Right Utility Panel */}
        <aside className="audio-right">
          <div className="audio-right-tabs">
            <button className={`audio-right-tab ${rightTab === "assets" ? "active" : ""}`} onClick={() => setRightTab("assets")}>
              {t("audioRightAssets")} ({assets.length})
            </button>
            <button className={`audio-right-tab ${rightTab === "models" ? "active" : ""}`} onClick={() => setRightTab("models")}>
              <Cpu size={11} /> {t("audioRightModels")}
            </button>
            <button className={`audio-right-tab ${rightTab === "agent" ? "active" : ""}`} onClick={() => setRightTab("agent")}>
              <Bot size={11} /> {t("audioRightAgent")}
            </button>
          </div>
          <div className="audio-right-body">
            {rightTab === "assets" && (
              <>
                {assets.map((a) => (
                  <button
                    key={a.id}
                    className={`audio-voice-card ${activeAudioPath === a.filePath ? "active" : ""}`}
                    onClick={async () => {
                      const analysis = await ipc.audioAnalyze(a.filePath, 120).catch(() => null);
                      handleAudioReady(a.filePath, a.name, analysis?.waveformPeaks ?? []);
                    }}
                  >
                    <div style={{ minWidth: 0 }}>
                      <div className="ellipsis" style={{ fontSize: 12.5, fontWeight: 700 }}>{a.name}</div>
                      <div className="muted" style={{ fontSize: 11 }}>{(a.durationMs / 1000).toFixed(1)}s · {a.format.toUpperCase()}</div>
                    </div>
                  </button>
                ))}
                {assets.length === 0 && (
                  <div className="muted" style={{ fontSize: 12, padding: 8 }}>{t("audioEmptyAssets")}</div>
                )}
              </>
            )}
            {rightTab === "models" && (
              <>
                {hardware && (
                  <div className="audio-card" style={{ padding: 10, fontSize: 11.5 }}>
                    <div>RAM Free: <b>{(hardware.ramAvailableBytes / 1_073_741_824).toFixed(1)} GB</b></div>
                    <div>Workers: <b>{hardware.activeWorkers.length}</b> ({hardware.memoryPolicy})</div>
                    {hardware.vramTotalMb != null && <div>VRAM: <b>{hardware.vramFreeMb} / {hardware.vramTotalMb} MB</b></div>}
                  </div>
                )}
                {models.filter((m) => ["ready", "idle", "active"].includes(m.status)).map((m) => (
                  <div key={m.id} className="audio-card" style={{ padding: 9, fontSize: 12, display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                    <span className="ellipsis" title={m.id}>{m.name}</span>
                    <span className={`audio-pill ${m.status === "active" ? "lime" : "ok"}`}>{m.status}</span>
                  </div>
                ))}
                {models.filter((m) => ["ready", "idle", "active"].includes(m.status)).length === 0 && (
                  <div className="muted" style={{ fontSize: 12, padding: 6 }}>{t("audioNoActiveModels")}</div>
                )}
              </>
            )}
            {rightTab === "agent" && (
              <div style={{ display: "flex", flexDirection: "column", gap: 8, fontSize: 12 }}>
                <div className="audio-card" style={{ padding: 10 }}>
                  <b>Universal Audio Bridge v1.0</b>
                  <div className="muted" style={{ marginTop: 4 }}>{agentTools.length} {t("audioToolsExposedHint")}</div>
                </div>
                <button
                  className="audio-sec-btn"
                  onClick={async () => {
                    const res = await ipc.audioInvokeAgentTool("audio.list_models", {});
                    setAgentStatus(`Discovered ${Array.isArray(res) ? res.length : Object.keys(res).length} catalog model entries.`);
                  }}
                >
                  {t("audioProbeModelsBtn")}
                </button>
                <button
                  className="audio-sec-btn"
                  onClick={async () => {
                    const res = await ipc.audioInvokeAgentTool("audio.download_model", { model_id: "zerotts-vi-onnx" });
                    setAgentStatus(`Approval policy: ${String(res.status ?? "ok")}`);
                  }}
                >
                  {t("audioTestApprovalBtn")}
                </button>
                {agentStatus && <div className="muted" style={{ fontSize: 11.5 }}>{agentStatus}</div>}
              </div>
            )}
          </div>
        </aside>
      </div>

      {/* Bottom Transport & Waveform Bar */}
      <AudioTransportBar
        audioPath={activeAudioPath}
        label={activeAudioLabel}
        peaks={activePeaks}
        onSendToTimeline={onSendAudioToVideoEditor}
        onSendToVideoStudio={(p) => void handleSendToProject(p)}
      />
    </div>
  );
};
