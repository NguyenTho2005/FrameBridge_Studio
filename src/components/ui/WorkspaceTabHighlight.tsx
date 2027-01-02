import { useLayoutEffect, useRef } from "react";

// Follow the actual button box so translated labels and compact layouts stay aligned.
export function WorkspaceTabHighlight({ activeTab }: { activeTab: string }) {
  const highlightRef = useRef<HTMLSpanElement>(null);

  useLayoutEffect(() => {
    const highlight = highlightRef.current;
    const tabs = highlight?.parentElement;
    if (!highlight || !tabs) return;

    const measure = () => {
      const active = tabs.querySelector<HTMLButtonElement>(".workspace-tab.active");
      if (!active || !active.offsetWidth) {
        highlight.removeAttribute("data-visible");
        return;
      }
      highlight.style.width = `${active.offsetWidth}px`;
      highlight.style.height = `${active.offsetHeight}px`;
      highlight.style.transform = `translate(${active.offsetLeft}px, ${active.offsetTop}px)`;
      highlight.dataset.visible = "true";
    };

    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(tabs);
    for (const button of tabs.querySelectorAll(".workspace-tab")) observer.observe(button);
    return () => observer.disconnect();
  }, [activeTab]);

  return <span ref={highlightRef} className="workspace-tab-highlight" aria-hidden="true" />;
}
