import { ProgressRing } from "../ui/Production";
import { AnimatedPresence } from "../ui/AnimatedPresence";
import React, { useEffect, useMemo, useState } from "react";
import {
  Archive,
  CheckSquare,
  Copy,
  Edit3,
  FolderInput,
  FolderOpen,
  FolderPlus,
  PanelLeftClose,
  RotateCcw,
  Search,
  Settings,
  Sparkles,
  Trash2,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { formatBytes } from "../../lib/format";
import { ipc } from "../../lib/ipc";
import type {
  ImportReviewReport,
  Project,
  ProjectDeleteMode,
  ProjectDeletionInspection,
  ProjectTemplateInfo,
} from "../../types";
import { EmptyProjectsIllustration } from "../illustrations/StudioIllustrations";
import { FlatSelect } from "../ui/Select";

interface ProjectSidebarProps {
  lastAgent: ReadonlyMap<string, {status:string; at:number}>;
  agentRuns: Parameters<typeof import("../../lib/agentRuns").updateAgentRuns>[0];
  renders: ReadonlyMap<string, import("../../lib/production").LiveRender>;
  profiles: import("../../types").AgentProfile[];
  projects: Project[];
  activeProjectId: string | null;
  templates: ProjectTemplateInfo[];
  externalNewRequest?: ProjectTemplateInfo | null;
  onClearExternalNew?: () => void;
  externalImportRequest?: boolean;
  onClearExternalImport?: () => void;
  onSelectProject: (project: Project) => void;
  onRefreshProjects: (includeArchived?: boolean) => Promise<void>;
  onOpenSettings: () => void;
  onCollapse: () => void;
}

export const ProjectSidebar: React.FC<ProjectSidebarProps> = React.memo(({
  projects, lastAgent, agentRuns, renders, profiles,
  activeProjectId,
  templates,
  externalNewRequest,
  onClearExternalNew,
  externalImportRequest,
  onClearExternalImport,
  onSelectProject,
  onRefreshProjects,
  onOpenSettings,
  onCollapse,
}) => {
  const { t, lang } = useI18n();
  const vi = lang === "vi";
  const [showJobs, setShowJobs] = useState(false);
  const [jobError, setJobError] = useState("");
  const [busyJobs, setBusyJobs] = useState<Set<string>>(() => new Set());
  const manage = async (id: string, action: () => Promise<unknown>) => {
    setBusyJobs(prev => new Set(prev).add(id));
    setJobError("");
    try {
      if (await action() === false) setJobError(vi ? "Tác vụ đã dừng." : "Job already stopped.");
    } catch (error) {
      setJobError(String((error as {message?:string})?.message ?? error));
    } finally {
      setBusyJobs(prev => { const next = new Set(prev); next.delete(id); return next; });
    }
  };
  const jobs = [...agentRuns.values(), ...[...renders.values()].filter(j => !j.finishedAt)];
  const queued = jobs.filter(j => j.status === "queued").length;
  const runningIds = new Set([...agentRuns.keys(), ...[...renders.values()]
    .filter(job => !job.finishedAt).map(job => job.projectId)]);
  const jobTitle = vi ? "Tác vụ nền" : "Background jobs";
  function activity(p: Project) {
    const render = renders.get(p.id);
    const agent = render && !render.finishedAt ? undefined : agentRuns.get(p.id);
    const last = lastAgent.get(p.id);
    const showLast = !agent && last && (!render || (render.finishedAt && last.at > Date.parse(render.updatedAt)));
    const job = agent ?? (showLast ? last : render);
    if (!job) return null;
    const label = {
      queued: t("statusQueued"), connecting: t("statusConnecting"), reconnecting: t("statusReconnecting"),
      awaiting_permission: t("statusAwaitingPermission"), waiting_tool: t("statusWaitingTool"),
      incomplete: t("statusAgentIncomplete"), source_unchanged: t("statusSourceUnchanged"),
      completed: showLast ? t("statusAgentReplied") : t("statusCompleted"), failed: t("statusFailed"), cancelled: t("statusCancelled")
    }[job.status] ?? (agent ? t("statusRunning") : showLast || render?.finishedAt ? t("statusFailed") : t("statusRendering"));
    const name = agent && profiles.find(a => a.id === p.agentProfileId)?.name;
    return <div className="project-activity" title={agent || showLast ? label : render?.error ?? render?.outputPath ?? label}>
      {!showLast && <ProgressRing status={agent && !["queued","awaiting_permission"].includes(agent.status) ? "running" : job.status} progress={agent ? undefined : render?.progress} />}
      <span className="ellipsis">{name && name + " · "}{label}</span>
    </div>;
  }
  const [search, setSearch] = useState("");
  const [libraryTab, setLibraryTab] = useState<"recent" | "archive" | "removed">("recent");
  const [removedProjects, setRemovedProjects] = useState<Project[]>([]);
  const [removeTarget, setRemoveTarget] = useState<Project | null>(null);
  const [deleteInspection, setDeleteInspection] = useState<ProjectDeletionInspection | null>(null);
  const [deleteMode, setDeleteMode] = useState<ProjectDeleteMode>("remove_library");
  const [authorizeExternalDelete, setAuthorizeExternalDelete] = useState(false);
  const [confirmDeleteName, setConfirmDeleteName] = useState("");
  const [multiSelect, setMultiSelect] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
  const [undoToast, setUndoToast] = useState<{
    ids?: string[];
    trashed?: { project: Project; token: import("../../types").TrashUndoToken; external: boolean };
    label: string;
  } | null>(null);
  const [libraryBusy, setLibraryBusy] = useState(false);
  const [libraryError, setLibraryError] = useState<string | null>(null);
  const showArchived = libraryTab === "archive";
  const showRemoved = libraryTab === "removed";

  useEffect(() => {
    if (!showRemoved) return;
    let current = true;
    void ipc.listRemovedProjects().then((items) => {
      if (current) setRemovedProjects(items);
    }).catch((error) => {
      if (current) setLibraryError(String(error));
    });
    return () => { current = false; };
  }, [showRemoved, projects]);

  useEffect(() => {
    if (!removeTarget) {
      setDeleteInspection(null);
      setDeleteMode("remove_library");
      setAuthorizeExternalDelete(false);
      setConfirmDeleteName("");
      return;
    }
    let current = true;
    setAuthorizeExternalDelete(false);
    setConfirmDeleteName("");
    setDeleteMode("remove_library");
    void ipc.inspectProjectDeletion(removeTarget.id).then((insp) => {
      if (current) setDeleteInspection(insp);
    }).catch((error) => {
      if (current) setLibraryError(String(error));
    });
    return () => { current = false; };
  }, [removeTarget]);

  const changeLibraryVisibility = async (project: Project, removed: boolean) => {
    setLibraryBusy(true);
    setLibraryError(null);
    try {
      await ipc.setProjectLibraryRemoved(project.id, removed);
      setRemoveTarget(null);
      if (removed) setUndoToast({ ids: [project.id], label: `${t("projectRemovedToast")}: ${project.name}` });
      await onRefreshProjects(true);
    } catch (error) {
      setLibraryError(String(error));
    } finally {
      setLibraryBusy(false);
    }
  };

  const handleConfirmDeleteProject = async () => {
    if (!removeTarget) return;
    setLibraryBusy(true);
    setLibraryError(null);
    try {
      const target = removeTarget;
      const isExternal = deleteInspection?.ownership === "external";
      const res = await ipc.deleteProject(
        target.id,
        deleteMode,
        deleteMode === "permanent_delete" ? confirmDeleteName : undefined,
        isExternal ? authorizeExternalDelete : false
      );
      setRemoveTarget(null);
      if (res.mode === "remove_library") {
        setUndoToast({ ids: [target.id], label: `${t("projectRemovedToast")}: ${target.name}` });
      } else if (res.mode === "move_to_trash" && res.trashToken && res.savedProject) {
        setUndoToast({
          trashed: { project: res.savedProject, token: res.trashToken, external: !!isExternal },
          label: `${t("projectTrashedToast")}: ${target.name}`,
        });
      } else if (res.mode === "cleanup_missing") {
        setUndoToast({ label: `${t("projectCleanedToast")}: ${target.name}` });
      }
      setSelectedIds((prev) => {
        const next = new Set(prev);
        next.delete(target.id);
        return next;
      });
      await onRefreshProjects(true);
    } catch (error) {
      setLibraryError(String(error));
    } finally {
      setLibraryBusy(false);
    }
  };

  const handleBatchDelete = async (mode: "remove_library" | "move_to_trash") => {
    const ids = Array.from(selectedIds);
    if (ids.length === 0) return;
    setLibraryBusy(true);
    setLibraryError(null);
    try {
      await ipc.batchDeleteProjects(ids, mode);
      if (mode === "remove_library") {
        setUndoToast({ ids, label: `${t("projectRemovedToast")} (${ids.length})` });
      }
      setSelectedIds(new Set());
      setMultiSelect(false);
      await onRefreshProjects(true);
    } catch (error) {
      setLibraryError(String(error));
    } finally {
      setLibraryBusy(false);
    }
  };

  const handleUndoRemove = async () => {
    if (!undoToast) return;
    const toast = undoToast;
    setUndoToast(null);
    if (toast.trashed) {
      try {
        await ipc.restoreTrashedProject(toast.trashed.project, toast.trashed.token, toast.trashed.external);
      } catch (error) {
        setLibraryError(String(error));
      }
    } else if (toast.ids) {
      for (const id of toast.ids) {
        try {
          await ipc.setProjectLibraryRemoved(id, false);
        } catch (error) {
          setLibraryError(String(error));
        }
      }
    }
    await onRefreshProjects(true);
  };
  const [showNewModal, setShowNewModal] = useState(false);
  const [showImportModal, setShowImportModal] = useState(false);

  const [newName, setNewName] = useState("");
  const [newEngine, setNewEngine] = useState("hyperframes");
  const [newTemplate, setNewTemplate] = useState("blank-hyperframes");
  const [customDir, setCustomDir] = useState("");
  const [busy, setBusy] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);

  const [importPath, setImportPath] = useState("");
  const [importReview, setImportReview] = useState<ImportReviewReport | null>(
    null
  );
  const [importName, setImportName] = useState("");
  const [importEngine, setImportEngine] = useState("hyperframes");
  const [copyOnImport, setCopyOnImport] = useState(true);

  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameText, setRenameText] = useState("");

  useEffect(() => {
    if (externalNewRequest) {
      setNewEngine(externalNewRequest.engineId);
      setNewTemplate(externalNewRequest.id);
      setModalError(null);
      setShowNewModal(true);
      onClearExternalNew?.();
    }
  }, [externalNewRequest, onClearExternalNew]);

  useEffect(() => {
    if (!externalImportRequest) return;
    setModalError(null);
    setShowImportModal(true);
    onClearExternalImport?.();
  }, [externalImportRequest, onClearExternalImport]);

  useEffect(() => {
    if (!showNewModal && !showImportModal) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setShowNewModal(false);
        setShowImportModal(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [showNewModal, showImportModal]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return (showRemoved ? removedProjects : projects).filter((p) => {
      if (!showRemoved && p.archived !== showArchived) return false;
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.engineId.toLowerCase().includes(q) ||
        p.rootPath.toLowerCase().includes(q)
      );
    });
  }, [projects, removedProjects, search, showArchived, showRemoved]);

  const filteredTemplates = useMemo(
    () => templates.filter((tpl) => tpl.engineId === newEngine),
    [templates, newEngine]
  );

  const handleEnginePick = (eng: string) => {
    setNewEngine(eng);
    const first = templates.find((tpl) => tpl.engineId === eng);
    if (first) setNewTemplate(first.id);
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newName.trim()) return;
    setBusy(true);
    setModalError(null);
    try {
      const proj = await ipc.createProject({
        name: newName.trim(),
        engineId: newEngine,
        templateId: newTemplate,
        customParentDir: customDir.trim() || undefined,
      });
      await onRefreshProjects(true);
      onSelectProject(proj);
      setShowNewModal(false);
      setNewName("");
      setCustomDir("");
    } catch (err: unknown) {
      setModalError(err instanceof Error ? err.message : JSON.stringify(err));
    } finally {
      setBusy(false);
    }
  };

  const handleBrowseDir = async (target: "new" | "import") => {
    try {
      const picked = await ipc.pickLocalPaths(true);
      if (picked.length > 0) {
        if (target === "new") setCustomDir(picked[0]);
        else {
          setImportPath(picked[0]);
          setImportReview(null);
        }
      }
    } catch (err: unknown) {
      setModalError(
        err instanceof Error ? err.message : "Enter directory path manually."
      );
    }
  };

  const handleInspectImport = async () => {
    if (!importPath.trim()) return;
    setBusy(true);
    setModalError(null);
    try {
      const rep = await ipc.inspectImportDirectory(importPath.trim());
      setImportReview(rep);
      setImportEngine(rep.detectedEngine);
      const base = rep.path.split("/").filter(Boolean).pop() ?? "Imported";
      if (!importName.trim()) setImportName(base);
    } catch (err: unknown) {
      setModalError(err instanceof Error ? err.message : JSON.stringify(err));
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmImport = async () => {
    if (!importReview) return;
    setBusy(true);
    setModalError(null);
    try {
      const proj = await ipc.importProject({
        sourceDir: importReview.path,
        name: importName.trim() || undefined,
        engineId: importEngine,
        copyIntoWorkspace: copyOnImport,
      });
      await onRefreshProjects(true);
      onSelectProject(proj);
      setShowImportModal(false);
      setImportPath("");
      setImportReview(null);
      setImportName("");
    } catch (err: unknown) {
      setModalError(err instanceof Error ? err.message : JSON.stringify(err));
    } finally {
      setBusy(false);
    }
  };

  const handleRenameSubmit = async (id: string) => {
    if (!renameText.trim()) {
      setRenamingId(null);
      return;
    }
    await ipc.updateProject({ id, name: renameText.trim() });
    setRenamingId(null);
    await onRefreshProjects(true);
  };

  return (
    <aside className="panel panel-sidebar">
      {showJobs && <div className="modal-backdrop" onKeyDown={e => { if (e.key === "Escape") setShowJobs(false); }}>
        <div className="modal-card" role="dialog" aria-modal="true" aria-label={jobTitle}>
          <div className="modal-header">{jobTitle} · {runningIds.size} {vi ? "dự án đang hoạt động" : "active projects"}</div>
          <div className="modal-body">
            {projects.map(p => {
              const render = renders.get(p.id);
              const run = agentRuns.get(p.id);
              if (!run && !render && !lastAgent.has(p.id)) return null;
              return <section key={p.id} className="production-row">
                <button className="secondary ellipsis" onClick={() => {setShowJobs(false);onSelectProject(p);}}>{p.name}</button>
                {activity(p)}
                {run && <button className="secondary" disabled={busyJobs.has(run.runId)}
                  onClick={() => void manage(run.runId, () => ipc.cancelAgentRun(run.runId))}>{t("cancelBtn")} Agent</button>}
                {render && !render.finishedAt && <button className="secondary" disabled={busyJobs.has(render.id)}
                  onClick={() => void manage(render.id, () => ipc.cancelRender(render.id))}>{t("cancelBtn")} Render</button>}
                {render && !run && ["cancelled","failed"].includes(render.status) && p.engineId === render.engineId &&
                  <button className="secondary" disabled={busyJobs.has(render.id)}
                    onClick={() => void manage(render.id, () => ipc.startRender(p.id, render.quality === "final" ? "final" : "draft"))}>
                    {vi ? "Kết xuất lại" : "Retry render"}
                  </button>}
                {render && <details><summary>{vi ? "Nhật ký kết xuất" : "Render logs"}</summary>
                  <pre>{[...render.logs, render.error, render.outputPath].filter(Boolean).join("\n")}</pre>
                </details>}
              </section>;
            })}
            {jobError && <p role="alert">{jobError}</p>}
          </div>
          <div className="modal-footer"><button autoFocus className="secondary" onClick={() => setShowJobs(false)}>{t("closeBtn")}</button></div>
        </div>
      </div>}
      <div className="panel-header">
        <span>{t("projectsTitle")}</span>
        {(jobs.length > 0 || lastAgent.size > 0 || renders.size > 0) &&
          <button type="button" className="icon-btn production-summary" onClick={() => setShowJobs(true)}
            title={jobTitle} aria-label={jobTitle}>
            {jobs.length ? <>{jobs.length - queued} ▶ {queued > 0 && `· ${queued} ⏳`}</> : jobTitle}
          </button>}
        <button
          className="icon-btn"
          title={t("collapseSidebar")}
          aria-label={t("collapseSidebar")}
          onClick={onCollapse}
        >
          <PanelLeftClose size={14} />
        </button>
      </div>

      <div style={{ padding: 10, display: "flex", flexDirection: "column", gap: 8 }}>
        <div className="row project-actions" style={{ gap: 6 }}>
          <button
            className="primary"
            style={{ flex: 1, minHeight: 32, whiteSpace: "nowrap" }}
            onClick={() => {
              setModalError(null);
              setShowNewModal(true);
            }}
          >
            <FolderPlus size={14} />
            <span>{t("newProjectBtn")}</span>
          </button>
          <button
            className="secondary"
            style={{ flex: 1, minHeight: 32, whiteSpace: "nowrap" }}
            onClick={() => {
              setModalError(null);
              setShowImportModal(true);
            }}
          >
            <FolderInput size={14} />
            <span>{t("importProjectBtn")}</span>
          </button>
        </div>

        <div className="row" style={{ gap: 4 }}>
          <div style={{ position: "relative", flex: 1 }}>
            <Search
              size={13}
              style={{
                position: "absolute",
                left: 9,
                top: "50%",
                transform: "translateY(-50%)",
                color: "var(--text-muted)",
              }}
            />
            <input
              type="search"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t("searchProjectsPlaceholder")}
              style={{ width: "100%", paddingLeft: 28 }}
            />
          </div>
          {!showRemoved && (
            <button
              type="button"
              className={`icon-btn ${multiSelect ? "active" : ""}`}
              title={t("multiSelectToggle")}
              aria-label={t("multiSelectToggle")}
              aria-pressed={multiSelect}
              onClick={() => {
                setMultiSelect((v) => !v);
                setSelectedIds(new Set());
              }}
            >
              <CheckSquare size={13} />
            </button>
          )}
        </div>

        <div className="segmented-tabs project-library-tabs" aria-label={t("projectLibraryTabs")}>
          <button
            className={`segmented-tab ${libraryTab === "recent" ? "active" : ""}`}
            aria-pressed={libraryTab === "recent"}
            onClick={() => setLibraryTab("recent")}
          >
            {t("recentTab")} ({projects.filter((p) => !p.archived).length})
          </button>
          <button
            className={`segmented-tab ${showArchived ? "active" : ""}`}
            aria-pressed={showArchived}
            onClick={() => setLibraryTab("archive")}
          >
            {t("archiveTab")} ({projects.filter((p) => p.archived).length})
          </button>
          <button
            className={`segmented-tab ${showRemoved ? "active" : ""}`}
            aria-pressed={showRemoved}
            onClick={() => setLibraryTab("removed")}
          >
            {t("removedProjectsTab")}
          </button>
        </div>
      </div>

      {multiSelect && !showRemoved && filtered.length > 0 && (
        <div className="lifecycle-batch-bar">
          <span>{selectedIds.size} {t("selectedCountLabel")}</span>
          <button
            type="button"
            className="secondary"
            onClick={() =>
              setSelectedIds(
                selectedIds.size === filtered.length
                  ? new Set()
                  : new Set(filtered.map((p) => p.id))
              )
            }
          >
            {t("selectAllBtn")}
          </button>
          <button
            type="button"
            className="secondary"
            disabled={selectedIds.size === 0 || libraryBusy}
            onClick={() => void handleBatchDelete("remove_library")}
          >
            {t("batchRemoveBtn")}
          </button>
          <button
            type="button"
            className="btn-danger"
            disabled={selectedIds.size === 0 || libraryBusy}
            onClick={() => void handleBatchDelete("move_to_trash")}
          >
            {t("batchTrashBtn")}
          </button>
        </div>
      )}

      <div
        style={{
          flex: 1,
          overflowY: "auto",
          padding: "0 8px 8px",
          display: "flex",
          flexDirection: "column",
          gap: 4,
        }}
      >
        {libraryError && !removeTarget && <p role="alert">{libraryError}</p>}
        {filtered.length === 0 ? (
          <div className="empty-state" style={{ marginTop: 12 }}>
            <EmptyProjectsIllustration />
            <div className="empty-state-title">{t("emptyProjectsTitle")}</div>
            <div className="muted" style={{ fontSize: 11.5 }}>
              {showRemoved ? t("emptyRemovedProjects") : showArchived ? t("emptyArchivedDesc") : t("emptyProjectsDesc")}
            </div>
            {libraryTab === "recent" && (
              <button
                className="secondary"
                style={{ marginTop: 4 }}
                onClick={() => {
                  setModalError(null);
                  setShowNewModal(true);
                }}
              >
                <FolderPlus size={13} /> {t("emptyProjectsCta")}
              </button>
            )}
          </div>
        ) : (
          filtered.map((p) => {
            const active = p.id === activeProjectId;
            const checked = selectedIds.has(p.id);
            return (
              <div
                key={p.id}
                className="sidebar-project editorial-item"
                data-selected={active}
                tabIndex={showRemoved ? undefined : 0}
                onKeyDown={(e) => {
                  if (showRemoved || renamingId === p.id) return;
                  if (e.key === "Delete" && !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)) {
                    e.preventDefault();
                    setLibraryError(null);
                    setRemoveTarget(p);
                  }
                }}
                onClick={showRemoved ? undefined : () => {
                  if (multiSelect) {
                    setSelectedIds((prev) => {
                      const next = new Set(prev);
                      if (next.has(p.id)) next.delete(p.id);
                      else next.add(p.id);
                      return next;
                    });
                  } else {
                    onSelectProject(p);
                  }
                }}
                style={{
                  padding: "8px 9px",
                  cursor: showRemoved ? "default" : "pointer",
                  display: "flex",
                  flexDirection: "column",
                  gap: 4,
                }}
              >
                <div className="row" style={{ justifyContent: "space-between", gap: 4 }}>
                  {multiSelect && !showRemoved && (
                    <input
                      type="checkbox"
                      checked={checked}
                      aria-label={p.name}
                      onClick={(e) => e.stopPropagation()}
                      onChange={() => {
                        setSelectedIds((prev) => {
                          const next = new Set(prev);
                          if (next.has(p.id)) next.delete(p.id);
                          else next.add(p.id);
                          return next;
                        });
                      }}
                    />
                  )}
                  {showRemoved ? <span className="sidebar-project-title ellipsis">{p.name}</span> : renamingId === p.id ? (
                    <input
                      type="text"
                      autoFocus
                      value={renameText}
                      onChange={(e) => setRenameText(e.target.value)}
                      onClick={(e) => e.stopPropagation()}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") void handleRenameSubmit(p.id);
                        if (e.key === "Escape") setRenamingId(null);
                      }}
                      onBlur={() => void handleRenameSubmit(p.id)}
                      style={{ width: "100%", padding: "2px 6px" }}
                    />
                  ) : (
                    <button type="button" className="sidebar-project-title ellipsis"
                      aria-current={active ? "true" : undefined}
                      onClick={(event) => {
                        event.stopPropagation();
                        onSelectProject(p);
                      }}>
                      {p.name}
                    </button>
                  )}
                  <span
                    className="muted mono"
                    style={{ fontSize: 10, flexShrink: 0 }}
                  >
                    {p.engineId}
                  </span>
                </div>
                {activity(p)}

                <div
                  className="row"
                  style={{ justifyContent: "space-between", fontSize: 11 }}
                >
                  <span
                    className="muted ellipsis"
                    title={p.rootPath}
                    style={{ maxWidth: 140 }}
                  >
                    {p.rootPath.split("/").slice(-2).join("/")}
                  </span>
                  <div
                    className="row"
                    style={{ gap: 2 }}
                    onClick={(e) => e.stopPropagation()}
                  >
                    {showRemoved ? (
                      <button type="button" className="secondary" disabled={libraryBusy}
                        onClick={() => void changeLibraryVisibility(p, false)}>
                        <RotateCcw size={12} /> {t("restoreAction")}
                      </button>
                    ) : <>
                    <button
                      className="icon-btn"
                      title={t("renameAction")}
                      aria-label={t("renameAction")}
                      onClick={() => {
                        setRenamingId(p.id);
                        setRenameText(p.name);
                      }}
                    >
                      <Edit3 size={12} />
                    </button>
                    <button
                      className="icon-btn"
                      title={t("duplicateAction")}
                      aria-label={t("duplicateAction")}
                      onClick={async () => {
                        const dup = await ipc.duplicateProject(p.id);
                        await onRefreshProjects(true);
                        onSelectProject(dup);
                      }}
                    >
                      <Copy size={12} />
                    </button>
                    <button
                      className="icon-btn"
                      title={p.archived ? t("restoreAction") : t("archiveAction")}
                      aria-label={p.archived ? t("restoreAction") : t("archiveAction")}
                      onClick={async () => {
                        await ipc.updateProject({ id: p.id, archived: !p.archived });
                        await onRefreshProjects(true);
                      }}
                    >
                      {p.archived ? (
                        <RotateCcw size={12} />
                      ) : (
                        <Archive size={12} />
                      )}
                    </button>
                    <button
                      type="button"
                      className="icon-btn"
                      title={t("openProjectFolder")}
                      aria-label={t("openProjectFolder")}
                      onClick={() => void ipc.revealInFileManager(p.id, p.rootPath).catch(() => {})}
                    >
                      <FolderOpen size={12} />
                    </button>
                    <button
                      type="button"
                      className="icon-btn icon-btn-danger"
                      title={t("deleteProjectTitle")}
                      aria-label={t("deleteProjectTitle")}
                      disabled={libraryBusy}
                      onClick={() => {
                        setLibraryError(null);
                        setRemoveTarget(p);
                      }}
                    >
                      <Trash2 size={12} />
                    </button>
                    </>}
                  </div>
                </div>
              </div>
            );
          })
        )}
      </div>

      {undoToast && (
        <div className="lifecycle-toast" role="status">
          <span className="ellipsis">{undoToast.label}</span>
          {(undoToast.ids || undoToast.trashed) && (
            <button type="button" className="secondary" onClick={() => void handleUndoRemove()}>
              <RotateCcw size={11} /> {t("undoAction")}
            </button>
          )}
        </div>
      )}

      <div
        style={{
          padding: 8,
          borderTop: "1px solid var(--border)",
        }}
      >
        <button
          className="secondary"
          style={{ width: "100%" }}
          onClick={onOpenSettings}
        >
          <Settings size={14} />
          <span>{t("settingsBtn")}</span>
        </button>
      </div>

      {removeTarget && (() => {
        const isExternal = deleteInspection?.ownership === "external";
        const isMissing = deleteInspection?.directoryStatus === "missing";
        const needsExtAuth = !!isExternal && deleteInspection?.directoryStatus === "present" && !authorizeExternalDelete;
        const activeList = [
          deleteInspection?.activeAgent && t("deleteActiveAgentLabel"),
          deleteInspection?.activeRender && t("deleteActiveRenderLabel"),
          deleteInspection?.activeTts && t("deleteActiveTtsLabel"),
        ].filter(Boolean) as string[];
        const trashAllowed = !!deleteInspection?.canMoveToTrash && !needsExtAuth;
        const permAllowed = !!deleteInspection?.canPermanentDelete && !needsExtAuth;
        const trashReason = !deleteInspection?.canMoveToTrash
          ? deleteInspection?.trashDisabledReason
          : needsExtAuth
            ? t("deleteExternalAuthRequired")
            : null;
        const permReason = !deleteInspection?.canPermanentDelete
          ? deleteInspection?.permanentDeleteDisabledReason
          : needsExtAuth
            ? t("deleteExternalAuthRequired")
            : null;
        const statusBadge =
          deleteInspection?.directoryStatus === "missing"
            ? t("deleteMissingBadge")
            : deleteInspection?.directoryStatus === "symlink"
              ? t("deleteSymlinkBadge")
              : deleteInspection?.directoryStatus === "inaccessible" || deleteInspection?.directoryStatus === "not_directory"
                ? t("deleteInaccessibleBadge")
                : null;
        return (
        <div className="modal-backdrop" onKeyDown={(event) => {
          if (event.key === "Escape" && !libraryBusy) setRemoveTarget(null);
        }}>
          <div className="modal-card" style={{ maxWidth: 520 }} role="dialog" aria-modal="true" aria-labelledby="remove-project-title">
            <div className="modal-header" id="remove-project-title">
              <span>{t("deleteProjectTitle")}</span>
              <div className="row" style={{ gap: 4 }}>
                <span className={`badge ${deleteInspection?.ownership === "managed" ? "info" : "warn"}`}>
                  {deleteInspection ? (deleteInspection.ownership === "managed" ? t("deleteManagedBadge") : t("deleteExternalBadge")) : "…"}
                </span>
                {statusBadge && <span className="badge warn">{statusBadge}</span>}
              </div>
            </div>
            <div className="modal-body" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <div>
                <strong>{removeTarget.name}</strong>
                <div className="muted mono" style={{ fontSize: 11, wordBreak: "break-all" }}>{removeTarget.rootPath}</div>
              </div>
              {deleteInspection && (
                <div className="delete-info-grid">
                  <span>{t("deleteFilesCountLabel")}: <strong>{isMissing ? "—" : deleteInspection.fileCount}</strong></span>
                  <span>{t("deleteDiskUsageLabel")}: <strong>{isMissing ? t("deleteMissingBadge") : formatBytes(deleteInspection.actualDiskBytes)}</strong></span>
                  <span>{t("deleteReclaimableLabel")}: <strong>{formatBytes(deleteInspection.reclaimableBytes)}</strong></span>
                  <span>{t("deleteSnapshotsLabel")}: <strong>{formatBytes(deleteInspection.snapshotBytes)}</strong></span>
                </div>
              )}
              {activeList.length > 0 && (
                <div className="badge err" role="alert">
                  {t("deleteActiveJobBlocked")} {activeList.join(", ")}
                </div>
              )}
              {isMissing && (
                <div className="delete-external-warning" role="status">
                  {t("deleteMissingNotice")}
                </div>
              )}
              {deleteInspection && deleteInspection.sharedReferences.length > 0 && (
                <div className="delete-external-warning" role="alert">
                  <strong>{t("deleteSharedRefWarning")} ({deleteInspection.sharedReferences.length})</strong>
                  <ul className="delete-deps-list">
                    {deleteInspection.sharedReferences.slice(0, 6).map((ref) => (
                      <li key={ref}>{ref}</li>
                    ))}
                  </ul>
                </div>
              )}
              {deleteInspection && isExternal && deleteInspection.directoryStatus === "present" && (
                <div className="delete-external-warning" role="note">
                  <span>{t("deleteExternalProjectNote")}</span>
                  {(deleteInspection.canMoveToTrash || deleteInspection.canPermanentDelete) && (
                    <label className="row" style={{ gap: 6, cursor: "pointer", fontWeight: 600 }}>
                      <input
                        type="checkbox"
                        checked={authorizeExternalDelete}
                        onChange={(e) => {
                          const checked = e.target.checked;
                          setAuthorizeExternalDelete(checked);
                          if (!checked && (deleteMode === "move_to_trash" || deleteMode === "permanent_delete")) {
                            setDeleteMode("remove_library");
                          }
                        }}
                      />
                      <span>{t("deleteExternalAuthorizeLabel")}</span>
                    </label>
                  )}
                </div>
              )}

              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <label className="delete-mode-option" data-selected={deleteMode === "remove_library"}>
                  <input
                    type="radio"
                    name="project-delete-mode"
                    checked={deleteMode === "remove_library"}
                    onChange={() => setDeleteMode("remove_library")}
                  />
                  <div>
                    <strong>{t("removeProjectFromLibrary")}</strong>
                    <div className="muted" style={{ fontSize: 11 }}>{t("removeProjectLibraryHelp")}</div>
                  </div>
                </label>

                {isMissing && (
                  <label
                    className="delete-mode-option"
                    data-selected={deleteMode === "cleanup_missing"}
                    data-disabled={!deleteInspection?.canCleanupMissingMetadata}
                  >
                    <input
                      type="radio"
                      name="project-delete-mode"
                      disabled={!deleteInspection?.canCleanupMissingMetadata}
                      checked={deleteMode === "cleanup_missing"}
                      onChange={() => setDeleteMode("cleanup_missing")}
                    />
                    <div>
                      <strong>{t("deleteModeCleanupMissing")}</strong>
                      <div className="muted" style={{ fontSize: 11 }}>{t("deleteModeCleanupMissingHelp")}</div>
                    </div>
                  </label>
                )}

                <label
                  className="delete-mode-option"
                  data-selected={deleteMode === "move_to_trash"}
                  data-disabled={!trashAllowed}
                >
                  <input
                    type="radio"
                    name="project-delete-mode"
                    disabled={!trashAllowed}
                    checked={deleteMode === "move_to_trash"}
                    onChange={() => setDeleteMode("move_to_trash")}
                  />
                  <div>
                    <strong>{t("deleteModeTrash")}</strong>
                    <div className="muted" style={{ fontSize: 11 }}>{t("deleteModeTrashHelp")}</div>
                    {!trashAllowed && trashReason && (
                      <div className="delete-disabled-reason">{trashReason}</div>
                    )}
                  </div>
                </label>

                <label
                  className="delete-mode-option"
                  data-selected={deleteMode === "permanent_delete"}
                  data-disabled={!permAllowed}
                >
                  <input
                    type="radio"
                    name="project-delete-mode"
                    disabled={!permAllowed}
                    checked={deleteMode === "permanent_delete"}
                    onChange={() => setDeleteMode("permanent_delete")}
                  />
                  <div>
                    <strong>{t("deleteModePermanent")}</strong>
                    <div className="muted" style={{ fontSize: 11 }}>{t("deleteModePermanentHelp")}</div>
                    {!permAllowed && permReason && (
                      <div className="delete-disabled-reason">{permReason}</div>
                    )}
                  </div>
                </label>
              </div>

              {deleteMode === "permanent_delete" && (
                <div className="field">
                  <label style={{ fontSize: 11.5 }}>{t("deleteTypeNameLabel")}</label>
                  <input
                    type="text"
                    value={confirmDeleteName}
                    onChange={(e) => setConfirmDeleteName(e.target.value)}
                    placeholder={removeTarget.name}
                  />
                </div>
              )}

              {libraryError && <p role="alert" style={{ color: "var(--coral-text, #d94343)", fontSize: 11.5 }}>{libraryError}</p>}
            </div>
            <div className="modal-footer">
              <button autoFocus type="button" disabled={libraryBusy} onClick={() => setRemoveTarget(null)}>{t("cancelBtn")}</button>
              <button
                type="button"
                className={deleteMode === "remove_library" ? "secondary" : "btn-danger"}
                disabled={
                  libraryBusy ||
                  !deleteInspection ||
                  activeList.length > 0 ||
                  (deleteMode === "cleanup_missing" && !deleteInspection.canCleanupMissingMetadata) ||
                  (deleteMode === "move_to_trash" && !trashAllowed) ||
                  (deleteMode === "permanent_delete" &&
                    (!permAllowed || confirmDeleteName.trim() !== removeTarget.name.trim()))
                }
                onClick={() => void handleConfirmDeleteProject()}
              >
                {deleteMode === "remove_library"
                  ? t("removeProjectFromLibrary")
                  : deleteMode === "cleanup_missing"
                    ? t("deleteModeCleanupMissing")
                    : deleteMode === "move_to_trash"
                      ? t("deleteModeTrash")
                      : t("deleteModePermanent")}
              </button>
            </div>
          </div>
        </div>
        );
      })()}

      <AnimatedPresence open={showNewModal}>
        <div className="modal-backdrop" onClick={() => setShowNewModal(false)}>
          <form
            className="modal-card"
            style={{ maxWidth: 560 }}
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleCreate}
          >
            <div className="modal-header">
              <span className="row">
                <Sparkles size={15} color="var(--accent)" /> {t("newProjectModalTitle")}
              </span>
              <button type="button" onClick={() => setShowNewModal(false)}>
                {t("closeBtn")}
              </button>
            </div>
            <div className="modal-body">
              {modalError && <div className="badge err">{modalError}</div>}
              <div className="field">
                <label>{t("projectNameLabel")}</label>
                <input
                  type="text"
                  required
                  autoFocus
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  placeholder={t("projectNamePlaceholder")}
                />
              </div>
              <div className="field">
                <label>{t("videoEngineLabel")}</label>
                <FlatSelect
                  value={newEngine}
                  onChange={handleEnginePick}
                  options={[
                    { value: "hyperframes", label: "HyperFrames (HTML / CSS / GSAP / Three.js)" },
                    { value: "raea", label: "RAEA (React / TSX GPU Engine)" },
                    { value: "remotion", label: "Remotion (React / TSX)" },
                  ]}
                />
              </div>
              <div className="field">
                <label>{t("templateLabel")}</label>
                <div
                  style={{
                    display: "grid",
                    gridTemplateColumns: "1fr 1fr",
                    gap: 8,
                  }}
                >
                  {filteredTemplates.map((tpl) => {
                    const sel = newTemplate === tpl.id;
                    return (
                      <div
                        key={tpl.id}
                        onClick={() => setNewTemplate(tpl.id)}
                        style={{
                          padding: 10,
                          borderRadius: 12,
                          cursor: "pointer",
                          background: sel ? "var(--item-selected)" : "var(--bg-elevated)",
                          color: "var(--text-primary)",
                          border: "2px solid var(--editorial-outline)",
                          boxShadow: sel ? "3px 3px 0 var(--shadow-ink)" : "2px 2px 0 var(--shadow-ink)",
                          transition: "translate 160ms cubic-bezier(0.2,0.8,0.2,1), box-shadow 160ms cubic-bezier(0.2,0.8,0.2,1)",
                        }}
                      >
                        <div className="row" style={{ justifyContent: "space-between" }}>
                          <strong style={{ fontSize: 12 }}>{tpl.name}</strong>
                          <span className="badge mono" style={{ fontSize: 10 }}>
                            {tpl.aspect}
                          </span>
                        </div>
                        <div className="muted" style={{ fontSize: 11, marginTop: 3 }}>
                          {tpl.description}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
              <div className="field">
                <label>{t("parentDirLabel")}</label>
                <div className="row">
                  <input
                    type="text"
                    value={customDir}
                    onChange={(e) => setCustomDir(e.target.value)}
                    placeholder={t("parentDirPlaceholder")}
                    style={{ flex: 1 }}
                  />
                  <button
                    type="button"
                    className="secondary"
                    onClick={() => void handleBrowseDir("new")}
                  >
                    <FolderOpen size={14} /> {t("browseBtn")}
                  </button>
                </div>
              </div>
            </div>
            <div className="modal-footer">
              <button
                type="button"
                className="secondary"
                onClick={() => setShowNewModal(false)}
              >
                {t("cancelBtn")}
              </button>
              <button type="submit" className="primary" disabled={busy}>
                {busy ? t("creatingBtn") : t("createInitBtn")}
              </button>
            </div>
          </form>
        </div>
      </AnimatedPresence>

      <AnimatedPresence open={showImportModal}>
        <div
          className="modal-backdrop"
          onClick={() => setShowImportModal(false)}
        >
          <div
            className="modal-card"
            style={{ maxWidth: 560 }}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-header">
              <span>{t("importModalTitle")}</span>
              <button onClick={() => setShowImportModal(false)}>
                {t("closeBtn")}
              </button>
            </div>
            <div className="modal-body">
              {modalError && <div className="badge err">{modalError}</div>}
              <div className="field">
                <label>{t("projectDirPathLabel")}</label>
                <div className="row">
                  <input
                    type="text"
                    autoFocus
                    value={importPath}
                    onChange={(e) => {
                      setImportPath(e.target.value);
                      setImportReview(null);
                    }}
                    placeholder="/path/to/existing/video-project"
                    style={{ flex: 1 }}
                  />
                  <button
                    type="button"
                    className="secondary"
                    onClick={() => void handleBrowseDir("import")}
                  >
                    <FolderOpen size={14} /> {t("browseBtn")}
                  </button>
                  <button
                    type="button"
                    className="primary"
                    disabled={busy || !importPath.trim()}
                    onClick={() => void handleInspectImport()}
                  >
                    {t("reviewDirBtn")}
                  </button>
                </div>
              </div>

              {importReview && (
                <div className="bento-card" style={{ padding: 12 }}>
                  <div className="row" style={{ justifyContent: "space-between" }}>
                    <strong>{t("dirInspectionTitle")}</strong>
                    <span className="badge info">
                      {t("detectedLabel")}: {importReview.detectedEngine}
                    </span>
                  </div>
                  <div className="muted">
                    {t("filesCountLabel")}: {importReview.fileCount} |{" "}
                    {t("htmlEntryLabel")}:{" "}
                    {importReview.hasIndexHtml ? t("yesLabel") : t("noLabel")} |{" "}
                    {t("raeaFilesLabel")}:{" "}
                    {importReview.hasRaeaFiles ? t("yesLabel") : t("noLabel")} |{" "}
                    {t("mediaCountLabel")}: {importReview.mediaFiles.length}
                  </div>
                  {importReview.hasLegacyFramebridgeMeta && (
                    <div className="badge warn">{t("legacyWarning")}</div>
                  )}
                  <div className="muted">{importReview.notes}</div>

                  <div className="field">
                    <label>{t("projectNameInStudioLabel")}</label>
                    <input
                      type="text"
                      value={importName}
                      onChange={(e) => setImportName(e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label>{t("engineAdapterLabel")}</label>
                    <FlatSelect
                      value={importEngine}
                      onChange={setImportEngine}
                      options={[
                        { value: "hyperframes", label: "HyperFrames" },
                        { value: "raea", label: "RAEA" },
                        { value: "remotion", label: "Remotion" },
                      ]}
                    />
                  </div>
                  <label className="row" style={{ cursor: "pointer" }}>
                    <input
                      type="checkbox"
                      checked={copyOnImport}
                      onChange={(e) => setCopyOnImport(e.target.checked)}
                    />
                    <span>{t("copyWorkspaceLabel")}</span>
                  </label>
                </div>
              )}
            </div>
            <div className="modal-footer">
              <button
                className="secondary"
                onClick={() => setShowImportModal(false)}
              >
                {t("cancelBtn")}
              </button>
              <button
                className="primary"
                disabled={!importReview || busy}
                onClick={() => void handleConfirmImport()}
              >
                {busy ? t("importingBtn") : t("confirmImportBtn")}
              </button>
            </div>
          </div>
        </div>
      </AnimatedPresence>
    </aside>
  );
});
