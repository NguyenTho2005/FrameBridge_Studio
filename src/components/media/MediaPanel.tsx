import { useMediaStreamUrl } from "../../hooks/useMediaStreamUrl";
import React, { useMemo, useRef, useState } from "react";
import {
  Clapperboard,
  FileCode2,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Music,
  Paperclip,
  PanelRightClose,
  Plus,
  Search,
  Video,
} from "lucide-react";
import { useVirtualList } from "../../hooks/useVirtualList";
import { useI18n } from "../../i18n/I18nContext";
import { formatBytes } from "../../lib/format";
import { fbmediaUrl, ipc } from "../../lib/ipc";
import type { ProjectMediaItem } from "../../types";
import { EmptyMediaIllustration } from "../illustrations/StudioIllustrations";

interface MediaPanelProps {
  projectId: string | null;
  items: ProjectMediaItem[];
  previewVideoPath: string | null;
  onImportFiles: (paths: string[]) => Promise<void>;
  onSelectVideoForPreview: (absPath: string) => void;
  onAttachToAgent: (absPath: string) => void;
  onOpenInVideoEditor?: (absPath: string) => void;
  onCollapse: () => void;
}

type CategoryFilter = "all" | "video" | "image" | "audio" | "output" | "source";
const ITEM_HEIGHT = 56;

export const MediaPanel: React.FC<MediaPanelProps> = React.memo(({
  projectId,
  items,
  previewVideoPath,
  onImportFiles,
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
  const viewportRef = useRef<HTMLDivElement>(null);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return items.filter((item) => {
      if (category !== "all" && item.category !== category) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.relPath.toLowerCase().includes(q)
      );
    });
  }, [items, search, category]);

  const virt = useVirtualList(filtered, ITEM_HEIGHT, 520, 6);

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
            placeholder={t("filterAssetsPlaceholder")}
            style={{ width: "100%", paddingLeft: 28 }}
          />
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

      {/* Virtualized Asset List */}
      <div
        ref={viewportRef}
        onScroll={virt.onScroll}
        style={{ flex: 1, overflowY: "auto", padding: "0 8px 8px" }}
      >
        {filtered.length === 0 ? (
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
              {virt.visibleItems.map((item) => (
                <div
                  key={item.id}
                  className="editorial-item media-item"
                  data-selected={previewVideoPath === item.absPath || previewItem?.id === item.id}
                  onClick={() => selectAsset(item)}
                  style={{
                    height: ITEM_HEIGHT - 4,
                    marginBottom: 4,
                    padding: "6px 8px",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 6,
                    cursor: "pointer",
                  }}
                >
                  <div className="row" style={{ minWidth: 0, flex: 1 }}>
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
                      <div className="muted ellipsis" style={{ fontSize: 10 }}>
                        {item.relPath} • {formatBytes(item.sizeBytes)}
                      </div>
                    </div>
                  </div>
                  <div
                    className="row"
                    style={{ gap: 2 }}
                    onClick={(e) => e.stopPropagation()}
                  >
                    <button
                      className="icon-btn"
                      title={t("attachToPromptTip")}
                      aria-label={t("attachToPromptTip")}
                      onClick={() => onAttachToAgent(item.absPath)}
                    >
                      <Paperclip size={12} />
                    </button>
                    {onOpenInVideoEditor && (item.category === "video" || item.category === "output" || item.category === "audio" || item.category === "image") && (
                      <button
                        className="icon-btn"
                        title={t("openInVideoEditor")}
                        aria-label={t("openInVideoEditor")}
                        onClick={() => onOpenInVideoEditor(item.absPath)}
                      >
                        <Clapperboard size={12} />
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
                      <FolderOpen size={12} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>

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
