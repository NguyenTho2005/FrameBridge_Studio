"""Install the pinned runtime in a disposable native profile and render a real template.
Run from the repository root. Requires an existing Chromium, npm, Xephyr and FFmpeg.
"""

import argparse
import json
import os
import numpy as np
from PIL import Image
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, "test-artifacts/v1.1.0/scripts")
from e2e_common import seed_fixture_project, seed_profile
from fb_native import App, Display, xdg_env

parser = argparse.ArgumentParser()
parser.add_argument("out", type=Path)
parser.add_argument("--browser", type=Path, required=True)
parser.add_argument(
    "--allow-install",
    action="store_true",
    required=True,
    help="Allow npm download in the temporary test profile",
)
parser.add_argument("--display", type=int, default=287)
args = parser.parse_args()
assert os.access(args.browser, os.X_OK) and args.browser.is_file()
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=False)
binary = "src-tauri/target/release/framebridge-rust-studio"

with (
    tempfile.TemporaryDirectory(prefix="fb-remotion-check-") as temp,
    Display(args.display, "1700x1100x24"),
):
    work = Path(temp)
    env = xdg_env(work / "profile")
    env.update(
        FRAMEBRIDGE_REMOTION_BROWSER=str(args.browser.resolve()),
        NPM_CONFIG_CACHE=os.environ.get(
            "FRAMEBRIDGE_TEST_NPM_CACHE", str(work / "npm-cache")
        ),
        HOME=temp,
        TMPDIR=temp,
    )
    boot = App([binary], env, out / "boot.log")
    boot.start()
    time.sleep(3)
    boot.close_gracefully()
    seed_profile(env, layout={"themeMode": "dark", "language": "en"})
    seed_fixture_project(env, "Test fixture")
    app = App([binary], env, out / "native.log")
    app.start()
    try:
        app.resize(1440, 900)
        time.sleep(4)

        def click(x, y):
            app.click(x, y, pause=0.8)

        def shot(name):
            app.screenshot(out / (name + ".png"))

        click(1352, 35)
        click(547, 372)
        click(390, 671)
        shot("confirm")
        assert any("registry" in w.text.lower() for w in app.ocr())
        click(423, 716)
        runtime = (
            Path(env["XDG_CONFIG_HOME"])
            / "framebridge-rust-studio/engines/remotion/current"
        )
        deadline = time.monotonic() + 610
        while not (runtime / ".framebridge-remotion").is_file():
            if time.monotonic() > deadline:
                raise TimeoutError("Runtime installation did not complete")
            time.sleep(1)
        time.sleep(2)
        shot("installed")
        for name, version in [
            ("@remotion/cli", "4.0.551"),
            ("remotion", "4.0.551"),
            ("react", "19.2.4"),
            ("react-dom", "19.2.4"),
        ]:
            assert (
                json.loads(
                    (runtime / "node_modules" / name / "package.json").read_text()
                )["version"]
                == version
            )
        click(1101, 200)
        click(68, 146)
        click(510, 302)
        app.paste("E2E React")
        click(552, 366)
        app.key("End")
        app.key("Return")
        time.sleep(0.5)
        click(560, 451)
        click(913, 673)
        time.sleep(2)
        [(folder,)] = app.db_query(
            "select root_path from projects where engine_id='remotion'"
        )
        project = Path(folder).resolve()
        assert project.is_relative_to(work)
        click(1065, 98)
        sql = "select status,output_path,error from render_jobs where engine_id='remotion'"
        time.sleep(5)
        shot("rendering")
        app.wait_db(
            sql,
            lambda rows: bool(rows) and rows[0][0] not in ("running", "queued"),
            timeout=180,
        )
        [(status, path, error)] = app.db_query(sql)
        assert status == "completed", error
        assert Path(path).resolve().is_relative_to(project)
        assert not list(project.glob("out/.render-*"))
        assert not (project / ".cache/webpack").exists()
        shutil.copyfile(path, out / "draft.mp4")
        subprocess.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-xerror",
                "-i",
                path,
                "-map",
                "0:v:0",
                "-f",
                "null",
                "-",
            ],
            check=True,
        )
        shot("done")
        original = Path(path).read_bytes()

        click(1352, 35)
        click(547, 372)
        before = runtime.stat().st_ino
        click(370, 683)
        shot("repair")
        click(423, 729)
        for _ in range(30):
            if runtime.exists() and runtime.stat().st_ino != before:
                break
            time.sleep(1)
        assert runtime.stat().st_ino != before
        time.sleep(2)
        shot("repaired")
        click(530, 683)
        shot("remove")
        # Locate the pink confirmation button within the disposable runtime card.
        with Image.open(out / "remove.png") as image:
            pixels = np.asarray(image.convert("RGB"), dtype=np.int16)[620:800, 380:480]
        yy, xx = np.where(np.max(np.abs(pixels - [247, 175, 211]), axis=2) < 15)
        assert len(xx) > 100
        click(380 + int(np.median(xx)), 620 + int(np.median(yy)))
        time.sleep(2)
        shot("removed")
        assert not runtime.exists()
        assert (
            Path(path).read_bytes() == original and (project / "src/index.tsx").exists()
        )
    except Exception:
        shot("failure")
        raise
    finally:
        app.close_gracefully()
