#!/usr/bin/env python3
"""GTK 200% scaling capture on the packaged 1.1.0 AppImage."""
from __future__ import annotations
import json, pathlib, shutil, sys, time
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display
from e2e_common import ROOT, app_env, seed_profile, seed_fixture_project

ART = ROOT / "test-artifacts/v1.1.0/ui"
WORK = pathlib.Path("/tmp/fb110/scaling")
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"

def main():
    shutil.rmtree(WORK, ignore_errors=True); WORK.mkdir(parents=True)
    report = {"screens": [], "pass": False}
    profile = WORK / "profile"
    with Display(136, screen="2700x1680x24"):
        env = app_env(profile, {"APPIMAGE_EXTRACT_AND_RUN": "1", "GDK_SCALE": "2"})
        boot = App([APPIMAGE], env, ART / "scale-bootstrap.log")
        boot.start(timeout=60); time.sleep(1.3); boot.close_gracefully()
        seed_profile(env, opencode=True); seed_fixture_project(env, "Scale Fixture")
        app = App([APPIMAGE], env, ART / "scale-app.log")
        try:
            app.start(timeout=60); time.sleep(5)
            report["initial"] = app.origin()
            app.screenshot(ART / "scale2-initial.png"); report["screens"].append("scale2-initial.png")
            for w, h in ((2048, 1280), (2560, 1440)):
                geo = app.resize(w, h)
                app.screenshot(ART / f"scale2-{w}x{h}.png")
                report["screens"].append(f"scale2-{w}x{h}.png")
                text = " ".join(x.text for x in app.ocr())
                report[f"{w}x{h}"] = {"actual": geo, "has_timeline": "Timeline" in text or "Dòng" in text, "has_projects": "Projects" in text or "Dự" in text or "án" in text, "ocr_sample": text[:300]}
            report["exit_status"] = app.close_gracefully()
            report["pass"] = bool(report["exit_status"] == 0 and all(v.get("has_timeline") and v.get("has_projects") for k, v in report.items() if isinstance(v, dict) and "actual" in v))
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            try: app.screenshot(ART / "scale2-error.png")
            except Exception: pass
            report["exit_status"] = app.close_gracefully()
    (ART / "scaling-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps(report, indent=2, ensure_ascii=False))

if __name__ == "__main__":
    main()
