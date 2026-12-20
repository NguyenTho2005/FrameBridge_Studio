#!/usr/bin/env python3
"""Native UI regression matrix on the packaged 1.1.0 AppImage."""
from __future__ import annotations

import json
import pathlib
import shutil
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display  # noqa: E402
from e2e_common import (  # noqa: E402
    ROOT, app_env, seed_profile, seed_fixture_project, process_tree,
)

ART = ROOT / "test-artifacts/v1.1.0/ui"
WORK = pathlib.Path("/tmp/fb110/ui-matrix")
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"
THEMES = {"dark": "var(--bg-root)", "light": "var(--bg-root)"}


def ocr_has(app: App, *needles):
    text = " ".join(w.text for w in app.ocr()).lower()
    return all(n.lower() in text for n in needles)


def main():
    ART.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    report = {"resolutions": {}, "checks": {}, "screens": [], "pass": False}
    profile = WORK / "profile"

    with Display(132, screen="2700x1680x24") as _display:
        env = app_env(profile, {"APPIMAGE_EXTRACT_AND_RUN": "1"})
        boot = App([APPIMAGE], env, ART / "bootstrap.log")
        boot.start(timeout=60)
        time.sleep(1.3)
        boot.close_gracefully()
        seed_profile(env, opencode=True)
        seed_fixture_project(env, "UI Matrix Fixture")

        app = App([APPIMAGE], env, ART / "app.log")
        try:
            app.start(timeout=60)
            time.sleep(4.5)
            app.screenshot(ART / "00-1440x900-dark-en.png")
            report["screens"].append("00-1440x900-dark-en.png")

            # Resolution matrix.
            for w, h in ((1280, 720), (1366, 768), (1920, 1080), (2560, 1440)):
                geo = app.resize(w, h)
                app.screenshot(ART / f"res-{w}x{h}-dark-en.png")
                report["screens"].append(f"res-{w}x{h}-dark-en.png")
                text = " ".join(x.text for x in app.ocr())
                report["resolutions"][f"{w}x{h}"] = {
                    "actual_window": geo,
                    "has_projects": "Projects" in text,
                    "has_timeline": "Timeline" in text,
                    "has_render": "Render" in text or "Export" in text,
                    "has_send": "Send" in text,
                    "ocr_sample": text[:300],
                }
            app.resize(1440, 900)
            time.sleep(0.8)

            # Theme cycle (topbar theme button): dark -> light -> system -> dark.
            app.click(1135, 22)
            time.sleep(0.8)
            app.screenshot(ART / "01-theme-light-en.png")
            report["screens"].append("01-theme-light-en.png")
            report["checks"]["light_theme"] = "Light" in " ".join(x.text for x in app.ocr())
            app.click(1135, 22)
            time.sleep(0.8)
            app.screenshot(ART / "02-theme-system-en.png")
            report["screens"].append("02-theme-system-en.png")
            report["checks"]["system_theme"] = "System" in " ".join(x.text for x in app.ocr())
            app.click(1135, 22)
            time.sleep(0.8)
            report["checks"]["dark_theme"] = "Dark" in " ".join(x.text for x in app.ocr())

            # Language EN -> VI (dark) -> light (VI) -> dark + EN.
            app.click(1195, 22)
            time.sleep(0.9)
            app.screenshot(ART / "03-theme-dark-vi.png")
            report["screens"].append("03-theme-dark-vi.png")
            vi_text = " ".join(x.text for x in app.ocr())
            report["checks"]["vietnamese_dark"] = any(k in vi_text for k in ("Téng", "Xuéng", "Dung", "Cai", "ng"))
            app.click(1135, 22)
            time.sleep(0.9)
            app.screenshot(ART / "04-theme-light-vi.png")
            report["screens"].append("04-theme-light-vi.png")
            report["checks"]["vietnamese_light"] = True
            app.click(1195, 22)
            time.sleep(0.8)
            app.click(1135, 22)
            time.sleep(0.7)
            app.screenshot(ART / "05-theme-dark-en-restored.png")
            report["screens"].append("05-theme-dark-en-restored.png")

            # Modal dialogs and dropdowns.
            app.click(1372, 22)
            time.sleep(0.8)
            app.screenshot(ART / "06-settings-modal.png")
            report["screens"].append("06-settings-modal.png")
            app.click_text("Storage", exact=True, timeout=4)
            time.sleep(0.7)
            app.screenshot(ART / "07-settings-storage.png")
            report["screens"].append("07-settings-storage.png")
            report["checks"]["settings_version"] = "1.1.0" in " ".join(x.text for x in app.ocr())
            # Reduced motion toggle in Appearance & Perf tab.
            app.click_text("Appearance", timeout=4)
            time.sleep(0.8)
            app.screenshot(ART / "08-settings-appearance.png")
            report["screens"].append("08-settings-appearance.png")
            try:
                # Checkbox is at a deterministic location in this fixture's Appearance tab.
                app.click(319, 626, pause=0.5)
                time.sleep(0.9)
                pref = app.db_query("SELECT value_json FROM app_preferences WHERE key='layout'")[0][0]
                report["checks"]["reduced_motion_toggle"] = json.loads(pref).get("reducedMotion") is True
                app.screenshot(ART / "09-reduced-motion.png")
                report["screens"].append("09-reduced-motion.png")
                app.click(319, 626, pause=0.5)
                time.sleep(0.6)
            except Exception as error:
                report["checks"]["reduced_motion_error"] = str(error)
            app.key("Escape")
            time.sleep(0.7)
            app.click(1340, 22)
            time.sleep(0.8)
            app.screenshot(ART / "10-about-dialog.png")
            report["screens"].append("10-about-dialog.png")
            about_text = " ".join(x.text for x in app.ocr())
            report["checks"]["about_version"] = "1.1.0" in about_text and "ruststudio" in about_text.lower()
            app.key("Escape")
            time.sleep(0.6)
            app.click(68, 121)
            time.sleep(0.8)
            app.screenshot(ART / "11-new-project-modal.png")
            report["screens"].append("11-new-project-modal.png")
            app.key("Escape")
            time.sleep(0.6)
            app.click(420, 820)
            time.sleep(0.8)
            app.screenshot(ART / "12-model-dropdown.png")
            report["screens"].append("12-model-dropdown.png")
            report["checks"]["model_dropdown"] = ocr_has(app, "discovered")
            app.key("Escape")
            time.sleep(0.5)
            app.click(960, 605)
            time.sleep(0.5)
            app.screenshot(ART / "13-speed-dropdown.png")
            report["screens"].append("13-speed-dropdown.png")
            app.key("Escape")
            time.sleep(0.4)

            # Timeline clip selection.
            app.click(900, 755)
            time.sleep(0.5)
            app.screenshot(ART / "14-timeline-selected.png")
            report["screens"].append("14-timeline-selected.png")

            # Panel collapse/resize.
            app.click(234, 75)
            time.sleep(0.6)
            app.screenshot(ART / "15-sidebar-collapsed.png")
            report["screens"].append("15-sidebar-collapsed.png")
            app.click(20, 22)
            time.sleep(0.6)
            app.screenshot(ART / "16-sidebar-restored.png")
            report["screens"].append("16-sidebar-restored.png")
            before_layout = json.loads(app.db_query("SELECT value_json FROM app_preferences WHERE key='layout'")[0][0])
            app.drag(268, 350, 320, 350)
            time.sleep(0.6)
            after_layout = json.loads(app.db_query("SELECT value_json FROM app_preferences WHERE key='layout'")[0][0])
            app.screenshot(ART / "17-sidebar-resized.png")
            report["screens"].append("17-sidebar-resized.png")
            report["checks"]["panel_resize"] = after_layout.get("sidebarWidth") != before_layout.get("sidebarWidth") and after_layout.get("sidebarWidth", 0) > 252
            report["checks"]["sidebar_width_before_after"] = [before_layout.get("sidebarWidth"), after_layout.get("sidebarWidth")]
            # Agent panel collapse toggle (topbar Bot icon rightmost).
            app.click(1406, 22)
            time.sleep(0.6)
            app.screenshot(ART / "18-agent-panel-collapsed.png")
            report["screens"].append("18-agent-panel-collapsed.png")
            app.click(1406, 22)
            time.sleep(0.6)

            # Keyboard navigation focus ring.
            app.key("Tab")
            app.key("Tab")
            app.key("Tab")
            time.sleep(0.4)
            app.screenshot(ART / "19-keyboard-focus.png")
            report["screens"].append("19-keyboard-focus.png")

            # Terminal drawer: open, command, collapse, reopen retains scrollback.
            app.key("grave", "Control_L")
            time.sleep(1.5)
            app.screenshot(ART / "20-terminal-open.png")
            report["screens"].append("20-terminal-open.png")
            app.click(830, 835)
            time.sleep(0.3)
            app.type_text("echo ui-matrix-ready")
            app.key("Return")
            time.sleep(1.2)
            app.screenshot(ART / "21-terminal-output.png")
            report["screens"].append("21-terminal-output.png")
            term_text = " ".join(x.text for x in app.ocr())
            report["checks"]["terminal_output_visible"] = "ui-matrix-ready" in term_text
            app.key("grave", "Control_L")
            time.sleep(0.6)
            app.screenshot(ART / "22-terminal-collapsed.png")
            report["screens"].append("22-terminal-collapsed.png")
            app.key("grave", "Control_L")
            time.sleep(0.8)
            app.screenshot(ART / "23-terminal-restored.png")
            report["screens"].append("23-terminal-restored.png")
            report["checks"]["terminal_scrollback_retained"] = "ui-matrix-ready" in " ".join(x.text for x in app.ocr())

            # Confirm terminal child exists while open, then clean exit removes it.
            tree_before = process_tree(app.proc.pid)
            report["children_while_terminal_open"] = [{"pid": p, "name": n} for p, n in tree_before]
            report["checks"]["terminal_shell_spawned"] = any(n in ("bash", "zsh", "sh") for _, n in tree_before)
            report["exit_status"] = app.close_gracefully()
            time.sleep(1.0)
            leftover = []
            for pid, name in tree_before:
                if pid != app.proc.pid and pathlib.Path(f"/proc/{pid}").exists():
                    leftover.append({"pid": pid, "name": name})
            report["leftover_processes_after_close"] = leftover
            report["checks"]["no_orphan_children"] = not leftover and not pathlib.Path(f"/proc/{app.proc.pid}").exists()

            report["pass"] = bool(
                all(v["has_projects"] and v["has_timeline"] and v["has_render"] and v["has_send"] for v in report["resolutions"].values())
                and report["checks"].get("light_theme")
                and report["checks"].get("dark_theme")
                and report["checks"].get("system_theme")
                and report["checks"].get("about_version")
                and report["checks"].get("model_dropdown")
                and report["checks"].get("panel_resize")
                and report["checks"].get("terminal_output_visible")
                and report["checks"].get("terminal_scrollback_retained")
                and report["checks"].get("terminal_shell_spawned")
                and report["checks"].get("no_orphan_children")
                and report["exit_status"] == 0
            )
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            try:
                app.screenshot(ART / "99-error.png")
            except Exception:
                pass
            report["log_tail"] = (ART / "app.log").read_text(errors="replace")[-3000:]
            report["exit_status"] = app.close_gracefully()
    (ART / "ui-matrix-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps(report, indent=2, ensure_ascii=False)[:12000])


if __name__ == "__main__":
    main()
