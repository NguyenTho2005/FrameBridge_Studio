import { useEffect, useRef, useState } from "react";
import { Download, RefreshCw, TerminalSquare, Upload } from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { ipc } from "../../lib/ipc";
import type { AgentDeadlinePolicy, AgentProfile, ConnectionTestResult, DiscoveredAgent, ModelDiscoveryResult } from "../../types";
import { SearchableSelect } from "../ui/Select";

interface AddAgentWizardProps {
  discoveredAgents: DiscoveredAgent[];
  editingProfile?: AgentProfile | null;
  onSaved: (profile: AgentProfile) => void;
  onClose: () => void;
  onDetect: () => Promise<DiscoveredAgent[]>;
  onOpenTerminal: (kind: string, title: string, profileId?: string) => void;
}

export function AddAgentWizard({ discoveredAgents, editingProfile, onSaved, onClose, onDetect, onOpenTerminal }: AddAgentWizardProps) {
  const { t } = useI18n();
  const initial = discoveredAgents.find((agent) => agent.adapterKind === editingProfile?.adapterKind)
    ?? discoveredAgents.find((agent) => agent.installed);
  const [kind, setKind] = useState(editingProfile?.adapterKind ?? initial?.adapterKind ?? "opencode");
  const [name, setName] = useState(editingProfile?.name ?? initial?.displayName ?? "OpenCode");
  const [binary, setBinary] = useState(editingProfile?.executablePath ?? initial?.executablePath ?? "");
  const [endpoint, setEndpoint] = useState(editingProfile?.endpointUrl ?? "");
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState(editingProfile?.defaultModel ?? "");
  const [manual, setManual] = useState(editingProfile?.manualModels.join(", ") ?? "");
  const [args, setArgs] = useState(JSON.stringify(editingProfile?.args ?? [], null, 2));
  const [env, setEnv] = useState(JSON.stringify(editingProfile?.env ?? {}, null, 2));
  const [inputMode, setInputMode] = useState(editingProfile?.inputMode ?? "arg");
  const [modelFlag, setModelFlag] = useState(editingProfile?.modelArgFlag ?? initial?.defaultModelFlag ?? "");
  const [cwd, setCwd] = useState(editingProfile?.workingDirOverride ?? "");
  const [timeout, setTimeoutSeconds] = useState(editingProfile?.timeoutSecs ?? 300);
  const [deadlinePolicy, setDeadlinePolicy] = useState<AgentDeadlinePolicy>(
    editingProfile?.deadlinePolicy ?? (timeout === 300 ? "adaptive" : "custom"),
  );
  const [isDefault, setIsDefault] = useState(editingProfile?.isDefault ?? false);
  const [catalog, setCatalog] = useState<ModelDiscoveryResult | null>(null);
  const [nativeAgents, setNativeAgents] = useState<string[]>([]);
  const [contract, setContract] = useState<Awaited<ReturnType<typeof ipc.agentAdapterContract>> | null>(null);
  const [connection, setConnection] = useState<ConnectionTestResult | null>(null);
  const [manifest, setManifest] = useState("");
  const [reviewed, setReviewed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const fileInput = useRef<HTMLInputElement>(null);
  const failure = useRef<HTMLParagraphElement>(null);
  const candidate = discoveredAgents.find((agent) => agent.adapterKind === kind);
  const http = kind === "custom_http";
  const selectableModel = kind !== "xkiro" && kind !== "custom_pty";

  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) onClose();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [onClose]);

  useEffect(() => {
    if (editingProfile) void ipc.agentAdapterContract(editingProfile.id).then(setContract).catch(() => {});
  }, [editingProfile]);
  useEffect(() => {
    if (error) failure.current?.focus();
  }, [error]);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    try { await action(); }
    catch (error) { setError(String(error)); }
    finally { setBusy(false); }
  };

  const selectAgent = (value: string, agents = discoveredAgents) => {
    const next = agents.find((agent) => agent.adapterKind === value);
    setKind(value);
    setName(next?.displayName ?? value);
    setBinary(next?.executablePath ?? "");
    setModelFlag(next?.defaultModelFlag ?? "");
    setInputMode("arg");
    setModel("");
    setArgs("[]");
    setManual("");
    setApiKey("");
    setCatalog(null);
    setConnection(null);
  };

  const matchesSaved = editingProfile?.adapterKind === kind
    && (http ? editingProfile.endpointUrl === endpoint.trim() && !apiKey : (editingProfile.executablePath ?? "") === binary);
  const catalogItems = (catalog?.models ?? []).map((entry) => ({
    value: entry.id,
    label: entry.name === entry.id ? entry.name : `${entry.name} · ${entry.id}`,
    group: entry.provider ?? entry.source,
    meta: `${entry.isDefault ? "★ " : ""}${entry.source}`,
  }));

  const save = () => run(async () => {
    const argv: unknown = JSON.parse(args);
    const variables: unknown = JSON.parse(env);
    if (!Array.isArray(argv) || argv.some((arg) => typeof arg !== "string")) throw t("adapterArgumentError");
    if (!variables || Array.isArray(variables) || typeof variables !== "object"
      || Object.values(variables).some((value) => typeof value !== "string")) throw t("adapterEnvironmentError");
    const saved = await ipc.saveAgentProfile({
      id: editingProfile?.id, name, adapterKind: kind, executablePath: binary || null,
      args: argv, inputMode, modelArgFlag: modelFlag || null, env: variables as Record<string, string>,
      workingDirOverride: cwd || null, timeoutSecs: Number.isFinite(timeout) ? timeout : 300, deadlinePolicy, endpointUrl: http ? endpoint : null,
      apiKey: apiKey || null, defaultModel: selectableModel ? model.trim() || null : null,
      manualModels: manual.split(",").map((value) => value.trim()).filter(Boolean), isDefault,
    });
    onSaved(saved);
  });

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card agent-setup" role="dialog" aria-modal="true" aria-labelledby="agent-setup-title" onClick={(event) => event.stopPropagation()}>
        <div className="modal-header">
          <h2 id="agent-setup-title">{t(editingProfile ? "wizardEditTitle" : "wizardAddTitle")}</h2>
          <button type="button" onClick={onClose}>{t("closeBtn")}</button>
        </div>
        <form onSubmit={(event) => { event.preventDefault(); void save(); }}>
          <div className="modal-body agent-setup-body">
            {error && <p role="alert" tabIndex={-1} ref={failure}>{error}</p>}
            <fieldset disabled={busy}>
              <legend>{t("adapterSelect")}</legend>
              <div className="row agent-setup-actions">
                <label>{t("agentLabel")}
                  <select autoFocus value={kind} onChange={(event) => selectAgent(event.target.value)} disabled={!!editingProfile}>
                    {!candidate && <option value={kind}>{editingProfile?.name ?? kind}</option>}
                    {!discoveredAgents.some((agent) => agent.adapterKind === "opencode") && candidate && <option value="opencode">OpenCode</option>}
                    {discoveredAgents.map((agent) => <option key={agent.adapterKind} value={agent.adapterKind}>
                      {agent.displayName}{agent.executablePath ? ` · ${t("wizardInstalled")}` : ""}
                    </option>)}
                  </select>
                </label>
                <button type="button" onClick={() => void run(async () => {
                  const agents = await onDetect();
                  if (!editingProfile && !binary) selectAgent(kind, agents);
                })}><RefreshCw size={14} /> {t("adapterDetect")}</button>
              </div>
              {http && <>
                <label>{t("wizardEndpointLabel")}<input type="url" required value={endpoint} onChange={(event) => { setEndpoint(event.target.value); setConnection(null); setCatalog(null); }} /></label>
                <label>{t("wizardApiKeyLabel")}<input type="password" autoComplete="off" value={apiKey} onChange={(event) => { setApiKey(event.target.value); setConnection(null); setCatalog(null); }} /></label>
              </>}
              {!http && (!candidate?.executablePath || kind.startsWith("custom_")) &&
                <label>{t("wizardExecutableLabel")}<input value={binary} onChange={(event) => { setBinary(event.target.value); setConnection(null); setCatalog(null); }} /></label>}
            </fieldset>
            <fieldset disabled={busy}>
              <legend>{t("adapterVerify")}</legend>
              <div role="status" className="agent-connection">
                {connection ? <><strong>{t(connection.ok ? "adapterConnectionChecked" : "adapterConnectionFailed")}</strong><span>{connection.version} {connection.message}</span></>
                  : <span>{candidate?.version} {candidate?.authDetail ?? t("adapterNotChecked")}</span>}
                {contract ? <span className="muted">{contract.transport.toUpperCase()} · {[
                  contract.capabilities.modelDiscovery && t("adapterRefreshModels"),
                  contract.capabilities.streaming && t("adapterStreaming"),
                  t(contract.capabilities.nativeToolBroker ? "adapterNativeTools" : "adapterNativeToolsUnavailable"),
                  contract.capabilities.sessions && t("adapterSessions"),
                  contract.capabilities.permissionHandling && t("agentApproval"),
                  contract.capabilities.interactiveTerminal && t("terminalBtn"),
                ].filter(Boolean).join(" · ")}</span>
                : candidate?.integrationModes.length ? <span className="muted">{candidate.integrationModes.join(" · ")}</span> : null}
              </div>
              <div className="row agent-setup-actions">
                <button type="button" onClick={() => void run(async () => setConnection(await ipc.testAgentConnection({
                  adapterKind: kind, executablePath: binary, endpointUrl: endpoint, apiKey,
                  profileId: matchesSaved ? editingProfile?.id : null,
                })))}>{t("adapterTest")}</button>
                {!http && (editingProfile || candidate?.installed) && <button type="button" onClick={() => onOpenTerminal(kind, name, editingProfile?.id)}>
                  <TerminalSquare size={14} /> {t("openTerminalBtn")}
                </button>}
              </div>
            </fieldset>
            <fieldset disabled={busy}>
              <legend>{t("adapterModel")}</legend>
              {selectableModel ? <>
                <div className="row agent-setup-actions">
                  <SearchableSelect value={model} options={[{ value: "", label: t("useDefaultModel") }, ...catalogItems]}
                    triggerLabel={model || t("useDefaultModel")} onChange={setModel} placeholder={t("useDefaultModel")}
                    searchPlaceholder={t("searchModelsPlaceholder")} ariaLabel={t("adapterModel")} />
                  <button type="button" onClick={() => void run(async () => setCatalog(matchesSaved && editingProfile
                    ? await ipc.discoverAgentModels(editingProfile.id, true)
                    : await ipc.discoverDraftModels(kind, binary, endpoint, apiKey)))}>
                    <RefreshCw size={14} /> {t("adapterRefreshModels")}
                  </button>
                </div>
                {catalog && <p className="muted" role="status">{catalog.message || t("adapterCatalogNote")} · {new Date(catalog.fetchedAt).toLocaleString()}</p>}
                <label>{t("wizardPreferredModelLabel")}<input value={model} onChange={(event) => setModel(event.target.value)} /></label>
              </> : <p className="muted">{t("adapterTerminalModel")}</p>}
            </fieldset>
            <details>
              <summary>{t("wizardAdvancedBtn")}</summary>
              <div className="agent-setup-body agent-advanced-fields">
                {kind === "agy" && <div className="agent-advanced-fields">
                  <button type="button" onClick={() => void run(async () => setNativeAgents(await ipc.discoverAntigravityAgents(editingProfile?.id)))}>
                    {t("adapterDiscoverNativeAgents")}
                  </button>
                  {!!nativeAgents.length && <label>{t("agentLabel")}<select onChange={(event) => void run(async () => {
                    const value = event.target.value;
                    const argv = JSON.parse(args) as string[];
                    const index = argv.indexOf("--agent");
                    if (index >= 0) argv.splice(index, 2);
                    if (value) argv.push("--agent", value);
                    setArgs(JSON.stringify(argv, null, 2));
                  })}>
                    <option value="">{t("useDefaultModel")}</option>
                    {nativeAgents.map((agent) => <option key={agent} value={agent}>{agent}</option>)}
                  </select></label>}
                </div>}
                <label>{t("wizardProfileLabel")}<input required value={name} onChange={(event) => setName(event.target.value)} /></label>
                {!http && candidate?.executablePath && !kind.startsWith("custom_") && <label>{t("wizardExecutableLabel")}<input value={binary} onChange={(event) => setBinary(event.target.value)} /></label>}
                <label>{t("wizardInputModeLabel")}<select value={inputMode} onChange={(event) => setInputMode(event.target.value)}>
                  {http ? <><option value="arg">JSON</option><option value="sse">SSE</option></> : <>
                    <option value="arg">argv</option><option value="stdin">stdin</option><option value="prompt_file">prompt file</option>
                  </>}
                </select></label>
                <label>{t("wizardModelFlagLabel")}<input value={modelFlag} onChange={(event) => setModelFlag(event.target.value)} /></label>
                <label>{t("adapterArgv")}<textarea rows={3} value={args} onChange={(event) => setArgs(event.target.value)} /></label>
                <label>{t("adapterEnv")}<textarea rows={3} value={env} onChange={(event) => setEnv(event.target.value)} /></label>
                <label>{t("wizardDeadlinePolicy")}
                  <select value={deadlinePolicy} aria-describedby="agent-deadline-help" onChange={(event) => setDeadlinePolicy(event.target.value as AgentDeadlinePolicy)}>
                    <option value="adaptive">{t("wizardDeadlineAdaptive")}</option>
                    <option value="standard">{t("wizardDeadlineStandard")}</option>
                    <option value="extended">{t("wizardDeadlineExtended")}</option>
                    <option value="custom">{t("wizardDeadlineCustom")}</option>
                    <option value="unlimited">{t("wizardDeadlineUnlimited")}</option>
                  </select>
                </label>
                <small id="agent-deadline-help">{t("wizardDeadlineHelp")}</small>
                {deadlinePolicy === "custom" && <label>{t("wizardTimeoutLabel")}
                  <input required type="number" min={15} max={86400} value={Number.isFinite(timeout) ? timeout : ""} onChange={(event) => setTimeoutSeconds(event.target.valueAsNumber)} />
                </label>}
                <label>{t("wizardCwdOverrideLabel")}<input value={cwd} onChange={(event) => setCwd(event.target.value)} /></label>
                <label>{t("wizardManualModelsLabel")}<input value={manual} onChange={(event) => setManual(event.target.value)} /></label>
                <label className="row"><input type="checkbox" checked={isDefault} onChange={(event) => setIsDefault(event.target.checked)} /> {t("wizardSetDefaultLabel")}</label>
              </div>
            </details>
            {manifest && <fieldset disabled={busy}>
              <legend>{t("adapterReview")}</legend>
              <pre className="adapter-manifest-preview">{manifest}</pre>
              <label className="row"><input type="checkbox" checked={reviewed} onChange={(event) => setReviewed(event.target.checked)} /> {t("adapterAuthorize")}</label>
              <button type="button" disabled={!reviewed} onClick={() => void run(async () => onSaved(await ipc.importAgentAdapter(manifest, reviewed)))}>
                {t("adapterImport")}
              </button>
            </fieldset>}
          </div>
          <div className="modal-footer agent-setup-actions">
            <input ref={fileInput} type="file" accept=".json,application/json" hidden onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (!file) return;
              setReviewed(false);
              setManifest("");
              void run(async () => {
                if (file.size > 65536) throw t("adapterFileTooLarge");
                const text = await file.text();
                await ipc.previewAgentAdapter(text);
                setManifest(text);
              });
            }} />
            <button type="button" disabled={busy} onClick={() => fileInput.current?.click()}><Upload size={14} /> {t("adapterImport")}</button>
            {editingProfile?.adapterKind.startsWith("custom_") && <button type="button" disabled={busy} onClick={() => void run(async () => {
              const text = await ipc.exportAgentAdapter(editingProfile.id);
              const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
              const anchor = document.createElement("a");
              anchor.href = url;
              anchor.download = "framebridge-adapter.json";
              anchor.click();
              window.setTimeout(() => URL.revokeObjectURL(url), 1000);
            })}><Download size={14} /> {t("adapterExport")}</button>}
            <button className="primary" type="submit" disabled={busy}>{t("wizardSaveBtn")}</button>
          </div>
        </form>
      </div>
    </div>
  );
}
