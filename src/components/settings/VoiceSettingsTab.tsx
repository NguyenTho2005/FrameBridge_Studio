import React, { useCallback, useEffect, useState } from "react";
import {
  CheckCircle2,
  Download,
  Play,
  Plus,
  RefreshCw,
  Square,
  Trash2,
  Upload,
  Volume2,
  XCircle,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { useMediaStreamUrl } from "../../hooks/useMediaStreamUrl";
import { ipc } from "../../lib/ipc";
import type {
  TtsCapabilities,
  TtsConnectionTestResult,
  TtsDiscoveredProvider,
  TtsProviderConfig,
  TtsVoice,
} from "../../types";
import { FlatSelect } from "../ui/Select";

const PROVIDER_TYPES = [
  { value: "zerotts", label: "ZeroTTS (Local HTTP / CLI)" },
  { value: "edge_tts", label: "Edge TTS (Installed CLI)" },
  { value: "piper", label: "Piper TTS (Local ONNX)" },
  { value: "kokoro", label: "Kokoro TTS (Local)" },
  { value: "custom_cli", label: "Custom CLI TTS" },
  { value: "custom_http", label: "Custom HTTP TTS API" },
];

export const VoiceSettingsTab: React.FC = () => {
  const { t, lang } = useI18n();
  const [discovered, setDiscovered] = useState<TtsDiscoveredProvider[]>([]);
  const [saved, setSaved] = useState<TtsProviderConfig[]>([]);
  const [selectedId, setSelectedId] = useState<string>("");
  const [voices, setVoices] = useState<TtsVoice[]>([]);
  const [selectedVoice, setSelectedVoice] = useState<string>("");
  const [caps, setCaps] = useState<TtsCapabilities | null>(null);
  const [testResult, setTestResult] = useState<TtsConnectionTestResult | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [previewPath, setPreviewPath] = useState<string | null>(null);
  const [previewVersion, setPreviewVersion] = useState(0);
  const [activeJobId, setActiveJobId] = useState<string | null>(null);

  const [sampleText, setSampleText] = useState(
    lang === "vi"
      ? "Chào mừng bạn đến với FrameBridge Studio. Giọng đọc tiếng Việt đã sẵn sàng."
      : "Xin chào! This is a voice preview from FrameBridge Studio."
  );
  const [speed, setSpeed] = useState(1.0);
  const [pitch, setPitch] = useState(0);
  const [volume, setVolume] = useState(1.0);
  const [outputFormat, setOutputFormat] = useState("wav");

  // Manual add/edit form
  const [showForm, setShowForm] = useState(false);
  const [formName, setFormName] = useState("ZeroTTS Local");
  const [formType, setFormType] = useState("zerotts");
  const [formEndpoint, setFormEndpoint] = useState("");
  const [formExe, setFormExe] = useState("");
  const [formWorkDir, setFormWorkDir] = useState("");
  const [formModelPath, setFormModelPath] = useState("");
  const [formArgs, setFormArgs] = useState("");
  const [formStartCmd, setFormStartCmd] = useState("");
  const [formStopCmd, setFormStopCmd] = useState("");
  const [formApproveStartStop, setFormApproveStartStop] = useState(false);
  const [formApproveExternal, setFormApproveExternal] = useState(false);
  const [formApiKey, setFormApiKey] = useState("");
  const [formDefault, setFormDefault] = useState(true);
  const [showManifest, setShowManifest] = useState(false);
  const [manifestJson, setManifestJson] = useState("");

  const { url: previewUrl } = useMediaStreamUrl(previewPath, previewVersion);

  const refresh = useCallback(async () => {
    setBusy(true);
    try {
      const [disc, list] = await Promise.all([
        ipc.ttsDiscoverProviders(),
        ipc.ttsListProviders(),
      ]);
      setDiscovered(disc);
      setSaved(list);
      setSelectedId((prev) => {
        if (prev && (list.some((p) => p.id === prev) || disc.some((d) => d.id === prev))) {
          return prev;
        }
        const defSaved = list.find((p) => p.isDefault) ?? list[0];
        if (defSaved) return defSaved.id;
        const readyDisc = disc.find((d) => d.status === "ready" || d.status === "running");
        return readyDisc?.id ?? disc[0]?.id ?? "";
      });
    } catch (e) {
      setStatusMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (!selectedId) {
      setCaps(null);
      setVoices([]);
      return;
    }
    let alive = true;
    setTestResult(null);
    void ipc.ttsGetCapabilities(selectedId).then((c) => {
      if (alive) setCaps(c);
    }).catch(() => {});
    return () => {
      alive = false;
    };
  }, [selectedId]);

  const handleTest = async () => {
    if (!selectedId) return;
    setBusy(true);
    setStatusMsg(null);
    try {
      const res = await ipc.ttsTestConnection(selectedId);
      setTestResult(res);
      setCaps(res.capabilities);
      if (res.ok && res.capabilities.supportsVoiceDiscovery) {
        const vList = await ipc.ttsListVoices(selectedId).catch(() => []);
        setVoices(vList);
        if (vList.length && !vList.some((v) => v.id === selectedVoice)) {
          setSelectedVoice(vList[0].id);
        }
      }
    } catch (e) {
      setStatusMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleLoadVoices = async () => {
    if (!selectedId) return;
    setBusy(true);
    try {
      const vList = await ipc.ttsListVoices(selectedId);
      setVoices(vList);
      if (vList.length && !vList.some((v) => v.id === selectedVoice)) {
        setSelectedVoice(vList[0].id);
      }
      setStatusMsg(`Loaded ${vList.length} voice(s).`);
    } catch (e) {
      setStatusMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handlePreview = async () => {
    if (!selectedId) return;
    setBusy(true);
    setStatusMsg(null);
    try {
      const res = await ipc.ttsPreviewVoice({
        providerId: selectedId,
        voiceId: selectedVoice || null,
        language: "vi-VN",
        text: sampleText,
        speed,
        pitch: caps?.supportsPitch ? pitch : 0,
        volume: caps?.supportsVolume ? volume : 1,
      });
      setActiveJobId(res.jobId);
      setPreviewPath(res.audioPath);
      setPreviewVersion((v) => v + 1);
      setStatusMsg(
        `Preview OK (${(res.durationMs / 1000).toFixed(2)}s, ${res.timingSource}${res.cached ? ", cached" : ""}).`
      );
    } catch (e) {
      setStatusMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
      setActiveJobId(null);
    }
  };

  const handleSaveManual = async () => {
    try {
      const argsTemplate = formArgs.trim() ? formArgs.trim().split(/\s+/) : [];
      const startCommand = formStartCmd.trim() ? formStartCmd.trim().split(/\s+/) : [];
      const stopCommand = formStopCmd.trim() ? formStopCmd.trim().split(/\s+/) : [];
      const savedCfg = await ipc.ttsSaveProvider({
        name: formName.trim(),
        providerType: formType,
        endpointUrl: formEndpoint.trim() || null,
        executablePath: formExe.trim() || null,
        workingDir: formWorkDir.trim() || null,
        modelPath: formModelPath.trim() || null,
        argsTemplate,
        startCommand,
        stopCommand,
        startStopApproved: formApproveStartStop,
        externalTransferApproved: formApproveExternal,
        apiKey: formApiKey.trim() || null,
        outputFormat,
        isDefault: formDefault,
        enabled: true,
      });
      setFormApiKey("");
      setShowForm(false);
      setSelectedId(savedCfg.id);
      setStatusMsg(`Saved provider '${savedCfg.name}'.`);
      await refresh();
    } catch (e) {
      setStatusMsg(e instanceof Error ? e.message : String(e));
    }
  };

  const handleImportManifest = async () => {
    try {
      const cfg = await ipc.ttsImportProviderManifest(manifestJson, true);
      setManifestJson("");
      setShowManifest(false);
      setSelectedId(cfg.id);
      setStatusMsg(`Imported manifest '${cfg.name}' (no rebuild needed).`);
      await refresh();
    } catch (e) {
      setStatusMsg(e instanceof Error ? e.message : String(e));
    }
  };

  const allOptions = [
    ...saved.map((p) => ({
      value: p.id,
      label: `${p.name} [${p.providerType}]${p.isDefault ? " ★" : ""}`,
    })),
    ...discovered
      .filter((d) => !saved.some((p) => p.id === d.id))
      .map((d) => ({
        value: d.id,
        label: `${d.name} (${d.status})`,
      })),
  ];

  const activeSaved = saved.find((p) => p.id === selectedId);
  const statusBadgeClass = (s: string) =>
    s === "ready" || s === "connected" || s === "running"
      ? "badge ok"
      : s === "manifest" || s === "stopped"
        ? "badge info"
        : "badge warn";

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap" }}>
        <div>
          <strong style={{ fontSize: 14 }}>{t("voiceTitle")}</strong>
          <div className="muted" style={{ fontSize: 11.5 }}>{t("voiceSub")}</div>
        </div>
        <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
          <button className="secondary" disabled={busy} onClick={() => void refresh()}>
            <RefreshCw size={13} /> {t("voiceDetectBtn")}
          </button>
          <button className="secondary" onClick={() => setShowManifest((v) => !v)}>
            <Upload size={13} /> {t("voiceImportManifestBtn")}
          </button>
          <button className="primary" onClick={() => setShowForm((v) => !v)}>
            <Plus size={13} /> {t("voiceAddBtn")}
          </button>
        </div>
      </div>

      {statusMsg && <div className="badge info" style={{ whiteSpace: "normal" }}>{statusMsg}</div>}

      {/* Discovered & Configured Provider Cards */}
      <div className="bento-grid">
        {discovered.map((d) => (
          <div
            key={d.id}
            className="bento-card bento-col-6"
            style={{
              padding: 10,
              gap: 4,
              cursor: "pointer",
              borderColor: selectedId === d.id ? "var(--accent)" : undefined,
            }}
            onClick={() => setSelectedId(d.id)}
          >
            <div className="row" style={{ justifyContent: "space-between" }}>
              <strong>{d.name}</strong>
              <span className={statusBadgeClass(d.status)}>{d.status}</span>
            </div>
            <div className="muted" style={{ fontSize: 11 }}>{d.detail}</div>
          </div>
        ))}
        {saved.map((p) => (
          <div
            key={p.id}
            className="bento-card bento-col-6"
            style={{
              padding: 10,
              gap: 4,
              cursor: "pointer",
              borderColor: selectedId === p.id ? "var(--accent)" : undefined,
            }}
            onClick={() => setSelectedId(p.id)}
          >
            <div className="row" style={{ justifyContent: "space-between" }}>
              <strong>{p.name}</strong>
              <div className="row" style={{ gap: 4 }}>
                <span className="badge info">{p.providerType}</span>
                {p.isDefault && <span className="badge ok">Default</span>}
                <button
                  className="secondary icon-btn"
                  title="Export manifest"
                  onClick={async (e) => {
                    e.stopPropagation();
                    const json = await ipc.ttsExportProviderManifest(p.id);
                    setManifestJson(json);
                    setShowManifest(true);
                  }}
                >
                  <Download size={12} />
                </button>
                <button
                  className="danger icon-btn"
                  title="Delete provider"
                  onClick={async (e) => {
                    e.stopPropagation();
                    await ipc.ttsDeleteProvider(p.id);
                    await refresh();
                  }}
                >
                  <Trash2 size={12} />
                </button>
              </div>
            </div>
            <div className="muted ellipsis" style={{ fontSize: 11 }}>
              {p.endpointUrl || p.executablePath || "(not configured)"}
            </div>
          </div>
        ))}
      </div>

      {/* Manifest Import/Export */}
      {showManifest && (
        <div className="bento-card" style={{ padding: 12, gap: 8 }}>
          <strong style={{ fontSize: 12 }}>Versioned TTS Manifest (schemaVersion: &quot;1.0&quot;)</strong>
          <textarea
            rows={6}
            value={manifestJson}
            onChange={(e) => setManifestJson(e.target.value)}
            placeholder='{"schemaVersion":"1.0","name":"My Custom TTS","providerType":"custom_cli","executablePath":"/path/to/tts","argsTemplate":["--text","{text}","--out","{output}"],"defaultLanguage":"vi-VN","outputFormat":"wav","timeoutSecs":60}'
            style={{ width: "100%", fontFamily: "var(--font-mono)", fontSize: 11 }}
          />
          <div className="row" style={{ justifyContent: "flex-end", gap: 6 }}>
            <button className="secondary" onClick={() => setShowManifest(false)}>{t("closeBtn")}</button>
            <button className="primary" onClick={() => void handleImportManifest()}>{t("voiceImportManifestBtn")}</button>
          </div>
        </div>
      )}

      {/* Manual Provider Form */}
      {showForm && (
        <div className="bento-card" style={{ padding: 12, gap: 8 }}>
          <strong style={{ fontSize: 12 }}>Manual Provider Configuration</strong>
          <div className="bento-grid">
            <div className="bento-col-6 field">
              <label>Name</label>
              <input type="text" value={formName} onChange={(e) => setFormName(e.target.value)} />
            </div>
            <div className="bento-col-6 field">
              <label>Type</label>
              <FlatSelect value={formType} onChange={setFormType} options={PROVIDER_TYPES} />
            </div>
            <div className="bento-col-6 field">
              <label>API Endpoint URL (no default assumed)</label>
              <input type="text" value={formEndpoint} onChange={(e) => setFormEndpoint(e.target.value)} placeholder="http://127.0.0.1:<port>" />
            </div>
            <div className="bento-col-6 field">
              <label>Executable Path</label>
              <input type="text" value={formExe} onChange={(e) => setFormExe(e.target.value)} placeholder="/path/to/zerotts or piper" />
            </div>
            <div className="bento-col-6 field">
              <label>Working Directory / Project Dir</label>
              <input type="text" value={formWorkDir} onChange={(e) => setFormWorkDir(e.target.value)} placeholder="/path/to/project" />
            </div>
            <div className="bento-col-6 field">
              <label>Model Path (optional .onnx / weights)</label>
              <input type="text" value={formModelPath} onChange={(e) => setFormModelPath(e.target.value)} />
            </div>
            <div className="bento-col-6 field">
              <label>Args Template (space-separated)</label>
              <input type="text" value={formArgs} onChange={(e) => setFormArgs(e.target.value)} placeholder="--text {text} --voice {voice} --output {output}" />
            </div>
            <div className="bento-col-6 field">
              <label>API Key / Token (stored in SecretStore)</label>
              <input type="password" value={formApiKey} onChange={(e) => setFormApiKey(e.target.value)} />
            </div>
            <div className="bento-col-6 field">
              <label>Optional Start Command (requires approval)</label>
              <input type="text" value={formStartCmd} onChange={(e) => setFormStartCmd(e.target.value)} />
            </div>
            <div className="bento-col-6 field">
              <label>Optional Stop Command</label>
              <input type="text" value={formStopCmd} onChange={(e) => setFormStopCmd(e.target.value)} />
            </div>
          </div>
          <div className="row" style={{ flexWrap: "wrap", gap: 12, fontSize: 12 }}>
            <label className="row" style={{ gap: 6 }}>
              <input type="checkbox" checked={formDefault} onChange={(e) => setFormDefault(e.target.checked)} />
              Set as default provider
            </label>
            <label className="row" style={{ gap: 6 }}>
              <input type="checkbox" checked={formApproveStartStop} onChange={(e) => setFormApproveStartStop(e.target.checked)} />
              Approve start/stop service commands
            </label>
            <label className="row" style={{ gap: 6 }}>
              <input type="checkbox" checked={formApproveExternal} onChange={(e) => setFormApproveExternal(e.target.checked)} />
              Approve external narration transfer
            </label>
          </div>
          <div className="row" style={{ justifyContent: "flex-end", gap: 6 }}>
            <button className="secondary" onClick={() => setShowForm(false)}>{t("closeBtn")}</button>
            <button className="primary" onClick={() => void handleSaveManual()}>Save Provider</button>
          </div>
        </div>
      )}

      {/* Active Provider Test, Capabilities & Voice Preview */}
      <div className="bento-card" style={{ padding: 12, gap: 10 }}>
        <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap", gap: 8 }}>
          <div style={{ minWidth: 220, flex: 1 }}>
            <FlatSelect value={selectedId} onChange={setSelectedId} options={allOptions} />
          </div>
          <button className="secondary" disabled={busy || !selectedId} onClick={() => void handleTest()}>
            {t("voiceTestBtn")}
          </button>
          <button className="secondary" disabled={busy || !selectedId} onClick={() => void handleLoadVoices()}>
            List Voices
          </button>
          {activeSaved?.startCommand?.length ? (
            <>
              <button className="secondary" onClick={() => void ipc.ttsStartService(activeSaved.id).then(setStatusMsg).catch((e) => setStatusMsg(String(e)))}>
                {t("voiceStartService")}
              </button>
              <button className="secondary" onClick={() => void ipc.ttsStopService(activeSaved.id).then(setStatusMsg).catch((e) => setStatusMsg(String(e)))}>
                {t("voiceStopService")}
              </button>
            </>
          ) : null}
        </div>

        {testResult && (
          <div className={`badge ${testResult.ok ? "ok" : "warn"}`} style={{ gap: 6, whiteSpace: "normal" }}>
            {testResult.ok ? <CheckCircle2 size={13} /> : <XCircle size={13} />}
            <span>{testResult.message} ({testResult.latencyMs} ms, {testResult.voicesCount} voices)</span>
          </div>
        )}

        {caps && (
          <div className="row" style={{ flexWrap: "wrap", gap: 5, fontSize: 10.5 }}>
            <span className={`badge ${caps.supportsVietnamese ? "ok" : "warn"}`}>VI: {caps.supportsVietnamese ? "Yes" : "No"}</span>
            <span className={`badge ${caps.supportsTimestamps ? "ok" : "info"}`}>Timing: {caps.timestampSource}</span>
            <span className="badge info">Speed: {caps.supportsSpeed ? "Yes" : "No"}</span>
            <span className="badge info">Pitch: {caps.supportsPitch ? "Yes" : "No"}</span>
            <span className="badge info">Network: {caps.requiresNetwork ? "Required" : "Local"}</span>
            <span className="badge info">Formats: {caps.outputFormats.join(", ")}</span>
          </div>
        )}

        <div className="bento-grid">
          <div className="bento-col-6 field">
            <label>{t("voiceSelectLabel")}</label>
            {voices.length > 0 ? (
              <FlatSelect
                value={selectedVoice}
                onChange={setSelectedVoice}
                options={voices.map((v) => ({
                  value: v.id,
                  label: `${v.name} (${v.language}${v.gender ? ` · ${v.gender}` : ""})`,
                }))}
              />
            ) : (
              <input
                type="text"
                value={selectedVoice}
                onChange={(e) => setSelectedVoice(e.target.value)}
                placeholder={t("voiceNoVoices")}
              />
            )}
          </div>
          <div className="bento-col-6 field">
            <label>{t("voiceFormatLabel")}</label>
            <FlatSelect
              value={outputFormat}
              onChange={setOutputFormat}
              options={[
                { value: "wav", label: "WAV (PCM 24kHz)" },
                { value: "mp3", label: "MP3" },
                { value: "ogg", label: "OGG Opus" },
              ]}
            />
          </div>
        </div>

        <div className="bento-grid">
          <div className="bento-col-4 field">
            <label>{t("voiceSpeedLabel")}: {speed.toFixed(2)}×</label>
            <input type="range" min={0.5} max={1.8} step={0.05} value={speed} onChange={(e) => setSpeed(Number(e.target.value))} />
          </div>
          <div className="bento-col-4 field">
            <label>{t("voicePitchLabel")}: {pitch}Hz</label>
            <input
              type="range"
              min={-30}
              max={30}
              step={1}
              value={pitch}
              disabled={caps ? !caps.supportsPitch : false}
              onChange={(e) => setPitch(Number(e.target.value))}
            />
          </div>
          <div className="bento-col-4 field">
            <label>{t("voiceVolumeLabel")}: {Math.round(volume * 100)}%</label>
            <input
              type="range"
              min={0.2}
              max={1.5}
              step={0.05}
              value={volume}
              disabled={caps ? !caps.supportsVolume : false}
              onChange={(e) => setVolume(Number(e.target.value))}
            />
          </div>
        </div>

        <textarea
          rows={2}
          value={sampleText}
          onChange={(e) => setSampleText(e.target.value)}
          style={{ width: "100%", fontSize: 12 }}
        />

        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          <button className="primary" disabled={busy || !selectedId} onClick={() => void handlePreview()}>
            <Volume2 size={13} /> {t("voicePreviewBtn")}
          </button>
          {activeJobId && (
            <button className="danger" onClick={() => void ipc.ttsCancelJob(activeJobId)}>
              <Square size={13} /> {t("voiceStopBtn")}
            </button>
          )}
          {previewUrl && (
            <audio controls src={previewUrl} style={{ height: 32, flex: 1, minWidth: 200 }}>
              <Play size={12} />
            </audio>
          )}
        </div>
      </div>
    </div>
  );
};
