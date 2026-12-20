import { getMenuSpace, placeFloatingMenu } from "./floatingPlacement";
import { useLayoutEffect, useRef, type ComponentPropsWithoutRef } from "react";

interface FloatingMenuProps extends ComponentPropsWithoutRef<"div"> {
  open: boolean;
  alignRight?: boolean;
  openUp?: boolean;
}

export function FloatingMenu({
  open, alignRight = false, openUp = false, className = "", ...props
}: FloatingMenuProps) {
  const ref = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const menu = ref.current;
    const anchor = menu?.parentElement;
    if (!menu || !anchor || !menu.showPopover) return;
    if (!menu.matches(":popover-open")) menu.showPopover();
    menu.dataset.floating = "true";
    menu.style.setProperty("--menu-min-width", menu.style.minWidth || "0px");
    menu.style.setProperty("--menu-limit", menu.style.maxHeight || "400px");

    const position = () => {
      const box = anchor.getBoundingClientRect();
      const { above, below } = getMenuSpace(box, window.innerHeight);
      menu.style.setProperty("--menu-anchor-width", `${box.width}px`);
      menu.style.setProperty("--menu-room", `${Math.max(above, below)}px`);
      const placement = placeFloatingMenu(
        box, menu.offsetWidth, menu.offsetHeight, window.innerWidth, window.innerHeight, openUp, alignRight,
      );
      menu.style.left = `${placement.left}px`;
      menu.style.top = `${placement.top}px`;
      menu.dataset.direction = placement.direction;
    };

    position();
    const resize = new ResizeObserver(position);
    resize.observe(anchor);
    resize.observe(menu);
    const onScroll = (event: Event) => {
      if (!(event.target instanceof Node && menu.contains(event.target))) position();
    };
    window.addEventListener("resize", position);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      resize.disconnect();
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [alignRight, openUp]);

  const supportsPopover = typeof HTMLElement.prototype.showPopover === "function";

  return (
    <div
      {...props}
      ref={ref}
      popover={supportsPopover ? "manual" : undefined}
      className={`flat-select-menu ${alignRight ? "align-right" : ""} ${openUp ? "open-up" : ""} ${className}`}
      data-closing={!open}
      inert={!open}
    />
  );
}
