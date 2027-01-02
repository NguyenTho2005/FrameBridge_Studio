#!/usr/bin/env python3
"""Launch smoke test for final AppImage, DEB and RPM package payloads."""
from __future__ import annotations
import argparse, json, os, pathlib, shutil, subprocess, sys, time, tempfile
import sqlite3
from contextlib import closing
import numpy as np
from PIL import Image
ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env, extract_rpm  # noqa: E402
from e2e_common import seed_profile, seed_fixture_project  # noqa: E402

def main() -> int:
    version = json.loads((ROOT / "package.json").read_text())["version"]
    parser = argparse.ArgumentParser()
    parser.add_argument("--packages", type=pathlib.Path, default=ROOT / "dist-packages")
    parser.add_argument("--out", type=pathlib.Path, default=ROOT / f"docs/verification/v{version}/packages-ui")
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(tempfile.mkdtemp(prefix="fb-softneo-pkgui-"))
    packages = args.packages.resolve()
    appimage = packages / f"framebridge-rust-studio_{version}_amd64.AppImage"
    deb = packages / f"framebridge-rust-studio_{version}_amd64.deb"
    rpm = packages / f"framebridge-rust-studio-{version}-1.x86_64.rpm"
    deb_root = work / "deb"; deb_root.mkdir(); subprocess.run(["dpkg-deb", "-x", str(deb), str(deb_root)], check=True)
    deb_bin = deb_root / "usr/bin/framebridge-rust-studio"
    rpm_bin = extract_rpm(rpm, work / "rpm")
    report = {"packages": {}}
    targets = [("appimage", appimage), ("deb", deb_bin), ("rpm", rpm_bin)]
    with Display(205, "1700x1100x24"):
        for name, binary in targets:
            entry = {}
            writer = None
            profile = work / f"profile-{name}"
            env = xdg_env(profile, {**os.environ})
            if name == "appimage": env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
            try:
                ver = subprocess.check_output([str(binary), "--version"], env=env, text=True, timeout=90).strip()
                entry["versionOutput"] = ver
                boot = App([binary], env, work / f"{name}-boot.log"); boot.start(timeout=90); time.sleep(1.3); boot.close_gracefully()
                db = seed_profile(env, opencode=True)
                fixture = seed_fixture_project(env, "Package UI Smoke Fixture")
                # Mirror v1.8.1 (schema v7) in this disposable profile. Keep the writer open so the
                # committed marker is still in WAL when the native app starts.
                writer = sqlite3.connect(db)
                writer.executescript("""
                    PRAGMA journal_mode=WAL;
                    DROP TABLE script_versions;
                    ALTER TABLE script_docs DROP COLUMN production_json;
                    DELETE FROM schema_migrations WHERE version=8;
                    PRAGMA wal_checkpoint(TRUNCATE);
                    INSERT INTO app_preferences VALUES ('upgrade_probe', 'true', CURRENT_TIMESTAMP);
                """)
                writer.execute(
                    """INSERT INTO script_docs (id,project_id,title,language,idea,script_text,updated_at)
                       VALUES('upgrade-script',?,'Kịch bản cũ','vi','Tiền kỳ','Chữ tiếng Việt',CURRENT_TIMESTAMP)""",
                    (fixture["id"],),
                )
                writer.commit()
                entry["wal"] = pathlib.Path(str(db) + "-wal").stat().st_size > 32
                app = App([binary], env, work / f"{name}-app.log"); app.start(timeout=90); app.resize(1440, 900); time.sleep(4.5)
                shot = out / f"{name}-studio.png"; app.screenshot(shot)
                img = np.array(Image.open(shot).convert("RGB"))
                unique_colors = int(len(np.unique(img.reshape(-1, 3), axis=0)))
                entry.update({"window": list(app.origin()), "screenshot": shot.name, "bgPixel": [int(v) for v in img[5, 5]], "uniqueColors": unique_colors, "exitStatus": app.close_gracefully()})
                backups = list(db.parent.rglob("pre_v8_*.db"))
                if len(backups) != 1:
                    raise RuntimeError(f"Expected one schema v7 backup, got {len(backups)}")
                for key, file in [("backup", backups[0]), ("current", db)]:
                    with closing(sqlite3.connect(f"file:{file}?mode=ro", uri=True)) as conn:
                        entry[key] = {
                            "version": conn.execute("select max(version) from schema_migrations").fetchone()[0],
                            "integrity": conn.execute("pragma integrity_check").fetchone()[0],
                            "walMarker": bool(conn.execute("select 1 from app_preferences where key='upgrade_probe' and value_json='true'").fetchone()),
                            "project": bool(conn.execute("select 1 from projects where id=?", (fixture["id"],)).fetchone()),
                            "profile": bool(conn.execute("select 1 from agent_profiles where id='prof-opencode'").fetchone()),
                            "script": conn.execute("select script_text from script_docs where id='upgrade-script'").fetchone() == ("Chữ tiếng Việt",),
                        }
                entry["upgrade"] = entry["wal"] and pathlib.Path(fixture["mp4"]).is_file() and all(
                    entry[key] == dict(version=v, integrity="ok", walMarker=True, project=True, profile=True, script=True)
                    for key, v in [("backup", 7), ("current", 8)]
                )
                entry["status"] = "PASS" if entry["upgrade"] and ver == f"framebridge-rust-studio {version}" and list(entry["window"][2:]) == [1440, 900] and entry["exitStatus"] == 0 and unique_colors >= 1000 and entry["bgPixel"] != [255, 255, 255] else "FAIL"
            except Exception as exc:
                entry["error"] = f"{type(exc).__name__}: {exc}"; entry["status"] = "FAIL"
            finally:
                if writer is not None:
                    writer.close()
            report["packages"][name] = entry
            print(name, entry["status"], entry.get("versionOutput"), entry.get("window"), entry.get("exitStatus"), entry.get("error", ""), flush=True)
    report["pass"] = all(v["status"] == "PASS" for v in report["packages"].values())
    (out / "packages-ui.json").write_text(json.dumps(report, indent=2) + "\n")
    if report["pass"]:
        shutil.rmtree(work)
    return 0 if report["pass"] else 1

if __name__ == "__main__":
    raise SystemExit(main())
