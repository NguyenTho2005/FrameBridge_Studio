import { useEffect, useState } from "react";
import { ipc } from "../lib/ipc";

export function useMediaStreamUrl(path: string | null, version = 0) {
  const [result, setResult] = useState<{ path: string; version: number; url: string | null } | null>(null);
  useEffect(() => {
    if (!path) return;
    let active = true;
    void ipc.mediaStreamUrl(path)
      .then((url) => {
        if (active) setResult({ path, version, url: `${url}?v=${version}` });
      })
      .catch(() => {
        if (active) setResult({ path, version, url: null });
      });
    return () => { active = false; };
  }, [path, version]);
  const current = result?.path === path && result?.version === version ? result : null;
  return { url: current?.url ?? null, unavailable: current !== null && current.url === null };
}
