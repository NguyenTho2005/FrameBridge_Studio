import React, { useEffect, useRef, useState } from "react";

interface TooltipState {
  text: string;
  x: number;
  y: number;
  below: boolean;
}

/**
 * Single shared tooltip layer for elements using the native `title` attribute.
 * Keeps the tooltip inside the Soft Neo-Brutalism design system (thick border,
 * hard offset shadow, soft 145ms fade/slide) without per-component wrappers.
 * Uses event delegation only; no polling and no idle animation.
 */
export const TooltipLayer: React.FC = () => {
  const [tip, setTip] = useState<TooltipState | null>(null);
  const tipRef = useRef<HTMLDivElement>(null);
  const activeRef = useRef<HTMLElement | null>(null);
  const savedTitleRef = useRef<string>("");
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    const clearTimer = () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };

    const hide = () => {
      clearTimer();
      const node = activeRef.current;
      if (node && savedTitleRef.current && !node.hasAttribute("title")) {
        node.setAttribute("title", savedTitleRef.current);
      }
      activeRef.current = null;
      savedTitleRef.current = "";
      setTip(null);
    };

    const showFor = (node: HTMLElement) => {
      const text = node.getAttribute("title")?.trim();
      if (!text) return;
      // Avoid hijacking the tooltip while the user is typing in form fields.
      if (node.matches("input, textarea")) return;
      clearTimer();
      timerRef.current = window.setTimeout(() => {
        const current = activeRef.current;
        if (!current || !current.isConnected) return;
        const rect = current.getBoundingClientRect();
        const below = rect.top < 60;
        setTip({
          text,
          x: Math.max(12, Math.min(window.innerWidth - 12, rect.left + rect.width / 2)),
          y: below ? rect.bottom + 9 : rect.top - 9,
          below,
        });
        if (current.hasAttribute("title")) {
          current.removeAttribute("title");
        }
      }, 280);
    };

    const onOver = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const node = target.closest<HTMLElement>("[title]");
      if (!node || node === activeRef.current) return;
      if (activeRef.current) hide();
      activeRef.current = node;
      savedTitleRef.current = node.getAttribute("title") ?? "";
      showFor(node);
    };

    const onOut = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const from = target.closest("[title]") ?? activeRef.current;
      const to = event.relatedTarget;
      if (activeRef.current && from === activeRef.current) {
        if (to instanceof Node && activeRef.current.contains(to)) return;
        hide();
      }
    };

    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") hide();
    };

    document.addEventListener("pointerover", onOver, true);
    document.addEventListener("pointerout", onOut, true);
    document.addEventListener("pointerdown", hide, true);
    window.addEventListener("blur", hide);
    window.addEventListener("keydown", onKey);
    return () => {
      clearTimer();
      document.removeEventListener("pointerover", onOver, true);
      document.removeEventListener("pointerout", onOut, true);
      document.removeEventListener("pointerdown", hide, true);
      window.removeEventListener("blur", hide);
      window.removeEventListener("keydown", onKey);
      const node = activeRef.current;
      if (node && savedTitleRef.current && !node.hasAttribute("title")) {
        node.setAttribute("title", savedTitleRef.current);
      }
    };
  }, []);

  // Keep the tooltip horizontally inside the viewport once its width is known.
  useEffect(() => {
    const el = tipRef.current;
    if (!el || !tip) return;
    const rect = el.getBoundingClientRect();
    const half = rect.width / 2;
    const clampedX = Math.max(12 + half, Math.min(window.innerWidth - 12 - half, tip.x));
    if (Math.abs(clampedX - tip.x) > 1) {
      const left = Math.max(12, Math.min(window.innerWidth - rect.width - 12, clampedX - half));
      el.style.left = `${left}px`;
    } else {
      el.style.left = `${Math.max(12, Math.min(window.innerWidth - rect.width - 12, tip.x - half))}px`;
    }
  }, [tip]);

  if (!tip) return null;

  return (
    <div
      ref={tipRef}
      className={`ui-tooltip ${tip.below ? "below" : "above"}`}
      role="tooltip"
      style={{ top: tip.y }}
    >
      {tip.text}
    </div>
  );
};
