import React, { useEffect, useState } from "react";
import { ChevronDown, ChevronUp, Mic, Square, Volume2 } from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { useMediaStreamUrl } from "../../hooks/useMediaStreamUrl";
import { ipc } from "../../lib/ipc";
import type {
  ProjectVoiceoverSettings,
  TtsDiscoveredProvider,
  TtsProviderConfig,
  TtsWordTiming,
  TtsVoice,
} from "../../types";
import { FlatSelect } from "../ui/Select";

interface CompactVoiceBarProps {
  projectId: string | null;
  getText: () => string;
  onVoiceGenerated?: (audioPath: string, durationMs: number, text: string, words: TtsWordTiming[]) => void;
}

export const CompactVoiceBar: React.FC<CompactVoiceBarProps> = ({
  projectId,
  getText,
  onVoiceGenerated,
}) => {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(false);
  const [providers, setProviders] = useState<Array<{ value: string; label: string }>>([]);
  const [voices, setVoices] = useState<TtsVoice[]>([]);
  const [settings, setSettings] = useState<ProjectVoiceoverSettings | null>(null);
  const [busy, setBusy] = useState(false);
  const [activeJobId, setActiveJobId] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [inlineText, setInlineText] = useState("");
  const [audioPath, setAudioPath] = useState<string | null>(null);
  const [audioVer, setAudioVer] = useState(0);

  const { url: audioUrl } = useMediaStreamUrl(audioPath, audioVer);

  const [providerCatalog, setProviderCatalog] = useState<{
    saved: TtsProviderConfig[];
    disc: TtsDiscoveredProvider[];
    opts: Array<{ value: string; label: string }>;
  } | null>(null);

  useEffect(() => {
    let alive = true;
    void Promise.all([
      ipc.ttsListProviders(),
      ipc.ttsDiscoverProviders(),
    ])
      .then(([saved, disc]: [TtsProviderConfig[], TtsDiscoveredProvider[]]) => {
        if (!alive) return;
        const opts = [
          ...saved.map((p) => ({ value: p.id, label: `${p.name} (${p.providerType})` })),
          ...disc
            .filter((d) => !saved.some((p) => p.id === d.id))
            .map((d) => ({ value: d.id, label: `${d.name} (${d.status})` })),
        ];
        setProviders(opts);
        setProviderCatalog({ saved, disc, opts });
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    if (!projectId) return;
    let alive = true;
    void ipc.ttsGetProjectSettings(projectId)
      .then((s: ProjectVoiceoverSettings) => {
        if (!alive) return;
        const saved = providerCatalog?.saved ?? [];
        const disc = providerCatalog?.disc ?? [];
        const opts = providerCatalog?.opts ?? [];
        const defaultProvider =
          s.providerId ||
          saved.find((p) => p.isDefault)?.id ||
          disc.find((d) => d.status === "ready" || d.status === "running")?.id ||
          opts[0]?.value ||
          null;
        setSettings({ ...s, providerId: defaultProvider });
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [projectId, providerCatalog]);

  useEffect(() => {
    if (!expanded || !settings?.providerId) return;
    let alive = true;
    void ipc.ttsListVoices(settings.providerId)
      .then((list) => {
        if (alive) setVoices(list);
      })
      .catch(() => {
        if (alive) setVoices([]);
      });
    return () => {
      alive = false;
    };
  }, [expanded, settings?.providerId]);

  if (!projectId || !settings) return null;

  const update = (patch: Partial<ProjectVoiceoverSettings>) => {
    const next = { ...settings, ...patch };
    setSettings(next);
    void ipc.ttsSaveProjectSettings(next).catch(() => {});
  };

  const handleGenerate = async () => {
    const text = (getText().trim() || inlineText.trim());
    if (!text) {
      setExpanded(true);
      setStatus("Enter narration text first.");
      return;
    }
    if (!settings.providerId) {
      setStatus("Configure a TTS provider in Settings → Voice / TTS.");
      return;
    }
    setBusy(true);
    setStatus(null);
    try {
      const res = await ipc.ttsGenerateProjectVoiceover({
        projectId,
        providerId: settings.providerId,
        text,
        voiceId: settings.voiceId,
        language: settings.language,
        speed: settings.speed,
        pitch: settings.pitch,
        volume: settings.volume,
        outputFormat: settings.outputFormat,
      });
      setActiveJobId(res.jobId);
      setAudioPath(res.audioPath);
      setAudioVer((v) => v + 1);
      setStatus(`Saved (${(res.durationMs / 1000).toFixed(2)}s, ${res.timingSource})`);
      onVoiceGenerated?.(res.audioPath, res.durationMs, text, res.words);
    } catch (e) {
      setStatus(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
      setActiveJobId(null);
    }
  };

  return (
    <div
      className="bento-card"
      style={{ padding: "8px 10px", gap: 6, flexShrink: 0 }}
      data-testid="compact-voice-bar"
    >
      <div className="row" style={{ justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
        <button
          type="button"
          className="secondary"
          style={{ padding: "3px 8px", fontSize: 11.5 }}
          onClick={() => setExpanded((v) => !v)}
        >
          <Mic size={12} /> {t("settingsTabVoice")}
          {expanded ? <ChevronUp size={12} /> : <ChevronDown size={12} />}
        </button>

        <div className="row" style={{ gap: 6 }}>
          <label className="row" style={{ gap: 4, fontSize: 11 }}>
            <input
              type="checkbox"
              checked={settings.enabled}
              onChange={(e) => update({ enabled: e.target.checked })}
            />
            Voiceover
          </label>
          <button
            type="button"
            className="primary"
            style={{ padding: "3px 9px", fontSize: 11.5 }}
            disabled={busy || !settings.providerId}
            onClick={() => void handleGenerate()}
          >
            <Volume2 size={12} /> {t("voiceGenerateBtn")}
          </button>
          {activeJobId && (
            <button type="button" className="danger" onClick={() => void ipc.ttsCancelJob(activeJobId)}>
              <Square size={12} />
            </button>
          )}
        </div>
      </div>

      {expanded && (
        <div className="bento-grid" style={{ gap: 6, marginTop: 4 }}>
          <div className="bento-col-6 field">
            <label>{t("voiceProviderLabel")}</label>
            <FlatSelect
              compact
              value={settings.providerId ?? ""}
              onChange={(v) => update({ providerId: v })}
              options={providers}
            />
          </div>
          <div className="bento-col-6 field">
            <label>{t("voiceSelectLabel")}</label>
            {voices.length > 0 ? (
              <FlatSelect
                compact
                value={settings.voiceId ?? ""}
                onChange={(v) => update({ voiceId: v })}
                options={voices.map((v) => ({ value: v.id, label: `${v.name} (${v.language})` }))}
              />
            ) : (
              <input
                type="text"
                value={settings.voiceId ?? ""}
                onChange={(e) => update({ voiceId: e.target.value })}
                placeholder="vi-VN-HoaiMyNeural / quangminh"
              />
            )}
          </div>
          <div className="bento-col-4 field">
            <label>{t("voiceSpeedLabel")}: {settings.speed.toFixed(2)}×</label>
            <input
              type="range"
              min={0.6}
              max={1.5}
              step={0.05}
              value={settings.speed}
              onChange={(e) => update({ speed: Number(e.target.value) })}
            />
          </div>
          <div className="bento-col-4 field">
            <label>Timing Mode</label>
            <FlatSelect
              compact
              value={settings.timingMode}
              onChange={(v) => update({ timingMode: v as ProjectVoiceoverSettings["timingMode"] })}
              options={[
                { value: "voice_driven", label: "Voice-Driven" },
                { value: "preserve_subtitle", label: "Preserve Subtitle" },
                { value: "hybrid", label: "Hybrid" },
              ]}
            />
          </div>
          <div className="bento-col-4 field" style={{ justifyContent: "flex-end" }}>
            <label className="row" style={{ gap: 4, fontSize: 11 }}>
              <input
                type="checkbox"
                checked={settings.autoSubtitles}
                onChange={(e) => update({ autoSubtitles: e.target.checked })}
              />
              Auto Captions
            </label>
          </div>
          <div className="bento-col-12 field">
            <input
              type="text"
              value={inlineText}
              onChange={(e) => setInlineText(e.target.value)}
              placeholder="Optional quick narration text (overrides empty script)..."
              style={{ width: "100%", fontSize: 11.5 }}
            />
          </div>
        </div>
      )}

      {status && <div className="muted" style={{ fontSize: 11 }}>{status}</div>}
      {audioUrl && <audio controls src={audioUrl} style={{ width: "100%", height: 28 }} />}
    </div>
  );
};
