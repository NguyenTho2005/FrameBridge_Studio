"""Exercise real old and new Linux payloads on the same disposable XDG profile."""
from pathlib import Path
import hashlib
import json
import runpy
import sqlite3
import subprocess
import sys
import tempfile
import time
from contextlib import closing

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env, extract_deb, extract_rpm
from e2e_common import seed_profile, seed_fixture_project


def digest(data):
    return hashlib.sha256(data).hexdigest()


def nle(binary, env, tool, args):
    return json.loads(subprocess.check_output(
        [binary, "--nle-exec", "editor." + tool, json.dumps(args)], env=env, timeout=90))


def seed(old, env, profile):
    db = seed_profile(env, model="opencode/mimo-v2.6-flash-free",
                      layout={"language": "en", "themeMode": "dark"})
    runpy.run_path(str(ROOT / "scripts/verify-soft-neo-live.py"))["seed_zerotts"](profile)
    f = seed_fixture_project(env, "Upgrade fixture")
    root, movie = Path(f["root"]), Path(f["mp4"])
    skill = profile / "skills/upgrade"
    skill.mkdir(parents=True)
    (skill / "SKILL.md").write_text("---\nname: upgrade\ndescription: Upgrade check\n---\nCheck captions.")
    with closing(sqlite3.connect(db)) as c, c:
        c.execute("""INSERT INTO agent_profiles(id,name,adapter_kind,executable_path,created_at,updated_at)
                     VALUES('custom','Local QA','custom_cli','/usr/bin/echo',datetime('now'),datetime('now'))""")
        c.execute("INSERT INTO skill_sources VALUES('qa',?,'local',1,datetime('now'))", (str(skill.parent),))
        c.execute("""INSERT INTO audio_voices(id,name,engine_id,is_default,created_at)
                     VALUES('voice','Voice QA','zerotts',1,datetime('now'))""")
        c.execute("""INSERT INTO sessions VALUES('session',?,'prof-opencode','external','Existing conversation',
                     datetime('now'),datetime('now'))""", (f["id"],))
        c.execute("""INSERT INTO messages(id,session_id,role,content,created_at)
                     VALUES('message','session','user','Giữ nguyên video',datetime('now'))""")
        c.execute("""INSERT INTO project_media_assets(id,project_id,source_url,original_filename,
                     local_path,relative_path,mime_type,file_size,content_hash,downloaded_at)
                     VALUES('asset',?,?,?,?,?,'video/mp4',?,?,datetime('now'))""",
                  (f["id"], movie.as_uri(), movie.name, str(movie), str(movie.relative_to(root)),
                   movie.stat().st_size, digest(movie.read_bytes())))
    p = nle(old, env, "create_project", {"name": "Upgrade NLE"})
    nle(old, env, "apply_transaction", {"confirmed": True, "transaction": {
        "schema_version": "1.0", "project_id": p["id"], "base_revision": p["revision"],
        "description": "Upgrade", "operations": [{"type": "add_text", "text": "Tiếng Việt",
                                                 "time_us": 0, "duration_us": 4000000, "animation": "none"}]}})
    return db, p["id"], [movie, root / "index.html", skill / "SKILL.md"]


def snapshot(binary, env, db, project, files):
    result = {}
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as c:
        assert c.execute("pragma integrity_check").fetchall() == [("ok",)]
        assert not c.execute("pragma foreign_key_check").fetchall()
        assert c.execute("select max(version) from schema_migrations").fetchone() == (7,)
        for table in ("schema_migrations projects agent_profiles sessions messages skill_sources audio_models "
                      "audio_settings audio_voices project_media_assets render_jobs app_preferences").split():
            rows = c.execute("select * from " + table + " order by 1").fetchall()
            assert rows, table
            result[table] = digest(json.dumps(rows).encode())
    result["files"] = [digest(p.read_bytes()) for p in files]
    result["timeline"] = digest(json.dumps(nle(binary, env, "get_timeline", {"project_id": project}),
                                            sort_keys=True).encode())
    result["backups"] = sorted(p.name for p in (db.parent / "backups").glob("*.db"))
    return result


def launch(binary, env, work, label, shot=None):
    app = App([binary], env, work / (label + ".log"))
    app.start(timeout=90)
    try:
        app.resize(1440, 900)
        time.sleep(2)
        if shot:
            app.screenshot(shot)
    finally:
        status = app.close_gracefully()
    assert status == 0, status


def packages(folder, work, version):
    if not list(folder.glob(f"*{version}*.AppImage")) and (folder / "linux").is_dir():
        folder = folder / "linux"
    binaries = {"deb": extract_deb(next(folder.glob(f"*{version}*.deb")), work / "deb"),
                "rpm": extract_rpm(next(folder.glob(f"*{version}*.rpm")), work / "rpm"),
                "AppImage": next(folder.glob(f"*{version}*.AppImage"))}
    for binary in binaries.values():
        assert subprocess.check_output([binary, "--version"], text=True).strip() == "framebridge-rust-studio " + version
    return binaries


def main():
    old_ver = sys.argv[1] if len(sys.argv) > 1 else "1.5.5"
    new_ver = sys.argv[2] if len(sys.argv) > 2 else json.loads((ROOT / "package.json").read_text())["version"]
    out = ROOT / f"docs/verification/v{new_ver}/upgrade"
    out.mkdir(parents=True, exist_ok=True)
    folder = ROOT / "dist-packages"
    with tempfile.TemporaryDirectory(prefix="fb-upgrade-") as tmp, Display(280, "1700x1100x24"):
        work = Path(tmp)
        old = packages(folder / f"v{old_ver}", work / "old", old_ver)
        new = packages(folder, work / "new", new_ver)
        for src, before in old.items():
            for dst, after in new.items():
                if src != dst and "AppImage" not in (src, dst):
                    continue
                label = src + "-" + dst
                profile = work / label
                env = xdg_env(profile)
                env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
                launch(before, env, profile, "bootstrap")
                fixture = seed(before, env, profile)
                launch(before, env, profile, "old", out / (label + "-old.png"))
                baseline = snapshot(before, env, *fixture)
                launch(after, env, profile, "new", out / (label + "-new.png"))
                current = snapshot(after, env, *fixture)
                differences = [k for k in baseline if baseline[k] != current[k]]
                (out / (label + ".json")).write_text(json.dumps(
                    {"before": baseline, "after": current, "differences": differences}, indent=2))
                assert not differences, differences
                print(label, "PASS", flush=True)


if __name__ == "__main__":
    main()
