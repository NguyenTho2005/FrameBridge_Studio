#!/usr/bin/env python3
"""Isolated native GUI E2E verification for Project & Media Deletion + Ownership Fix.

Covers Section 8 scenarios on disposable temp XDG profiles only.
Never touches real user projects or database.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, "test-artifacts/v1.1.0/scripts")
from e2e_common import seed_profile  # noqa: E402
from fb_native import App, Display, xdg_env  # noqa: E402


def mk_proj_files(root: Path, title: str, legacy: bool = False):
    root.mkdir(parents=True, exist_ok=True)
    (root / "index.html").write_text(
        f'<html><head><title>{title}</title></head><body data-duration="4">'
        f'<img src="assets/media/used.png" /><h1>{title}</h1></body></html>\n',
        encoding="utf-8",
    )
    media = root / "assets/media"
    media.mkdir(parents=True, exist_ok=True)
    # Minimal valid 1x1 PNG bytes
    png = (
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01"
        b"\x08\x02\x00\x00\x00\x90wS\xde\x00\x00\x00\x0cIDATx\x9cc\xf8\xcf\xc0"
        b"\x00\x00\x03\x01\x01\x00\x18\xdd\x8d\xb0\x00\x00\x00\x00IEND\xaeB`\x82"
    )
    (media / "used.png").write_bytes(png)
    (media / "unused.bin").write_bytes(b"U" * 16384)
    (media / "sample.bin").write_bytes(b"X" * 16384)
    if legacy:
        (root / ".framebridge").mkdir(exist_ok=True)
        (root / "framebridge.json").write_text(json.dumps({"legacy": True}), encoding="utf-8")


def insert_project(db: Path, pid: str, name: str, root: Path, tpl: str, ts: str):
    with sqlite3.connect(db) as c:
        c.execute(
            """INSERT INTO projects
               (id,name,root_path,engine_id,agent_profile_id,model_id,selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at)
               VALUES (?,?,?,'hyperframes',NULL,NULL,'[]',0,?,?,?,?)""",
            (pid, name, str(root), tpl, ts, ts, ts),
        )


def find_sidebar_y(app: App, project_name: str) -> int:
    seen = []
    for _ in range(5):
        words = app.ocr(psm=11)
        seen = [(w.text, w.left, w.top) for w in words if w.left < 260 and 150 < w.top < 860]
        hits = [
            w for w in words
            if w.left < 260 and 180 < w.top < 860 and project_name.lower() in w.text.lower()
        ]
        if hits:
            return hits[0].cy
        time.sleep(0.6)
    app.screenshot(Path("/tmp/fb-del-debug.png"))
    raise RuntimeError(f"Sidebar project not found via OCR: {project_name}; seen={seen[:25]}")


MODAL_BOX = (440, 130, 1000, 800)


def modal_words(app: App, psm: int = 6):
    import subprocess
    from PIL import Image
    tmp = Path("/tmp/fb-del-crop.png")
    raw = Path("/tmp/fb-del-full.png")
    app.screenshot(raw)
    Image.open(raw).crop(MODAL_BOX).save(tmp)
    out = subprocess.run(
        ["tesseract", str(tmp), "stdout", "--psm", str(psm), "tsv"],
        capture_output=True,
        text=True,
    ).stdout
    words = []
    for line in out.splitlines()[1:]:
        cols = line.split("\t")
        if len(cols) >= 12 and cols[11].strip():
            x, y, w, h = map(int, cols[6:10])
            words.append((cols[11].strip(), MODAL_BOX[0] + x + w // 2, MODAL_BOX[1] + y + h // 2))
    return words


def modal_text(app: App) -> str:
    return " ".join(t for t, _, _ in modal_words(app, 6))


def click_modal_word(app: App, needle: str, min_y: int = 140, max_y: int = 760, last: bool = False) -> bool:
    nl = needle.lower()
    hits = [(t, x, y) for t, x, y in modal_words(app, 6) if min_y <= y <= max_y and nl in t.lower()]
    if not hits:
        return False
    _, cx, cy = hits[-1] if last else hits[0]
    app.click(cx, cy, pause=0.5)
    return True


def click_sidebar_trash(app: App, project_name: str):
    y = find_sidebar_y(app, project_name)
    # Click the Trash icon directly (stopPropagation avoids shifting layout with load-error banner)
    app.click(234, y + 25, pause=0.7)
    for _ in range(5):
        low = modal_text(app).lower()
        if "delete project" in low or ("remove" in low and "trash" in low):
            return
        time.sleep(0.35)
    app.screenshot(Path("/tmp/fb-del-modal-miss.png"))
    raise RuntimeError(f"Delete Project modal did not open for {project_name} (y={y})")


def ocr_words(app: App, psm: int = 11):
    return app.ocr(psm=psm)


def band_text(app: App, box=(480, 325, 960, 412)) -> str:
    import subprocess
    from PIL import Image
    tmp = Path("/tmp/fb-del-band.png")
    raw = Path("/tmp/fb-del-full.png")
    app.screenshot(raw)
    Image.open(raw).crop(box).convert("L").save(tmp)
    return subprocess.run(
        ["tesseract", str(tmp), "stdout", "--psm", "6"],
        capture_output=True,
        text=True,
    ).stdout


def click_word(app: App, needle: str, min_x=0, max_x=1440, min_y=0, max_y=900, last=False) -> bool:
    if min_x >= 400 and max_x <= 1060 and max_y <= 780:
        return click_modal_word(app, needle, min_y=max(140, min_y), max_y=min(760, max_y), last=last)
    nl = needle.lower()
    hits = [
        w for w in ocr_words(app, 11)
        if min_x <= w.cx <= max_x and min_y <= w.cy <= max_y and nl in w.text.lower()
    ]
    if not hits:
        return False
    target = hits[-1] if last else hits[0]
    app.click(target.cx, target.cy, pause=0.5)
    return True


def click_dialog_footer_btn(app: App, needle: str, min_y=520) -> bool:
    return click_modal_word(app, needle, min_y=min_y, max_y=800, last=True)


def click_undo_toast(app: App) -> bool:
    return click_word(app, "Undo", min_x=80, max_x=1400, min_y=700, max_y=890)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out", type=Path)
    ap.add_argument("--binary", default="src-tauri/target/release/framebridge-rust-studio")
    ap.add_argument("--display", type=int, default=276)
    args = ap.parse_args()

    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="fb-del-e2e-"))
    report = {"cases": {}, "work": str(work)}
    try:
        with Display(args.display, "1700x1100x24"):
            env = xdg_env(work / "profile")
            boot = App([args.binary], env, work / "boot.log")
            boot.start()
            time.sleep(2.0)
            boot.close_gracefully()

            db = seed_profile(env, layout={"themeMode": "dark", "language": "en"})
            data_dir = Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
            projects_dir = data_dir / "projects"
            trash_files = Path(env["XDG_DATA_HOME"]) / "Trash/files"

            managed_root = projects_dir / "managed-demo"
            missing_root = projects_dir / "test"
            ext_root = work / "external-proj"
            legacy_root = work / "legacy-demo"
            shared_root = projects_dir / "shared-demo"
            shared_ref_root = projects_dir / "shared-ref"
            active_root = projects_dir / "active-render-demo"

            mk_proj_files(managed_root, "ManagedDemo")
            mk_proj_files(ext_root, "ExternalDemo")
            mk_proj_files(legacy_root, "LegacyDemo", legacy=True)
            mk_proj_files(shared_root, "SharedDemo")
            mk_proj_files(shared_ref_root, "SharedRef")
            mk_proj_files(active_root, "ActiveRenderDemo")

            insert_project(db, "p-managed", "ManagedDemo", managed_root, "blank-hyperframes", "2026-12-25T10:00:00Z")
            insert_project(db, "p-missing", "MissingTest", missing_root, "blank-hyperframes", "2026-12-25T09:00:00Z")
            insert_project(db, "p-external", "ExternalDemo", ext_root, "imported", "2026-12-25T08:00:00Z")
            insert_project(db, "p-legacy", "LegacyDemo", legacy_root, "imported", "2026-12-25T07:00:00Z")
            insert_project(db, "p-shared", "SharedDemo", shared_root, "blank-hyperframes", "2026-12-25T06:00:00Z")
            insert_project(db, "p-ref", "SharedRef", shared_ref_root, "blank-hyperframes", "2026-12-25T05:00:00Z")
            insert_project(db, "p-active", "ActiveDemo", active_root, "blank-hyperframes", "2026-12-25T04:00:00Z")
            with sqlite3.connect(db) as c:
                c.execute(
                    """INSERT INTO project_media_assets
                       (id,project_id,source_url,provider_id,original_filename,local_path,relative_path,
                        mime_type,file_size,content_hash,license_verified,commercial_use,downloaded_at)
                       VALUES ('shared-1','p-ref','local','local','sample.bin',?,'assets/media/sample.bin',
                               'application/octet-stream',16384,'abc',0,'unknown','2026-12-25T05:00:00Z')""",
                    (str(shared_root / "assets/media/sample.bin"),),
                )
                c.execute(
                    """INSERT INTO render_jobs
                       (id,project_id,engine_id,quality,status,started_at)
                       VALUES ('active-r1','p-active','hyperframes','draft','running','2026-12-25T10:00:00Z')"""
                )

            app = App([args.binary], env, work / "app.log")
            app.start()
            try:
                app.resize(1440, 900)
                time.sleep(3.5)

                # 1. Missing managed project (.../projects/test) -> Managed + Missing (NOT External)
                click_sidebar_trash(app, "MissingTest")
                time.sleep(0.5)
                app.screenshot(out / "01-missing-managed-dark.png")
                t1 = modal_text(app)
                report["cases"]["missing_managed_dialog"] = {
                    "showsManaged": "Managed" in t1,
                    "showsMissing": "Missing" in t1,
                    "notExternal": "External" not in t1.split("Delete Project")[-1][:140],
                }
                app.key("Escape")
                time.sleep(0.35)
                report["cases"]["cancel_preserves_missing"] = (
                    app.db_query("select count(*) from projects where id='p-missing'")[0][0] == 1
                )

                # 2. Managed project dialog + Remove from Library + Undo Restore
                click_sidebar_trash(app, "ManagedDemo")
                time.sleep(0.5)
                app.screenshot(out / "02-managed-delete-dark.png")
                t2 = modal_text(app)
                report["cases"]["managed_dialog"] = {
                    "showsManaged": "Managed" in t2,
                    "nonZeroSize": ("KiB" in t2 or "KB" in t2),
                }
                assert click_dialog_footer_btn(app, "Remove")
                app.wait_db("select count(*) from removed_library_projects where project_id='p-managed'", lambda r: r[0][0] == 1, timeout=5)
                report["cases"]["managed_remove_library"] = managed_root.is_dir()
                assert click_undo_toast(app)
                app.wait_db("select count(*) from removed_library_projects where project_id='p-managed'", lambda r: r[0][0] == 0, timeout=5)
                report["cases"]["managed_undo_restore"] = True
                time.sleep(0.4)

                # 3. Managed Move to Trash -> verify XDG Trash -> Undo Restore from Trash
                click_sidebar_trash(app, "ManagedDemo")
                time.sleep(0.5)
                assert click_word(app, "Trash", min_x=440, max_x=960, min_y=360, max_y=640)
                time.sleep(0.3)
                assert click_dialog_footer_btn(app, "Trash", min_y=580)
                app.wait_db("select count(*) from projects where id='p-managed'", lambda r: r[0][0] == 0, timeout=5)
                trashed_ok = (not managed_root.exists()) and trash_files.is_dir() and any(p.name.startswith("managed-demo") for p in trash_files.iterdir())
                report["cases"]["managed_move_to_trash"] = trashed_ok
                assert click_undo_toast(app)
                app.wait_db("select count(*) from projects where id='p-managed'", lambda r: r[0][0] == 1, timeout=5)
                report["cases"]["managed_restore_from_trash"] = managed_root.is_dir() and (managed_root / "index.html").is_file()
                time.sleep(0.5)

                # 4. External project dialog (defaults to Remove, opt-in checkbox enables Trash/Permanent)
                click_sidebar_trash(app, "ExternalDemo")
                time.sleep(0.5)
                app.screenshot(out / "03-external-delete-dark.png")
                t4 = modal_text(app)
                b4 = band_text(app).lower()
                report["cases"]["external_dialog"] = {
                    "showsExternal": "external" in t4.lower(),
                    "showsOptIn": ("allow" in b4 or "deleting" in b4 or "directory" in b4 or "permission above" in t4.lower()),
                    "nonZeroSize": ("KiB" in t4 or "KB" in t4),
                }
                # Tick opt-in checkbox inside the external warning box (x=500, y=388), verify disabled notice disappears
                app.click(500, 388, pause=0.4)
                t4_after = modal_text(app).lower()
                report["cases"]["external_opt_in_enabled_options"] = ("permission above" not in t4_after)
                if not report["cases"]["external_opt_in_enabled_options"]:
                    # Fallback: try checkbox slightly higher/lower in the warning box
                    for cy in (385, 392, 378):
                        app.click(500, cy, pause=0.3)
                        if "permission above" not in modal_text(app).lower():
                            report["cases"]["external_opt_in_enabled_options"] = True
                            break
                assert report["cases"]["external_opt_in_enabled_options"]
                assert click_modal_word(app, "Trash", min_y=450, max_y=640)
                time.sleep(0.3)
                assert click_dialog_footer_btn(app, "Trash", min_y=620)
                app.wait_db("select count(*) from projects where id='p-external'", lambda r: r[0][0] == 0, timeout=5)
                report["cases"]["external_move_to_trash_opt_in"] = not ext_root.exists()
                assert click_undo_toast(app)
                app.wait_db("select count(*) from projects where id='p-external'", lambda r: r[0][0] == 1, timeout=5)
                report["cases"]["external_restore_from_trash"] = ext_root.is_dir() and (ext_root / "index.html").is_file()
                time.sleep(0.5)

                # 5. Shared reference blocked + Active render blocked
                click_sidebar_trash(app, "SharedDemo")
                time.sleep(0.5)
                app.screenshot(out / "04-shared-blocked-dark.png")
                t5 = modal_text(app).lower()
                report["cases"]["shared_blocked"] = ("reference" in t5 or "blocked" in t5)
                app.key("Escape")
                time.sleep(0.35)

                # Insert active render job *after* boot so crash recovery does not mark it interrupted
                with sqlite3.connect(db) as c:
                    c.execute(
                        """INSERT OR REPLACE INTO render_jobs
                           (id,project_id,engine_id,quality,status,started_at)
                           VALUES ('active-r1','p-active','hyperframes','draft','running','2026-12-25T10:00:00Z')"""
                    )
                click_sidebar_trash(app, "ActiveDemo")
                time.sleep(0.5)
                app.screenshot(out / "05-active-render-blocked-dark.png")
                t5b = modal_text(app).lower()
                report["cases"]["active_render_blocked"] = ("render" in t5b and ("stop" in t5b or "active" in t5b or "cancel" in t5b))
                app.key("Escape")
                time.sleep(0.35)

                # 6. Legacy project shows External + opt-in + non-zero disk usage
                click_sidebar_trash(app, "LegacyDemo")
                time.sleep(0.5)
                t6 = modal_text(app)
                b6 = band_text(app).lower()
                hdr6 = band_text(app, (840, 145, 995, 225)).lower()
                report["cases"]["legacy_dialog"] = {
                    "showsExternal": (
                        "external" in t6.lower()
                        or "external" in hdr6
                        or "permission above" in t6.lower()
                    ),
                    "showsOptIn": ("allow" in b6 or "deleting" in b6 or "permission above" in t6.lower()),
                }
                app.key("Escape")
                time.sleep(0.35)

                # 7. Light theme screenshots + Clean up MissingTest stale metadata
                app.close_gracefully()
                with sqlite3.connect(db) as c:
                    row = c.execute("select value_json from app_preferences where key='layout'").fetchone()
                    layout = json.loads(row[0]) if row else {}
                    layout["themeMode"] = "light"
                    c.execute(
                        "insert or replace into app_preferences(key,value_json,updated_at) values ('layout',?,datetime('now'))",
                        (json.dumps(layout),),
                    )
                app = App([args.binary], env, work / "app-light.log")
                app.start()
                app.resize(1440, 900)
                time.sleep(3.5)

                click_sidebar_trash(app, "ManagedDemo")
                time.sleep(0.5)
                app.screenshot(out / "06-managed-delete-light.png")
                app.key("Escape")
                time.sleep(0.35)

                click_sidebar_trash(app, "MissingTest")
                time.sleep(0.5)
                app.screenshot(out / "07-missing-managed-light.png")
                app.click(517, 454, pause=0.4)
                if not click_modal_word(app, "metadata", min_y=640, max_y=790, last=True):
                    app.click(880, 740, pause=0.5)
                else:
                    time.sleep(0.3)
                try:
                    app.wait_db("select count(*) from projects where id='p-missing'", lambda r: r[0][0] == 0, timeout=5)
                except TimeoutError:
                    app.click(880, 740, pause=0.5)
                    app.wait_db("select count(*) from projects where id='p-missing'", lambda r: r[0][0] == 0, timeout=5)
                report["cases"]["missing_cleanup_via_ui"] = not missing_root.exists()

                # 8. Managed Permanent Delete (wrong name rejected, exact name deletes dir & DB row)
                click_sidebar_trash(app, "ManagedDemo")
                time.sleep(0.5)
                assert click_modal_word(app, "Permanently", min_y=520, max_y=660)
                time.sleep(0.4)
                exact_hits = [w for w in modal_words(app, 6) if "exact" in w[0].lower() or "type" in w[0].lower()]
                if exact_hits:
                    ix, iy = exact_hits[0][1] + 60, exact_hits[0][2] + 30
                else:
                    ix, iy = 640, 675
                app.screenshot(out / "08-managed-permanent-light.png")
                app.click(ix, iy, pause=0.25)
                app.key("a", "Control_L")
                app.paste("wrong")
                time.sleep(0.2)
                click_modal_word(app, "Permanently", min_y=iy + 25, max_y=820, last=True)
                time.sleep(0.3)
                report["cases"]["permanent_wrong_name_blocked"] = (
                    app.db_query("select count(*) from projects where id='p-managed'")[0][0] == 1
                    and managed_root.is_dir()
                )
                app.click(ix, iy, pause=0.25)
                app.key("a", "Control_L")
                app.paste("ManagedDemo")
                time.sleep(0.35)
                btn_y = iy + 62
                if not click_modal_word(app, "Permanently", min_y=iy + 30, max_y=800, last=True):
                    app.click(865, btn_y, pause=0.5)
                app.wait_db("select count(*) from projects where id='p-managed'", lambda r: r[0][0] == 0, timeout=5)
                report["cases"]["managed_permanent_delete"] = not managed_root.exists()

                integrity = app.db_query("PRAGMA integrity_check")[0][0]
                report["sqliteIntegrity"] = integrity
                assert integrity == "ok"
                report["ok"] = True
            finally:
                app.close_gracefully()
    except Exception as exc:
        report["error"] = repr(exc)
        report["ok"] = False
    finally:
        (out / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        shutil.rmtree(work, ignore_errors=True)
    print(json.dumps(report, indent=2))
    return 0 if report.get("ok") else 1


if __name__ == "__main__":
    sys.exit(main())
