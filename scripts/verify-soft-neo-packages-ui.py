#!/usr/bin/env python3
"""Launch smoke test for final AppImage, DEB and RPM package payloads."""
from __future__ import annotations
import json, os, pathlib, shutil, subprocess, sys, time
import numpy as np
from PIL import Image
ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env  # noqa: E402
from e2e_common import seed_profile, seed_fixture_project  # noqa: E402

def extract_rpm(rpm: pathlib.Path, dest: pathlib.Path) -> pathlib.Path:
    shutil.rmtree(dest, ignore_errors=True); dest.mkdir(parents=True)
    raw = dest / "raw"; raw.mkdir()
    subprocess.run(["7z", "x", "-y", str(rpm), f"-o{raw}"], check=True, stdout=subprocess.DEVNULL)
    cpio = sorted(raw.glob("*.cpio"))[0]
    data = subprocess.run(["gzip", "-dc", str(cpio)] if cpio.suffix == ".gz" else ["cat", str(cpio)], check=True, stdout=subprocess.PIPE).stdout
    root = dest / "root"; root.mkdir()
    subprocess.run(["cpio", "-idm", "--quiet"], cwd=root, input=data, check=True)
    return root / "usr/bin/framebridge-rust-studio"

def main() -> int:
    out = ROOT / "docs/verification/v1.5.3-soft-neo/packages-ui"; out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(f"/tmp/fb-softneo-pkgui-{os.getpid()}"); shutil.rmtree(work, ignore_errors=True); work.mkdir(parents=True)
    appimage = ROOT / "dist-packages/framebridge-rust-studio_1.5.3_amd64.AppImage"
    deb = ROOT / "dist-packages/framebridge-rust-studio_1.5.3_amd64.deb"
    rpm = ROOT / "dist-packages/framebridge-rust-studio-1.5.3-1.x86_64.rpm"
    deb_root = work / "deb"; deb_root.mkdir(); subprocess.run(["dpkg-deb", "-x", str(deb), str(deb_root)], check=True)
    deb_bin = deb_root / "usr/bin/framebridge-rust-studio"
    rpm_bin = extract_rpm(rpm, work / "rpm")
    report = {"packages": {}}
    targets = [("appimage", appimage), ("deb", deb_bin), ("rpm", rpm_bin)]
    with Display(205, "1700x1100x24"):
        for name, binary in targets:
            entry = {}
            profile = work / f"profile-{name}"
            env = xdg_env(profile, {**os.environ})
            if name == "appimage": env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
            try:
                ver = subprocess.check_output([str(binary), "--version"], env=env, text=True, timeout=90).strip()
                entry["versionOutput"] = ver
                boot = App([binary], env, work / f"{name}-boot.log"); boot.start(timeout=90); time.sleep(1.3); boot.close_gracefully()
                seed_profile(env, opencode=True); seed_fixture_project(env, "Package UI Smoke Fixture")
                app = App([binary], env, work / f"{name}-app.log"); app.start(timeout=90); app.resize(1440, 900); time.sleep(4.5)
                shot = out / f"{name}-studio.png"; app.screenshot(shot)
                img = np.array(Image.open(shot).convert("RGB"))
                entry.update({"window": list(app.origin()), "screenshot": shot.name, "bgPixel": [int(v) for v in img[5, 5]], "exitStatus": app.close_gracefully()})
                entry["status"] = "PASS" if ver == "framebridge-rust-studio 1.5.3" and list(entry["window"][2:]) == [1440, 900] and entry["exitStatus"] == 0 else "FAIL"
            except Exception as exc:
                entry["error"] = f"{type(exc).__name__}: {exc}"; entry["status"] = "FAIL"
            report["packages"][name] = entry
            print(name, entry["status"], entry.get("versionOutput"), entry.get("window"), entry.get("exitStatus"), entry.get("error", ""), flush=True)
    report["pass"] = all(v["status"] == "PASS" for v in report["packages"].values())
    (out / "packages-ui.json").write_text(json.dumps(report, indent=2) + "\n")
    return 0 if report["pass"] else 1

if __name__ == "__main__":
    raise SystemExit(main())
