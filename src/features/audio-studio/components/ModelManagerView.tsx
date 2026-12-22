import React, { useCallback, useEffect, useState } from "react";
import {
  CheckCircle2,
  Cpu,
  Download,
  FolderOpen,
  HardDrive,
  Pause,
  Play,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { useI18n } from "../../../i18n/I18nContext";
import { ipc } from "../../../lib/ipc";
import type {
  AudioCatalogModel,
  DownloadPreflightReport,
  ModelDeletePreview,
  ModelDownloadProgress,
  StorageBreakdown,
} from "../../../types";

function fmtBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 MB";
  if (bytes >= 1_073_741_824) return `${(bytes / 1_073_741_824).toFixed(2)} GB`;
  return `${(bytes / 1_048_576).toFixed(1)} MB`;
}

interface ModelManagerViewProps {
  models: AudioCatalogModel[];
  storage: StorageBreakdown | null;
  onRefresh: () => Promise<void>;
}

export const ModelManagerView: React.FC<ModelManagerViewProps> = ({
  models,
  storage,
  onRefresh,
}) => {
  const { t, lang } = useI18n();
  const [progressMap, setProgressMap] = useState<Record<string, ModelDownloadProgress>>({});
  const [banner, setBanner] = useState<{ kind: "ok" | "err" | "info"; text: string } | null>(null);
  const [preflight, setPreflight] = useState<DownloadPreflightReport | null>(null);
  const [installRuntime, setInstallRuntime] = useState(true);
  const [manageModel, setManageModel] = useState<AudioCatalogModel | null>(null);
  const [deletePreview, setDeletePreview] = useState<ModelDeletePreview | null>(null);
  const [deleteExternal, setDeleteExternal] = useState(false);
  const [cancelActive, setCancelActive] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);

  // Local model import dialog
  const [showImport, setShowImport] = useState(false);
  const [impPath, setImpPath] = useState("");
  const [impId, setImpId] = useState("");
  const [impName, setImpName] = useState("");
  const [impEngine, setImpEngine] = useState("zerotts");
  const [impType, setImpType] = useState("tts");
  const [impCopy, setImpCopy] = useState(false);

  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    void ipc
      .onAudioDownloadProgress((ev) => {
        if (!alive) return;
        setProgressMap((prev) => ({ ...prev, [ev.modelId]: ev }));
        if (ev.status === "ready" || ev.status === "cancelled" || ev.status === "error") {
          void onRefresh();
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [onRefresh]);

  const openDownloadConfirm = useCallback(async (modelId: string) => {
    setBanner(null);
    setBusyId(modelId);
    try {
      const rep = await ipc.audioModelDownloadPreflight(modelId, true);
      setInstallRuntime(!rep.runtimeAlreadyInstalled && !!rep.runtimeName);
      setPreflight(rep);
    } catch (e) {
      setBanner({ kind: "err", text: String(e) });
    } finally {
      setBusyId(null);
    }
  }, []);

  const confirmDownload = async () => {
    if (!preflight) return;
    const modelId = preflight.modelId;
    setPreflight(null);
    setBanner({ kind: "info", text: lang === "vi" ? `Đang tải ${modelId}...` : `Downloading ${modelId}...` });
    try {
      await ipc.audioModelDownloadStart(modelId, installRuntime, "audio-studio");
      setBanner({ kind: "ok", text: lang === "vi" ? `Đã cài đặt ${modelId} thành công.` : `${modelId} installed and verified.` });
      await onRefresh();
    } catch (e) {
      setBanner({ kind: "err", text: String(e) });
      await onRefresh();
    }
  };

  const openDeleteConfirm = async (m: AudioCatalogModel) => {
    setDeleteExternal(false);
    setCancelActive(false);
    try {
      const prev = await ipc.audioModelDeletePreview(m.id);
      setDeletePreview(prev);
    } catch (e) {
      setBanner({ kind: "err", text: String(e) });
    }
  };

  const confirmDelete = async () => {
    if (!deletePreview) return;
    const targetId = deletePreview.modelId;
    setDeletePreview(null);
    setManageModel(null);
    setBusyId(targetId);
    try {
      const res = await ipc.audioModelDelete({
        modelId: targetId,
        deleteExternalFiles: deleteExternal,
        cancelActiveJobs: cancelActive,
      });
      setBanner({
        kind: "ok",
        text: `${res.message} (${fmtBytes(res.reclaimedBytes)} ${lang === "vi" ? "đã giải phóng thực tế" : "reclaimed"})`,
      });
      await onRefresh();
    } catch (e) {
      setBanner({ kind: "err", text: String(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleLoadUnload = async (m: AudioCatalogModel, load: boolean) => {
    setBusyId(m.id);
    setBanner(null);
    try {
      if (load) {
        const res = await ipc.audioModelLoad(m.id);
        setBanner({ kind: "ok", text: `Loaded ${m.name} (${String(res.device_used ?? "cpu")})` });
      } else {
        await ipc.audioModelUnload(m.id);
        setBanner({ kind: "info", text: `Unloaded ${m.name} from RAM/VRAM.` });
      }
      await onRefresh();
    } catch (e) {
      setBanner({ kind: "err", text: String(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleVerify = async (m: AudioCatalogModel) => {
    setBusyId(m.id);
    try {
      const res = await ipc.audioModelVerify(m.id);
      setBanner({
        kind: res.ok ? "ok" : "err",
        text: res.ok ? `${m.name}: OK (${fmtBytes(res.sizeBytes ?? 0)})` : `${m.name}: ${res.issues.join("; ")}`,
      });
      await onRefresh();
    } catch (e) {
      setBanner({ kind: "err", text: String(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleImportLocal = async () => {
    if (!impPath.trim() || !impId.trim() || !impName.trim()) return;
    try {
      await ipc.audioModelImportLocal({
        sourcePath: impPath.trim(),
        modelId: impId.trim(),
        name: impName.trim(),
        engineId: impEngine,
        modelType: impType,
        copyIntoManaged: impCopy,
      });
      setShowImport(false);
      setBanner({ kind: "ok", text: `Imported local model '${impName}'.` });
      await onRefresh();
    } catch (e) {
      setBanner({ kind: "err", text: String(e) });
    }
  };

  const statusBadge = (m: AudioCatalogModel) => {
    const dl = progressMap[m.id];
    const st = dl && ["downloading", "paused", "installing", "verifying"].includes(dl.status) ? dl.status : m.status;
    if (st === "ready" || st === "idle") return <span className="audio-pill ok">{t("audioInstalled")}</span>;
    if (st === "active" || st === "loading") return <span className="audio-pill lime">{st}</span>;
    if (st === "downloading" || st === "verifying" || st === "installing") return <span className="audio-pill lime">{st}</span>;
    if (st === "paused") return <span className="audio-pill warn">paused</span>;
    if (st === "unsupported") return <span className="audio-pill bad">unsupported</span>;
    if (st === "corrupted" || st === "missing_files" || st === "error") return <span className="audio-pill bad">{st}</span>;
    return <span className="audio-pill">{t("audioNotInstalled")}</span>;
  };

  return (
    <div className="audio-center-scroll">
      <div className="audio-view-header">
        <div>
          <h2 className="audio-view-title">{t("audioModelsHeading")}</h2>
          <p className="audio-view-sub">{t("audioModelsSub")}</p>
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
          {storage && (
            <span className="audio-pill" title={storage.storageRoot}>
              <HardDrive size={12} /> {fmtBytes(storage.modelWeightsBytes)} / {fmtBytes(storage.availableDiskBytes)} free
            </span>
          )}
          <button className="audio-sec-btn" onClick={() => setShowImport(true)}>
            <FolderOpen size={13} /> {lang === "vi" ? "Nhập model local" : "Import local"}
          </button>
          <button className="audio-sec-btn" onClick={() => void onRefresh()}>
            <RefreshCw size={13} />
          </button>
        </div>
      </div>

      {banner && (
        <div
          className="audio-card"
          role="status"
          style={{
            borderColor: banner.kind === "ok" ? "var(--sage)" : banner.kind === "err" ? "var(--coral)" : "var(--accent)",
            background: banner.kind === "ok" ? "var(--sage-tint)" : banner.kind === "err" ? "var(--coral-tint)" : "var(--accent-tint)",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            gap: 10,
            padding: "10px 14px",
            fontSize: 12.5,
          }}
        >
          <span>{banner.text}</span>
          <button className="icon-btn ghost-btn" onClick={() => setBanner(null)}><X size={13} /></button>
        </div>
      )}

      <div className="audio-model-list">
        {models.map((m) => {
          const isInstalled = ["ready", "idle", "active", "loading", "corrupted", "missing_files"].includes(m.status);
          const dl = progressMap[m.id];
          const isDownloading = dl && ["downloading", "paused", "installing", "verifying"].includes(dl.status);
          return (
            <div key={m.id} className={`audio-model-card ${isInstalled ? "installed" : ""}`}>
              <div className="audio-model-info">
                <div className="audio-model-icon">
                  <Cpu size={19} />
                </div>
                <div style={{ minWidth: 0, flex: 1 }}>
                  <h3 className="audio-model-name">
                    <span>{m.name}</span>
                    {m.isDefault && <span className="audio-pill lime">default</span>}
                  </h3>
                  <p className="audio-model-desc">{m.description}</p>
                  <div className="audio-model-meta">
                    {statusBadge(m)}
                    <span className="audio-pill">{m.license}</span>
                    {m.installedSizeBytes > 0 ? (
                      <span className="audio-pill">{fmtBytes(m.installedSizeBytes)}</span>
                    ) : m.downloadSizeBytes > 0 ? (
                      <span className="audio-pill">~{fmtBytes(m.downloadSizeBytes)}</span>
                    ) : (
                      <span className="audio-pill">Online CLI</span>
                    )}
                    {m.gpuCompatible ? (
                      <span className="audio-pill ok">CUDA</span>
                    ) : m.cpuCompatible ? (
                      <span className="audio-pill">CPU</span>
                    ) : (
                      <span className="audio-pill bad">GPU ≥{m.minVramMb ?? 0} MB</span>
                    )}
                  </div>
                  {isDownloading && dl && (
                    <div style={{ marginTop: 10, display: "flex", flexDirection: "column", gap: 4 }}>
                      <div className="audio-progress-track">
                        <div className="audio-progress-fill" style={{ width: `${Math.round(dl.progress * 100)}%` }} />
                      </div>
                      <div style={{ fontSize: 11, color: "var(--text-muted)", display: "flex", justifyContent: "space-between" }}>
                        <span>{dl.message}</span>
                        <span>
                          {fmtBytes(dl.downloadedBytes)} / {fmtBytes(dl.totalBytes)}
                          {dl.speedBytesPerSec > 0 ? ` · ${fmtBytes(dl.speedBytesPerSec)}/s` : ""}
                        </span>
                      </div>
                    </div>
                  )}
                </div>
              </div>

              <div className="audio-model-action">
                {isDownloading ? (
                  <div style={{ display: "flex", gap: 6 }}>
                    {dl?.status === "paused" ? (
                      <button className="audio-sec-btn" style={{ flex: 1 }} onClick={() => void ipc.audioModelDownloadResume(m.id)}>
                        <Play size={13} />
                      </button>
                    ) : (
                      <button className="audio-sec-btn" style={{ flex: 1 }} onClick={() => void ipc.audioModelDownloadPause(m.id)}>
                        <Pause size={13} />
                      </button>
                    )}
                    <button className="audio-danger-btn" style={{ flex: 1 }} onClick={() => void ipc.audioModelDownloadCancel(m.id)}>
                      <X size={13} />
                    </button>
                  </div>
                ) : isInstalled ? (
                  <button
                    className="audio-sec-btn"
                    style={{ height: 52 }}
                    onClick={() => setManageModel(m)}
                    disabled={busyId === m.id}
                  >
                    <Settings2 size={14} /> {t("audioManageModel")}
                  </button>
                ) : (
                  <button
                    className="audio-cta-btn"
                    style={{ height: 52 }}
                    disabled={busyId === m.id || m.status === "unsupported"}
                    onClick={() => void openDownloadConfirm(m.id)}
                  >
                    <Download size={14} /> {t("audioDownloadModel")}
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {/* Pre-download confirmation modal */}
      {preflight && (
        <div className="audio-modal-scrim" onClick={() => setPreflight(null)}>
          <div className="audio-modal-card" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ margin: 0 }}>{lang === "vi" ? "Xác nhận tải model" : "Confirm Model Download"}: {preflight.modelName}</h3>
            <div style={{ fontSize: 12.5, display: "flex", flexDirection: "column", gap: 6 }}>
              <div>Download: <b>{fmtBytes(preflight.downloadBytes)}</b></div>
              <div>Temp disk required: <b>{fmtBytes(preflight.tempSpaceBytes)}</b></div>
              <div>Runtime dependency: <b>{preflight.runtimeAlreadyInstalled ? "Already installed" : fmtBytes(preflight.runtimeBytes)}</b></div>
              <div>Available disk: <b>{fmtBytes(preflight.availableDiskBytes)}</b></div>
              <div>License: <b>{preflight.license}</b> {preflight.commercialOk === true ? "(Commercial OK)" : ""}</div>
              <div className="muted" style={{ fontSize: 11.5 }}>Storage: {preflight.storageDir}</div>
              {preflight.hardwareWarnings.map((w, i) => (
                <div key={i} className="audio-pill warn">{w}</div>
              ))}
              {preflight.blockReason && (
                <div className="audio-pill bad">{preflight.blockReason}</div>
              )}
              {!preflight.runtimeAlreadyInstalled && preflight.runtimeName && (
                <label style={{ display: "flex", alignItems: "center", gap: 8, marginTop: 6 }}>
                  <input type="checkbox" checked={installRuntime} onChange={(e) => setInstallRuntime(e.target.checked)} />
                  <span>{lang === "vi" ? `Cài runtime cách ly '${preflight.runtimeName}' bằng uv` : `Install isolated '${preflight.runtimeName}' runtime`}</span>
                </label>
              )}
            </div>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button className="audio-sec-btn" onClick={() => setPreflight(null)}>{t("cancelBtn")}</button>
              <button className="audio-cta-btn" disabled={!preflight.canProceed} onClick={() => void confirmDownload()}>
                <Download size={13} /> {t("audioDownloadModel")}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Manage installed model modal */}
      {manageModel && (
        <div className="audio-modal-scrim" onClick={() => setManageModel(null)}>
          <div className="audio-modal-card" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ margin: 0 }}>{manageModel.name}</h3>
            <div style={{ fontSize: 12.5, display: "flex", flexDirection: "column", gap: 6 }}>
              <div>Status: <b>{manageModel.status}</b></div>
              <div>Size on disk: <b>{fmtBytes(manageModel.installedSizeBytes)}</b></div>
              <div>Revision: <code>{manageModel.revision}</code></div>
              <div>License: <b>{manageModel.license}</b></div>
              <div className="muted" style={{ wordBreak: "break-all", fontSize: 11.5 }}>{manageModel.storageLocation}</div>
            </div>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              {manageModel.modelSource !== "online_cli" && (
                <>
                  {["active", "idle", "ready"].includes(manageModel.status) && manageModel.requiredRuntime && (
                    <button className="audio-sec-btn" onClick={() => void handleLoadUnload(manageModel, false)}>
                      Unload RAM/VRAM
                    </button>
                  )}
                  <button className="audio-sec-btn" onClick={() => void handleVerify(manageModel)}>
                    <ShieldCheck size={13} /> Verify
                  </button>
                </>
              )}
              <button
                className="audio-sec-btn"
                onClick={() => {
                  const key = manageModel.modelType === "stt" ? "default_stt_model" : "default_tts_model";
                  void ipc.audioSetSetting(key, manageModel.id).then(() => onRefresh());
                  setBanner({ kind: "ok", text: `Set ${manageModel.name} as default.` });
                }}
              >
                <CheckCircle2 size={13} /> Set Default
              </button>
              {manageModel.modelSource !== "online_cli" && (
                <button className="audio-danger-btn" onClick={() => void openDeleteConfirm(manageModel)}>
                  <Trash2 size={13} /> {t("audioDeleteModel")}
                </button>
              )}
            </div>
            <div style={{ display: "flex", justifyContent: "flex-end" }}>
              <button className="audio-sec-btn" onClick={() => setManageModel(null)}>{t("closeBtn")}</button>
            </div>
          </div>
        </div>
      )}

      {/* Real delete confirmation modal */}
      {deletePreview && (
        <div className="audio-modal-scrim" onClick={() => setDeletePreview(null)}>
          <div className="audio-modal-card" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ margin: 0, color: "var(--coral-text)" }}>{t("audioDeleteModel")}: {deletePreview.name}</h3>
            <div style={{ fontSize: 12.5, display: "flex", flexDirection: "column", gap: 6 }}>
              <div>Path: <code style={{ wordBreak: "break-all" }}>{deletePreview.installPath}</code></div>
              <div>Logical size: <b>{fmtBytes(deletePreview.logicalSizeBytes)}</b></div>
              <div>Reclaimable disk space: <b>{fmtBytes(deletePreview.reclaimableBytes)}</b></div>
              {deletePreview.notes.map((n, i) => (
                <div key={i} className="muted" style={{ fontSize: 12 }}>• {n}</div>
              ))}
              {deletePreview.isExternalLink && (
                <label style={{ display: "flex", gap: 8, alignItems: "center" }}>
                  <input type="checkbox" checked={deleteExternal} onChange={(e) => setDeleteExternal(e.target.checked)} />
                  <span>Also delete external source files (default: unlink only)</span>
                </label>
              )}
              {deletePreview.activeJobs > 0 && (
                <label style={{ display: "flex", gap: 8, alignItems: "center" }}>
                  <input type="checkbox" checked={cancelActive} onChange={(e) => setCancelActive(e.target.checked)} />
                  <span>Cancel active jobs and unload model before deleting</span>
                </label>
              )}
            </div>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button className="audio-sec-btn" onClick={() => setDeletePreview(null)}>{t("cancelBtn")}</button>
              <button className="audio-danger-btn" onClick={() => void confirmDelete()}>
                <Trash2 size={13} /> {deletePreview.isExternalLink && !deleteExternal ? "Remove from library" : "Confirm Delete"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Import local model modal */}
      {showImport && (
        <div className="audio-modal-scrim" onClick={() => setShowImport(false)}>
          <div className="audio-modal-card" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ margin: 0 }}>{lang === "vi" ? "Nhập model local" : "Import Local Model"}</h3>
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <div style={{ display: "flex", gap: 6 }}>
                <input className="audio-input" placeholder="/path/to/model" value={impPath} onChange={(e) => setImpPath(e.target.value)} />
                <button className="audio-sec-btn" onClick={() => void ipc.pickLocalPaths(true).then((p) => { if (p[0]) setImpPath(p[0]); })}>{t("browseBtn")}</button>
              </div>
              <input className="audio-input" placeholder="Model ID (e.g. my-zerotts)" value={impId} onChange={(e) => setImpId(e.target.value)} />
              <input className="audio-input" placeholder="Display Name" value={impName} onChange={(e) => setImpName(e.target.value)} />
              <div style={{ display: "flex", gap: 8 }}>
                <select className="audio-input" value={impEngine} onChange={(e) => setImpEngine(e.target.value)}>
                  <option value="zerotts">zerotts</option>
                  <option value="faster_whisper">faster_whisper</option>
                  <option value="whisper_cpp">whisper_cpp</option>
                  <option value="kokoro">kokoro</option>
                  <option value="custom">custom</option>
                </select>
                <select className="audio-input" value={impType} onChange={(e) => setImpType(e.target.value)}>
                  <option value="tts">tts</option>
                  <option value="stt">stt</option>
                  <option value="voice_cloning">voice_cloning</option>
                </select>
              </div>
              <label style={{ display: "flex", gap: 8, alignItems: "center", fontSize: 12.5 }}>
                <input type="checkbox" checked={impCopy} onChange={(e) => setImpCopy(e.target.checked)} />
                <span>Copy into managed storage (default: link existing path with 0 duplication)</span>
              </label>
            </div>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button className="audio-sec-btn" onClick={() => setShowImport(false)}>{t("cancelBtn")}</button>
              <button className="audio-cta-btn" onClick={() => void handleImportLocal()}>Import</button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
