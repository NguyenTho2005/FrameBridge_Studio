import React, { useEffect, useId, useMemo, useRef, useState } from "react";
import { FloatingMenu } from "./FloatingMenu";
import { useExitPresence } from "./AnimatedPresence";
import { Check, ChevronDown, Search } from "lucide-react";
import { computeVirtualWindow } from "../../lib/format";
import {
  filterSelectOptions,
  stepHighlightIndex,
  type FlatSelectOption,
} from "./selectHelpers";

export type { FlatSelectOption };

interface FlatSelectProps {
  value: string;
  options: FlatSelectOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  alignRight?: boolean;
  openUp?: boolean;
  triggerClassName?: string;
  menuClassName?: string;
  minMenuWidth?: number;
  leadingIcon?: React.ReactNode;
  ariaLabel?: string;
  title?: string;
  compact?: boolean;
}

export const FlatSelect: React.FC<FlatSelectProps> = ({
  value,
  options,
  onChange,
  placeholder = "Select...",
  disabled = false,
  alignRight = false,
  openUp = false,
  triggerClassName,
  menuClassName,
  minMenuWidth,
  leadingIcon,
  ariaLabel,
  title,
  compact = false,
}) => {
  const [open, setOpen] = useState(false);
  const menuPresent = useExitPresence(open, 160);
  const [highlight, setHighlight] = useState(-1);
  const wrapRef = useRef<HTMLDivElement>(null);
  const listId = useId();

  const selectedOpt = useMemo(
    () => options.find((o) => o.value === value),
    [options, value]
  );

  useEffect(() => {
    if (!open) return;
    const onDocDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocDown);
    return () => document.removeEventListener("mousedown", onDocDown);
  }, [open]);

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (disabled) return;
    if (!open) {
      if (["Enter", " ", "ArrowDown", "ArrowUp"].includes(e.key)) {
        e.preventDefault();
        setOpen(true);
        const idx = options.findIndex((o) => o.value === value);
        setHighlight(idx >= 0 ? idx : 0);
      }
      return;
    }

    if (e.key === "Escape" || e.key === "Tab") {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
      }
      setOpen(false);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setHighlight((h) => stepHighlightIndex(h, 1, options.length));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setHighlight((h) => stepHighlightIndex(h, -1, options.length));
    } else if (e.key === "Home") {
      e.preventDefault();
      setHighlight(options.length > 0 ? 0 : -1);
    } else if (e.key === "End") {
      e.preventDefault();
      setHighlight(options.length - 1);
    } else if ((e.key === "Enter" || e.key === " ") && highlight >= 0 && options[highlight]) {
      e.preventDefault();
      const chosen = options[highlight];
      if (!chosen.disabled) {
        onChange(chosen.value);
        setOpen(false);
      }
    }
  };

  return (
    <div ref={wrapRef} className="flat-select-wrap">
      <button
        type="button"
        role="combobox"
        aria-label={ariaLabel}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={menuPresent ? listId : undefined}
        aria-activedescendant={open && options[highlight] ? `${listId}-${highlight}` : undefined}
        disabled={disabled}
        title={title ?? selectedOpt?.label ?? placeholder}
        className={`flat-select-trigger ${triggerClassName ?? ""}`}
        style={
          compact && !triggerClassName
            ? { minHeight: 28, padding: "2px 8px", fontSize: 12 }
            : undefined
        }
        onClick={() => {
          if (disabled) return;
          setOpen((v) => !v);
          const idx = options.findIndex((o) => o.value === value);
          setHighlight(idx >= 0 ? idx : 0);
        }}
        onKeyDown={handleKeyDown}
      >
        <span className="row ellipsis" style={{ gap: 5, minWidth: 0 }}>
          {leadingIcon}
          <span className="ellipsis">
            {selectedOpt ? selectedOpt.label : placeholder}
          </span>
        </span>
        <ChevronDown className="flat-select-chevron" aria-hidden="true" size={12} style={{ flexShrink: 0, color: "var(--text-muted)" }} />
      </button>

      {menuPresent && (
        <FloatingMenu open={open} alignRight={alignRight} openUp={openUp} role="listbox"
          id={listId} aria-label={ariaLabel} className={menuClassName}
          style={{ minWidth: minMenuWidth, maxHeight: 260, overflowY: "auto" }}
        >
          {options.map((opt, idx) => {
            const isSel = opt.value === value;
            const isHi = idx === highlight;
            return (
              <div
                key={opt.value}
                id={`${listId}-${idx}`}
                role="option"
                aria-selected={isSel}
                aria-disabled={opt.disabled || undefined}
                className={`flat-select-option ${isSel ? "selected" : ""} ${
                  isHi ? "highlighted" : ""
                }`}
                onMouseEnter={() => setHighlight(idx)}
                onClick={() => {
                  if (opt.disabled) return;
                  onChange(opt.value);
                  setOpen(false);
                }}
              >
                <span className="ellipsis" title={opt.label}>
                  {opt.label}
                </span>
                <span className="row" style={{ gap: 4, flexShrink: 0 }}>
                  {opt.meta && (
                    <span className="muted" style={{ fontSize: 10.5 }}>
                      {opt.meta}
                    </span>
                  )}
                  {isSel && <Check size={12} />}
                </span>
              </div>
            );
          })}
        </FloatingMenu>
      )}
    </div>
  );
};

interface SearchableSelectProps {
  value: string;
  options: FlatSelectOption[];
  onChange: (value: string) => void;
  placeholder: string;
  searchPlaceholder: string;
  disabled?: boolean;
  openUp?: boolean;
  alignRight?: boolean;
  triggerClassName?: string;
  leadingIcon?: React.ReactNode;
  triggerLabel?: string;
  minMenuWidth?: number;
  ariaLabel?: string;
  menuHeader?: React.ReactNode;
  banner?: React.ReactNode;
  footer?: React.ReactNode | ((close: () => void) => React.ReactNode);
}

const OPTION_ROW_H = 34;

export const SearchableSelect: React.FC<SearchableSelectProps> = ({
  value,
  options,
  onChange,
  placeholder,
  searchPlaceholder,
  disabled = false,
  openUp = false,
  alignRight = false,
  triggerClassName,
  leadingIcon,
  triggerLabel,
  minMenuWidth = 260,
  ariaLabel,
  menuHeader,
  banner,
  footer,
}) => {
  const [open, setOpen] = useState(false);
  const menuPresent = useExitPresence(open, 160);
  const [query, setQuery] = useState("");
  const [scrollTop, setScrollTop] = useState(0);
  const [highlight, setHighlight] = useState(0);
  const wrapRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const selectedOpt = useMemo(
    () => options.find((o) => o.value === value),
    [options, value]
  );

  const filtered = useMemo(
    () => filterSelectOptions(options, query),
    [options, query]
  );

  const virt = useMemo(
    () => computeVirtualWindow(filtered.length, scrollTop, 210, OPTION_ROW_H, 5),
    [filtered.length, scrollTop]
  );

  useEffect(() => {
    if (!open) return;
    setScrollTop(0);
    setHighlight(0);
    const focusTimer = window.setTimeout(() => searchRef.current?.focus({ preventScroll: true }), 0);
    const onDocDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocDown);
    return () => {
      window.clearTimeout(focusTimer);
      document.removeEventListener("mousedown", onDocDown);
    };
  }, [open]);

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      setOpen(false);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setHighlight((h) => stepHighlightIndex(h, 1, filtered.length));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setHighlight((h) => stepHighlightIndex(h, -1, filtered.length));
    } else if (e.key === "Enter" && filtered[highlight]) {
      e.preventDefault();
      onChange(filtered[highlight].value);
      setOpen(false);
      setQuery("");
    }
  };

  return (
    <div ref={wrapRef} className="flat-select-wrap">
      <button
        type="button"
        role="combobox"
        aria-label={ariaLabel}
        aria-expanded={open}
        aria-haspopup="listbox"
        disabled={disabled}
        title={selectedOpt?.label ?? (value || placeholder)}
        className={`flat-select-trigger ${triggerClassName ?? ""}`}
        onClick={() => !disabled && setOpen((v) => !v)}
      >
        <span className="row ellipsis" style={{ gap: 5, minWidth: 0 }}>
          {leadingIcon}
          <span className="ellipsis">
            {triggerLabel ?? (selectedOpt ? selectedOpt.label : value || placeholder)}
          </span>
        </span>
        <ChevronDown size={12} style={{ flexShrink: 0, color: "var(--text-muted)" }} />
      </button>

      {menuPresent && (
        <FloatingMenu open={open} alignRight={alignRight} openUp={openUp}
          style={{ minWidth: minMenuWidth, maxWidth: 420 }}
          onKeyDown={handleKeyDown}
        >
          <div className="row" style={{ gap: 6 }}>
            <div style={{ position: "relative", flex: 1, minWidth: 0 }}>
              <Search
                size={12}
                style={{
                  position: "absolute",
                  left: 9,
                  top: "50%",
                  transform: "translateY(-50%)",
                  color: "var(--text-muted)",
                }}
              />
              <input
                ref={searchRef}
                type="search"
                value={query}
                onChange={(e) => {
                  setQuery(e.target.value);
                  setScrollTop(0);
                  setHighlight(0);
                }}
                placeholder={searchPlaceholder}
                style={{ width: "100%", paddingLeft: 27, paddingRight: 42 }}
              />
              <span
                className="muted mono"
                style={{
                  position: "absolute",
                  right: 8,
                  top: "50%",
                  transform: "translateY(-50%)",
                  fontSize: 10.5,
                  pointerEvents: "none",
                }}
              >
                {filtered.length}
              </span>
            </div>
            {menuHeader}
          </div>

          {banner}

          <div
            role="listbox"
            onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
            style={{ height: Math.min(210, Math.max(38, filtered.length * OPTION_ROW_H)), overflowY: "auto" }}
          >
            <div style={{ height: virt.totalHeight, position: "relative" }}>
              <div
                style={{
                  position: "absolute",
                  top: virt.offsetTop,
                  left: 0,
                  right: 0,
                }}
              >
                {filtered
                  .slice(virt.startIndex, virt.endIndex)
                  .map((opt, localIdx) => {
                    const idx = virt.startIndex + localIdx;
                    const isSel = opt.value === value;
                    const isHi = idx === highlight;
                    return (
                      <div
                        key={opt.value + "::" + idx}
                        role="option"
                        aria-selected={isSel}
                        className={`flat-select-option ${isSel ? "selected" : ""} ${
                          isHi ? "highlighted" : ""
                        }`}
                        style={{ height: OPTION_ROW_H }}
                        onMouseEnter={() => setHighlight(idx)}
                        onClick={() => {
                          onChange(opt.value);
                          setOpen(false);
                          setQuery("");
                        }}
                      >
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <div className="ellipsis" title={opt.label}>
                            {opt.label}
                          </div>
                        </div>
                        <span className="row" style={{ gap: 5, flexShrink: 0 }}>
                          {opt.group && (
                            <span className="badge" style={{ fontSize: 10 }}>
                              {opt.group}
                            </span>
                          )}
                          {opt.meta && (
                            <span className="muted" style={{ fontSize: 10 }}>
                              {opt.meta}
                            </span>
                          )}
                          {isSel && <Check size={12} />}
                        </span>
                      </div>
                    );
                  })}
              </div>
            </div>
          </div>

          {typeof footer === "function" ? footer(() => setOpen(false)) : footer}
        </FloatingMenu>
      )}
    </div>
  );
};
