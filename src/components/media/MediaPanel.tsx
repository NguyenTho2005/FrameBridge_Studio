import { useMediaStreamUrl } from "../../hooks/useMediaStreamUrl";
import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  CheckSquare,
  Clapperboard,
  FileCode2,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Music,
  Paperclip,
  PanelRightClose,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Trash2,
  Video,
} from "lucide-react";
import { useVirtualList } from "../../hooks/useVirtualList";
import { useI18n } from "../../i18n/I18nContext";
import { formatBytes } from "../../lib/format";
import { fbmediaUrl, ipc } from "../../lib/ipc";
import type {
  MediaTrashUndoToken,
  ProjectMediaItem,
  ProjectMediaLifecycleReport,
} from "../../types";
import { EmptyMediaIllustration } from "../illustrations/StudioIllustrations";

interface MediaPanelProps {
  projectId: string | null;
  items: ProjectMediaItem[];
  previewVideoPath: string | null;
  onImportFiles: (paths: string[]) => Promise<void>;
  onMediaChanged?: (deletedPaths?: string[]) => Promise<void>;
  onSelectVideoForPreview: (absPath: string) => void;
  onAttachToAgent: (absPath: string) => void;
  onOpenInVideoEditor?: (absPath: string) => void;
  onCollapse: () => void;
}

type CategoryFilter =
  | "all"
  | "video"
  | "image"
  | "audio"
  | "output"
  | "source"
  | "unused"
  | "duplicates"
  | "missing";
const ITEM_HEIGHT = 56;

export const MediaPanel: React.FC<MediaPanelProps> = React.memo(({
  projectId,
  items,
  previewVideoPath,
  onImportFiles,
  onMediaChanged,
  onSelectVideoForPreview,
  onAttachToAgent,
  onOpenInVideoEditor,
  onCollapse,
}) => {
  const { t } = useI18n();
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [previewItem, setPreviewItem] = useState<ProjectMediaItem | null>(null);
  const { url: audioUrl, unavailable: audioUnavailable } = useMediaStreamUrl(previewItem?.category === "audio" ? previewItem.absPath : null);
  const [manualImportPath, setManualImportPath] = useState("");
  const [showManualImport, setShowManualImport] = useState(false);
  const [dragActive, setDragActive] = useState(false);
  const [lifecycle, setLifecycle] = useState<ProjectMediaLifecycleReport | null>(null);
  const [multiSelect, setMultiSelect] = useState(false);
  const [selectedRels, setSelectedRels] = useState<Set<string>>(() => new Set());
  const [deleteTargets, setDeleteTargets] = useState<ProjectMediaItem[] | null>(null);
  const [deleteMode, setDeleteMode] = useState<"remove_library" | "move_to_trash" | "permanent_delete">("remove_library");
  const [allowExternalMediaDelete, setAllowExternalMediaDelete] = useState(false);
  const [forceReferenced, setForceReferenced] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [undoToast, setUndoToast] = useState<{ label: string; tokens: MediaTrashUndoToken[] } | null>(null);
  const viewportRef = useRef<HTMLDivElement>(null);

  const refreshLifecycle = useCallback(async () => {
    if (!projectId) {
      setLifecycle(null);
      return;
    }
    try {
      const rep = await ipc.inspectProjectMediaLifecycle(projectId);
      setLifecycle(rep);
    } catch {
      setLifecycle(null);
    }
  }, [projectId]);

  useEffect(() => {
    void refreshLifecycle();
    setSelectedRels(new Set());
  }, [refreshLifecycle, items.length]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return items.filter((item) => {
      const usage = lifecycle?.items[item.relPath];
      if (category === "unused") {
        if (!usage?.isUnused) return false;
      } else if (category === "duplicates") {
        if (!usage?.duplicateGroup) return false;
      } else if (category === "missing") {
        return false;
      } else if (category !== "all" && item.category !== category) {
        return false;
      }
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.relPath.toLowerCase().includes(q)
      );
    });
  }, [items, search, category, lifecycle]);

  const missingAssets = lifecycle?.missingAssets ?? [];
  const virt = useVirtualList(filtered, ITEM_HEIGHT, 520, 6);

  const handleConfirmDelete = async () => {
    if (!projectId || !deleteTargets?.length) return;
    setBusy(true);
    setActionError(null);
    try {
      const rels = deleteTargets.map((i) => i.relPath);
      const absDeleted = deleteMode === "remove_library" ? [] : deleteTargets.map((i) => i.absPath);
      const res = await ipc.deleteProjectMedia(
        projectId,
        rels,
        deleteMode,
        forceReferenced,
        lifecycle?.projectIsManaged === false ? allowExternalMediaDelete : false
      );
      if (previewItem && rels.includes(previewItem.relPath) && deleteMode !== "remove_library") {
        setPreviewItem(null);
      }
      if (deleteMode !== "permanent_delete" && res.undoTokens.length > 0) {
        setUndoToast({
          label: `${deleteMode === "move_to_trash" ? t("mediaMovedToTrashToast") : t("mediaRemovedLibraryToast")} (${res.deletedRelPaths.length})`,
          tokens: res.undoTokens,
        });
      }
      setDeleteTargets(null);
      setAllowExternalMediaDelete(false);
      setForceReferenced(false);
      setSelectedRels(new Set());
      setMultiSelect(false);
      await onMediaChanged?.(absDeleted);
      await refreshLifecycle();
    } catch (error) {
      setActionError(String(error));
    } finally {
      setBusy(false);
    }
  };

  const handleUndo = async () => {
    if (!projectId || !undoToast) return;
    const tokens = undoToast.tokens;
    setUndoToast(null);
    setActionError(null);
    try {
      await ipc.restoreProjectMedia(projectId, tokens);
      await onMediaChanged?.();
      await refreshLifecycle();
    } catch (error) {
      setActionError(String(error));
    }
  };

  const handleReplace = async (item: ProjectMediaItem) => {
    if (!projectId) return;
    setActionError(null);
    try {
      const picked = await ipc.pickLocalPaths(false);
      if (!picked[0]) return;
      await ipc.replaceProjectMedia(projectId, item.relPath, picked[0]);
      await onMediaChanged?.();
      await refreshLifecycle();
    } catch (error) {
      setActionError(String(error));
    }
  };

  const handleRelinkMissing = async (assetId: string) => {
    if (!projectId) return;
    setActionError(null);
    try {
      const picked = await ipc.pickLocalPaths(false);
      if (!picked[0]) return;
      await ipc.relinkMissingProjectMedia(projectId, assetId, picked[0]);
      await onMediaChanged?.();
      await refreshLifecycle();
    } catch (error) {
      setActionError(String(error));
    }
  };

  const handleRemoveMissing = async (assetIds: string[]) => {
    if (!projectId || !assetIds.length) return;
    setActionError(null);
    try {
      await ipc.removeMissingProjectMedia(projectId, assetIds);
      await refreshLifecycle();
    } catch (error) {
      setActionError(String(error));
    }
  };

  const handleImportClick = async () => {
    if (!projectId) return;
    try {
      const paths = await ipc.pickLocalPaths(false);
      if (paths.length > 0) {
        await onImportFiles(paths);
      }
    } catch {
      setShowManualImport(true);
    }
  };

  const selectAsset = (item: ProjectMediaItem) => {
    if (item.category === "output" || item.category === "video") {
      onSelectVideoForPreview(item.absPath);
    } else {
      setPreviewItem(item);
    }
  };

  const iconForCategory = (cat: ProjectMediaItem["category"]) => {
    switch (cat) {
      case "output":
        return <Film size={14} color="var(--accent)" />;
      case "video":
        return <Video size={14} color="var(--wisteria)" />;
      case "image":
        return <ImageIcon size={14} color="var(--ochre)" />;
      case "audio":
        return <Music size={14} color="var(--sage)" />;
      default:
        return <FileCode2 size={14} color="var(--text-secondary)" />;
    }
  };

  return (
    <aside
      className="panel panel-media"
      data-drag-active={dragActive}
      onDragOver={(e) => {
        if (!projectId) return;
        e.preventDefault();
        setDragActive(true);
      }}
      onDragLeave={(event) => {
        if (!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))) {
          setDragActive(false);
        }
      }}
      onDrop={(e) => {
        e.preventDefault();
        setDragActive(false);
      }}
    >
      <div className="panel-header">
        <span>{t("mediaPanelTitle")}</span>
        <button
          className="icon-btn"
          title={t("collapseMediaTip")}
          aria-label={t("collapseMediaTip")}
          onClick={onCollapse}
        >
          <PanelRightClose size={14} />
        </button>
      </div>

      <div style={{ padding: 10, display: "flex", flexDirection: "column", gap: 8 }}>
        <button
          className="primary"
          disabled={!projectId}
          style={{ width: "100%" }}
          onClick={() => void handleImportClick()}
        >
          <Plus size={14} /> {t("importAssetsBtn")}
        </button>

        {showManualImport && (
          <div className="row">
            <input
              type="text"
              value={manualImportPath}
              onChange={(e) => setManualImportPath(e.target.value)}
              placeholder="/path/to/media.mp4"
              style={{ flex: 1 }}
            />
            <button
              className="secondary"
              onClick={async () => {
                if (manualImportPath.trim()) {
                  await onImportFiles([manualImportPath.trim()]);
                  setManualImportPath("");
                  setShowManualImport(false);
                }
              }}
            >
              Add
            </button>
          </div>
        )}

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
              placeholder={t("filterAssetsPlaceholder")}
              style={{ width: "100%", paddingLeft: 28 }}
            />
          </div>
          <button
            type="button"
            className={`icon-btn ${multiSelect ? "active" : ""}`}
            title={t("multiSelectToggle")}
            aria-label={t("multiSelectToggle")}
            aria-pressed={multiSelect}
            onClick={() => {
              setMultiSelect((v) => !v);
              setSelectedRels(new Set());
            }}
          >
            <CheckSquare size={13} />
          </button>
        </div>

        <div className="row" style={{ flexWrap: "wrap", gap: 3 }}>
          {(
            [
              ["all", t("catAll")],
              ["output", t("catOutput")],
              ["video", t("catVideo")],
              ["image", t("catImage")],
              ["audio", t("catAudio")],
              ["source", t("catSource")],
              ["unused", `${t("mediaFilterUnused")}${lifecycle?.unusedRelPaths.length ? ` (${lifecycle.unusedRelPaths.length})` : ""}`],
              ["duplicates", `${t("mediaFilterDuplicates")}${lifecycle?.duplicateGroups.length ? ` (${lifecycle.duplicateGroups.length})` : ""}`],
              ["missing", `${t("mediaFilterMissing")}${missingAssets.length ? ` (${missingAssets.length})` : ""}`],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              className={`filter-chip ${category === key ? "active" : ""}`}
              onClick={() => setCategory(key)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {actionError && !deleteTargets && <p role="alert" style={{ padding: "0 10px", fontSize: 11, color: "var(--coral-text, #d94343)" }}>{actionError}</p>}

      {multiSelect && filtered.length > 0 && (
        <div className="lifecycle-batch-bar">
          <span>{selectedRels.size} {t("selectedCountLabel")}</span>
          <button
            type="button"
            className="secondary"
            onClick={() =>
              setSelectedRels(
                selectedRels.size === filtered.length
                  ? new Set()
                  : new Set(filtered.map((i) => i.relPath))
              )
            }
          >
            {t("selectAllBtn")}
          </button>
          <button
            type="button"
            className="btn-danger"
            disabled={selectedRels.size === 0 || busy}
            onClick={() => {
              const list = items.filter((i) => selectedRels.has(i.relPath));
              if (list.length > 0) {
                setDeleteMode(lifecycle?.projectIsManaged === false ? "remove_library" : "move_to_trash");
                setAllowExternalMediaDelete(false);
                setForceReferenced(false);
                setActionError(null);
                setDeleteTargets(list);
              }
            }}
          >
            <Trash2 size={11} /> {t("batchTrashBtn")}
          </button>
        </div>
      )}

      {/* Virtualized Asset List */}
      <div
        ref={viewportRef}
        onScroll={virt.onScroll}
        style={{ flex: 1, overflowY: "auto", padding: "0 8px 8px" }}
      >
        {category === "missing" ? (
          missingAssets.length === 0 ? (
            <div className="empty-state" style={{ marginTop: 12 }}>
              <div className="muted" style={{ fontSize: 11.5 }}>{t("emptyMediaDesc")}</div>
            </div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
              <div className="row" style={{ justifyContent: "space-between", padding: "2px 4px" }}>
                <strong style={{ fontSize: 11 }}>{t("mediaMissingSection")} ({missingAssets.length})</strong>
                <button
                  type="button"
                  className="btn-danger"
                  style={{ fontSize: 10, padding: "2px 6px", minHeight: 22 }}
                  onClick={() => void handleRemoveMissing(missingAssets.map((a) => a.id))}
                >
                  {t("mediaRemoveMissingBtn")}
                </button>
              </div>
              {missingAssets.map((rec) => (
                <div key={rec.id} className="editorial-item media-item" style={{ padding: "6px 8px", display: "flex", flexDirection: "column", gap: 4 }}>
                  <div className="row" style={{ justifyContent: "space-between", gap: 6 }}>
                    <span className="ellipsis" style={{ fontSize: 11.5, fontWeight: 700 }}>{rec.originalFilename}</span>
                    <span className="media-badge-ref missing">{t("mediaFilterMissing")}</span>
                  </div>
                  <div className="muted ellipsis" style={{ fontSize: 10 }}>{rec.relativePath}</div>
                  <div className="row" style={{ gap: 4 }}>
                    <button type="button" className="secondary" style={{ fontSize: 10, minHeight: 22, padding: "2px 6px" }} onClick={() => void handleRelinkMissing(rec.id)}>
                      {t("mediaRelinkAction")}
                    </button>
                    <button type="button" className="icon-btn icon-btn-danger" title={t("mediaRemoveMissingBtn")} aria-label={t("mediaRemoveMissingBtn")} onClick={() => void handleRemoveMissing([rec.id])}>
                      <Trash2 size={11} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )
        ) : filtered.length === 0 ? (
          <div className="empty-state" style={{ marginTop: 12 }}>
            <EmptyMediaIllustration />
            <div className="empty-state-title">{t("emptyMediaTitle")}</div>
            <div className="muted" style={{ fontSize: 11.5 }}>
              {t("emptyMediaDesc")}
            </div>
            {projectId && (
              <button
                className="secondary"
                style={{ marginTop: 4 }}
                onClick={() => void handleImportClick()}
              >
                <Plus size={13} /> {t("emptyMediaCta")}
              </button>
            )}
          </div>
        ) : (
          <div style={{ height: virt.totalHeight, position: "relative" }}>
            <div
              style={{
                position: "absolute",
                top: virt.offsetTop,
                left: 0,
                right: 0,
              }}
            >
              {virt.visibleItems.map((item) => {
                const usage = lifecycle?.items[item.relPath];
                return (
                <div
                  key={item.id}
                  className="editorial-item media-item"
                  data-selected={previewVideoPath === item.absPath || previewItem?.id === item.id}
                  onClick={() => {
                    if (multiSelect) {
                      setSelectedRels((prev) => {
                        const next = new Set(prev);
                        if (next.has(item.relPath)) next.delete(item.relPath);
                        else next.add(item.relPath);
                        return next;
                      });
                    } else {
                      selectAsset(item);
                    }
                  }}
                  style={{
                    height: ITEM_HEIGHT - 4,
                    marginBottom: 4,
                    padding: "6px 8px",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 4,
                    cursor: "pointer",
                  }}
                >
                  <div className="row" style={{ minWidth: 0, flex: 1, gap: 4 }}>
                    {multiSelect && (
                      <input
                        type="checkbox"
                        checked={selectedRels.has(item.relPath)}
                        aria-label={item.name}
                        onClick={(e) => e.stopPropagation()}
                        onChange={() => {
                          setSelectedRels((prev) => {
                            const next = new Set(prev);
                            if (next.has(item.relPath)) next.delete(item.relPath);
                            else next.add(item.relPath);
                            return next;
                          });
                        }}
                      />
                    )}
                    {iconForCategory(item.category)}
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <button type="button" className="media-item-title ellipsis" title={item.name}
                        aria-current={previewVideoPath === item.absPath || previewItem?.id === item.id ? "true" : undefined}
                        onClick={(event) => {
                          event.stopPropagation();
                          selectAsset(item);
                        }}>
                        {item.name}
                      </button>
                      <div className="muted ellipsis row" style={{ fontSize: 10, gap: 4 }}>
                        <span>{formatBytes(item.sizeBytes)}</span>
                        {usage?.usedByOtherProject && <span className="media-badge-ref shared">{t("mediaSharedBadge")}</span>}
                        {usage && usage.referenceCount > 0 && <span className="media-badge-ref" style={{ background: "var(--sage, #b8f2a6)", color: "#171717" }}>{usage.referenceCount} {t("mediaRefCountLabel")}</span>}
                        {usage?.isUnused && <span className="media-badge-ref unused">{t("mediaUnusedBadge")}</span>}
                      </div>
                    </div>
                  </div>
                  <div
                    className="row"
                    style={{ gap: 1, flexShrink: 0 }}
                    onClick={(e) => e.stopPropagation()}
                  >
                    <button
                      className="icon-btn"
                      title={t("attachToPromptTip")}
                      aria-label={t("attachToPromptTip")}
                      onClick={() => onAttachToAgent(item.absPath)}
                    >
                      <Paperclip size={11} />
                    </button>
                    {item.category !== "source" && (
                      <button
                        type="button"
                        className="icon-btn"
                        title={t("mediaReplaceAction")}
                        aria-label={t("mediaReplaceAction")}
                        onClick={() => void handleReplace(item)}
                      >
                        <RefreshCw size={11} />
                      </button>
                    )}
                    {onOpenInVideoEditor && (item.category === "video" || item.category === "output" || item.category === "audio" || item.category === "image") && (
                      <button
                        className="icon-btn"
                        title={t("openInVideoEditor")}
                        aria-label={t("openInVideoEditor")}
                        onClick={() => onOpenInVideoEditor(item.absPath)}
                      >
                        <Clapperboard size={11} />
                      </button>
                    )}
                    <button
                      className="icon-btn"
                      title={t("revealInFmTip")}
                      aria-label={t("revealInFmTip")}
                      onClick={() =>
                        projectId &&
                        ipc.revealInFileManager(projectId, item.absPath)
                      }
                    >
                      <FolderOpen size={11} />
                    </button>
                    <button
                      type="button"
                      className="icon-btn icon-btn-danger"
                      title={t("mediaDeleteAction")}
                      aria-label={t("mediaDeleteAction")}
                      disabled={busy}
                      onClick={() => {
                        setDeleteMode(lifecycle?.projectIsManaged === false ? "remove_library" : "move_to_trash");
                        setAllowExternalMediaDelete(false);
                        setForceReferenced(false);
                        setActionError(null);
                        setDeleteTargets([item]);
                      }}
                    >
                      <Trash2 size={11} />
                    </button>
                  </div>
                </div>
                );
              })}
            </div>
          </div>
        )}
      </div>

      {undoToast && (
        <div className="lifecycle-toast" role="status">
          <span className="ellipsis">{undoToast.label}</span>
          <button type="button" className="secondary" onClick={() => void handleUndo()}>
            <RotateCcw size={11} /> {t("undoAction")}
          </button>
        </div>
      )}

      {deleteTargets && (
        <div className="modal-backdrop" onKeyDown={(e) => { if (e.key === "Escape" && !busy) setDeleteTargets(null); }}>
          <div className="modal-card" style={{ maxWidth: 480 }} role="dialog" aria-modal="true" aria-labelledby="delete-media-title">
            <div className="modal-header" id="delete-media-title">
              <span>{t("mediaDeleteTitle")} ({deleteTargets.length})</span>
            </div>
            <div className="modal-body" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <div className="muted mono" style={{ fontSize: 11, maxHeight: 72, overflowY: "auto" }}>
                {deleteTargets.map((it) => (
                  <div key={it.relPath}>{it.relPath} ({formatBytes(it.sizeBytes)})</div>
                ))}
              </div>
              {lifecycle?.activeTts && (
                <div className="badge err" role="alert">{t("mediaActiveTtsBlocked")}</div>
              )}
              {deleteTargets.some((it) => lifecycle?.items[it.relPath]?.usedByOtherProject) && (
                <div className="badge err" role="alert">{t("mediaCrossProjectBlocked")}</div>
              )}
              {lifecycle?.projectIsManaged === false && (
                <div className="delete-external-warning" role="note">
                  <span>{t("mediaDeleteExternalNote")}</span>
                  <label className="row" style={{ gap: 6, cursor: "pointer", fontWeight: 600 }}>
                    <input
                      type="checkbox"
                      checked={allowExternalMediaDelete}
                      onChange={(e) => {
                        const checked = e.target.checked;
                        setAllowExternalMediaDelete(checked);
                        if (!checked && deleteMode !== "remove_library") setDeleteMode("remove_library");
                      }}
                    />
                    <span>{t("mediaExternalAuthorizeLabel")}</span>
                  </label>
                </div>
              )}
              {deleteTargets.some((it) => (lifecycle?.items[it.relPath]?.referenceCount ?? 0) > 0) && (
                <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                  <div className="muted" style={{ fontSize: 10.5 }}>
                    {t("mediaRefsLabel")}:{" "}
                    {Array.from(
                      new Set(deleteTargets.flatMap((it) => lifecycle?.items[it.relPath]?.referenceLocations ?? []))
                    ).slice(0, 4).join(", ")}
                  </div>
                  <label className="row" style={{ gap: 6, fontSize: 11.5 }}>
                    <input type="checkbox" checked={forceReferenced} onChange={(e) => setForceReferenced(e.target.checked)} />
                    <span>{t("mediaForceRefLabel")}</span>
                  </label>
                </div>
              )}
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                {(["remove_library", "move_to_trash", "permanent_delete"] as const).map((m) => {
                  const crossBlocked = m !== "remove_library" && deleteTargets.some((it) => lifecycle?.items[it.relPath]?.usedByOtherProject);
                  const ttsBlocked = !!lifecycle?.activeTts;
                  const extBlocked = m !== "remove_library" && lifecycle?.projectIsManaged === false && !allowExternalMediaDelete;
                  const disabled = ttsBlocked || crossBlocked || extBlocked;
                  const reason = ttsBlocked
                    ? t("mediaActiveTtsBlocked")
                    : crossBlocked
                      ? t("mediaCrossProjectBlocked")
                      : extBlocked
                        ? t("mediaExternalAuthRequired")
                        : null;
                  return (
                    <label key={m} className="delete-mode-option" data-selected={deleteMode === m} data-disabled={disabled}>
                      <input type="radio" name="media-del-mode" disabled={disabled} checked={deleteMode === m} onChange={() => setDeleteMode(m)} />
                      <div>
                        <strong>{m === "remove_library" ? t("mediaDeleteModeLibrary") : m === "move_to_trash" ? t("deleteModeTrash") : t("deleteModePermanent")}</strong>
                        <div className="muted" style={{ fontSize: 11 }}>
                          {m === "remove_library" ? t("mediaDeleteModeLibraryHelp") : m === "move_to_trash" ? t("deleteModeTrashHelp") : t("deleteModePermanentHelp")}
                        </div>
                        {disabled && reason && <div className="delete-disabled-reason">{reason}</div>}
                      </div>
                    </label>
                  );
                })}
              </div>
              {actionError && <p role="alert" style={{ color: "var(--coral-text, #d94343)", fontSize: 11.5 }}>{actionError}</p>}
            </div>
            <div className="modal-footer">
              <button type="button" disabled={busy} onClick={() => setDeleteTargets(null)}>{t("cancelBtn")}</button>
              <button
                type="button"
                className={deleteMode === "remove_library" ? "secondary" : "btn-danger"}
                disabled={
                  busy ||
                  !!lifecycle?.activeTts ||
                  (deleteMode !== "remove_library" &&
                    (deleteTargets.some((it) => lifecycle?.items[it.relPath]?.usedByOtherProject) ||
                      (lifecycle?.projectIsManaged === false && !allowExternalMediaDelete)))
                }
                onClick={() => void handleConfirmDelete()}
              >
                {t("deleteConfirmBtn")}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Inline Quick Preview */}
      {previewItem && (
        <div
          style={{
            borderTop: "1px solid var(--border)",
            padding: 10,
            background: "var(--bg-input)",
          }}
        >
          <div className="row" style={{ justifyContent: "space-between", marginBottom: 6 }}>
            <strong className="ellipsis" style={{ fontSize: 12 }}>
              {previewItem.name}
            </strong>
            <button
              className="icon-btn"
              onClick={() => setPreviewItem(null)}
              style={{ fontSize: 11 }}
            >
              {t("closeBtn")}
            </button>
          </div>
          {previewItem.category === "image" && (
            <img
              src={fbmediaUrl(previewItem.absPath)}
              alt={previewItem.name}
              style={{
                width: "100%",
                maxHeight: 140,
                objectFit: "contain",
                borderRadius: 6,
                background: "#000",
              }}
            />
          )}
          {previewItem.category === "audio" && (
            audioUnavailable ? <p role="status">{t("previewCodecError")}</p>
              : <audio controls src={audioUrl ?? undefined} style={{ width: "100%" }} />
          )}
          {previewItem.category === "source" && (
            <div className="muted" style={{ fontSize: 11 }}>
              {previewItem.relPath} ({formatBytes(previewItem.sizeBytes)})
            </div>
          )}
          {(previewItem.license || previewItem.sourceUrl) && (
            <div className="muted ellipsis" style={{ fontSize: 10, marginTop: 6 }} title={previewItem.attribution || previewItem.sourceUrl || ""}>
              {previewItem.license ? `${previewItem.license} · ` : ""}
              {previewItem.licenseVerified ? t("mediaLicenseVerified") : t("mediaLicenseUnverified")}
              {previewItem.author ? ` · ${previewItem.author}` : ""}
              {previewItem.width && previewItem.height ? ` · ${previewItem.width}×${previewItem.height}` : ""}
            </div>
          )}
        </div>
      )}
    </aside>
  );
});
