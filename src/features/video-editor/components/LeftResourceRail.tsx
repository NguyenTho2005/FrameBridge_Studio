import React, { useMemo, useState } from "react";
import {
  Captions,
  CheckSquare,
  Film,
  FolderOpen,
  Image as ImageIcon,
  LayoutTemplate,
  Music,
  Palette,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Sparkles,
  Sticker,
  Trash2,
  Type,
  Wand2,
  Zap,
} from "lucide-react";
import { EFFECTS, FILTER_PRESETS, type FilterPreset } from "../effects/catalog";
import { ORIGINAL_GRAPHICS, type OriginalGraphicItem } from "../graphics/catalog";
import { nleT, type NleLang } from "../i18n/nleTranslations";
import { TRANSITIONS } from "../transitions/catalog";
import type {
  NleAgentEditPlan,
  NleAiModelStatus,
  NleLeftRailTab,
  NleMediaAsset,
  NleMediaLifecycleReport,
  NleTemplate,
} from "../types";

interface LeftResourceRailProps {
  lang: NleLang;
  activeTab: NleLeftRailTab;
  onSelectTab: (t: NleLeftRailTab) => void;
  assets: NleMediaAsset[];
  mediaLifecycle?: NleMediaLifecycleReport | null;
  templates: NleTemplate[];
  aiModels: NleAiModelStatus[];
  agentPlan: NleAgentEditPlan | null;
  aiStatusMsg: string | null;
  onImportMedia: (copyManaged: boolean, folder: boolean) => void;
  onAddAssetToTimeline: (asset: NleMediaAsset) => void;
  onRelinkAsset: (assetId: string) => void;
  onReplaceAsset?: (assetId: string) => void;
  onDeleteAssets?: (
    assets: NleMediaAsset[],
    mode: "remove_library" | "move_to_trash" | "permanent_delete",
    removeClips: boolean,
    allowExternalDelete?: boolean
  ) => Promise<void>;
  onUndoDeleteAssets?: () => Promise<void>;
  undoAssetsLabel?: string | null;
  onGenerateProxy: (assetId: string) => void;
  onAddTextClip: (content: string) => void;
  onAddSubtitleClip: () => void;
  subtitlePanel?: React.ReactNode;
  onAddGraphic: (g: OriginalGraphicItem) => void;
  onApplyTransition: (transitionId: string, durationUs: number) => void;
  onApplyEffect: (effectId: string, intensity: number) => void;
  onApplyFilter: (preset: FilterPreset) => void;
  onUseTemplate: (tpl: NleTemplate) => void;
  onDetectSilence: () => void;
  onDetectScenes: () => void;
  onDetectBeats: () => void;
  onMeasureLoudness: () => void;
  onPlanAgentEdit: (instruction: string) => void;
  onApplyAgentPlan: (confirm: boolean) => void;
}

export const LeftResourceRail: React.FC<LeftResourceRailProps> = ({
  lang,
  activeTab,
  onSelectTab,
  assets,
  mediaLifecycle,
  templates,
  aiModels,
  agentPlan,
  aiStatusMsg,
  onImportMedia,
  onAddAssetToTimeline,
  onRelinkAsset,
  onReplaceAsset,
  onDeleteAssets,
  onUndoDeleteAssets,
  undoAssetsLabel,
  onGenerateProxy,
  onAddTextClip,
  onAddSubtitleClip,
  subtitlePanel,
  onAddGraphic,
  onApplyTransition,
  onApplyEffect,
  onApplyFilter,
  onUseTemplate,
  onDetectSilence,
  onDetectScenes,
  onDetectBeats,
  onMeasureLoudness,
  onPlanAgentEdit,
  onApplyAgentPlan,
}) => {
  const [search, setSearch] = useState("");
  const [agentPrompt, setAgentPrompt] = useState("");
  const [mediaFilter, setMediaFilter] = useState<"all" | "unused" | "missing" | "duplicates">("all");
  const [multiSelect, setMultiSelect] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
  const [deleteTargets, setDeleteTargets] = useState<NleMediaAsset[] | null>(null);
  const [deleteMode, setDeleteMode] = useState<"remove_library" | "move_to_trash" | "permanent_delete">("remove_library");
  const [removeClips, setRemoveClips] = useState(false);
  const [allowExternal, setAllowExternal] = useState(false);
  const [delError, setDelError] = useState<string | null>(null);
  const [delBusy, setDelBusy] = useState(false);

  const railItems: Array<[NleLeftRailTab, string, React.ElementType]> = [
    ["media", nleT(lang, "railMedia"), Film],
    ["audio", nleT(lang, "railAudio"), Music],
    ["text", nleT(lang, "railText"), Type],
    ["captions", nleT(lang, "railCaptions"), Captions],
    ["stickers", nleT(lang, "railStickers"), Sticker],
    ["transitions", nleT(lang, "railTransitions"), Zap],
    ["effects", nleT(lang, "railEffects"), Wand2],
    ["filters", nleT(lang, "railFilters"), Palette],
    ["templates", nleT(lang, "railTemplates"), LayoutTemplate],
    ["ai", nleT(lang, "railAi"), Sparkles],
  ];

  const filteredAssets = useMemo(() => {
    const q = search.trim().toLowerCase();
    return assets.filter((a) => {
      if (activeTab === "audio" && a.kind !== "audio") return false;
      const info = mediaLifecycle?.items[a.id];
      if (mediaFilter === "unused" && !info?.isUnused) return false;
      if (mediaFilter === "missing" && !a.missing && !info?.isMissing) return false;
      if (mediaFilter === "duplicates" && !info?.duplicateGroup) return false;
      if (!q) return true;
      return a.name.toLowerCase().includes(q) || a.kind.toLowerCase().includes(q);
    });
  }, [assets, search, activeTab, mediaFilter, mediaLifecycle]);

  return (
    <aside className="nle-panel nle-left-panel">
      <nav className="nle-rail-tabs" aria-label="Editor resources">
        {railItems.map(([id, label, Icon]) => (
          <button
            key={id}
            className={`nle-rail-tab ${activeTab === id ? "active" : ""}`}
            onClick={() => onSelectTab(id)}
            aria-pressed={activeTab === id}
          >
            <Icon size={15} />
            <span>{label}</span>
          </button>
        ))}
      </nav>

      <div className="nle-rail-content">
        {(activeTab === "media" || activeTab === "audio") && (
          <>
            <div className="nle-grid-2">
              <button className="nle-btn-primary" onClick={() => onImportMedia(false, false)}>
                <Plus size={12} /> {nleT(lang, "importMedia")}
              </button>
              <button className="nle-btn-secondary" onClick={() => onImportMedia(false, true)}>
                <FolderOpen size={12} /> {nleT(lang, "importFolder")}
              </button>
            </div>
            <div style={{ display: "flex", gap: 4 }}>
              <div style={{ position: "relative", flex: 1 }}>
                <Search size={12} style={{ position: "absolute", left: 8, top: 8, color: "var(--text-muted)" }} />
                <input
                  type="search"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder={nleT(lang, "searchMedia")}
                  style={{ width: "100%", paddingLeft: 26, minHeight: 28, fontSize: 12 }}
                />
              </div>
              {onDeleteAssets && (
                <button
                  type="button"
                  className={`nle-btn-secondary ${multiSelect ? "active" : ""}`}
                  style={{ minHeight: 28, padding: "0 6px" }}
                  aria-pressed={multiSelect}
                  title={lang === "vi" ? "Chọn nhiều" : "Multi-select"}
                  onClick={() => {
                    setMultiSelect((v) => !v);
                    setSelectedIds(new Set());
                  }}
                >
                  <CheckSquare size={12} />
                </button>
              )}
            </div>
            <div style={{ display: "flex", flexWrap: "wrap", gap: 3 }}>
              {(
                [
                  ["all", lang === "vi" ? "Tất cả" : "All"],
                  ["unused", `${lang === "vi" ? "Chưa dùng" : "Unused"}${mediaLifecycle?.unusedAssetIds.length ? ` (${mediaLifecycle.unusedAssetIds.length})` : ""}`],
                  ["missing", `${lang === "vi" ? "Thiếu" : "Missing"}${mediaLifecycle?.missingAssetIds.length ? ` (${mediaLifecycle.missingAssetIds.length})` : ""}`],
                  ["duplicates", `${lang === "vi" ? "Trùng" : "Dup"}${mediaLifecycle?.duplicateGroups.length ? ` (${mediaLifecycle.duplicateGroups.length})` : ""}`],
                ] as const
              ).map(([k, lbl]) => (
                <button
                  key={k}
                  type="button"
                  className={`filter-chip ${mediaFilter === k ? "active" : ""}`}
                  onClick={() => setMediaFilter(k)}
                >
                  {lbl}
                </button>
              ))}
            </div>
            {multiSelect && filteredAssets.length > 0 && onDeleteAssets && (
              <div className="lifecycle-batch-bar" style={{ margin: 0 }}>
                <span>{selectedIds.size}</span>
                <button
                  type="button"
                  className="nle-btn-secondary"
                  onClick={() =>
                    setSelectedIds(
                      selectedIds.size === filteredAssets.length
                        ? new Set()
                        : new Set(filteredAssets.map((a) => a.id))
                    )
                  }
                >
                  {lang === "vi" ? "Tất cả" : "All"}
                </button>
                <button
                  type="button"
                  className="btn-danger"
                  disabled={selectedIds.size === 0}
                  onClick={() => {
                    const list = assets.filter((a) => selectedIds.has(a.id));
                    if (list.length > 0) {
                      setDeleteMode("remove_library");
                      setRemoveClips(false);
                      setAllowExternal(false);
                      setDelError(null);
                      setDeleteTargets(list);
                    }
                  }}
                >
                  <Trash2 size={10} /> {lang === "vi" ? "Xoá" : "Delete"}
                </button>
              </div>
            )}
            {filteredAssets.length === 0 ? (
              <div className="muted" style={{ fontSize: 11, padding: "12px 2px" }}>
                <strong>{nleT(lang, "noMediaTitle")}</strong>
                <p style={{ margin: "4px 0 0" }}>{nleT(lang, "noMediaDesc")}</p>
              </div>
            ) : (
              filteredAssets.map((a) => {
                const info = mediaLifecycle?.items[a.id];
                return (
                <div key={a.id} className="nle-asset-card">
                  {multiSelect && (
                    <input
                      type="checkbox"
                      checked={selectedIds.has(a.id)}
                      aria-label={a.name}
                      onChange={() => {
                        setSelectedIds((prev) => {
                          const next = new Set(prev);
                          if (next.has(a.id)) next.delete(a.id);
                          else next.add(a.id);
                          return next;
                        });
                      }}
                    />
                  )}
                  <div className="nle-asset-thumb">
                    {a.kind === "audio" ? <Music size={14} /> : a.kind === "image" ? <ImageIcon size={14} /> : <Film size={14} />}
                  </div>
                  <div className="nle-asset-info">
                    <div className="nle-asset-name" title={a.sourcePath}>{a.name}</div>
                    <div className="nle-asset-meta" style={{ display: "flex", flexWrap: "wrap", gap: 3, alignItems: "center" }}>
                      <span>{a.kind} · {(a.durationUs / 1_000_000).toFixed(1)}s</span>
                      {a.missing && <span className="media-badge-ref missing">{nleT(lang, "missingBadge")}</span>}
                      {info && info.referenceCount > 0 && <span className="media-badge-ref">{info.referenceCount} refs</span>}
                      {info?.usedByOtherProject && <span className="media-badge-ref shared">{lang === "vi" ? "Chung" : "Shared"}</span>}
                      {info?.isUnused && !a.missing && <span className="media-badge-ref unused">{lang === "vi" ? "Chưa dùng" : "Unused"}</span>}
                    </div>
                  </div>
                  <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                    {a.missing ? (
                      <button className="nle-btn-secondary" style={{ fontSize: 10, padding: "0 4px", minHeight: 20 }} onClick={() => onRelinkAsset(a.id)}>
                        {nleT(lang, "relinkBtn")}
                      </button>
                    ) : (
                      <button className="nle-btn-secondary" style={{ fontSize: 11, padding: "0 5px", minHeight: 20 }} onClick={() => onAddAssetToTimeline(a)}>
                        +
                      </button>
                    )}
                    <div style={{ display: "flex", gap: 2 }}>
                      {a.kind === "video" && !a.proxyPath && !a.missing && (
                        <button
                          className="nle-btn-ghost"
                          style={{ fontSize: 9, padding: "0 3px", minHeight: 18 }}
                          onClick={() => onGenerateProxy(a.id)}
                          title="Generate fast-seek proxy"
                        >
                          PX
                        </button>
                      )}
                      {onReplaceAsset && (
                        <button
                          type="button"
                          className="nle-btn-ghost"
                          style={{ padding: "0 3px", minHeight: 18 }}
                          title={lang === "vi" ? "Thay thế" : "Replace"}
                          aria-label={lang === "vi" ? "Thay thế" : "Replace"}
                          onClick={() => onReplaceAsset(a.id)}
                        >
                          <RefreshCw size={10} />
                        </button>
                      )}
                      {onDeleteAssets && (
                        <button
                          type="button"
                          className="nle-btn-ghost icon-btn-danger"
                          style={{ padding: "0 3px", minHeight: 18 }}
                          title={lang === "vi" ? "Xoá media" : "Delete media"}
                          aria-label={lang === "vi" ? "Xoá media" : "Delete media"}
                          onClick={() => {
                            setDeleteMode("remove_library");
                            setRemoveClips(false);
                            setAllowExternal(false);
                            setDelError(null);
                            setDeleteTargets([a]);
                          }}
                        >
                          <Trash2 size={10} />
                        </button>
                      )}
                    </div>
                  </div>
                </div>
                );
              })
            )}
            {undoAssetsLabel && onUndoDeleteAssets && (
              <div className="lifecycle-toast" style={{ margin: "6px 0 0" }} role="status">
                <span className="ellipsis">{undoAssetsLabel}</span>
                <button type="button" className="nle-btn-secondary" onClick={() => void onUndoDeleteAssets()}>
                  <RotateCcw size={10} /> {lang === "vi" ? "Hoàn tác" : "Undo"}
                </button>
              </div>
            )}
            {deleteTargets && onDeleteAssets && (() => {
              const hasExternal = deleteTargets.some((it) => !it.managedCopy);
              const hasShared = deleteTargets.some((it) => mediaLifecycle?.items[it.id]?.usedByOtherProject);
              const hasMissing = deleteTargets.some((it) => it.missing);
              return (
              <div className="modal-backdrop" onKeyDown={(e) => { if (e.key === "Escape" && !delBusy) setDeleteTargets(null); }}>
                <div className="modal-card" style={{ maxWidth: 460 }} role="dialog" aria-modal="true">
                  <div className="modal-header">{lang === "vi" ? "Xoá media NLE" : "Delete NLE Media"} ({deleteTargets.length})</div>
                  <div className="modal-body" style={{ display: "flex", flexDirection: "column", gap: 6, fontSize: 11.5 }}>
                    <div className="muted mono" style={{ maxHeight: 60, overflowY: "auto" }}>
                      {deleteTargets.map((it) => (
                        <div key={it.id}>{it.name} {it.managedCopy ? "" : "(external)"}</div>
                      ))}
                    </div>
                    {hasExternal && !hasMissing && (
                      <div className="delete-external-warning" role="note">
                        <span>{lang === "vi" ? "Tệp nguồn bên ngoài: xoá vật lý tác động trực tiếp đến tệp gốc ngoài FrameBridge." : "External source file(s): physical deletion affects original files outside FrameBridge."}</span>
                        <label className="row" style={{ gap: 6, cursor: "pointer", fontWeight: 600 }}>
                          <input
                            type="checkbox"
                            checked={allowExternal}
                            onChange={(e) => {
                              const checked = e.target.checked;
                              setAllowExternal(checked);
                              if (!checked && deleteMode !== "remove_library") setDeleteMode("remove_library");
                            }}
                          />
                          <span>{lang === "vi" ? "Cho phép xoá tệp nguồn bên ngoài này" : "Allow deleting these external source file(s)"}</span>
                        </label>
                      </div>
                    )}
                    {deleteTargets.some((it) => (mediaLifecycle?.items[it.id]?.referenceCount ?? 0) > 0) && (
                      <label className="row" style={{ gap: 6 }}>
                        <input type="checkbox" checked={removeClips} onChange={(e) => setRemoveClips(e.target.checked)} />
                        <span>{lang === "vi" ? "Gỡ các clip tham chiếu khỏi timeline" : "Remove referencing clips from timeline"}</span>
                      </label>
                    )}
                    <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                      {(["remove_library", "move_to_trash", "permanent_delete"] as const).map((m) => {
                        const physicalAllowed =
                          m === "remove_library" ||
                          (!hasShared && !hasMissing && (!hasExternal || allowExternal));
                        const reason = physicalAllowed
                          ? null
                          : hasShared
                            ? (lang === "vi" ? "Đang được dự án khác tham chiếu." : "Referenced by another project.")
                            : hasMissing
                              ? (lang === "vi" ? "Tệp không còn tồn tại trên ổ đĩa." : "File is missing on disk.")
                              : (lang === "vi" ? "Cần xác nhận cho phép xoá tệp bên ngoài ở trên." : "Confirm external deletion permission above.");
                        return (
                          <label key={m} className="delete-mode-option" data-selected={deleteMode === m} data-disabled={!physicalAllowed}>
                            <input
                              type="radio"
                              name="nle-del-mode"
                              disabled={!physicalAllowed}
                              checked={deleteMode === m}
                              onChange={() => setDeleteMode(m)}
                            />
                            <div>
                              <strong>
                                {m === "remove_library"
                                  ? (lang === "vi" ? "Gỡ khỏi thư viện" : "Remove from Library")
                                  : m === "move_to_trash"
                                    ? (lang === "vi" ? "Chuyển vào Thùng rác" : "Move to Trash")
                                    : (lang === "vi" ? "Xoá vĩnh viễn" : "Permanently Delete")}
                              </strong>
                              {!physicalAllowed && reason && <div className="delete-disabled-reason">{reason}</div>}
                            </div>
                          </label>
                        );
                      })}
                    </div>
                    {delError && <p role="alert" style={{ color: "var(--coral-text, #d94343)" }}>{delError}</p>}
                  </div>
                  <div className="modal-footer">
                    <button type="button" disabled={delBusy} onClick={() => setDeleteTargets(null)}>{lang === "vi" ? "Huỷ" : "Cancel"}</button>
                    <button
                      type="button"
                      className={deleteMode === "remove_library" ? "nle-btn-secondary" : "btn-danger"}
                      disabled={delBusy || (deleteMode !== "remove_library" && (hasShared || hasMissing || (hasExternal && !allowExternal)))}
                      onClick={async () => {
                        setDelBusy(true);
                        setDelError(null);
                        try {
                          await onDeleteAssets(deleteTargets, deleteMode, removeClips, allowExternal);
                          setDeleteTargets(null);
                          setAllowExternal(false);
                          setSelectedIds(new Set());
                          setMultiSelect(false);
                        } catch (err) {
                          setDelError(String(err));
                        } finally {
                          setDelBusy(false);
                        }
                      }}
                    >
                      {lang === "vi" ? "Xác nhận" : "Confirm"}
                    </button>
                  </div>
                </div>
              </div>
              );
            })()}
          </>
        )}

        {activeTab === "text" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railText")}</div>
            <button className="nle-btn-primary" onClick={() => onAddTextClip(lang === "vi" ? "Tiêu đề mới" : "New Title")}>
              <Plus size={12} /> {nleT(lang, "addTextClip")}
            </button>
            <div className="nle-grid-2">
              {["Xin chào Việt Nam", "Lower Third", "Chapter 01", "CALL TO ACTION"].map((sample) => (
                <button key={sample} className="nle-card-btn" onClick={() => onAddTextClip(sample)}>
                  {sample}
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "captions" && (
          subtitlePanel ? (
            <>{subtitlePanel}</>
          ) : (
            <>
              <div className="nle-section-title">{nleT(lang, "railCaptions")}</div>
              <button className="nle-btn-primary" onClick={onAddSubtitleClip}>
                <Plus size={12} /> {nleT(lang, "addSubtitleClip")}
              </button>
              <p className="muted" style={{ fontSize: 11 }}>
                Supports UTF-8 Vietnamese SRT, VTT, and ASS import/export and real libass burn-in.
              </p>
            </>
          )
        )}

        {activeTab === "stickers" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railStickers")}</div>
            <div className="nle-grid-2">
              {ORIGINAL_GRAPHICS.map((g) => (
                <button key={g.id} className="nle-card-btn" onClick={() => onAddGraphic(g)}>
                  <div
                    style={{ width: 32, height: 24 }}
                    dangerouslySetInnerHTML={{ __html: g.svgMarkup }}
                  />
                  <span>{lang === "vi" ? g.labelVi : g.label}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "transitions" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railTransitions")} ({TRANSITIONS.length})</div>
            <div className="nle-grid-2">
              {TRANSITIONS.map((tr) => (
                <button
                  key={tr.id}
                  className="nle-card-btn"
                  onClick={() => onApplyTransition(tr.id, tr.defaultDurationUs)}
                >
                  <span>{lang === "vi" ? tr.nameVi : tr.name}</span>
                  <span className="nle-asset-meta">{(tr.defaultDurationUs / 1_000_000).toFixed(2)}s</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "effects" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railEffects")} ({EFFECTS.length})</div>
            <div className="nle-grid-2">
              {EFFECTS.map((fx) => (
                <button
                  key={fx.id}
                  className="nle-card-btn"
                  onClick={() => onApplyEffect(fx.id, fx.defaultIntensity)}
                >
                  <span>{lang === "vi" ? fx.nameVi : fx.name}</span>
                  <span className="nle-asset-meta">{fx.category}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "filters" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railFilters")}</div>
            <div className="nle-grid-2">
              {FILTER_PRESETS.map((p) => (
                <button key={p.id} className="nle-card-btn" onClick={() => onApplyFilter(p)}>
                  <span>{lang === "vi" ? p.nameVi : p.name}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {activeTab === "templates" && (
          <>
            <div className="nle-section-title">{nleT(lang, "railTemplates")} ({templates.length})</div>
            {templates.map((tpl) => (
              <button key={tpl.id} className="nle-card-btn" style={{ width: "100%" }} onClick={() => onUseTemplate(tpl)}>
                <div style={{ display: "flex", justifyContent: "space-between", width: "100%" }}>
                  <strong>{tpl.name}</strong>
                  <span className="nle-chip">{tpl.aspect}</span>
                </div>
                <span className="nle-asset-meta">{tpl.category}</span>
              </button>
            ))}
          </>
        )}

        {activeTab === "ai" && (
          <>
            <div className="nle-section-title">{nleT(lang, "aiSmartTools")}</div>
            <div className="nle-grid-2">
              <button className="nle-btn-secondary" onClick={onDetectSilence}>{nleT(lang, "aiDetectSilence")}</button>
              <button className="nle-btn-secondary" onClick={onDetectScenes}>{nleT(lang, "aiDetectScenes")}</button>
              <button className="nle-btn-secondary" onClick={onDetectBeats}>{nleT(lang, "aiDetectBeats")}</button>
              <button className="nle-btn-secondary" onClick={onMeasureLoudness}>{nleT(lang, "aiLoudness")}</button>
            </div>
            {aiStatusMsg && <div className="nle-chip ok" style={{ whiteSpace: "normal" }}>{aiStatusMsg}</div>}

            <div className="nle-section-title" style={{ marginTop: 6 }}>{nleT(lang, "aiAgentBridge")}</div>
            <textarea
              rows={2}
              value={agentPrompt}
              onChange={(e) => setAgentPrompt(e.target.value)}
              placeholder={nleT(lang, "aiAgentPlaceholder")}
              style={{ width: "100%", fontSize: 11, background: "var(--bg-input)", border: "1px solid var(--border-strong)", borderRadius: 6, padding: 6 }}
            />
            <button
              className="nle-btn-primary"
              disabled={!agentPrompt.trim()}
              onClick={() => onPlanAgentEdit(agentPrompt)}
            >
              {nleT(lang, "aiPlanBtn")}
            </button>
            {agentPlan && (
              <div className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch" }}>
                <strong style={{ fontSize: 11 }}>{agentPlan.summary}</strong>
                <button className="nle-btn-secondary" onClick={() => onApplyAgentPlan(agentPlan.requiresConfirmation)}>
                  {nleT(lang, "aiApplyBtn")}
                </button>
              </div>
            )}

            <div className="nle-section-title" style={{ marginTop: 6 }}>{nleT(lang, "aiModelsTitle")}</div>
            <p className="muted" style={{ fontSize: 10, margin: 0 }}>{nleT(lang, "aiNeverBundledNote")}</p>
            {aiModels.map((m) => (
              <div key={m.id} className="nle-asset-card" style={{ flexDirection: "column", alignItems: "stretch", gap: 2 }}>
                <div className="nle-field-row">
                  <strong style={{ fontSize: 11 }}>{m.name}</strong>
                  <span className={`nle-chip ${m.status === "available" ? "ok" : ""}`}>{m.status}</span>
                </div>
                <span className="nle-asset-meta">{m.license} · {m.diskSizeMb} MiB</span>
              </div>
            ))}
          </>
        )}
      </div>
    </aside>
  );
};
