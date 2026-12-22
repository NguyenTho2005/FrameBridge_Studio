import React, { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { useI18n } from "../../../i18n/I18nContext";
import { ipc } from "../../../lib/ipc";
import type { CustomAudioEngineManifest } from "../../../types";

interface CustomEnginesViewProps {
  engines: CustomAudioEngineManifest[];
  onRefresh: () => Promise<void>;
}

const SAMPLE_MANIFEST = JSON.stringify(
  {
    schemaVersion: "1.0",
    id: "custom-local-tts",
    name: "My Custom Local TTS",
    version: "1.0.0",
    engineKind: "tts",
    transport: "cli",
    executablePath: "/usr/local/bin/my-tts",
    argsTemplate: ["--text", "{text}", "--out", "{output}"],
    timeoutSecs: 120,
    capabilities: ["tts"],
    deviceSupport: ["cpu"],
    cancellationSupported: true,
    notes: "Custom adapter imported without rebuilding FrameBridge.",
  },
  null,
  2
);

export const CustomEnginesView: React.FC<CustomEnginesViewProps> = ({ engines, onRefresh }) => {
  const { t } = useI18n();
  const [raw, setRaw] = useState(SAMPLE_MANIFEST);
  const [msg, setMsg] = useState<string | null>(null);

  const handleImport = async () => {
    try {
      const m = await ipc.audioImportCustomEngine(raw);
      setMsg(`Imported '${m.name}' (${m.transport}).`);
      await onRefresh();
    } catch (e) {
      setMsg(String(e));
    }
  };

  return (
    <div className="audio-center-scroll">
      <h2 className="audio-view-title">{t("audioCustomHeading")}</h2>
      <p className="audio-view-sub">{t("audioCustomSub")}</p>
      {msg && <div className="audio-card" style={{ padding: "8px 12px", fontSize: 12.5 }}>{msg}</div>}

      <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <textarea className="audio-textarea" style={{ fontFamily: "var(--font-mono)", fontSize: 12, minHeight: 160 }} value={raw} onChange={(e) => setRaw(e.target.value)} />
        <div style={{ display: "flex", justifyContent: "flex-end" }}>
          <button className="audio-cta-btn" onClick={() => void handleImport()}>
            <Plus size={14} /> {t("audioImportManifestBtn")}
          </button>
        </div>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        {engines.map((e) => (
          <div key={e.id} className="audio-card" style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <div style={{ minWidth: 0 }}>
              <b>{e.name}</b> <span className="audio-pill">{e.transport}</span> <span className="audio-pill lime">{e.engineKind}</span>
              <div className="muted ellipsis" style={{ fontSize: 11.5 }} title={e.executablePath ?? e.endpointUrl ?? undefined}>{e.executablePath ?? e.endpointUrl}</div>
            </div>
            <button className="icon-btn ghost-btn" onClick={() => void ipc.audioDeleteCustomEngine(e.id).then(() => onRefresh())}>
              <Trash2 size={14} />
            </button>
          </div>
        ))}
        {engines.length === 0 && <div className="muted" style={{ fontSize: 12.5 }}>{t("audioNoCustomEngines")}</div>}
      </div>
    </div>
  );
};
