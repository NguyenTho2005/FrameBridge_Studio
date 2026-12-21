import React, { useEffect, useRef, useState } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { AudioLines, File, FileUp, Film, Image as ImageIcon, RotateCcw, X } from "lucide-react";
import { ipc } from "../../lib/ipc";
import { attachmentError, attachmentLimit, type AttachmentDraft, type AttachmentRow } from "./attachmentState";
import { measureAttachmentFrames } from "./attachmentTiming";
import "./attachments.css";

const labels = {
  en: {
    drop: "Drop files here", types: "Images, video, audio and documents", attach: "Attach files",
    count: "Attachments", clear: "Remove all", remove: "Remove attachment", cancel: "Cancel import",
    retry: "Retry import", pending: "Importing…", failed: "Import failed", preview: "Attachment preview",
    close: "Close preview", clipboard: "Clipboard image", project: "Select a project before attaching files.",
    limit: `Up to ${attachmentLimit} attachments per message.`, rename: "Attachment display name",
  },
  vi: {
    drop: "Thả tài nguyên vào đây", types: "Hình ảnh, video, âm thanh và tài liệu", attach: "Đính kèm tệp",
    count: "Tệp đính kèm", clear: "Xóa tất cả", remove: "Xóa tệp đính kèm", cancel: "Hủy nhập",
    retry: "Thử nhập lại", pending: "Đang nhập…", failed: "Nhập thất bại", preview: "Xem trước tệp đính kèm",
    close: "Đóng xem trước", clipboard: "Ảnh từ bộ nhớ tạm", project: "Chọn dự án trước khi đính kèm tệp.",
    limit: `Tối đa ${attachmentLimit} tệp mỗi tin nhắn.`, rename: "Tên hiển thị của tệp",
  },
};

export async function pickChatAttachments(draft: AttachmentDraft) {
  try {
    draft.addPaths(await ipc.pickLocalPaths(false));
  } catch (error) {
    draft.setError(attachmentError(error));
  }
}

function AttachmentVisual({ row, thumbnail }: { row: AttachmentRow; thumbnail?: string | null }) {
  const mime = row.attachment?.mimeType ?? "";
  if (thumbnail) return <img src={thumbnail} alt="" loading="lazy" decoding="async" draggable={false} />;
  if (mime.startsWith("image/")) return <ImageIcon size={19} aria-hidden />;
  if (mime.startsWith("video/")) return <Film size={19} aria-hidden />;
  if (mime.startsWith("audio/")) return <AudioLines size={19} aria-hidden />;
  return <File size={19} aria-hidden />;
}

function fileSize(bytes: number, lang: "en" | "vi") {
  const units = ["B", "KB", "MB", "GB"];
  let unit = 0;
  while (bytes >= 1024 && unit < units.length - 1) {
    bytes /= 1024;
    unit++;
  }
  return `${new Intl.NumberFormat(lang, { maximumFractionDigits: unit ? 1 : 0 }).format(bytes)} ${units[unit]}`;
}

export function AttachmentComposer({ draft, lang, enabled, className = "", onSubmit, children }: {
  draft: AttachmentDraft;
  lang: "en" | "vi";
  enabled: boolean;
  className?: string;
  onSubmit?: React.FormEventHandler<HTMLFormElement>;
  children: React.ReactNode;
}) {
  const l = labels[lang];
  const { projectKind, projectId } = draft;
  const surface = useRef<HTMLDivElement>(null);
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const [highlight, setHighlight] = useState(false);
  const [preview, setPreview] = useState<string>();
  const [thumbs, setThumbs] = useState<Record<string, string | null>>({});
  const dialog = useRef<HTMLDialogElement>(null);
  const interactive = enabled && !draft.busy;

  useEffect(() => {
    setHighlight(false);
    if (!interactive || !isTauri()) return;
    let alive = true;
    let unlisten: (() => void) | undefined;
    let active = false;
    let inside = false;
    let frame = 0;
    let position: { x: number; y: number } | undefined;
    const hit = ({ x, y }: { x: number; y: number }) => {
      // GTK supplies widget coordinates even though the Tauri event wraps them in PhysicalPosition.
      const target = document.elementFromPoint(x, y);
      return Boolean(target && surface.current?.contains(target));
    };
    void getCurrentWebviewWindow().onDragDropEvent(({ payload }) => {
      if (!alive) return;
      if (payload.type === "leave" || payload.type === "drop") {
        cancelAnimationFrame(frame);
        frame = 0;
        setHighlight(false);
        active = false;
        if (payload.type === "drop" && payload.paths.length && hit(payload.position)) {
          measureAttachmentFrames("drop");
          draftRef.current.addPaths(payload.paths);
        } else if (inside) measureAttachmentFrames("drag-leave");
        inside = false;
        return;
      }
      if (payload.type === "enter") active = payload.paths.length > 0;
      if (!active) return;
      position = payload.position;
      if (!frame) frame = requestAnimationFrame(() => {
        frame = 0;
        if (!position) return;
        const next = hit(position);
        if (inside === next) return;
        inside = next;
        measureAttachmentFrames(next ? "drag-enter" : "drag-leave");
        setHighlight(next);
      });
    }).then((dispose) => { if (alive) unlisten = dispose; else dispose(); }).catch(() => {});
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      unlisten?.();
    };
  }, [interactive, draft.key]);

  useEffect(() => {
    if (!enabled || !draft.ready.length) return;
    let alive = true;
    const rows = draft.ready.filter((item) => !item.thumbnailDataUrl && !(item.id in thumbs)
      && (item.mimeType.startsWith("image/") || item.mimeType.startsWith("video/")));
    for (const item of rows) {
      void invoke<string | null>("chat_attachment_thumbnail", { path: item.path, workspace: projectKind, projectId }).catch(() => null).then((thumbnail) => {
        if (alive) setThumbs((state) => ({ ...state, [item.id]: thumbnail }));
      });
    }
    return () => { alive = false; };
    // Cache hydration follows the ready path list rather than rerunning for editable draft text.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, draft.key, JSON.stringify(draft.paths)]);

  useEffect(() => {
    setThumbs({});
    setPreview(undefined);
  }, [draft.key]);

  const selected = draft.rows.find((row) => row.requestId === preview && row.status === "ready");
  useEffect(() => {
    if (selected && !dialog.current?.open) dialog.current?.showModal();
    else if (!selected) dialog.current?.close();
  }, [selected]);
  const thumbnail = (row: AttachmentRow) => row.attachment?.thumbnailDataUrl ?? (row.attachment ? thumbs[row.attachment.id] : null);
  const error = draft.error === "limit" ? l.limit : draft.error;
  const body = <>
    {draft.rows.length > 0 && (
      <section className="chat-attachment-tray" aria-label={l.count}>
        <div className="chat-attachment-summary">
          <span aria-live="polite">{l.count} · {draft.rows.filter((row) => row.status !== "removing").length}</span>
          <button type="button" className="chat-attachment-clear" onClick={draft.removeAll} disabled={draft.busy}>{l.clear}</button>
        </div>
        <ul className="chat-attachment-list">
          {draft.rows.map((row) => (
            <li key={row.requestId} className="chat-attachment-card" data-state={row.status}>
              <button className="chat-attachment-visual" type="button" disabled={row.status !== "ready"}
                aria-label={`${l.preview} · ${row.name}`} onClick={() => setPreview(row.requestId)}>
                <AttachmentVisual row={row} thumbnail={thumbnail(row)} />
              </button>
              <div className="chat-attachment-copy">
                <span className="chat-attachment-name" title={row.name}>{row.name || l.clipboard}</span>
                {row.status === "importing" && <span role="status">
                  {l.pending} {row.progress !== undefined && `${row.progress}%`}
                </span>}
                {row.status === "failed" && <span role="alert" title={row.error}>{row.error?.replace(/^Validation failed: |^I\/O error: /, "") || l.failed}</span>}
                {row.attachment && <span>
                  {fileSize(row.attachment.sizeBytes, lang)}
                  {row.attachment.mediaMetadata.durationSecs != null && ` · ${row.attachment.mediaMetadata.durationSecs.toFixed(1)} s`}
                </span>}
              </div>
              {row.status === "failed" && (
                <button type="button" className="chat-attachment-icon" title={l.retry} aria-label={l.retry} onClick={() => draft.retry(row)}>
                  <RotateCcw size={13} aria-hidden />
                </button>
              )}
              <button type="button" className="chat-attachment-icon" title={row.status === "importing" ? l.cancel : l.remove}
                aria-label={`${row.status === "importing" ? l.cancel : l.remove} · ${row.name || l.clipboard}`}
                disabled={draft.busy || row.status === "removing"} onClick={() => draft.remove(row)}>
                <X size={14} aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      </section>
    )}
    {error && <p className="chat-attachment-error" role="alert">{error}</p>}
    {children}
  </>;
  return (
    <div ref={surface} className="chat-attachment-surface" data-file-drag={highlight}
      onKeyDownCapture={(event) => {
        if (!interactive || !isTauri() || event.repeat || !event.ctrlKey || event.key.toLowerCase() !== "v") return;
        const target = event.target;
        if (!(target instanceof HTMLTextAreaElement || target instanceof HTMLInputElement && target.hasAttribute("data-chat-prompt"))
            || target.closest("dialog")) return;
        event.preventDefault();
        const key = draft.key;
        // Handle Ctrl+V once. File managers can expose the same selection as URI data and plain text.
        void draft.paste(undefined, true).then((result) => {
          if (result?.kind === "text" && draftRef.current.key === key && target.isConnected && document.activeElement === target) {
            document.execCommand("insertText", false, result.text);
          }
        });
      }}
      onPasteCapture={(event) => {
        if (!interactive || !isTauri() || !(event.target instanceof HTMLElement) || event.target.closest("dialog")) return;
        const target = event.target;
        const text = event.clipboardData.getData("text/plain");
        const webviewImage = [...event.clipboardData.files].find((file) => /^image\/(png|jpeg|webp|gif)$/.test(file.type));
        const key = draft.key;
        event.preventDefault();
        void draft.paste(webviewImage).then((result) => {
          if (result?.kind !== "paths" && text && draftRef.current.key === key && document.activeElement === target) {
            document.execCommand("insertText", false, text);
          }
        });
      }}
    >
      {onSubmit ? <form className={className} onSubmit={onSubmit}>{body}</form> : <div className={className}>{body}</div>}
      <div className="chat-attachment-overlay" aria-hidden="true">
        <div><FileUp size={19} aria-hidden /><strong>{l.drop}</strong><small>{l.types}</small></div>
      </div>
      <dialog ref={dialog} className="chat-attachment-preview" aria-label={l.preview} onClose={() => setPreview(undefined)}>
        {selected && (
          <>
            <div className="chat-attachment-preview-heading">
              <strong>{selected.name}</strong>
              <button type="button" className="chat-attachment-icon" onClick={() => dialog.current?.close()} aria-label={l.close}>
                <X size={17} aria-hidden />
              </button>
            </div>
            <AttachmentVisual row={selected} thumbnail={thumbnail(selected)} />
            {!draft.busy && (
              <label className="field">
                {l.rename}
                <input key={selected.requestId} maxLength={120} defaultValue={selected.name}
                  onBlur={(event) => draft.rename(selected, event.currentTarget.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") event.currentTarget.blur();
                  }} />
              </label>
            )}
            <p>{selected.attachment?.mimeType} · {fileSize(selected.attachment?.sizeBytes ?? 0, lang)}</p>
          </>
        )}
      </dialog>
    </div>
  );
}
