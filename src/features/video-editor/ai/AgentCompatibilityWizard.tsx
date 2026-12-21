import React, { useEffect, useState } from "react";
import { CheckCircle2, Play, RefreshCw, ShieldAlert, Wrench, X, XCircle } from "lucide-react";
import { nleIpc } from "../hooks/useNleIpc";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import type {
  AgentEditingCompatibility,
  AgentOnboardingTestReport,
  DiscoveredHostAgent,
} from "../types";

interface AgentCompatibilityWizardProps {
  lang: NleLang;
  onClose: () => void;
  onOnboarded: (profileId: string) => void;
}

type CustomMode = "discovered" | "custom_cli" | "custom_http";

const compatFlagBadge = (ok: boolean) => (
  <span className={`nle-chip ${ok ? "ok" : ""}`} style={{ fontSize: 10, padding: "2px 6px" }}>
    {ok ? <CheckCircle2 size={11} /> : <XCircle size={11} />}
    {ok ? "YES" : "NO"}
  </span>
);

const stepBadgeClass = (status: string) =>
  status === "PASS" ? "nle-chip ok" : status === "BLOCKED" ? "nle-chip warn" : "nle-chip warn";

export const AgentCompatibilityWizard: React.FC<AgentCompatibilityWizardProps> = ({
  lang,
  onClose,
  onOnboarded,
}) => {
  const [step, setStep] = useState<number>(1);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Step 1: Detect or configure
  const [mode, setMode] = useState<CustomMode>("discovered");
  const [discovered, setDiscovered] = useState<DiscoveredHostAgent[]>([]);
  const [selectedDiscovered, setSelectedDiscovered] = useState<string>("");
  const [name, setName] = useState("");
  const [execPath, setExecPath] = useState("");
  const [argsText, setArgsText] = useState("");
  const [inputMode, setInputMode] = useState("stdin");
  const [endpointUrl, setEndpointUrl] = useState("http://127.0.0.1:11434/v1");
  const [apiKey, setApiKey] = useState("");
  const [manualModel, setManualModel] = useState("");

  // Persisted draft profile ID (in existing Universal Agent Manager store)
  const [profileId, setProfileId] = useState<string | null>(null);

  // Step 2: Models
  const [models, setModels] = useState<Array<{ id: string; name: string }>>([]);
  const [selectedModel, setSelectedModel] = useState<string>("");

  // Step 3: Protocols
  const [compat, setCompat] = useState<AgentEditingCompatibility | null>(null);

  // Step 4 & 5: Live Read + Reversible Edit Probe
  const [report, setReport] = useState<AgentOnboardingTestReport | null>(null);

  useEffect(() => {
    setLoading(true);
    void nleIpc
      .discoverHostAgents()
      .then((list) => {
        setDiscovered(list);
        const first = list.find((a) => a.installed);
        if (first) setSelectedDiscovered(first.adapterKind);
      })
      .catch((e) => setError(String(e)))
      .finally(() => setLoading(false));
  }, []);

  const ensureSavedProfile = async (): Promise<string> => {
    if (profileId) return profileId;
    if (mode === "discovered") {
      const picked = discovered.find((d) => d.adapterKind === selectedDiscovered);
      if (!picked || !picked.installed) {
        throw new Error("Select an installed detected agent or configure a custom CLI/HTTP agent.");
      }
      const saved = await nleIpc.saveHostAgentProfile({
        name: name.trim() || picked.displayName,
        adapterKind: picked.adapterKind,
        executablePath: picked.executablePath,
        args: [],
        inputMode: picked.capabilities.supportsStdin ? "stdin" : "arg",
        env: {},
        timeoutSecs: 120,
        manualModels: manualModel.trim() ? [manualModel.trim()] : [],
        defaultModel: manualModel.trim() || null,
        isDefault: false,
      });
      setProfileId(saved.id);
      return saved.id;
    }
    if (mode === "custom_cli") {
      if (!name.trim() || !execPath.trim()) {
        throw new Error("Custom CLI requires both a name and an executable path.");
      }
      const saved = await nleIpc.saveHostAgentProfile({
        name: name.trim(),
        adapterKind: "custom_cli",
        executablePath: execPath.trim(),
        args: argsText
          .split(/\s+/)
          .map((s) => s.trim())
          .filter(Boolean),
        inputMode,
        env: {},
        timeoutSecs: 120,
        manualModels: manualModel.trim() ? [manualModel.trim()] : [],
        defaultModel: manualModel.trim() || null,
        isDefault: false,
      });
      setProfileId(saved.id);
      return saved.id;
    }
    // custom_http
    if (!name.trim() || !endpointUrl.trim()) {
      throw new Error("Custom HTTP requires both a name and a base URL.");
    }
    const saved = await nleIpc.saveHostAgentProfile({
      name: name.trim(),
      adapterKind: "custom_http",
      args: [],
      inputMode: "json",
      env: {},
      timeoutSecs: 120,
      endpointUrl: endpointUrl.trim(),
      apiKey: apiKey.trim() || null,
      defaultModel: manualModel.trim() || null,
      manualModels: manualModel.trim() ? [manualModel.trim()] : [],
      isDefault: false,
    });
    setProfileId(saved.id);
    return saved.id;
  };

  const handleGoStep2 = async () => {
    setError(null);
    setLoading(true);
    try {
      const pid = await ensureSavedProfile();
      const res = await nleIpc.discoverHostAgentModels(pid).catch(() => ({ models: [] }));
      const found = res.models ?? [];
      setModels(found);
      setSelectedModel(found[0]?.id ?? manualModel.trim());
      setStep(2);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleGoStep3 = async () => {
    setError(null);
    setLoading(true);
    try {
      const pid = await ensureSavedProfile();
      const c = await nleIpc.detectAgentProtocols(pid);
      setCompat(c);
      setStep(3);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleRunProbe = async () => {
    setError(null);
    setLoading(true);
    setStep(4);
    try {
      const pid = await ensureSavedProfile();
      const rep = await nleIpc.runAgentOnboardingTest(pid, selectedModel || null);
      setReport(rep);
      setCompat(rep.compatibility);
      setStep(5);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  };

  const handleFinish = async () => {
    setError(null);
    setLoading(true);
    try {
      const pid = await ensureSavedProfile();
      onOnboarded(pid);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  };

  const stepLabels = [
    nleT(lang, "wizardStep1"),
    nleT(lang, "wizardStep2"),
    nleT(lang, "wizardStep3"),
    nleT(lang, "wizardStep4"),
    nleT(lang, "wizardStep5"),
    nleT(lang, "wizardStep6"),
  ];

  return (
    <div className="nle-modal-backdrop" role="dialog" aria-modal="true" aria-label={nleT(lang, "wizardTitle")}>
      <div className="nle-modal" style={{ width: "min(680px, 94vw)", maxHeight: "90vh", display: "flex", flexDirection: "column" }}>
        <div className="nle-modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Wrench size={15} />
            <strong>{nleT(lang, "wizardTitle")}</strong>
          </div>
          <button className="nle-icon-btn" onClick={onClose} aria-label={nleT(lang, "close")}>
            <X size={14} />
          </button>
        </div>

        {/* 6-step pill bar */}
        <div style={{ display: "flex", flexWrap: "wrap", gap: 4, padding: "8px 14px", borderBottom: "1px solid var(--border)" }}>
          {stepLabels.map((lbl, idx) => (
            <span
              key={lbl}
              className={`nle-chip ${step === idx + 1 ? "ok" : ""}`}
              style={{ fontSize: 10, opacity: step >= idx + 1 ? 1 : 0.55 }}
            >
              {lbl}
            </span>
          ))}
        </div>

        <div className="nle-modal-body" style={{ overflowY: "auto", flex: 1, display: "flex", flexDirection: "column", gap: 10 }}>
          {error && (
            <div className="nle-chip warn" style={{ whiteSpace: "normal", display: "flex", gap: 6 }}>
              <ShieldAlert size={13} />
              <span>{error}</span>
            </div>
          )}

          {step === 1 && (
            <>
              <div style={{ display: "flex", gap: 6 }}>
                {(["discovered", "custom_cli", "custom_http"] as CustomMode[]).map((m) => (
                  <button
                    key={m}
                    className={`nle-btn-ghost ${mode === m ? "active" : ""}`}
                    onClick={() => {
                      setMode(m);
                      setProfileId(null);
                    }}
                  >
                    {m === "discovered" ? "Detected CLIs" : m === "custom_cli" ? "Custom CLI" : "Custom HTTP"}
                  </button>
                ))}
              </div>

              {mode === "discovered" && (
                <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                  {discovered.map((d) => (
                    <label
                      key={d.adapterKind}
                      className="nle-asset-card"
                      style={{ cursor: d.installed ? "pointer" : "not-allowed", opacity: d.installed ? 1 : 0.55 }}
                    >
                      <input
                        type="radio"
                        name="disc-agent"
                        disabled={!d.installed}
                        checked={selectedDiscovered === d.adapterKind}
                        onChange={() => setSelectedDiscovered(d.adapterKind)}
                      />
                      <div className="nle-asset-info">
                        <div className="nle-asset-name">{d.displayName} ({d.adapterKind})</div>
                        <div className="nle-asset-meta">
                          {d.installed ? `${d.executablePath ?? ""} · auth: ${d.authStatus}` : "Not installed"}
                        </div>
                      </div>
                    </label>
                  ))}
                </div>
              )}

              {mode === "custom_cli" && (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <input className="nle-input" placeholder="Agent name (e.g. My Custom Editor CLI)" value={name} onChange={(e) => setName(e.target.value)} />
                  <input className="nle-input" placeholder="Executable path (e.g. /usr/local/bin/my-agent)" value={execPath} onChange={(e) => setExecPath(e.target.value)} />
                  <input className="nle-input" placeholder="Arguments (space-separated, optional)" value={argsText} onChange={(e) => setArgsText(e.target.value)} />
                  <select className="nle-select-compact" value={inputMode} onChange={(e) => setInputMode(e.target.value)}>
                    <option value="stdin">Pass prompt via stdin</option>
                    <option value="arg">Pass prompt as CLI argument</option>
                  </select>
                </div>
              )}

              {mode === "custom_http" && (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <input className="nle-input" placeholder="Agent name (e.g. Local Ollama / vLLM)" value={name} onChange={(e) => setName(e.target.value)} />
                  <input className="nle-input" placeholder="Base URL (e.g. http://127.0.0.1:11434/v1)" value={endpointUrl} onChange={(e) => setEndpointUrl(e.target.value)} />
                  <input className="nle-input" type="password" placeholder="API key (optional, stored securely)" value={apiKey} onChange={(e) => setApiKey(e.target.value)} />
                  <input className="nle-input" placeholder="Default model ID (optional)" value={manualModel} onChange={(e) => setManualModel(e.target.value)} />
                </div>
              )}
            </>
          )}

          {step === 2 && (
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <div className="nle-asset-meta">
                {models.length > 0
                  ? `Discovered ${models.length} model(s). Pick one for onboarding verification:`
                  : "No models auto-discovered for this adapter. Enter a manual model ID or continue with adapter default."}
              </div>
              {models.length > 0 && (
                <select className="nle-select-compact" value={selectedModel} onChange={(e) => setSelectedModel(e.target.value)}>
                  {models.map((m) => (
                    <option key={m.id} value={m.id}>{m.name || m.id}</option>
                  ))}
                </select>
              )}
              <input
                className="nle-input"
                placeholder="Manual model ID override (optional)"
                value={selectedModel}
                onChange={(e) => setSelectedModel(e.target.value)}
              />
            </div>
          )}

          {step >= 3 && compat && (
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <div className="nle-field-row">
                <strong style={{ fontSize: 12 }}>Selected Protocol:</strong>
                <span className="nle-chip ok">{compat.selectedProtocol}</span>
              </div>
              <div className="nle-grid-2" style={{ gap: 6 }}>
                <div className="nle-field-row"><span>{nleT(lang, "compatChat")}</span>{compatFlagBadge(compat.chatSupported)}</div>
                <div className="nle-field-row"><span>{nleT(lang, "compatModelDiscovery")}</span>{compatFlagBadge(compat.modelDiscoverySupported)}</div>
                <div className="nle-field-row"><span>{nleT(lang, "compatProjectAnalysis")}</span>{compatFlagBadge(compat.projectAnalysisSupported)}</div>
                <div className="nle-field-row"><span>{nleT(lang, "compatDirectEdit")}</span>{compatFlagBadge(compat.directEditingSupported)}</div>
                <div className="nle-field-row"><span>{nleT(lang, "compatStructuredPlan")}</span>{compatFlagBadge(compat.structuredPlanEditingSupported)}</div>
                <div className="nle-field-row"><span>{nleT(lang, "compatStreaming")}</span>{compatFlagBadge(compat.streamingSupported)}</div>
                <div className="nle-field-row"><span>{nleT(lang, "compatSessions")}</span>{compatFlagBadge(compat.sessionContinuationSupported)}</div>
                <div className="nle-field-row"><span>{nleT(lang, "compatCancel")}</span>{compatFlagBadge(compat.cancellationSupported)}</div>
              </div>
              {compat.limitations.length > 0 && (
                <div style={{ fontSize: 11, color: "var(--text-muted)", borderTop: "1px solid var(--border)", paddingTop: 6 }}>
                  {compat.limitations.map((l, i) => (
                    <div key={i}>• {l}</div>
                  ))}
                </div>
              )}
            </div>
          )}

          {step === 4 && loading && (
            <div style={{ fontSize: 12, display: "flex", alignItems: "center", gap: 6 }}>
              <RefreshCw size={13} className="spin" />
              Running Step 4 (Read Project) and Step 5 (Reversible Edit + Checkpoint Rollback) in isolated test project...
            </div>
          )}

          {step >= 5 && report && (
            <div style={{ display: "flex", flexDirection: "column", gap: 8, borderTop: "1px solid var(--border)", paddingTop: 8 }}>
              <div className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch" }}>
                <div className="nle-field-row">
                  <strong>Step 4 — Read Project Info</strong>
                  <span className={stepBadgeClass(report.readTest.status)}>{report.readTest.status} · {report.readTest.latencyMs}ms</span>
                </div>
                <div style={{ fontSize: 11 }}>{report.readTest.detail}</div>
              </div>
              <div className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch" }}>
                <div className="nle-field-row">
                  <strong>Step 5 — Reversible Edit & Rollback</strong>
                  <span className={stepBadgeClass(report.editTest.status)}>{report.editTest.status} · {report.editTest.latencyMs}ms</span>
                </div>
                <div style={{ fontSize: 11 }}>{report.editTest.detail}</div>
                <div style={{ fontSize: 10, color: "var(--text-muted)" }}>
                  Rollback verified: {report.rollbackVerified ? "YES" : "NO"}
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="nle-modal-footer" style={{ display: "flex", justifyContent: "space-between", padding: "10px 14px", borderTop: "1px solid var(--border)" }}>
          <button className="nle-btn-secondary" onClick={onClose}>{nleT(lang, "close")}</button>
          <div style={{ display: "flex", gap: 6 }}>
            {step === 1 && (
              <button className="nle-btn-primary" disabled={loading} onClick={() => void handleGoStep2()}>
                {loading ? "..." : "Next: Models →"}
              </button>
            )}
            {step === 2 && (
              <button className="nle-btn-primary" disabled={loading} onClick={() => void handleGoStep3()}>
                {loading ? "..." : "Next: Protocols →"}
              </button>
            )}
            {step === 3 && (
              <button className="nle-btn-primary" disabled={loading} onClick={() => void handleRunProbe()}>
                <Play size={12} /> {nleT(lang, "runProbeBtn")}
              </button>
            )}
            {step >= 5 && (
              <>
                <button className="nle-btn-secondary" disabled={loading} onClick={() => void handleRunProbe()}>
                  Re-test
                </button>
                <button className="nle-btn-primary" disabled={loading} onClick={() => void handleFinish()}>
                  {nleT(lang, "saveAdapterBtn")}
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
