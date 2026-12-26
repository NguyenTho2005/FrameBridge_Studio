#!/usr/bin/env python3
"""Capture Vietnamese workspaces with a long project name and no prior render."""
import argparse
from pathlib import Path
import runpy
import sqlite3
import tempfile
import time


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--display", type=int, default=254)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    ui = runpy.run_path(str(Path(__file__).with_name("verify-soft-neo-ui.py")))
    sizes = [(1440, 900), (1024, 768), (1280, 720), (1366, 768),
             (1600, 900), (1920, 1080), (2560, 1440)]
    tabs = [("studio", None), ("script", 717), ("editor", 856),
            ("audio", 996), ("dashboard", 476)]
    with tempfile.TemporaryDirectory(prefix="fb-vi-") as temp, ui["Display"](args.display, "2700x1640x24"):
        work = Path(temp)
        for theme in ("dark", "light"):
            env = ui["xdg_env"](work / theme)
            app = ui["App"]([args.binary.resolve()], env, work / "boot.log")
            try:
                app.start()
                time.sleep(1.5)
            finally:
                boot_status = app.close_gracefully()
            if boot_status:
                raise RuntimeError(f"Bootstrap exit {boot_status}")
            db = ui["seed_profile"](env, layout={"language": "vi", "themeMode": theme})
            fixture = ui["seed_fixture_project"](env, "Kiểm thử dự án có tên rất dài với tiếng Việt")
            Path(fixture["mp4"]).unlink()
            with sqlite3.connect(db) as conn:
                conn.execute("DELETE FROM render_jobs")
            app = ui["App"]([args.binary.resolve()], env, work / "app.log")
            driver = ui["Driver"](app, args.out)
            try:
                app.start()
                app.resize(1440, 900)
                time.sleep(6)
                for label, x in tabs:
                    if x:
                        app.click(x, 35, pause=2.5)
                        app.move(300, 400)
                    for width, height in sizes:
                        driver.responsive_shot(label, width, height, theme)
                    app.resize(1440, 900)
                    time.sleep(0.85)
            finally:
                status = app.close_gracefully()
            if status:
                raise RuntimeError(f"Application exit {status}")
            print(theme, len(driver.shots), "frames", flush=True)


if __name__ == "__main__":
    main()
