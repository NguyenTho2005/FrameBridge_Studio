export interface FlatSelectOption {
  value: string;
  label: string;
  meta?: string;
  group?: string;
  disabled?: boolean;
}

export function stepHighlightIndex(
  current: number,
  delta: 1 | -1,
  count: number
): number {
  if (count <= 0) return -1;
  if (current < 0) return delta > 0 ? 0 : count - 1;
  return (current + delta + count) % count;
}

export function filterSelectOptions(
  options: FlatSelectOption[],
  query: string
): FlatSelectOption[] {
  const q = query.trim().toLowerCase();
  if (!q) return options;
  return options.filter(
    (o) =>
      o.label.toLowerCase().includes(q) ||
      o.value.toLowerCase().includes(q) ||
      (o.group ?? "").toLowerCase().includes(q) ||
      (o.meta ?? "").toLowerCase().includes(q)
  );
}
