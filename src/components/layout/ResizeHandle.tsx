import React, { useState } from "react";

import { useI18n } from "../../i18n/I18nContext";

interface ResizeHandleProps {
  direction: "vertical" | "horizontal";
  onDragDelta: (delta: number) => void;
  onDragEnd: () => void;
}

export const ResizeHandle: React.FC<ResizeHandleProps> = ({
  direction,
  onDragDelta,
  onDragEnd,
}) => {
  const { t } = useI18n();
  const [dragging, setDragging] = useState(false);

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !e.isPrimary) return;
    e.preventDefault();
    const target = e.currentTarget;
    target.focus({ preventScroll: true });
    target.setPointerCapture(e.pointerId);
    setDragging(true);
    let lastPos = direction === "vertical" ? e.clientX : e.clientY;
    let rafId = 0;
    let accum = 0;

    const flush = () => {
      rafId = 0;
      if (accum !== 0) {
        onDragDelta(accum);
        accum = 0;
      }
    };

    const onMove = (ev: PointerEvent) => {
      if (ev.pointerId !== e.pointerId) return;
      const current = direction === "vertical" ? ev.clientX : ev.clientY;
      const delta = current - lastPos;
      if (delta !== 0) {
        lastPos = current;
        accum += delta;
        if (!rafId) rafId = requestAnimationFrame(flush);
      }
    };

    const onUp = (ev: PointerEvent) => {
      if (ev.pointerId !== e.pointerId) return;
      cancelAnimationFrame(rafId);
      flush();
      setDragging(false);
      onDragEnd();
      target.removeEventListener("pointermove", onMove);
      target.removeEventListener("pointerup", onUp);
      target.removeEventListener("pointercancel", onUp);
      target.removeEventListener("lostpointercapture", onUp);
    };

    target.addEventListener("pointermove", onMove);
    target.addEventListener("pointerup", onUp);
    target.addEventListener("pointercancel", onUp);
    target.addEventListener("lostpointercapture", onUp);
  };

  return (
    <div
      role="separator"
      aria-orientation={direction}
      aria-label={t("resizePanel")}
      tabIndex={0}
      onKeyDown={(event) => {
        const backward = direction === "vertical" ? "ArrowLeft" : "ArrowUp";
        const forward = direction === "vertical" ? "ArrowRight" : "ArrowDown";
        if (event.key !== backward && event.key !== forward) return;
        event.preventDefault();
        onDragDelta((event.key === backward ? -1 : 1) * (event.shiftKey ? 32 : 8));
        onDragEnd();
      }}
      onPointerDown={onPointerDown}
      className={`${
        direction === "vertical" ? "resize-handle-v" : "resize-handle-h"
      } ${dragging ? "active" : ""}`}
    />
  );
};
