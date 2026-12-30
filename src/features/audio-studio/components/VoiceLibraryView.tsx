import React, { useState } from "react";
import { Heart, Mic, Plus, Search, Trash2, Upload } from "lucide-react";
import { useI18n } from "../../../i18n/I18nContext";
import { ipc } from "../../../lib/ipc";
import type { AudioCatalogModel, AudioVoiceProfile } from "../../../types";

interface VoiceLibraryViewProps {
  mode: "library" | "clone" | "design";
  models: AudioCatalogModel[];
  voices: AudioVoiceProfile[];
  onRefresh: () => Promise<void>;
  onAudioReady: (path: string, label: string, peaks?: number[]) => void;
}

export const VoiceLibraryView: React.FC<VoiceLibraryViewProps> = ({
  mode,
  models,
  voices,
  onRefresh,
  onAudioReady,
}) => {
  const { t, lang } = useI18n();
  const [query, setQuery] = useState("");
  const [name, setName] = useState("");
  const [engineId, setEngineId] = useState("zerotts");
  const [language, setLanguage] = useState("vi-VN");
  const [refPath, setRefPath] = useState("");
  const [cloneText, setCloneText] = useState(
    lang === "vi" ? "Xin chào, đây là giọng nói được clone thử nghiệm trên máy." : "Hello, this is a cloned voice sample."
  );
  const [consent, setConsent] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  if (mode === "design") {
    const designModel = models.find((m) => m.capabilities.voiceDesign && ["ready", "idle", "active"].includes(m.status));
    return (
      <div className="audio-center-scroll">
        <h2 className="audio-view-title">{t("audioDesignHeading")}</h2>
        <div className="audio-card" style={{ borderColor: "var(--ochre)", background: "var(--ochre-tint)" }}>
          {designModel ? (
            <p style={{ margin: 0, fontSize: 13 }}>Ready with <b>{designModel.name}</b>.</p>
          ) : (
            <p style={{ margin: 0, fontSize: 13 }}>{t("audioDesignUnsupported")}</p>
          )}
        </div>
      </div>
    );
  }

  if (mode === "clone") {
    const cloneModel = models.find((m) => m.capabilities.voiceCloning && ["ready", "idle", "active"].includes(m.status));
    const handleClone = async () => {
      if (!cloneModel) {
        setMsg("No local voice cloning model installed yet (download ZeroTTS in Model Manager).");
        return;
      }
      if (!refPath.trim() || !cloneText.trim()) return;
      setBusy(true);
      try {
        const asset = await ipc.audioCloneSynthesize({
          modelId: cloneModel.id,
          text: cloneText.trim(),
          referenceAudio: refPath.trim(),
          consentConfirmed: consent,
        });
        const analysis = await ipc.audioAnalyze(asset.filePath, 120).catch(() => null);
        onAudioReady(asset.filePath, "Cloned Voice", analysis?.waveformPeaks ?? []);
        setMsg("Cloned speech generated successfully.");
        await onRefresh();
      } catch (e) {
        setMsg(String(e));
      } finally {
        setBusy(false);
      }
    };

    return (
      <div className="audio-center-scroll">
        <h2 className="audio-view-title">{t("audioCloneHeading")}</h2>
        <p className="audio-view-sub">{t("audioCloneSub")}</p>
        {!cloneModel && (
          <div className="audio-card" style={{ borderColor: "var(--ochre)", background: "var(--ochre-tint)", fontSize: 12.5 }}>
            Install <b>ZeroTTS</b> in Model Manager to enable real local zero-shot Vietnamese voice cloning.
          </div>
        )}
        <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div style={{ display: "flex", gap: 8 }}>
            <input className="audio-input" placeholder="/path/to/reference.wav" value={refPath} onChange={(e) => setRefPath(e.target.value)} />
            <button className="audio-sec-btn" onClick={() => void ipc.pickLocalPaths(false).then((p) => { if (p[0]) setRefPath(p[0]); })}>
              <Upload size={13} /> Browse
            </button>
          </div>
          <textarea className="audio-textarea" style={{ minHeight: 84 }} value={cloneText} onChange={(e) => setCloneText(e.target.value)} />
          <label style={{ display: "flex", gap: 8, alignItems: "center", fontSize: 12.5 }}>
            <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
            <span>{lang === "vi" ? "Tôi xác nhận sở hữu hoặc được phép sử dụng giọng nói tham chiếu này." : "I confirm I own or have permission to use this reference voice."}</span>
          </label>
          <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
            <button className="audio-sec-btn" disabled={!refPath.trim()} onClick={() => {
              void ipc.audioSaveVoice({
                name: name.trim() || "Cloned Voice",
                engineId: cloneModel?.engineId ?? "zerotts",
                voiceType: "cloned",
                language: "vi-VN",
                referenceAudioPath: refPath.trim(),
                copyReferenceManaged: true,
              }).then(() => { setMsg("Saved voice profile."); return onRefresh(); });
            }}>
              {t("audioSaveToLibraryBtn")}
            </button>
            <button className="audio-cta-btn" disabled={busy || !consent || !refPath.trim()} onClick={() => void handleClone()}>
              <Mic size={14} /> {busy ? "..." : t("audioGenerateCloneBtn")}
            </button>
          </div>
        </div>
        {msg && <div className="audio-card" style={{ padding: "8px 12px", fontSize: 12.5 }}>{msg}</div>}
      </div>
    );
  }

  const filtered = voices.filter((v) =>
    `${v.name} ${v.engineId} ${v.language} ${v.tags.join(" ")}`.toLowerCase().includes(query.toLowerCase())
  );

  const handleCreate = async () => {
    if (!name.trim()) return;
    await ipc.audioSaveVoice({
      name: name.trim(),
      engineId,
      language,
      voiceType: refPath.trim() ? "cloned" : "preset",
      referenceAudioPath: refPath.trim() || null,
      copyReferenceManaged: !!refPath.trim(),
    });
    setName("");
    setRefPath("");
    setMsg("Voice profile saved.");
    await onRefresh();
  };

  return (
    <div className="audio-center-scroll">
      <div className="audio-view-header">
        <h2 className="audio-view-title">{t("audioNavVoices")}</h2>
        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <Search size={13} className="muted" />
          <input className="audio-input" style={{ width: 200 }} placeholder={t("audioVoiceSearchPlaceholder")} value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
      </div>

      {msg && <div className="audio-card" style={{ padding: "8px 12px", fontSize: 12.5 }}>{msg}</div>}

      <div className="audio-card" style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
        <input className="audio-input" style={{ flex: 1, minWidth: 140 }} placeholder="Voice name..." value={name} onChange={(e) => setName(e.target.value)} />
        <select className="audio-input" style={{ width: 120 }} value={engineId} onChange={(e) => setEngineId(e.target.value)}>
          <option value="zerotts">zerotts</option>
          <option value="edge_tts">edge_tts</option>
          <option value="kokoro">kokoro</option>
        </select>
        <select className="audio-input" style={{ width: 92 }} value={language} onChange={(e) => setLanguage(e.target.value)}>
          <option value="vi-VN">vi-VN</option>
          <option value="en-US">en-US</option>
        </select>
        <button className="audio-cta-btn" style={{ padding: "7px 14px" }} onClick={() => void handleCreate()}>
          <Plus size={14} /> {t("audioVoiceAddBtn")}
        </button>
      </div>

      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))", gap: 10 }}>
        {filtered.map((v) => {
          const isBuiltin = v.tags.includes("builtin");
          return (
            <div key={v.id} className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                <b>{v.name}</b>
                <div style={{ display: "flex", gap: 4, alignItems: "center" }}>
                  <button
                    type="button"
                    className={v.isDefault ? "audio-cta-btn" : "audio-sec-btn"}
                    style={{ padding: "2px 8px", fontSize: 11, minHeight: 22 }}
                    onClick={() =>
                      void ipc
                        .audioSetSetting("default_voice_id", v.id)
                        .then(() => {
                          setMsg(
                            lang === "vi"
                              ? `Đã đặt giọng mặc định: ${v.name}`
                              : `Default voice set to ${v.name}.`
                          );
                          return onRefresh();
                        })
                    }
                    title={t("audioSetDefaultVoiceBtn")}
                  >
                    {v.isDefault ? `★ ${t("audioDefaultVoiceBadge")}` : t("audioSetDefaultVoiceBtn")}
                  </button>
                  {!isBuiltin && (
                    <>
                      <button
                        className="icon-btn ghost-btn"
                        onClick={() => void ipc.audioSaveVoice({ ...v, favorite: !v.favorite }).then(() => onRefresh())}
                        title="Favorite"
                      >
                        <Heart size={13} fill={v.favorite ? "currentColor" : "none"} />
                      </button>
                      <button
                        className="icon-btn ghost-btn"
                        onClick={() => void ipc.audioDeleteVoice(v.id).then((b) => { setMsg(`Deleted voice (reclaimed ${b} B).`); return onRefresh(); })}
                        title="Delete"
                      >
                        <Trash2 size={13} />
                      </button>
                    </>
                  )}
                </div>
              </div>
              {v.description && (
                <div
                  className="muted"
                  style={{
                    fontSize: 11.5,
                    lineHeight: 1.35,
                    display: "-webkit-box",
                    WebkitLineClamp: 2,
                    WebkitBoxOrient: "vertical",
                    overflow: "hidden",
                  }}
                >
                  {v.description}
                </div>
              )}
              <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
                <span className="audio-pill">{v.engineId}</span>
                <span className="audio-pill">{v.language}</span>
                <span className="audio-pill lime">{isBuiltin ? t("audioBuiltinBadge") : v.voiceType}</span>
              </div>
            </div>
          );
        })}
        {filtered.length === 0 && (
          <div className="muted" style={{ fontSize: 13 }}>{t("audioNoVoicesSaved")}</div>
        )}
      </div>
    </div>
  );
};
