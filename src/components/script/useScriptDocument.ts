import { useCallback, useEffect, useRef, useState } from "react";
import { ipc } from "../../lib/ipc";
import type { Project, ScriptDoc } from "../../types";
import { emptyProduction, newScript } from "./scriptModel";

const pendingWrites = new Map<string, Promise<ScriptDoc>>();

export function useScriptDocument(project: Project, language: string) {
  const [doc, setDoc] = useState<ScriptDoc | null>(null);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [recovery, setRecovery] = useState<ScriptDoc | null>(null);
  const latest = useRef<ScriptDoc | null>(null);
  const saved = useRef<ScriptDoc | null>(null);
  const mounted = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const checkpoint = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const fallback = useRef(newScript(project, language));
  const id = project.id;
  const key = "framebridge.script-recovery." + id;

  const remember = useCallback(() => {
    if (!latest.current || latest.current === saved.current) return;
    try {
      localStorage.setItem(key, JSON.stringify({ base: saved.current?.updatedAt ?? "", doc: latest.current }));
    } catch { /* The workspace can continue with SQLite when local storage is full. */ }
  }, [key]);

  const persist = useCallback((snapshotLabel?: string): Promise<ScriptDoc> => {
    clearTimeout(timer.current);
    const draft = latest.current;
    if (!draft) return Promise.reject(new Error("Script not loaded"));
    const previous = pendingWrites.get(id);
    if (!snapshotLabel && draft === saved.current && !previous) return Promise.resolve(draft);
    if (mounted.current) setSaving(true);
    // Wait for an earlier save of this project, even after its editor has been unmounted.
    const write = (previous ?? Promise.resolve(saved.current)).then(async () => {
      const { id: _id, updatedAt: _updated, ...input } = draft;
      const result = await ipc.saveScriptDoc({
        ...input, expectedRevision: saved.current?.updatedAt ?? "", snapshotLabel,
      });
      saved.current = result;
      if (latest.current === draft) {
        latest.current = result;
        try { localStorage.removeItem(key); } catch { /* SQLite write already succeeded. */ }
        if (mounted.current) {
          setDoc(result);
          setDirty(false);
        }
      } else {
        remember();
      }
      return result;
    });
    pendingWrites.set(id, write);
    void write.then(() => {
      if (mounted.current) setError("");
    }, (failure) => {
      remember();
      if (mounted.current) setError(String(failure));
    }).finally(() => {
      if (pendingWrites.get(id) !== write) return;
      pendingWrites.delete(id);
      if (mounted.current) setSaving(false);
    });
    return write;
  }, [id, key, remember]);

  const edit = useCallback((change: (draft: ScriptDoc) => ScriptDoc) => {
    if (!latest.current) return;
    latest.current = change(latest.current);
    setDoc(latest.current);
    setDirty(true);
    clearTimeout(timer.current);
    clearTimeout(checkpoint.current);
    checkpoint.current = setTimeout(remember, 200);
    timer.current = setTimeout(() => { void persist().catch(() => {}); }, 650);
  }, [persist, remember]);

  useEffect(() => {
    mounted.current = true;
    let alive = true;
    void (async () => {
      await pendingWrites.get(id)?.catch(() => {});
      const stored = await ipc.getScriptDoc(id) ?? fallback.current;
      if (!alive) return;
      stored.production ??= emptyProduction();
      saved.current = stored;
      latest.current = stored;
      setDoc(stored);
      try {
        const raw = localStorage.getItem(key);
        if (!raw) return;
        const draft = JSON.parse(raw) as { base: string; doc: ScriptDoc };
        if (draft.doc?.projectId !== id || !draft.doc.production) return;
        if (draft.base === stored.updatedAt) edit(() => draft.doc);
        else setRecovery(draft.doc);
      } catch { /* A malformed recovery entry cannot replace the persisted document. */ }
    })().catch((failure) => { if (alive) setError(String(failure)); });
    window.addEventListener("pagehide", remember);
    return () => {
      alive = false;
      mounted.current = false;
      window.removeEventListener("pagehide", remember);
      clearTimeout(timer.current);
      clearTimeout(checkpoint.current);
      if (latest.current && latest.current !== saved.current) {
        remember();
        void persist().catch(() => {});
      }
    };
  }, [id, key, edit, persist, remember]);

  return { doc, error, saving, dirty, recovery, setRecovery, edit, persist };
}
