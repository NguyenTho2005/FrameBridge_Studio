import React, { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import {
  ChevronDown,
  Copy,
  Maximize2,
  Minimize2,
  Plus,
  RotateCw,
  TerminalSquare,
  X,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nContext";
import { ipc } from "../../lib/ipc";
import type { DiscoveredAgent, TerminalTabInfo } from "../../types";

export interface TerminalAgentLaunch {
  id: string;
  projectId: string;
  title: string;
  agentProfileId?: string;
  agentKind?: string;
}

interface TerminalDrawerProps {
  agentLaunch?: TerminalAgentLaunch | null;
  visible: boolean;
  resolvedTheme: "light" | "dark";
  projectId: string | null;
  projectRoot: string | null;
  discoveredAgents: DiscoveredAgent[];
  onCollapse: () => void;
}

interface TabInstance {
  info: TerminalTabInfo;
  term: Terminal;
  fit: FitAddon;
}

function decodeBase64Bytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    bytes[i] = bin.charCodeAt(i);
  }
  return bytes;
}

function xtermThemeFor(mode: "light" | "dark") {
  if (mode === "light") {
    return {
      background: "#FAF8F3",
      foreground: "#1C1B19",
      cursor: "#1F6E6C",
      selectionBackground: "rgba(31, 110, 108, 0.22)",
      black: "#2C2A26",
      red: "#B83B2E",
      green: "#2E6B4B",
      yellow: "#965D0E",
      blue: "#2E5A88",
      magenta: "#5B52A8",
      cyan: "#1F6E6C",
      white: "#E6E0D3",
      brightBlack: "#666159",
      brightRed: "#C84B3E",
      brightGreen: "#3A825C",
      brightYellow: "#B0731B",
      brightBlue: "#3C70A6",
      brightMagenta: "#7066BF",
      brightCyan: "#288582",
      brightWhite: "#1C1B19",
    };
  }
  return {
    background: "#101216",
    foreground: "#F1EFE9",
    cursor: "#4FB3AE",
    selectionBackground: "rgba(79, 179, 174, 0.26)",
    black: "#171A1F",
    red: "#E46B5E",
    green: "#6BBF8E",
    yellow: "#E2A94C",
    blue: "#6EA2DC",
    magenta: "#9B93E6",
    cyan: "#4FB3AE",
    white: "#D8D4CA",
    brightBlack: "#6B7384",
    brightRed: "#F28B80",
    brightGreen: "#8ED4AA",
    brightYellow: "#F0C372",
    brightBlue: "#8FB9E8",
    brightMagenta: "#B8B2F0",
    brightCyan: "#6FCAC5",
    brightWhite: "#F8F7F2",
  };
}

export const TerminalDrawer: React.FC<TerminalDrawerProps> = ({
  visible,
  resolvedTheme,
  projectId,
  projectRoot,
  discoveredAgents,
  agentLaunch,
  onCollapse,
}) => {
  const { t } = useI18n();
  const [tabs, setTabs] = useState<TerminalTabInfo[]>([]);
  const [activeTabId, setActiveTabId] = useState<string | null>(null);
  const activeCwd = tabs.find((tab) => tab.tabId === activeTabId)?.cwd ?? projectRoot;
  const instancesRef = useRef<Map<string, TabInstance>>(new Map());
  const containerRef = useRef<HTMLDivElement>(null);

  const exitedBeforeCreate = useRef(new Map<string, number | null>());
  const pendingTerminals = useRef(new Map<string, Terminal>());
  const subscribed = useRef<Promise<void> | null>(null);
  const alive = useRef(false);
  const [terminalError, setTerminalError] = useState(false);
  const [expanded, setExpanded] = useState(false);

  const openNewTab = async (title?: string, agent?: { agentProfileId?: string; agentKind?: string }) => {
    const tabId = crypto.randomUUID();
    setTerminalError(false);
    const term = new Terminal({
      cursorBlink: visible,
      scrollback: 1500, // Bounded memory buffer
      fontSize: 12.5,
      fontFamily: "Noto Sans Mono, JetBrains Mono, Liberation Mono, monospace",
      theme: xtermThemeFor(resolvedTheme),
      allowProposedApi: false,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(new WebLinksAddon());

    term.onData((data) => {
      void ipc.terminalWrite(tabId, data);
    });

    term.attachCustomKeyEventHandler((ev) => {
      if (ev.type === "keydown" && ev.ctrlKey && ev.shiftKey && ev.code === "KeyC") {
        const sel = term.getSelection();
        if (sel) void navigator.clipboard?.writeText(sel);
        return false;
      }
      if (ev.type === "keydown" && ev.ctrlKey && ev.shiftKey && ev.code === "KeyV") {
        void navigator.clipboard?.readText().then((txt) => {
          if (txt) void ipc.terminalWrite(tabId, txt);
        });
        return false;
      }
      return true;
    });

    pendingTerminals.current.set(tabId, term);
    try {
      await subscribed.current;
      if (!alive.current) {
        term.dispose();
        return;
      }
      const info = await ipc.terminalCreateTab({
        tabId,
        projectId,
        title: title ?? `${t("terminalShellTitle")} ${tabs.length + 1}`,
        rows: 24,
        cols: 100,
        agentProfileId: agent?.agentProfileId,
        agentKind: agent?.agentKind,
      });
      if (!alive.current) {
        term.dispose();
        await ipc.terminalCloseTab(tabId);
        return;
      }
      const exited = exitedBeforeCreate.current.has(tabId);
      if (exited) info.alive = false;
      instancesRef.current.set(tabId, { info, term, fit });
      setTabs((prev) => [...prev, info]);
      setActiveTabId(tabId);
    } catch {
      term.dispose();
      if (alive.current) setTerminalError(true);
    } finally {
      pendingTerminals.current.delete(tabId);
      exitedBeforeCreate.current.delete(tabId);
    }
  };

  useEffect(() => {
    alive.current = true;
    let disposed = false;
    const cleanups: Array<() => void> = [];
    const register = (unlisten: () => void) => {
      if (disposed) unlisten();
      else cleanups.push(unlisten);
    };
    subscribed.current = Promise.all([
      ipc.onTerminalOutput((event) => {
        const term = instancesRef.current.get(event.tabId)?.term ?? pendingTerminals.current.get(event.tabId);
        term?.write(decodeBase64Bytes(event.dataB64));
      }).then(register),
      ipc.onTerminalExit((event) => {
        const active = instancesRef.current.get(event.tabId);
        const pending = pendingTerminals.current.get(event.tabId);
        if (!active && !pending) return;
        if (!active) exitedBeforeCreate.current.set(event.tabId, event.exitCode);
        else active.info = { ...active.info, alive: false };
        (active?.term ?? pending)?.writeln(
          `\r\n\x1b[33m[${t("terminalExited")}: ${event.exitCode ?? "?"}]\x1b[0m`
        );
        setTabs((previous) =>
          previous.map((tab) => tab.tabId === event.tabId ? { ...tab, alive: false } : tab)
        );
      }).then(register),
    ]).then(() => {});
    void subscribed.current.catch(() => {
      if (!disposed) setTerminalError(true);
    });
    return () => {
      disposed = true;
      alive.current = false;
      for (const cleanup of cleanups) cleanup();
      for (const [id, instance] of instancesRef.current) {
        instance.term.dispose();
        void ipc.terminalCloseTab(id).catch(() => {});
      }
      instancesRef.current.clear();
    };
  }, []);

  useEffect(() => {
    // Delay initial creation until the listeners above exist. Clearing the
    // timer also prevents the development Strict Mode replay opening two tabs.
    if (agentLaunch?.projectId === projectId) return;
    const timer = window.setTimeout(() => { void openNewTab(t("terminalShellTitle")); }, 0);
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    const nextTheme = xtermThemeFor(resolvedTheme);
    for (const [id, instance] of instancesRef.current) {
      instance.term.options.theme = nextTheme;
      instance.term.options.cursorBlink = visible && id === activeTabId;
    }
  }, [resolvedTheme, visible, activeTabId]);

  useEffect(() => {
    if (!visible) return;
    const host = containerRef.current;
    if (!host || !activeTabId) return;
    const inst = instancesRef.current.get(activeTabId);
    if (!inst) return;

    host.innerHTML = "";
    const mount = document.createElement("div");
    mount.style.width = "100%";
    mount.style.height = "100%";
    host.appendChild(mount);

    if (!inst.term.element) {
      inst.term.open(mount);
    } else {
      mount.appendChild(inst.term.element);
    }

    let previousSize = "";
    const doFit = () => {
      try {
        inst.fit.fit();
        const size = `${inst.term.rows}x${inst.term.cols}`;
        if (size === previousSize) return;
        previousSize = size;
        void ipc.terminalResize(activeTabId, inst.term.rows, inst.term.cols).catch(() => {});
      } catch {
        // ignore layout transition
      }
    };
    doFit();
    inst.term.focus();

    const ro = new ResizeObserver(() => doFit());
    ro.observe(host);
    return () => ro.disconnect();
  }, [activeTabId, visible]);

  const handleCloseTab = async (tabId: string) => {
    await ipc.terminalCloseTab(tabId);
    const inst = instancesRef.current.get(tabId);
    inst?.term.dispose();
    instancesRef.current.delete(tabId);
    setTabs((prev) => {
      const next = prev.filter((tab) => tab.tabId !== tabId);
      if (activeTabId === tabId) {
        setActiveTabId(next[0]?.tabId ?? null);
      }
      return next;
    });
  };

  const handleRestartTab = async (tabId: string) => {
    const old = instancesRef.current.get(tabId);
    const title = old?.info.title ?? t("terminalShellTitle");
    await handleCloseTab(tabId);
    await openNewTab(title);
  };

  const lastLaunch = useRef<string | null>(null);
  useEffect(() => {
    if (!agentLaunch || agentLaunch.projectId !== projectId || agentLaunch.id === lastLaunch.current) return;
    lastLaunch.current = agentLaunch.id;
    void openNewTab(agentLaunch.title, agentLaunch);
  }, [agentLaunch, projectId]);

  const installedCliAgents = discoveredAgents.filter(
    (a) =>
      a.installed &&
      a.adapterKind !== "custom_cli" &&
      a.adapterKind !== "custom_http"
  );

  return (
    <div
      className="terminal-panel"
      data-collapsed={!visible}
      data-expanded={expanded}
      inert={!visible}
      style={{
        height: expanded ? "min(520px, 60vh)" : "var(--terminal-h)",
        minHeight: 160,
        background: "var(--bg-panel)",
        flexDirection: "column",
        overflow: "hidden",
      }}
    >
      {terminalError && <div role="alert" className="project-load-error">{t("terminalOpenFailed")}</div>}
      {/* Terminal Tab Bar */}
      <div
        style={{
          height: 32,
          minHeight: 32,
          background: "var(--primary)",
          color: "#171717",
          borderBottom: "2px solid var(--editorial-outline)",
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          padding: "0 8px",
          gap: 8,
        }}
      >
        <div className="row" style={{ gap: 4, overflowX: "auto" }}>
          <TerminalSquare size={13} color="var(--accent)" />
          {tabs.map((tab) => (
            <div
              key={tab.tabId}
              onClick={() => setActiveTabId(tab.tabId)}
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: 6,
                padding: "4px 9px",
                borderRadius: 9,
                cursor: "pointer",
                fontSize: 12,
                fontWeight: 700,
                background:
                  tab.tabId === activeTabId
                    ? "var(--bg-panel)"
                    : "transparent",
                color: tab.tabId === activeTabId ? "#171717" : "#171717",
                border:
                  tab.tabId === activeTabId
                    ? "2px solid var(--editorial-outline)"
                    : "2px solid transparent",
                boxShadow:
                  tab.tabId === activeTabId
                    ? "2px 2px 0 var(--shadow-ink)"
                    : "none",
              }}
            >
              <span>{tab.title}</span>
              {!tab.alive && (
                <span className="badge warn" style={{ fontSize: 9 }}>
                  {t("terminalExitedBadge")}
                </span>
              )}
              <X
                size={11}
                onClick={(e) => {
                  e.stopPropagation();
                  void handleCloseTab(tab.tabId);
                }}
              />
            </div>
          ))}
          <button
            className="icon-btn ghost-btn"
            title={t("terminalNewTabTip")}
            aria-label={t("terminalNewTabTip")}
            onClick={() => void openNewTab()}
          >
            <Plus size={12} />
          </button>
        </div>

        <div className="row" style={{ gap: 3, flexShrink: 0 }}>
          {installedCliAgents.map((a) => (
            <button
              key={a.adapterKind}
              className="ghost-btn"
              style={{ fontSize: 11, minHeight: 24, padding: "2px 6px" }}
              onClick={() =>
                void openNewTab(a.displayName, { agentKind: a.adapterKind })
              }
            >
              {a.executableName}
            </button>
          ))}
          {activeTabId && (
            <>
              <button
                className="icon-btn ghost-btn"
                title={t("terminalCopyTip")}
                aria-label={t("terminalCopyTip")}
                onClick={() => {
                  const sel = instancesRef.current.get(activeTabId)?.term.getSelection();
                  if (sel) void navigator.clipboard?.writeText(sel);
                }}
              >
                <Copy size={12} />
              </button>
              <button
                className="icon-btn ghost-btn"
                title={t("terminalRestartTip")}
                aria-label={t("terminalRestartTip")}
                onClick={() => void handleRestartTab(activeTabId)}
              >
                <RotateCw size={12} />
              </button>
            </>
          )}
          <button
            className="icon-btn ghost-btn"
            title={t(expanded ? "terminalRestore" : "terminalExpand")}
            aria-label={t(expanded ? "terminalRestore" : "terminalExpand")}
            onClick={() => setExpanded((previous) => !previous)}
          >
            {expanded ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
          </button>
          <button
            className="icon-btn ghost-btn"
            title={t("terminalCloseTip")}
            aria-label={t("terminalCloseTip")}
            onClick={onCollapse}
          >
            <ChevronDown size={14} />
          </button>
        </div>
      </div>

      {activeCwd && (
        <div
          className="muted mono"
          style={{
            fontSize: 10.5,
            padding: "2px 8px",
            background: "var(--bg-input)",
            borderBottom: "2px solid var(--editorial-outline)",
          }}
        >
          CWD: {activeCwd} • {t("terminalShortcutFooter")}
        </div>
      )}

      <div
        ref={containerRef}
        style={{
          flex: 1,
          minHeight: 0,
          padding: "4px 6px",
          overflow: "hidden",
        }}
      />
    </div>
  );
};
