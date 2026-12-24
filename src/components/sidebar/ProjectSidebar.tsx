import { AnimatedPresence } from "../ui/AnimatedPresence";
import React, { useEffect, useMemo, useState } from "react";
import {
  Archive,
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
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { ipc } from "../../lib/ipc";
import type {
  ImportReviewReport,
  Project,
  ProjectTemplateInfo,
} from "../../types";
import { EmptyProjectsIllustration } from "../illustrations/StudioIllustrations";
import { FlatSelect } from "../ui/Select";

interface ProjectSidebarProps {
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
  projects,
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
  const { t } = useI18n();
  const [search, setSearch] = useState("");
  const [showArchived, setShowArchived] = useState(false);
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
    return projects.filter((p) => {
      if (!showArchived && p.archived) return false;
      if (showArchived && !p.archived) return false;
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.engineId.toLowerCase().includes(q) ||
        p.rootPath.toLowerCase().includes(q)
      );
    });
  }, [projects, search, showArchived]);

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
      <div className="panel-header">
        <span>{t("projectsTitle")}</span>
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
        <div className="row" style={{ gap: 6 }}>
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

        <div style={{ position: "relative" }}>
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

        <div className="segmented-tabs" style={{ width: "100%" }}>
          <button
            className={`segmented-tab ${!showArchived ? "active" : ""}`}
            style={{ flex: 1, justifyContent: "center" }}
            onClick={() => setShowArchived(false)}
          >
            {t("recentTab")} ({projects.filter((p) => !p.archived).length})
          </button>
          <button
            className={`segmented-tab ${showArchived ? "active" : ""}`}
            style={{ flex: 1, justifyContent: "center" }}
            onClick={() => setShowArchived(true)}
          >
            {t("archiveTab")} ({projects.filter((p) => p.archived).length})
          </button>
        </div>
      </div>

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
        {filtered.length === 0 ? (
          <div className="empty-state" style={{ marginTop: 12 }}>
            <EmptyProjectsIllustration />
            <div className="empty-state-title">{t("emptyProjectsTitle")}</div>
            <div className="muted" style={{ fontSize: 11.5 }}>
              {showArchived ? t("emptyArchivedDesc") : t("emptyProjectsDesc")}
            </div>
            {!showArchived && (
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
            return (
              <div
                key={p.id}
                className="sidebar-project editorial-item"
                data-selected={active}
                onClick={() => onSelectProject(p)}
                style={{
                  padding: "8px 9px",
                  cursor: "pointer",
                  display: "flex",
                  flexDirection: "column",
                  gap: 4,
                }}
              >
                <div className="row" style={{ justifyContent: "space-between" }}>
                  {renamingId === p.id ? (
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
                  </div>
                </div>
              </div>
            );
          })
        )}
      </div>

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
                          background: sel ? "var(--video)" : "var(--bg-elevated)",
                          color: sel ? "#171717" : "var(--text-primary)",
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
