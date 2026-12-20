import { useMemo, useState, type UIEvent } from "react";
import { computeVirtualWindow } from "../lib/format";

export function useVirtualList<T>(
  items: T[],
  itemHeight: number,
  viewportHeight: number,
  overscan = 4
) {
  const [scrollTop, setScrollTop] = useState(0);

  const windowSlice = useMemo(
    () =>
      computeVirtualWindow(
        items.length,
        scrollTop,
        viewportHeight,
        itemHeight,
        overscan
      ),
    [items.length, scrollTop, viewportHeight, itemHeight, overscan]
  );

  const visibleItems = useMemo(
    () => items.slice(windowSlice.startIndex, windowSlice.endIndex),
    [items, windowSlice.startIndex, windowSlice.endIndex]
  );

  const onScroll = (e: UIEvent<HTMLDivElement>) => {
    setScrollTop(e.currentTarget.scrollTop);
  };

  return {
    visibleItems,
    ...windowSlice,
    onScroll,
  };
}
