#!/usr/bin/env python3
"""Isolated 1.0.0 -> 1.1.0 user data upgrade compatibility test."""
from __future__ import annotations

import hashlib
import json
import os
import pathlib
import shutil
import sqlite3
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).with_name("scripts")))
from fb_native import App, Display, extract_deb, xdg_env  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[3]
ART = ROOT / "test-artifacts/v1.1.0/upgrade"
WORK = pathlib.Path("/tmp/fb110/upgrade")
MODEL = "opencode/nemotron-3.5-lightning-free"


def sha(path: pathlib.Path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def snapshot_db(db: pathlib.Path):
    tables = [
        "schema_migrations", "projects", "agent_profiles", "sessions", "messages",
        "render_jobs", "project_snapshots", "skill_sources", "script_docs", "app_preferences",
    ]
    with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as c:
        return {
            table: [list(row) for row in c.execute(f"SELECT * FROM {table} ORDER BY 1")]
            for table in tables
        }


def main():
    ART.mkdir(parents=True, exist_ok=True)
    if WORK.exists():
        shutil.rmtree(WORK)
    WORK.mkdir(parents=True)
    old_deb = ROOT / "dist-packages/framebridge-rust-studio_1.0.0_amd64.deb"
    old_bin = extract_deb(old_deb, WORK / "old-deb")
    profile = WORK / "profile"
    report = {"old_deb": str(old_deb), "old_deb_sha256": sha(old_deb)}

    with Display(121) as _display:
        env = xdg_env(profile)
        # 1) First launch of the real 1.0.0 package creates its real schema/XDG layout.
        old = App([old_bin], env, WORK / "old-1.0.0.log").start(timeout=45)
        time.sleep(2)
        old_screenshot = ART / "1.0.0-first-launch.png"
        old.screenshot(old_screenshot)
        report["old_version_note"] = "1.0.0 has no --version CLI flag; version was taken from the real package metadata."
        old.close_gracefully()

        data = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
        config = pathlib.Path(env["XDG_CONFIG_HOME"]) / "framebridge-rust-studio"
        db = data / "framebridge.db"
        assert db.exists(), "1.0.0 database was not created"
        assert snapshot_db(db)["schema_migrations"]

        # 2) Populate representative existing-user data directly in the 1.0.0 schema.
        projects_dir = data / "projects"
        hf = projects_dir / "legacy-hf"
        raea = projects_dir / "legacy-raea"
        for project in (hf, raea):
            (project / "out").mkdir(parents=True, exist_ok=True)
            (project / "assets").mkdir(exist_ok=True)
        gsap = ROOT / "src-tauri/vendor/gsap-3.14.2.min.js"
        shutil.copy(gsap, hf / "assets/gsap-3.14.2.min.js")
        (hf / "index.html").write_text(
            "<!doctype html><html><body><div id=\"root\" data-composition-id=\"legacy\" "
            "data-width=\"640\" data-height=\"360\" data-fps=\"30\" data-duration=\"3\">"
            "<section class=\"clip\" id=\"legacy-title\" data-start=\"0\" data-duration=\"3\">Legacy</section>"
            "</div><script src=\"assets/gsap-3.14.2.min.js\"></script></body></html>\n"
        )
        (hf / "assets/legacy-note.txt").write_text("user-authored legacy asset\n")
        (raea / "brief.ts").write_text("export default { title: 'Legacy RAEA' };\n")
        (raea / "compositions").mkdir(exist_ok=True)
        (raea / "compositions/main.tsx").write_text(
            "import { Composition, registerRoot } from 'raea';\n"
            "registerRoot(() => <Composition id=\"main\" width={640} height={360} fps={30} durationInFrames={90} />);\n"
        )
        for project, name in ((hf, "draft_seed.mp4"), (raea, "final_seed.mp4")):
            mp4 = project / "out" / name
            subprocess.run(
                [
                    "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
                    "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3",
                    "-f", "lavfi", "-i", "sine=f=440:d=3",
                    "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac",
                    "-movflags", "+faststart", str(mp4),
                ],
                check=True,
            )
        hf_mp4 = hf / "out/draft_seed.mp4"
        raea_mp4 = raea / "out/final_seed.mp4"

        (config / "engines").mkdir(parents=True, exist_ok=True)
        (config / "engines/legacy-custom.json").write_text(json.dumps({
            "id": "legacy_custom_engine",
            "displayName": "Legacy Custom Engine",
            "executable": "/usr/bin/true",
            "renderArgs": [],
            "entryFile": None,
        }, indent=2))
        secrets = config / "secrets.json"
        secrets.write_text(json.dumps({"secrets": {"legacy-http-key": "sk-not-a-real-test-secret"}}, indent=2))
        secrets.chmod(0o600)

        now = "2026-12-19T12:00:00Z"
        manifest_opt = {
            "versionArgs": ["--version"], "authArgs": [], "modelsArgs": [],
            "modelsPath": None, "completionPath": None, "sessionArg": None,
            "modelArg": None, "workingDirectory": None, "inputMode": "arg",
            "output": None, "timeoutSeconds": 55, "environment": {},
            "compatibleSkills": [], "terminalArgs": [], "modifiesFiles": False,
            "response": None, "rpc": None,
        }
        with sqlite3.connect(db) as c:
            c.executemany(
                "INSERT OR REPLACE INTO agent_profiles (id,name,adapter_kind,executable_path,args_json,input_mode,model_arg_flag,env_json,working_dir_override,timeout_secs,endpoint_url,secret_ref,default_model,last_used_model,manual_models_json,is_default,created_at,updated_at,adapter_options_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                [
                    ("prof-opencode", "OpenCode Legacy", "opencode", "/home/tho/.opencode/bin/opencode", "[]", "arg", "-m", "{}", None, 300, None, None, MODEL, MODEL, '["opencode/manual-legacy-model"]', 1, now, now, None),
                    ("prof-custom-cli", "Legacy Custom CLI", "custom_cli", "/usr/bin/python3", '["-c","import sys; print(\\"Legacy heard: \\"+sys.argv[1],flush=True)","{prompt}"]', "arg", None, "{}", None, 55, None, None, None, None, "[]", 0, now, now, json.dumps(manifest_opt)),
                    ("prof-custom-http", "Legacy HTTP API", "custom_http", None, "[]", "arg", None, "{}", None, 60, "http://127.0.0.1:9/v1", "legacy-http-key", "legacy-local-model", "legacy-local-model", "[]", 0, now, now, None),
                ],
            )
            c.executemany(
                "INSERT OR REPLACE INTO projects (id,name,root_path,engine_id,agent_profile_id,model_id,selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
                [
                    ("legacy-hf", "Legacy Horizon Film", str(hf), "hyperframes", "prof-opencode", MODEL, '["hyperframes"]', 0, "blank-hyperframes", now, now, now),
                    ("legacy-raea", "Legacy RAEA Study", str(raea), "raea", "prof-custom-cli", None, "[]", 0, "blank-raea", now, now, now),
                ],
            )
            c.execute(
                "INSERT OR REPLACE INTO sessions (id,project_id,agent_profile_id,external_session_id,title,created_at,updated_at) VALUES (?,?,?,?,?,?,?)",
                ("legacy-session", "legacy-hf", "prof-opencode", "ses_legacy_123", "Legacy Story Session", now, now),
            )
            c.executemany(
                "INSERT OR REPLACE INTO messages (id,session_id,role,content,attachments_json,status,logs_json,changed_files_json,output_path,created_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
                [
                    ("legacy-msg-u1", "legacy-session", "user", "Create a legacy title sequence", "[]", "completed", "[]", "[]", None, "2026-12-19T12:00:01Z"),
                    ("legacy-msg-a1", "legacy-session", "assistant", "Legacy title sequence completed.", "[]", "completed", '["Legacy log line"]', '["index.html"]', None, "2026-12-19T12:00:02Z"),
                ],
            )
            c.executemany(
                "INSERT OR REPLACE INTO render_jobs (id,project_id,engine_id,quality,entry_file,output_path,status,error,started_at,finished_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
                [
                    ("legacy-render-hf", "legacy-hf", "hyperframes", "draft", str(hf / "index.html"), str(hf_mp4), "completed", None, now, now),
                    ("legacy-render-raea", "legacy-raea", "raea", "final", str(raea / "compositions/main.tsx"), str(raea_mp4), "completed", None, now, now),
                ],
            )
            c.execute(
                "INSERT OR REPLACE INTO project_snapshots (id,project_id,reason,manifest_json,snapshot_dir,created_at) VALUES (?,?,?,?,?,?)",
                ("legacy-snap", "legacy-hf", "pre-agent-run", '{"index.html":"abc"}', str(data / "snapshots/legacy"), now),
            )
            c.execute(
                "INSERT OR REPLACE INTO skill_sources (id,path,kind,enabled,created_at) VALUES (?,?,?,?,?)",
                ("legacy-skill-source", "/home/tho/.agents/skills", "directory", 1, now),
            )
            scenes = json.dumps([
                {"id": "s1", "index": 0, "title": "Opening", "durationSecs": 2.0, "narration": "Hello", "visualCue": "Title", "cameraMotion": "slow push"}
            ])
            storyboard = json.dumps([
                {"id": "b1", "sceneId": "s1", "shotType": "wide", "compositionNotes": "centered", "audioNotes": "music"}
            ])
            c.execute(
                "INSERT OR REPLACE INTO script_docs (id,project_id,title,language,idea,script_text,scenes_json,storyboard_json,notes,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
                ("legacy-script", "legacy-hf", "Legacy Storyboard", "vi", "Ý tưởng cũ", "Kịch bản cũ", scenes, storyboard, "Ghi chú", now),
            )
            layout = {
                "sidebarOpen": True, "sidebarWidth": 260, "agentWidth": 360,
                "agentOpen": True, "mediaOpen": True, "mediaWidth": 280,
                "timelineHeight": 210, "terminalOpen": False, "terminalHeight": 224,
                "reducedMotion": False, "language": "vi", "themeMode": "light",
            }
            c.executemany(
                "INSERT OR REPLACE INTO app_preferences (key,value_json,updated_at) VALUES (?,?,?)",
                [
                    ("layout", json.dumps(layout, ensure_ascii=False), now),
                    ("legacySentinel", json.dumps({"keep": True, "note": "preserve"}, ensure_ascii=False), now),
                ],
            )
            c.commit()

        protected = [db, secrets, config / "engines/legacy-custom.json", hf / "index.html",
                     hf / "assets/legacy-note.txt", hf_mp4, raea / "compositions/main.tsx", raea_mp4]
        before_files = {str(p): sha(p) for p in protected}
        before_db = snapshot_db(db)
        report["seeded"] = {
            "projects": len(before_db["projects"]),
            "profiles": len(before_db["agent_profiles"]),
            "sessions": len(before_db["sessions"]),
            "messages": len(before_db["messages"]),
            "render_jobs": len(before_db["render_jobs"]),
            "script_docs": len(before_db["script_docs"]),
            "preferences": len(before_db["app_preferences"]),
            "schema_versions": before_db["schema_migrations"],
            "secrets_mode": oct(secrets.stat().st_mode & 0o777),
        }

        # 3) Launch packaged 1.1.0 AppImage (extract-and-run) against the same XDG profile.
        appimage = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"
        new_env = dict(env, APPIMAGE_EXTRACT_AND_RUN="1", FRAMEBRIDGE_HYPERFRAMES_CLI="/tmp/framebridge-stabilization/bin/hyperframes-cli")
        app = App([appimage], new_env, ART / "new-1.1.0.log").start(timeout=60)
        try:
            time.sleep(7.5)
            app.screenshot(ART / "1.1.0-first-launch.png")
            # Verify light + Vietnamese UI and project visibility via OCR.
            words = app.ocr()
            texts = " ".join(w.text for w in words)
            report["ui_text_sample"] = texts[:500]
            report["ui_has_vietnamese"] = any(k in texts for k in ("Téng", "Xuéng", "Kich", "Dung", "Cai", "Gi6i", "Trg", "nguy") or "" in texts and "Dự án" not in texts)
            from PIL import Image
            shot = Image.open(ART / "1.1.0-first-launch.png").convert("L")
            report["ui_light_theme_mean_luma"] = round(sum(shot.resize((64, 40)).getdata()) / (64 * 40), 1)
            report["ui_has_vietnamese"] = report["ui_has_vietnamese"] and report["ui_light_theme_mean_luma"] > 150
            report["ui_has_legacy_project"] = "Legacy" in texts

            # About dialog via topbar info icon.
            app.click(1342, 22)
            time.sleep(0.8)
            app.screenshot(ART / "1.1.0-about.png")
            about_words = " ".join(w.text for w in app.ocr())
            report["about_has_version"] = "1.1.0" in about_words
            low_about = about_words.lower()
            report["about_has_app_id"] = "ruststudio" in low_about or "ruststudiol" in low_about
            report["about_has_binary"] = "framebridge-rust" in low_about or "ramebridge-rust-studio" in low_about
            report["about_has_engine"] = "HyperFrames" in about_words
            app.key("Escape")
            time.sleep(0.4)

            # Settings -> Storage version display.
            app.click(1374, 22)
            time.sleep(0.8)
            app.screenshot(ART / "1.1.0-settings.png")
            settings_words = " ".join(w.text for w in app.ocr())
            report["settings_has_about_button"] = "Giới" in settings_words or "About" in settings_words
            # Storage tab in the Settings modal (labels carry Vietnamese diacritics;
            # the tab strip is deterministic at the 1440x900 default window size).
            app.click(660, 289)
            time.sleep(0.8)
            app.screenshot(ART / "1.1.0-settings-storage.png")
            storage_words = " ".join(w.text for w in app.ocr())
            report["settings_has_version"] = "1.1.0" in storage_words
            app.key("Escape")
            time.sleep(1)
            report["new_log_initialized"] = "initialized in" in (ART / "new-1.1.0.log").read_text(errors="replace")
        finally:
            report["new_exit_status"] = app.close_gracefully()

        # 4) Verify persisted state after the 1.1.0 session.
        after_db = snapshot_db(db)
        after_files = {str(p): sha(p) for p in protected if p != db}
        # DB file bytes change due to WAL; compare logical rows.
        changed_rows = {}
        for table in before_db:
            if before_db[table] != after_db.get(table):
                changed_rows[table] = {"before": before_db[table], "after": after_db.get(table)}
        report["db_tables_changed"] = list(changed_rows)
        report["db_changed_detail"] = changed_rows
        report["files_unchanged"] = all(after_files[k] == before_files[k] for k in after_files)
        report["schema_versions_after"] = after_db["schema_migrations"]
        report["secrets_mode_after"] = oct(secrets.stat().st_mode & 0o777)
        report["preferences_after"] = after_db["app_preferences"]
        # Ensure no schema migration backup was triggered (schema stays v2).
        backups = list((data / "backups").glob("pre_v*.db"))
        report["schema_backups_created"] = [b.name for b in backups]
        report["pass"] = (
            len(after_db["projects"]) == 2
            and len(after_db["agent_profiles"]) == 3
            and len(after_db["messages"]) == 2
            and len(after_db["script_docs"]) == 1
            and after_files == {k: before_files[k] for k in after_files}
            and report["secrets_mode_after"] == "0o600"
            and after_db["schema_migrations"] == before_db["schema_migrations"]
            and not backups
            and report.get("about_has_version")
            and report.get("about_has_app_id")
            and report.get("about_has_binary")
            and report.get("settings_has_version")
            and report.get("ui_has_vietnamese")
        )
    (ART / "upgrade-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps({k: v for k, v in report.items() if k != "db_changed_detail"}, indent=2, ensure_ascii=False))
    print("changed DB tables:", list(changed_rows))


if __name__ == "__main__":
    main()
