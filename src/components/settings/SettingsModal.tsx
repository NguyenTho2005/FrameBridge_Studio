import { RemotionRuntime } from "./RemotionRuntime";
import { ProductionSettings } from "../ui/Production";
import React, { Suspense, lazy, useEffect, useState } from "react";
import {
  Activity,
  Bot,
  DatabaseBackup,
  ExternalLink,
  FolderPlus,
  Gauge,
  History,
  Image as ImageIcon,
  Mic,
  Plus,
  RotateCcw,
  Sparkles,
  Trash2,
} from "lucide-react";

const VoiceSettingsTab = lazy(() =>
  import("./VoiceSettingsTab").then((m) => ({ default: m.VoiceSettingsTab }))
);
const MediaSearchSettingsTab = lazy(() =>
  import("./MediaSearchSettingsTab").then((m) => ({ default: m.MediaSearchSettingsTab }))
);
import { useI18n } from "../../i18n/I18nContext";
import { ipc } from "../../lib/ipc";
import type {
  AgentProfile,
  AppInfoPayload,
  EngineStatus,
  LayoutPreferences,
  MotionMode,
  Project,
  ProjectSnapshot,
  RuntimeMetricsPayload,
  SkillInfo,
  SkillSource,
  ThemeMode,
} from "../../types";
import { FlatSelect } from "../ui/Select";

interface SettingsModalProps {
  initialTab?: "agents" | "skills" | "engines" | "voice" | "media" | "storage" | "telemetry";
  activeProject: Project | null;
  profiles: AgentProfile[];
  engines: EngineStatus[];
  onRefreshEngines: () => Promise<void>;
  skills: SkillInfo[];
  layout: LayoutPreferences;
  fullAccess?: boolean;
  onToggleFullAccess?: (next: boolean) => void;
  onUpdateLayout: (patch: Partial<LayoutPreferences>) => void;
  onOpenWizard: (editing?: AgentProfile) => void;
  onProfilesChanged: () => Promise<void>;
  onSkillsChanged: () => Promise<void>;
  onRestoredSnapshot: () => Promise<void>;
  onOpenAbout: () => void;
  onClose: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  initialTab = "agents",
  activeProject,
  profiles,
  engines,
  onRefreshEngines,
  skills,
  layout,
  fullAccess = true,
  onToggleFullAccess,
  onUpdateLayout,
  onOpenWizard,
  onProfilesChanged,
  onSkillsChanged,
  onRestoredSnapshot,
  onOpenAbout,
  onClose,
}) => {
  const { t } = useI18n();
  const [tab, setTab] = useState<
    "agents" | "skills" | "engines" | "voice" | "media" | "storage" | "telemetry"
  >(initialTab);
  const [appInfo, setAppInfo] = useState<AppInfoPayload | null>(null);
  const [metrics, setMetrics] = useState<RuntimeMetricsPayload | null>(null);
  const [skillSources, setSkillSources] = useState<SkillSource[]>([]);
  const [newSkillPath, setNewSkillPath] = useState("");
  const [snapshots, setSnapshots] = useState<ProjectSnapshot[]>([]);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [fpsBench, setFpsBench] = useState<{
    avgMs: number;
    p95Ms: number;
    fps: number;
    dropped: number;
  } | null>(null);
  const [benchingFps, setBenchingFps] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    void ipc.getAppInfo().then(setAppInfo);
    void ipc.getRuntimeMetrics().then(setMetrics);
    void ipc.listSkillSources().then(setSkillSources);
    if (activeProject) {
      void ipc.listSnapshots(activeProject.id).then(setSnapshots);
    }
  }, [activeProject]);

  const handleAddSkillPath = async () => {
    if (!newSkillPath.trim()) return;
    try {
      await ipc.addSkillSource(newSkillPath.trim());
      setNewSkillPath("");
      setSkillSources(await ipc.listSkillSources());
      await onSkillsChanged();
      setStatusMsg("Skill source registered.");
    } catch (e: unknown) {
      setStatusMsg(e instanceof Error ? e.message : JSON.stringify(e));
    }
  };

  const handleBrowseSkill = async () => {
    try {
      const picked = await ipc.pickLocalPaths(true);
      if (picked[0]) setNewSkillPath(picked[0]);
    } catch {
      // manual fallback available
    }
  };

  const handleRunFpsSelfTest = () => {
    if (benchingFps) return;
    setBenchingFps(true);
    const deltas: number[] = [];
    let last = performance.now();
    let count = 0;

    const step = (now: number) => {
      if (count > 0) {
        deltas.push(now - last);
      }
      last = now;
      count += 1;
      if (count <= 60) {
        requestAnimationFrame(step);
      } else {
        const sorted = [...deltas].sort((a, b) => a - b);
        const avgMs =
          deltas.reduce((a, b) => a + b, 0) / Math.max(1, deltas.length);
        const p95Ms = sorted[Math.floor(sorted.length * 0.95)] ?? avgMs;
        const dropped = deltas.filter((d) => d > 20).length;
        setFpsBench({
          avgMs: Number(avgMs.toFixed(2)),
          p95Ms: Number(p95Ms.toFixed(2)),
          fps: Number((1000 / Math.max(1, avgMs)).toFixed(1)),
          dropped,
        });
        setBenchingFps(false);
      }
    };
    requestAnimationFrame(step);
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ maxWidth: 860 }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <span>{t("settingsTitle")}</span>
          <button onClick={onClose}>{t("closeBtn")}</button>
        </div>

        <div
          className="settings-tab-strip"
          style={{
            padding: "10px 16px",
            borderBottom: "2px solid var(--border)",
            display: "flex",
            gap: 8,
            flexWrap: "wrap",
          }}
        >
          {(
            [
              ["agents", t("settingsTabAgents"), Bot],
              ["skills", t("settingsTabSkills"), Sparkles],
              ["engines", t("settingsTabEngines"), ExternalLink],
              ["voice", t("settingsTabVoice"), Mic],
              ["media", t("settingsTabMedia"), ImageIcon],
              ["storage", t("settingsTabStorage"), DatabaseBackup],
              ["telemetry", t("settingsTabPerf"), Activity],
            ] as const
          ).map(([id, label, Icon]) => (
            <button
              key={id}
              className={tab === id ? "primary" : "secondary"}
              onClick={() => setTab(id)}
            >
              <Icon size={13} /> {label}
            </button>
          ))}
        </div>

        <div className="modal-body">
          {statusMsg && <div className="badge info">{statusMsg}</div>}

          {tab === "agents" && (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="bento-card" style={{ display: "flex", flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 12 }}>
                <div style={{ display: "flex", flexDirection: "column", gap: 2, minWidth: 0 }}>
                  <strong>{t("settingsFullAccessTitle")}</strong>
                  <span className="muted" style={{ fontSize: 12 }}>{t("settingsFullAccessDesc")}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={fullAccess}
                  className={fullAccess ? "primary" : "secondary"}
                  style={{ flexShrink: 0, whiteSpace: "nowrap" }}
                  onClick={() => onToggleFullAccess?.(!fullAccess)}
                >
                  {fullAccess ? t("fullAccessEnabledLabel") : t("fullAccessSafeLabel")}
                </button>
              </div>
              <div className="row" style={{ justifyContent: "space-between" }}>
                <strong>
                  {t("settingsSavedProfiles")} ({profiles.length})
                </strong>
                <button className="primary" onClick={() => onOpenWizard()}>
                  <Plus size={13} /> {t("settingsAddAgentBtn")}
                </button>
              </div>
              <div className="bento-grid">
                {profiles.map((p) => (
                  <div key={p.id} className="bento-card bento-col-6">
                    <div className="row" style={{ justifyContent: "space-between" }}>
                      <strong className="ellipsis">{p.name}</strong>
                      <div className="row" style={{ gap: 4 }}>
                        <span className="badge info">{p.adapterKind}</span>
                        {p.isDefault && <span className="badge ok">Default</span>}
                      </div>
                    </div>
                    <div className="muted ellipsis">
                      {p.endpointUrl || p.executablePath || "(auto-resolved)"}
                    </div>
                    <div className="muted ellipsis">
                      {t("modelField")}:{" "}
                      {p.lastUsedModel || p.defaultModel || t("useDefaultModel")}
                    </div>
                    <div className="row" style={{ justifyContent: "flex-end" }}>
                      <button
                        className="secondary"
                        onClick={() => onOpenWizard(p)}
                      >
                        Edit
                      </button>
                      <button
                        className="danger"
                        onClick={async () => {
                          await ipc.deleteAgentProfile(p.id);
                          await onProfilesChanged();
                        }}
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {tab === "skills" && (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="field">
                <label>{t("settingsRegisterSkillLabel")}</label>
                <div className="row">
                  <input
                    type="text"
                    value={newSkillPath}
                    onChange={(e) => setNewSkillPath(e.target.value)}
                    placeholder="/path/to/skills or /path/to/SKILL.md"
                    style={{ flex: 1 }}
                  />
                  <button
                    className="secondary"
                    onClick={() => void handleBrowseSkill()}
                  >
                    <FolderPlus size={13} /> {t("browseBtn")}
                  </button>
                  <button
                    className="primary"
                    onClick={() => void handleAddSkillPath()}
                  >
                    {t("settingsRegisterBtn")}
                  </button>
                </div>
              </div>

              {skillSources.length > 0 && (
                <div>
                  <strong style={{ fontSize: 12 }}>
                    {t("settingsManualSources")}
                  </strong>
                  {skillSources.map((src) => (
                    <div
                      key={src.id}
                      className="row"
                      style={{
                        justifyContent: "space-between",
                        padding: "4px 0",
                      }}
                    >
                      <span className="mono" style={{ fontSize: 11 }}>
                        {src.path} ({src.kind})
                      </span>
                      <button
                        className="danger"
                        style={{ padding: "2px 6px", minHeight: 24 }}
                        onClick={async () => {
                          await ipc.removeSkillSource(src.id);
                          setSkillSources(await ipc.listSkillSources());
                          await onSkillsChanged();
                        }}
                      >
                        {t("settingsRemoveBtn")}
                      </button>
                    </div>
                  ))}
                </div>
              )}

              <div>
                <strong style={{ fontSize: 12 }}>
                  {t("settingsDiscoveredSkills")} ({skills.length})
                </strong>
                <div
                  className="bento-grid"
                  style={{ marginTop: 8, maxHeight: 260, overflowY: "auto" }}
                >
                  {skills.map((s) => (
                    <div key={s.id} className="bento-card bento-col-6" style={{ padding: 10 }}>
                      <div className="row" style={{ justifyContent: "space-between", gap: 6 }}>
                        <strong className="ellipsis">{s.name}</strong>
                        <div className="row" style={{ gap: 4, flexShrink: 0 }}>
                          <span className={`badge ${s.disabled ? "warn" : s.available ? "ok" : "warn"}`}>
                            {s.disabled
                              ? t("settingsDisabledBadge")
                              : s.available
                                ? t("settingsReadyBadge")
                                : t("settingsMissingDepBadge")}
                          </span>
                          <button
                            type="button"
                            className="secondary"
                            style={{ padding: "1px 6px", minHeight: 22, fontSize: 10.5 }}
                            onClick={async () => {
                              await ipc.setSkillEnabled(s.name, !!s.disabled);
                              await onSkillsChanged();
                            }}
                          >
                            {s.disabled ? t("skillEnableBtn") : t("skillDisableBtn")}
                          </button>
                        </div>
                      </div>
                      <div className="row" style={{ gap: 4, flexWrap: "wrap", marginTop: 2 }}>
                        {s.supportedEngines.map((eng) => (
                          <span key={eng} className="badge info" style={{ fontSize: 9.5 }}>{eng}</span>
                        ))}
                        {s.version && <span className="muted mono" style={{ fontSize: 9.5 }}>v{s.version}</span>}
                      </div>
                      <div className="muted ellipsis">{s.description}</div>
                      <div className="muted mono ellipsis" style={{ fontSize: 10 }}>
                        {s.location}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

          {tab === "engines" && (
            <div className="bento-grid">
              <button className="secondary bento-col-12" onClick={() => void onRefreshEngines().catch(e => setStatusMsg(String(e)))}>
                {layout.language === "vi" ? "Quét lại bộ kết xuất" : "Rescan engines"}
              </button>
              {engines.map((eng) => (
                <div key={eng.id} className="bento-card bento-col-6">
                  <div className="row" style={{ justifyContent: "space-between" }}>
                    <strong>{eng.displayName}</strong>
                    <span className={`badge ${eng.installed ? "ok" : eng.platformStatus === "installable" ? "info" : "warn"}`}>
                      {eng.installed
                        ? `${t("settingsCliReady")} (${eng.version ?? ""})`
                        : eng.platformStatus === "installable"
                        ? (layout.language === "vi" ? "Có thể cài" : "Installable")
                        : eng.platformStatus === "unsupported"
                        ? (layout.language === "vi" ? "Không hỗ trợ OS" : "Unsupported OS")
                        : t("settingsCliMissing")}
                    </span>
                  </div>
                  <div className="muted">{eng.notes}</div>
                  {eng.cliPath && (
                    <div className="muted mono ellipsis" style={{ fontSize: 11 }}>
                      CLI: {eng.cliPath}
                    </div>
                  )}
                  {eng.supportedPlatforms && eng.supportedPlatforms.length > 0 && (
                    <div className="muted" style={{ fontSize: 11 }}>
                      OS: {eng.supportedPlatforms.join(", ")}
                      {typeof eng.managedSizeBytes === "number"
                        ? ` · ${(eng.managedSizeBytes / (1024 * 1024)).toFixed(1)} MiB`
                        : ""}
                    </div>
                  )}
                  {eng.dependencies && eng.dependencies.length > 0 && (
                    <div className="row" style={{ gap: 4, flexWrap: "wrap" }}>
                      {eng.dependencies.map((d) => (
                        <span key={d.name} className={`badge ${d.installed ? "ok" : "warn"}`} style={{ fontSize: 10 }}>
                          {d.name} {d.installed ? "✓" : "×"}
                        </span>
                      ))}
                    </div>
                  )}
                  {eng.license && (
                    <div className="muted" style={{ fontSize: 10.5 }}>
                      {eng.license}
                    </div>
                  )}
                  {eng.id === "remotion" && <RemotionRuntime installed={eng.installed} refresh={onRefreshEngines} />}
                  {(eng.studioGuiPath || eng.id === "raea") && (
                    <div>
                      <button
                        className="secondary"
                        onClick={() =>
                          void ipc.openExternalStudio(
                            eng.id,
                            activeProject?.rootPath
                          )
                        }
                      >
                        <ExternalLink size={13} /> {t("settingsLaunchExternalApp")}
                      </button>
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}

          {tab === "storage" && (
            <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
              {appInfo && (
                <div className="bento-card" style={{ padding: 12, gap: 6 }}>
                  <div>
                    <strong>{t("settingsAppVersion")}:</strong>{" "}
                    <span className="mono">v{appInfo.version}</span>
                  </div>
                  <div>
                    <strong>App ID:</strong>{" "}
                    <span className="mono">{appInfo.appId}</span>
                  </div>
                  <div className="ellipsis">
                    <strong>SQLite DB:</strong>{" "}
                    <span className="mono">{appInfo.dbPath}</span>
                  </div>
                  <div className="ellipsis">
                    <strong>Workspace:</strong>{" "}
                    <span className="mono">{appInfo.projectsDir}</span>
                  </div>
                </div>
              )}

              <div className="row" style={{ flexWrap: "wrap" }}>
                <button
                  className="primary"
                  onClick={async () => {
                    const path = await ipc.createDbBackup("manual");
                    setStatusMsg(`SQLite backup written: ${path}`);
                  }}
                >
                  <DatabaseBackup size={13} /> {t("settingsBackupDbBtn")}
                </button>
                <button className="secondary" onClick={onOpenAbout}>
                  <ExternalLink size={13} /> {t("aboutBtn")}
                </button>
                {activeProject && (
                  <button
                    className="secondary"
                    onClick={async () => {
                      await ipc.createSnapshot(
                        activeProject.id,
                        "manual-checkpoint"
                      );
                      setSnapshots(await ipc.listSnapshots(activeProject.id));
                      setStatusMsg("Snapshot saved.");
                    }}
                  >
                    <History size={13} /> {t("settingsSnapshotBtn")}
                  </button>
                )}
                {activeProject && (
                  <button
                    className="secondary"
                    onClick={async () => {
                      try {
                        const dirs = await ipc.pickLocalPaths(true);
                        if (!dirs[0]) return;
                        const res = await ipc.exportPortableProject(activeProject.id, dirs[0]);
                        setStatusMsg(
                          layout.language === "vi"
                            ? `Đã xuất gói di động: ${res.bundlePath} (${res.fileCount} tệp)`
                            : `Portable bundle exported: ${res.bundlePath} (${res.fileCount} files)`
                        );
                      } catch (e) {
                        setStatusMsg(String(e));
                      }
                    }}
                  >
                    <FolderPlus size={13} />{" "}
                    {layout.language === "vi" ? "Xuất dự án di động" : "Export Portable Project"}
                  </button>
                )}
                <button
                  className="secondary"
                  onClick={async () => {
                    try {
                      const dirs = await ipc.pickLocalPaths(true);
                      if (!dirs[0]) return;
                      const imp = await ipc.importPortableProject(dirs[0]);
                      setStatusMsg(
                        layout.language === "vi"
                          ? `Đã nhập dự án: ${imp.name}`
                          : `Imported portable project: ${imp.name}`
                      );
                      await onRestoredSnapshot();
                    } catch (e) {
                      setStatusMsg(String(e));
                    }
                  }}
                >
                  <FolderPlus size={13} />{" "}
                  {layout.language === "vi" ? "Nhập dự án di động" : "Import Portable Project"}
                </button>
              </div>

              {activeProject && (
                <div>
                  <strong style={{ fontSize: 12 }}>
                    {t("settingsVersionHistory")} ({snapshots.length})
                  </strong>
                  <div
                    style={{
                      marginTop: 6,
                      maxHeight: 200,
                      overflowY: "auto",
                      display: "flex",
                      flexDirection: "column",
                      gap: 4,
                    }}
                  >
                    {snapshots.map((snap) => (
                      <div
                        key={snap.id}
                        className="row"
                        style={{
                          justifyContent: "space-between",
                          padding: "6px 8px",
                          background: "var(--bg-elevated)",
                          border: "1px solid var(--border)",
                          borderRadius: 6,
                        }}
                      >
                        <div>
                          <strong>{snap.reason}</strong>
                          <div className="muted" style={{ fontSize: 11 }}>
                            {snap.createdAt} • {snap.fileCount} files
                          </div>
                        </div>
                        <button
                          className="secondary"
                          onClick={async () => {
                            const count = await ipc.restoreSnapshot(
                              activeProject.id,
                              snap.id
                            );
                            await onRestoredSnapshot();
                            setSnapshots(
                              await ipc.listSnapshots(activeProject.id)
                            );
                            setStatusMsg(`Restored ${count} file(s).`);
                          }}
                        >
                          <RotateCcw size={12} /> {t("settingsRestoreBtn")}
                        </button>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}

          {tab === "voice" && (
            <Suspense fallback={<div className="muted">Loading Voice / TTS...</div>}>
              <VoiceSettingsTab />
            </Suspense>
          )}

          {tab === "media" && (
            <Suspense fallback={<div className="muted">Loading Media Search...</div>}>
              <MediaSearchSettingsTab />
            </Suspense>
          )}

          {tab === "telemetry" && (
            <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
              <ProductionSettings />
              {metrics && (
                <div className="bento-grid">
                  {[
                    [t("settingsStartupLabel"), `${metrics.startupMs} ms`],
                    [t("settingsTreePssLabel"), `${metrics.totalTreePssMb} MiB`],
                    [t("settingsMainPssLabel"), `${metrics.pssMb} MiB`],
                    [t("settingsWebkitPssLabel"), `${metrics.webkitPssMb} MiB`],
                    [t("settingsTotalRssLabel"), `${metrics.totalTreeRssMb} MiB`],
                    [t("settingsThreadsLabel"), `${metrics.threads}`],
                  ].map(([label, val]) => (
                    <div key={label} className="bento-card bento-col-4" style={{ padding: 10, gap: 4 }}>
                      <div className="muted">{label}</div>
                      <strong className="mono" style={{ fontSize: 16 }}>
                        {val}
                      </strong>
                    </div>
                  ))}
                </div>
              )}

              <div className="bento-grid">
                <div className="bento-card bento-col-6">
                  <div className="field">
                    <label>{t("settingsThemeLabel")}</label>
                    <FlatSelect
                      value={layout.themeMode}
                      onChange={(val) =>
                        onUpdateLayout({ themeMode: val as ThemeMode })
                      }
                      options={[
                        { value: "dark", label: t("themeDark") },
                        { value: "light", label: t("themeLight") },
                        { value: "system", label: t("themeSystem") },
                      ]}
                    />
                  </div>
                </div>
                <div className="bento-card bento-col-6">
                  <div className="field">
                    <label>{t("settingsLanguageLabel")}</label>
                    <FlatSelect
                      value={layout.language}
                      onChange={(val) =>
                        onUpdateLayout({ language: val as "en" | "vi" })
                      }
                      options={[
                        { value: "en", label: "English" },
                        { value: "vi", label: "Tiếng Việt" },
                      ]}
                    />
                  </div>
                </div>
              </div>

              <div className="bento-card" style={{ padding: 12, gap: 8 }}>
                <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap", gap: 8 }}>
                  <span className="field-label">{t("settingsMotionLabel")}</span>
                  <div className="segmented-tabs" role="group" aria-label={t("settingsMotionLabel")}>
                    {(["full", "reduced", "off"] as MotionMode[]).map((mode) => {
                      const active = (layout.motionMode ?? (layout.reducedMotion ? "reduced" : "full")) === mode;
                      return (
                        <button
                          key={mode}
                          type="button"
                          className={`segmented-tab ${active ? "active" : ""}`}
                          aria-pressed={active}
                          onClick={() =>
                            onUpdateLayout({
                              motionMode: mode,
                              reducedMotion: mode !== "full",
                            })
                          }
                        >
                          {mode === "full"
                            ? t("motionFull")
                            : mode === "reduced"
                            ? t("motionReduced")
                            : t("motionOff")}
                        </button>
                      );
                    })}
                  </div>
                </div>
                <div className="muted" style={{ fontSize: 11.5 }}>
                  {t("settingsReducedMotionLabel")} · {t("settingsMotionLabel")}:{" "}
                  {layout.motionMode === "off"
                    ? t("motionOff")
                    : layout.motionMode === "reduced" || layout.reducedMotion
                    ? t("motionReduced")
                    : t("motionFull")}
                </div>
              </div>

              <div className="row" style={{ justifyContent: "flex-end", flexWrap: "wrap" }}>
                <button
                  className="secondary"
                  disabled={benchingFps}
                  onClick={handleRunFpsSelfTest}
                >
                  <Gauge size={14} /> {t("settingsFpsBenchBtn")}
                </button>
              </div>

              {fpsBench && (
                <div className="badge ok" style={{ padding: "8px 12px" }}>
                  {t("settingsFpsResultLabel")}: {fpsBench.fps} FPS (avg{" "}
                  {fpsBench.avgMs} ms, p95 {fpsBench.p95Ms} ms, dropped{" "}
                  {fpsBench.dropped}/60)
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
