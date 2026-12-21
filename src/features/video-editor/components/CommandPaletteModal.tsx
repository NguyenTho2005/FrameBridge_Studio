import React, { useEffect, useMemo, useRef, useState } from "react";
import { Search, X } from "lucide-react";

export interface PaletteCommand {
  id: string;
  label: string;
  category: string;
  shortcut?: string;
  run: () => void;
}

interface CommandPaletteModalProps {
  commands: PaletteCommand[];
  onClose: () => void;
}

export const CommandPaletteModal: React.FC<CommandPaletteModalProps> = ({
  commands,
  onClose,
}) => {
  const [query, setQuery] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (c) => c.label.toLowerCase().includes(q) || c.category.toLowerCase().includes(q)
    );
  }, [commands, query]);

  return (
    <div className="nle-modal-backdrop" onClick={onClose}>
      <div className="nle-modal" style={{ maxWidth: 520 }} onClick={(e) => e.stopPropagation()}>
        <div className="nle-modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8, flex: 1 }}>
            <Search size={14} />
            <input
              ref={inputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search editor commands..."
              style={{ flex: 1, background: "transparent", border: "none", outline: "none", fontSize: 13 }}
            />
          </div>
          <button className="nle-icon-btn" onClick={onClose} aria-label="Close">
            <X size={15} />
          </button>
        </div>
        <div className="nle-modal-body" style={{ maxHeight: 340, gap: 4 }}>
          {filtered.length === 0 && <p className="muted" style={{ fontSize: 12 }}>No matching commands.</p>}
          {filtered.map((cmd) => (
            <button
              key={cmd.id}
              className="nle-card-btn"
              style={{ width: "100%", flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}
              onClick={() => {
                cmd.run();
                onClose();
              }}
            >
              <span>
                <strong>{cmd.label}</strong>{" "}
                <span className="nle-asset-meta">· {cmd.category}</span>
              </span>
              {cmd.shortcut && <span className="nle-chip">{cmd.shortcut}</span>}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
};
