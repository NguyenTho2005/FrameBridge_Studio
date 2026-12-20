export const MENU_GUTTER = 10;
export const MENU_GAP = 6;

type AnchorBounds = Pick<DOMRect, "left" | "right" | "top" | "bottom">;

export function getMenuSpace(anchor: AnchorBounds, viewportHeight: number) {
  return {
    above: Math.max(0, anchor.top - MENU_GUTTER - MENU_GAP),
    below: Math.max(0, viewportHeight - anchor.bottom - MENU_GUTTER - MENU_GAP),
  };
}

export function placeFloatingMenu(
  anchor: AnchorBounds,
  width: number,
  height: number,
  viewportWidth: number,
  viewportHeight: number,
  preferUp: boolean,
  alignRight: boolean,
) {
  const { above, below } = getMenuSpace(anchor, viewportHeight);
  const up = preferUp ? height <= above || above > below : height > below && above > below;
  const left = alignRight ? anchor.right - width : anchor.left;
  return {
    direction: up ? "up" : "down",
    left: Math.max(MENU_GUTTER, Math.min(left, viewportWidth - width - MENU_GUTTER)),
    top: up ? anchor.top - MENU_GAP - height : anchor.bottom + MENU_GAP,
  };
}
