import React, { useState } from "react";
import { Cpu, HardDrive, RefreshCw, Trash2, Zap } from "lucide-react";
import { useI18n } from "../../../i18n/I18nContext";
import { ipc } from "../../../lib/ipc";
import type { CleanupReport, HardwareStatus, StorageBreakdown } from "../../../types";

function fmtBytes(b: number): string {
  if (!b || b <= 0) return "0 MB";
  if (b >= 1_073_741_824) return `${(b / 1_073_741_824).toFixed(2)} GB`;
  return `${(b / 1_048_576).toFixed(1)} MB`;
}

interface AudioSettingsViewProps {
  hardware: HardwareStatus | null;
  storage: StorageBreakdown | null;
  onRefresh: () => Promise<void>;
}

export const AudioSettingsView: React.FC<AudioSettingsViewProps> = ({
  hardware,
  storage,
  onRefresh,
}) => {
  const { lang } = useI18n();
  const [cleanupPreview, setCleanupPreview] = useState<CleanupReport | null>(null);
  const [migrateDir, setMigrateDir] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const [selectedCats, setSelectedCats] = useState<string[]>([
    "incomplete_downloads",
    "temporary_audio",
    "orphan_cache",
    "waveform_cache",
    "old_revisions",
  ]);

  const toggleCat = (c: string) =>
    setSelectedCats((prev) => (prev.includes(c) ? prev.filter((x) => x !== c) : [...prev, c]));

  const runCleanup = async (dryRun: boolean) => {
    const rep = await ipc.audioStorageCleanup(selectedCats, dryRun);
    setCleanupPreview(dryRun ? rep : null);
    setMsg(
      dryRun
        ? `Dry-run: ${fmtBytes(rep.reclaimableBytes)} reclaimable.`
        : `Cleaned ${rep.removedItems} item(s), reclaimed ${fmtBytes(rep.reclaimedBytes)}.`
    );
    if (!dryRun) await onRefresh();
  };

  const handleMigrate = async () => {
    if (!migrateDir.trim()) return;
    try {
      const res = await ipc.audioStorageMigrate(migrateDir.trim());
      setMsg(res.migrated ? `Migrated storage to ${res.storageRoot} (${fmtBytes(res.copiedBytes ?? 0)})` : (res.message ?? "No change."));
      setMigrateDir("");
      await onRefresh();
    } catch (e) {
      setMsg(String(e));
    }
  };

  return (
    <div className="audio-center-scroll">
      <div className="audio-view-header">
        <div>
          <h2 className="audio-view-title">{lang === "vi" ? "Cài đặt âm thanh & Lưu trữ" : "Audio Settings & Storage"}</h2>
          <p className="audio-view-sub">{lang === "vi" ? "Quản lý CPU/GPU, RAM/VRAM, chính sách bộ nhớ và dung lượng ổ đĩa." : "Manage CPU/GPU acceleration, RAM/VRAM lifecycle, and disk storage."}</p>
        </div>
        <button className="audio-sec-btn" onClick={() => void onRefresh()}>
          <RefreshCw size={13} />
        </button>
      </div>

      {msg && <div className="audio-card" style={{ padding: "9px 12px", fontSize: 12.5 }}>{msg}</div>}

      {/* Hardware & Lifecycle */}
      <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <h3 style={{ margin: 0, display: "flex", alignItems: "center", gap: 8, fontSize: 15 }}>
          <Cpu size={16} /> {lang === "vi" ? "Phần cứng & Bộ nhớ" : "Hardware & Memory"}
        </h3>
        {hardware ? (
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(190px, 1fr))", gap: 8, fontSize: 12.5 }}>
            <div>CPU: <b>{hardware.cpuCores} cores</b></div>
            <div>RAM Free: <b>{fmtBytes(hardware.ramAvailableBytes)}</b> / {fmtBytes(hardware.ramTotalBytes)}</div>
            <div>Process PSS: <b>{fmtBytes(hardware.processPssBytes)}</b></div>
            <div>GPU: <b>{hardware.gpuName ?? "None detected"}</b></div>
            {hardware.vramTotalMb != null && (
              <div>VRAM: <b>{hardware.vramFreeMb ?? 0} MB free</b> / {hardware.vramTotalMb} MB</div>
            )}
            <div>CUDA Ready: <span className={`audio-pill ${hardware.cudaRuntimeReady ? "ok" : "warn"}`}>{hardware.cudaRuntimeReady ? "Yes" : "CPU only"}</span></div>
          </div>
        ) : (
          <span className="muted">Probing hardware…</span>
        )}

        <div style={{ display: "flex", gap: 10, alignItems: "center", flexWrap: "wrap", marginTop: 4 }}>
          <label style={{ fontSize: 12.5, display: "flex", alignItems: "center", gap: 6 }}>
            <Zap size={13} /> Device:
            <select
              className="audio-input"
              style={{ width: 120 }}
              defaultValue="auto"
              onChange={(e) => void ipc.audioSetSetting("default_device", e.target.value).then(() => onRefresh())}
            >
              <option value="auto">Auto</option>
              <option value="cpu">CPU</option>
              <option value="cuda">NVIDIA CUDA</option>
              <option value="vulkan">Vulkan</option>
              <option value="rocm">AMD ROCm</option>
            </select>
          </label>
          <label style={{ fontSize: 12.5, display: "flex", alignItems: "center", gap: 6 }}>
            Policy:
            <select
              className="audio-input"
              style={{ width: 150 }}
              value={hardware?.memoryPolicy ?? "balanced"}
              onChange={(e) => void ipc.audioSetSetting("memory_policy", e.target.value).then(() => onRefresh())}
            >
              <option value="low_memory">Low Memory (15s idle)</option>
              <option value="balanced">Balanced (3m idle)</option>
              <option value="keep_warm">Keep Model Warm</option>
            </select>
          </label>
        </div>

        {hardware && hardware.activeWorkers.length > 0 && (
          <div style={{ marginTop: 6, display: "flex", flexDirection: "column", gap: 6 }}>
            <div style={{ fontSize: 12, fontWeight: 700 }}>Active Workers ({hardware.activeWorkers.length})</div>
            {hardware.activeWorkers.map((w) => (
              <div key={w.modelId} style={{ display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: 12, padding: "6px 10px", background: "var(--bg-input)", borderRadius: 6 }}>
                <span><b>{w.modelId}</b> · {w.device} · {w.pssMb} MB PSS · idle {w.idleSecs}s</span>
                <button className="audio-sec-btn" style={{ padding: "4px 8px", fontSize: 11 }} onClick={() => void ipc.audioModelUnload(w.modelId).then(() => onRefresh())}>
                  Unload
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Storage Manager */}
      <div className="audio-card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <h3 style={{ margin: 0, display: "flex", alignItems: "center", gap: 8, fontSize: 15 }}>
          <HardDrive size={16} /> Storage Manager
        </h3>
        {storage && (
          <>
            <div className="muted" style={{ fontSize: 11.5, wordBreak: "break-all" }}>Root: {storage.storageRoot}</div>
            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(175px, 1fr))", gap: 8, fontSize: 12.5 }}>
              <div>Model weights: <b>{fmtBytes(storage.modelWeightsBytes)}</b></div>
              <div>Runtimes: <b>{fmtBytes(storage.runtimesBytes)}</b></div>
              <div>Voices (user): <b>{fmtBytes(storage.voicesBytes)}</b></div>
              <div>Generated audio: <b>{fmtBytes(storage.generatedAudioBytes)}</b></div>
              <div>Partial downloads: <b>{fmtBytes(storage.partialDownloadsBytes)}</b></div>
              <div>Temp cache: <b>{fmtBytes(storage.temporaryBytes)}</b></div>
              <div>Total managed: <b>{fmtBytes(storage.totalManagedBytes)}</b></div>
              <div>Reclaimable: <b style={{ color: "var(--sage-text)" }}>{fmtBytes(storage.totalReclaimableBytes)}</b></div>
              <div>Available disk: <b>{fmtBytes(storage.availableDiskBytes)}</b></div>
            </div>

            <div style={{ display: "flex", gap: 8, flexWrap: "wrap", fontSize: 12 }}>
              {[
                ["incomplete_downloads", "Incomplete downloads"],
                ["temporary_audio", "Temp audio"],
                ["orphan_cache", "Download cache"],
                ["waveform_cache", "Waveform cache"],
                ["old_revisions", "Old revisions"],
              ].map(([id, lbl]) => (
                <label key={id} style={{ display: "flex", gap: 5, alignItems: "center" }}>
                  <input type="checkbox" checked={selectedCats.includes(id)} onChange={() => toggleCat(id)} />
                  <span>{lbl}</span>
                </label>
              ))}
            </div>

            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button className="audio-sec-btn" onClick={() => void runCleanup(true)}>
                Preview Cleanup (Dry-Run)
              </button>
              <button className="audio-danger-btn" onClick={() => void runCleanup(false)}>
                <Trash2 size={13} /> Clean Audio Cache
              </button>
            </div>
            {cleanupPreview && (
              <div className="muted" style={{ fontSize: 11.5 }}>
                {cleanupPreview.details.length === 0 ? "Nothing to clean." : cleanupPreview.details.join(" · ")}
              </div>
            )}

            <div style={{ borderTop: "1px solid var(--border)", paddingTop: 10, display: "flex", gap: 6 }}>
              <input
                className="audio-input"
                placeholder={lang === "vi" ? "Thư mục lưu model mới..." : "New storage directory path..."}
                value={migrateDir}
                onChange={(e) => setMigrateDir(e.target.value)}
              />
              <button className="audio-sec-btn" onClick={() => void ipc.pickLocalPaths(true).then((p) => { if (p[0]) setMigrateDir(p[0]); })}>
                Browse
              </button>
              <button className="audio-sec-btn" disabled={!migrateDir.trim()} onClick={() => void handleMigrate()}>
                Migrate
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
};
