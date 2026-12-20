import { useEffect, useState, type ReactNode } from "react";

export function useExitPresence(open: boolean, duration: number) {
  const [retained, setRetained] = useState(open);
  useEffect(() => {
    if (open) {
      setRetained(true);
      return;
    }
    const timer = window.setTimeout(() => setRetained(false), duration);
    return () => window.clearTimeout(timer);
  }, [open, duration]);
  return open || retained;
}

export function AnimatedPresence({ open, children }: { open: boolean; children: ReactNode }) {
  return useExitPresence(open, 200) ? (
    <div className="surface-presence" data-closing={!open} inert={!open}>
      {children}
    </div>
  ) : null;
}
