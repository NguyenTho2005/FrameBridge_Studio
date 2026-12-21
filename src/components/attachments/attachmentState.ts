import { measureAttachmentFrames } from "./attachmentTiming";
import { useCallback, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type ProjectKind = "studio" | "editor";
export type Attachment = {
  id: string;
  originalFilename: string;
  path: string;
  reference: string;
  mimeType: string;
  sizeBytes: number;
  mediaMetadata: { durationSecs?: number | null; width?: number | null; height?: number | null };
  thumbnailDataUrl?: string | null;
};
export type AttachmentRow = {
  requestId: string;
  name: string;
  source?: string;
  attachment?: Attachment;
  status: "importing" | "ready" | "failed" | "removing";
  progress?: number;
  error?: string;
};
type Draft = { prompt: string; rows: AttachmentRow[]; preferences: Record<string, string>; busy: boolean; error?: string };
type Scope = { projectId: string | null; projectKind: ProjectKind; surface: string };
type ClipboardResult =
  | { kind: "paths"; paths: string[] }
  | { kind: "image"; attachment: Attachment }
  | { kind: "text"; text: string }
  | { kind: "empty" };

const empty: Draft = { prompt: "", rows: [], preferences: {}, busy: false };
const drafts = new Map<string, Draft>();
const subscribers = new Map<string, Set<() => void>>();
const prefix = "framebridge.chat-draft.";
export const attachmentLimit = 24;

export function draftKey(surface: string, projectId: string | null) {
  return projectId ? prefix + surface + "." + projectId : "";
}

function read(key: string): Draft {
  if (!key) return empty;
  let draft = drafts.get(key);
  if (!draft) {
    draft = empty;
    try {
      const raw = localStorage.getItem(key);
      if (raw) {
        const saved = JSON.parse(raw) as Draft;
        draft = { ...empty, ...saved, busy: false };
      }
    } catch { /* Storage may be unavailable in private sessions. */ }
    drafts.set(key, draft);
  }
  return draft;
}

function update(key: string, transform: (draft: Draft) => Draft, persist = true) {
  if (!key) return;
  const previous = read(key);
  const draft = transform(previous);
  if (draft === previous) return;
  drafts.set(key, draft);
  if (persist) {
    const rows = draft.rows.filter((row) => row.status === "ready").map(({ attachment, ...row }) => ({
      ...row,
      attachment: attachment ? { ...attachment, thumbnailDataUrl: undefined } : undefined,
    }));
    try {
      localStorage.setItem(key, JSON.stringify({ prompt: draft.prompt, rows, preferences: draft.preferences }));
    } catch { /* Keep the in-memory draft if the storage quota is exhausted. */ }
  }
  subscribers.get(key)?.forEach((listener) => listener());
}

export function mergeReadyRow(rows: AttachmentRow[], requestId: string, attachment: Attachment) {
  if (rows.some((entry) => entry.requestId !== requestId && entry.status === "ready" && entry.attachment?.id === attachment.id)) {
    return rows.filter((entry) => entry.requestId !== requestId);
  }
  return rows.map((entry): AttachmentRow => entry.requestId === requestId && entry.status === "importing"
    ? { ...entry, name: attachment.originalFilename, attachment, status: "ready" } : entry);
}

function alterRow(key: string, id: string, action: (row: AttachmentRow) => AttachmentRow, persist = false) {
  update(key, (draft) => ({ ...draft, rows: draft.rows.map((row) => row.requestId === id ? action(row) : row) }), persist);
}

export function attachmentError(error: unknown) {
  if (error && typeof error === "object" && "message" in error) return String(error.message);
  return String(error);
}

type Progress = { requestId: string; bytes: number; total: number };
const pending = new Map<string, string>();
let progressListener: Promise<() => void> | undefined;

function listenToProgress(requestId: string, key: string) {
  pending.set(requestId, key);
  progressListener ??= listen<Progress>("attachment:progress", ({ payload }) => {
    const key = pending.get(payload.requestId);
    if (!key || payload.total <= 0) return;
    const progress = Math.min(99, Math.floor(payload.bytes / payload.total * 100));
    alterRow(key, payload.requestId, (row) => row.status === "importing" ? { ...row, progress } : row);
  }).catch(() => () => {});
  return () => {
    pending.delete(requestId);
    if (pending.size === 0 && progressListener) {
      void progressListener.then((unlisten) => unlisten());
      progressListener = undefined;
    }
  };
}

async function runPathImport(scope: Scope, row: AttachmentRow, onImported?: (id: string) => void) {
  const key = draftKey(scope.surface, scope.projectId);
  const id = scope.projectId;
  if (!id) return;
  const release = listenToProgress(row.requestId, key);
  try {
    const attachment = await invoke<Attachment>("import_chat_attachment", {
      workspace: scope.projectKind, projectId: id, requestId: row.requestId, path: row.source,
    });
    measureAttachmentFrames("thumbnail-ready");
    update(key, (draft) => ({ ...draft, rows: mergeReadyRow(draft.rows, row.requestId, attachment) }));
    onImported?.(id);
  } catch (error) {
    alterRow(key, row.requestId, (entry) => entry.status === "importing"
      ? { ...entry, status: "failed", error: attachmentError(error) } : entry);
  } finally {
    release();
  }
}

export function enqueueAttachmentPaths(scope: Scope, paths: string[], onImported?: (id: string) => void) {
  const key = draftKey(scope.surface, scope.projectId);
  if (!key || read(key).busy) return;
  const existing = read(key).rows;
  const reserved = new Set(existing.filter((entry) => entry.status !== "removing").flatMap((entry) => [entry.source, entry.attachment?.path]));
  const unique = [...new Set(paths)].filter((path) => !reserved.has(path));
  const capacity = Math.max(0, attachmentLimit - existing.length);
  const rows = unique.slice(0, capacity).map((source): AttachmentRow => ({
    requestId: crypto.randomUUID(), name: source.split(/[\\/]/).at(-1) || source, source, status: "importing",
  }));
  if (rows.length > 0) measureAttachmentFrames(rows.length > 1 ? "insert-batch" : "insert");
  update(key, (draft) => ({ ...draft, rows: [...draft.rows, ...rows], error: unique.length > capacity ? "limit" : undefined }), false);
  for (const row of rows) void runPathImport(scope, row, onImported);
}

const clipboardRequests = new Set<string>();
async function enqueueClipboard(scope: Scope, onImported?: (id: string) => void, webviewImage?: File, includeText = false) {
  const id = scope.projectId;
  const key = draftKey(scope.surface, id);
  if (!id || read(key).busy || clipboardRequests.has(key)) return;
  const capacity = read(key).rows.length < attachmentLimit;
  if (!capacity && webviewImage) {
    update(key, (draft) => ({ ...draft, error: "limit" }), false);
    return;
  }
  const requestId = crypto.randomUUID();
  const row: AttachmentRow = { requestId, name: "", status: "importing" };
  clipboardRequests.add(key);
  const addPlaceholder = () => update(key, (draft) => ({ ...draft, rows: [...draft.rows, row], error: undefined }), false);
  if (webviewImage) addPlaceholder();
  const removePlaceholder = () => update(key, (draft) => ({ ...draft, rows: draft.rows.filter((entry) => entry.requestId !== requestId) }), false);
  try {
    let result: ClipboardResult;
    try {
      result = await invoke<ClipboardResult>("paste_chat_attachment", { workspace: scope.projectKind, projectId: id, requestId, includeText });
    } catch (error) {
      if (!webviewImage) throw error;
      result = { kind: "empty" };
    }
    if (result.kind === "empty" && webviewImage && read(key).rows.some((item) => item.requestId === requestId && item.status === "importing")) {
      if (webviewImage.size > 32 * 1024 * 1024) throw new Error("Clipboard image exceeds the 32 MiB limit");
      const bytes = await webviewImage.arrayBuffer();
      if (!read(key).rows.some((item) => item.requestId === requestId && item.status === "importing")) return;
      const attachment = await invoke<Attachment>("import_webview_clipboard_image", bytes, { headers: {
        "x-framebridge-project": id,
        "x-framebridge-request": requestId,
        "x-framebridge-workspace": scope.projectKind,
        "x-framebridge-image-type": webviewImage.type,
      } });
      result = { kind: "image", attachment };
    }
    if (result.kind === "text") return result;
    if (result.kind === "image") {
      if (!webviewImage && !capacity) {
        update(key, (draft) => ({ ...draft, error: "limit" }), false);
        return result;
      }
      measureAttachmentFrames("clipboard-ready");
      if (!webviewImage && read(key).rows.length < attachmentLimit) addPlaceholder();
      update(key, (draft) => ({ ...draft, rows: mergeReadyRow(draft.rows, requestId, result.attachment) }));
      onImported?.(id);
    } else {
      if (webviewImage) removePlaceholder();
      if (result.kind === "paths") {
        enqueueAttachmentPaths(scope, result.paths, onImported);
      }
    }
    return result;
  } catch (error) {
    if (webviewImage) {
      alterRow(key, requestId, (entry) => entry.status === "importing" ? { ...entry, status: "failed", error: attachmentError(error) } : entry);
    }
  } finally {
    clipboardRequests.delete(key);
  }
}

function removeRow(key: string, row: AttachmentRow) {
  if (row.status === "importing") void invoke("cancel_attachment_import", { requestId: row.requestId }).catch(() => {});
  if (row.status === "removing") return;
  measureAttachmentFrames("remove");
  const remove = () => update(key, (draft) => ({ ...draft, rows: draft.rows.filter((entry) => entry.requestId !== row.requestId) }));
  if (document.querySelector(".studio-shell.reduced-motion") || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    remove();
    return;
  }
  alterRow(key, row.requestId, (entry) => ({ ...entry, status: "removing" }), true);
  window.setTimeout(remove, 140);
}

export function finishAttachmentSubmission(key: string, success: boolean, sentPrompt: string, paths: string[]) {
  update(key, (draft) => ({
    ...draft,
    busy: false,
    prompt: success && draft.prompt.trim() === sentPrompt.trim() ? "" : draft.prompt,
    rows: success ? draft.rows.filter((row) => !row.attachment || !paths.includes(row.attachment.path)) : draft.rows,
  }));
}

export function useAttachmentDraft(scope: Scope, onImported?: (id: string) => void) {
  const key = draftKey(scope.surface, scope.projectId);
  const subscribe = useCallback((listener: () => void) => {
    const group = subscribers.get(key) ?? new Set();
    group.add(listener);
    subscribers.set(key, group);
    return () => {
      group.delete(listener);
      if (group.size > 0) return;
      subscribers.delete(key);
      const current = drafts.get(key);
      if (current && !current.busy && !current.rows.some((row) => row.status === "importing")) {
        drafts.set(key, {
          ...current,
          rows: current.rows.map((row) => row.attachment
            ? { ...row, attachment: { ...row.attachment, thumbnailDataUrl: undefined } } : row),
        });
      }
    };
  }, [key]);
  const draft = useSyncExternalStore(subscribe, () => read(key));
  const rows = draft.rows;
  const ready = rows.filter((row) => row.status === "ready").flatMap((row) => row.attachment ? [row.attachment] : []);
  return {
    ...draft, key, ready, projectKind: scope.projectKind, projectId: scope.projectId,
    paths: ready.map((attachment) => attachment.path),
    originalNames: Object.fromEntries(ready.map((attachment) => [attachment.path, attachment.originalFilename])),
    blocked: rows.some((row) => row.status === "importing" || row.status === "failed"),
    setPrompt: (prompt: string) => update(key, (state) => ({ ...state, prompt })),
    setPreference: (name: string, value: string) => update(key, (state) => ({ ...state, preferences: { ...state.preferences, [name]: value } })),
    setError: (error?: string) => update(key, (state) => ({ ...state, error }), false),
    beginSubmission: () => {
      const current = read(key);
      if (!key || current.busy) return false;
      if (clipboardRequests.has(key) || current.rows.some((row) => row.status === "importing" || row.status === "failed")) return false;
      update(key, (state) => ({ ...state, busy: true, error: undefined }), false);
      return true;
    },
    finishSubmission: (success: boolean, text: string, paths: string[]) => finishAttachmentSubmission(key, success, text, paths),
    addPaths: (paths: string[]) => enqueueAttachmentPaths(scope, paths, onImported),
    paste: (webviewImage?: File, includeText?: boolean) => enqueueClipboard(scope, onImported, webviewImage, includeText),
    remove: (row: AttachmentRow) => removeRow(key, row),
    removeAll: () => read(key).rows.forEach((row) => removeRow(key, row)),
    retry: (row: AttachmentRow) => {
      if (!row.source) {
        removeRow(key, row);
        void enqueueClipboard(scope, onImported);
        return;
      }
      const next: AttachmentRow = { ...row, status: "importing", progress: undefined, error: undefined, requestId: crypto.randomUUID() };
      alterRow(key, row.requestId, () => next);
      void runPathImport(scope, next, onImported);
    },
    rename: (row: AttachmentRow, name: string) => {
      if (!row.attachment || !name.trim()) return;
      alterRow(key, row.requestId, (entry) => ({
        ...entry, name: name.trim(),
      }), true);
    },
  };
}

export type AttachmentDraft = ReturnType<typeof useAttachmentDraft>;
