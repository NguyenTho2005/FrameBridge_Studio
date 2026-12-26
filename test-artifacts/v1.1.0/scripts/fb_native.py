"""Reusable native Linux UI driver for FrameBridge Studio release verification.

Runs the real packaged executable inside an isolated Xephyr + metacity display
with isolated XDG directories. No production user data is touched.
"""
from __future__ import annotations

import ctypes as C
import json
import os
import pathlib
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import time
from dataclasses import dataclass

import gi

gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import Gdk, GdkX11  # noqa: E402


def _load_x11():
    x = C.CDLL("libX11.so.6")
    xt = C.CDLL("libXtst.so.6")
    x.XOpenDisplay.restype = C.c_void_p
    x.XStringToKeysym.restype = C.c_ulong
    x.XKeysymToKeycode.argtypes = [C.c_void_p, C.c_ulong]
    x.XFlush.argtypes = [C.c_void_p]
    xt.XTestFakeKeyEvent.argtypes = [C.c_void_p, C.c_uint, C.c_int, C.c_ulong]
    xt.XTestFakeButtonEvent.argtypes = [C.c_void_p, C.c_uint, C.c_int, C.c_ulong]
    xt.XTestFakeMotionEvent.argtypes = [C.c_void_p, C.c_int, C.c_int, C.c_int, C.c_ulong]
    return x, xt


class Display:
    """Owns an isolated Xephyr X11 display and a window manager."""

    def __init__(self, number: int, screen: str = "2700x1640x24"):
        self.number = number
        self.screen = screen
        self.root = pathlib.Path(f"/tmp/fb-nx-{number}-{os.getpid()}")
        self.xserver = None
        self.wm = None

    def __enter__(self):
        self.root.mkdir(parents=True, exist_ok=True)
        auth = self.root / "auth"
        auth.write_text("")
        auth.chmod(0o600)
        cookie = os.urandom(16).hex()
        subprocess.run(
            ["xauth", "-f", str(auth), "add", f":{self.number}", ".", cookie],
            check=True,
        )
        log = (self.root / "xserver.log").open("w")
        self.xserver = subprocess.Popen(
            [
                "Xephyr",
                f":{self.number}",
                "-screen",
                self.screen,
                "-nolisten",
                "tcp",
                "-auth",
                str(auth),
                "-title",
                "FrameBridge isolated verification",
            ],
            stdout=log,
            stderr=log,
        )
        os.environ["DISPLAY"] = f":{self.number}"
        os.environ["XAUTHORITY"] = str(auth)
        for _ in range(80):
            if subprocess.run(
                ["xwininfo", "-root"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            ).returncode == 0:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("Xephyr display did not start")
        self.wm = subprocess.Popen(
            ["metacity"],
            stdout=(self.root / "wm.log").open("w"),
            stderr=subprocess.STDOUT,
        )
        for _ in range(80):
            if subprocess.run(
                ["wmctrl", "-m"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
            ).returncode == 0:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("Window manager did not start")
        return self

    def __exit__(self, *_exc):
        for proc in (self.wm, self.xserver):
            if proc and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    proc.kill()
        shutil.rmtree(self.root, ignore_errors=True)


@dataclass
class Word:
    text: str
    left: int
    top: int
    width: int
    height: int
    line: tuple

    @property
    def cx(self):
        return self.left + self.width // 2

    @property
    def cy(self):
        return self.top + self.height // 2


class App:
    def __init__(self, argv, env: dict, log_path: pathlib.Path, cwd=None):
        self.argv = [str(a) for a in argv]
        self.env = env
        self.log_path = log_path
        self.cwd = cwd
        self.proc = None
        self.wid = None
        self.x, self.xt = _load_x11()
        self.dpy = self.x.XOpenDisplay(None)
        if not self.dpy:
            raise RuntimeError("Cannot open X display")
        self._log_handle = None

    def start(self, timeout=40):
        previous = set()
        for line in subprocess.run(
            ["wmctrl", "-lp"], capture_output=True, text=True
        ).stdout.splitlines():
            cols = line.split()
            if cols:
                previous.add(cols[0])
        self._log_handle = open(self.log_path, "w")
        self.proc = subprocess.Popen(
            self.argv,
            env=self.env,
            cwd=self.cwd,
            stdout=self._log_handle,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        started = time.monotonic()
        while time.monotonic() - started < timeout:
            lines = subprocess.run(
                ["wmctrl", "-lp"], capture_output=True, text=True
            ).stdout.splitlines()
            for line in lines:
                cols = line.split(None, 4)
                if len(cols) < 3 or cols[0] in previous:
                    continue
                title = cols[4] if len(cols) > 4 else ""
                if cols[2] == str(self.proc.pid) or "FrameBridge Studio" in title:
                    self.wid = cols[0]
                    break
            if self.wid:
                break
            if self.proc.poll() is not None:
                raise RuntimeError(
                    f"Application exited early status={self.proc.returncode}"
                )
            time.sleep(0.05)
        if not self.wid:
            raise RuntimeError("Native window did not map")
        subprocess.run(
            ["wmctrl", "-ia", self.wid],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        self.mapped_ms = round(1000 * (time.monotonic() - started))
        return self

    def origin(self):
        info = subprocess.check_output(["xwininfo", "-id", self.wid], text=True)
        left = int(re.search(r"Absolute upper-left X:\s+(-?\d+)", info)[1])
        top = int(re.search(r"Absolute upper-left Y:\s+(-?\d+)", info)[1])
        width = int(re.search(r"Width:\s+(\d+)", info)[1])
        height = int(re.search(r"Height:\s+(\d+)", info)[1])
        return left, top, width, height

    def move(self, x, y):
        left, top, _, _ = self.origin()
        self.xt.XTestFakeMotionEvent(self.dpy, -1, left + x, top + y, 0)
        self.x.XFlush(self.dpy)

    def click(self, x, y, pause=0.25):
        self.move(x, y)
        time.sleep(0.05)
        self.xt.XTestFakeButtonEvent(self.dpy, 1, 1, 0)
        self.xt.XTestFakeButtonEvent(self.dpy, 1, 0, 0)
        self.x.XFlush(self.dpy)
        time.sleep(pause)

    def double_click(self, x, y, pause=0.25):
        self.click(x, y, pause=0.05)
        self.click(x, y, pause=pause)

    def drag(self, x1, y1, x2, y2, steps=12, pause=0.35):
        self.move(x1, y1)
        time.sleep(0.08)
        self.xt.XTestFakeButtonEvent(self.dpy, 1, 1, 0)
        self.x.XFlush(self.dpy)
        time.sleep(0.05)
        for i in range(1, steps + 1):
            self.move(round(x1 + (x2 - x1) * i / steps), round(y1 + (y2 - y1) * i / steps))
            time.sleep(0.02)
        self.xt.XTestFakeButtonEvent(self.dpy, 1, 0, 0)
        self.x.XFlush(self.dpy)
        time.sleep(pause)

    def key(self, name, *mods, pause=0.15):
        codes = [
            self.x.XKeysymToKeycode(self.dpy, self.x.XStringToKeysym(k.encode()))
            for k in (*mods, name)
        ]
        if not all(codes):
            raise ValueError(f"Unknown key {name} {mods}")
        for code in codes:
            self.xt.XTestFakeKeyEvent(self.dpy, code, 1, 0)
        for code in reversed(codes):
            self.xt.XTestFakeKeyEvent(self.dpy, code, 0, 0)
        self.x.XFlush(self.dpy)
        time.sleep(pause)

    def type_text(self, text):
        punct = {" ": "space", "-": "minus", ".": "period", ",": "comma", "/": "slash"}
        for ch in text:
            self.key(
                punct.get(ch, ch.lower()),
                *(("Shift_L",) if ch.isupper() else ()),
                pause=0.03,
            )
        time.sleep(0.2)

    def paste(self, text, pause=0.5):
        helper = (
            "import gi; gi.require_version('Gtk','3.0'); "
            "from gi.repository import Gtk, Gdk; import sys; "
            "c=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD); "
            "c.set_text(sys.argv[1], -1); print('ready', flush=True); Gtk.main()"
        )
        owner = subprocess.Popen(
            ["/usr/bin/python3", "-c", helper, text],
            stdout=subprocess.PIPE,
            text=True,
        )
        try:
            assert owner.stdout.readline().strip() == "ready"
            self.key("v", "Control_L", pause=pause)
        finally:
            owner.terminate()
            owner.wait()

    def screenshot(self, path):
        left, top, width, height = self.origin()
        # Open the display explicitly: Gdk may have cached the shell's DISPLAY :0
        # before this driver switched to the isolated Xephyr display.
        display = getattr(self, "_capture_display", None)
        if display is None or display.is_closed():
            display = self._capture_display = Gdk.Display.open(os.environ["DISPLAY"])
        win = GdkX11.X11Window.foreign_new_for_display(display, int(self.wid, 16))
        if win is None:
            raise RuntimeError(f"Invalid X11 window {self.wid} on {os.environ['DISPLAY']}")
        pix = Gdk.pixbuf_get_from_window(win, 0, 0, width, height)
        if pix is None:
            raise RuntimeError("Unable to capture window")
        pix.savev(str(path), "png", [], [])

    def ocr(self, image: pathlib.Path | None = None, psm=11):
        tmp = None
        if image is None:
            tmp = pathlib.Path(f"/tmp/fb-ocr-{os.getpid()}-{time.time_ns()}.png")
            self.screenshot(tmp)
            image = tmp
        try:
            out = subprocess.check_output(
                ["tesseract", str(image), "stdout", "--psm", str(psm), "tsv"],
                stderr=subprocess.DEVNULL,
                text=True,
            )
        finally:
            if tmp:
                tmp.unlink(missing_ok=True)
        words = []
        for line in out.splitlines()[1:]:
            cols = line.split("\t")
            if len(cols) < 12 or not cols[11].strip():
                continue
            try:
                conf = float(cols[10])
            except ValueError:
                continue
            if conf < 25:
                continue
            line_id = (cols[0], cols[1], cols[2], cols[3], cols[4])
            words.append(
                Word(
                    cols[11].strip(),
                    int(cols[6]),
                    int(cols[7]),
                    int(cols[8]),
                    int(cols[9]),
                    line_id,
                )
            )
        return words

    def find_text(self, query, exact=False, last=False, timeout=0, screenshot=None):
        tokens = [t.lower() for t in query.split()]
        deadline = time.monotonic() + timeout
        while True:
            words = self.ocr(image=screenshot)
            lines: dict = {}
            for w in words:
                lines.setdefault(w.line, []).append(w)
            matches = []
            for line_words in lines.values():
                texts = [w.text.lower().strip(".,:;()[]{}") for w in line_words]
                if len(tokens) == 1:
                    for i, text in enumerate(texts):
                        hit = (text == tokens[0]) if exact else (tokens[0] in text)
                        if hit:
                            matches.append(line_words[i])
                else:
                    for i in range(len(texts)):
                        if i + len(tokens) <= len(texts):
                            segment = " ".join(texts[i : i + len(tokens)])
                            hit = (segment == query.lower()) if exact else (query.lower() in segment)
                            if hit:
                                group = line_words[i : i + len(tokens)]
                                left = min(w.left for w in group)
                                top = min(w.top for w in group)
                                right = max(w.left + w.width for w in group)
                                bottom = max(w.top + w.height for w in group)
                                matches.append(
                                    Word(
                                        query,
                                        left,
                                        top,
                                        right - left,
                                        bottom - top,
                                        line_words[0].line,
                                    )
                                )
            if matches:
                return matches[-1] if last else matches[0]
            if time.monotonic() >= deadline:
                raise LookupError(f"OCR text not found: {query!r}")
            time.sleep(0.4)

    def click_text(self, query, exact=False, last=False, timeout=5, pause=0.35):
        w = self.find_text(query, exact=exact, last=last, timeout=timeout)
        self.click(w.cx, w.cy, pause=pause)
        return w

    def resize(self, width, height):
        subprocess.run(
            ["wmctrl", "-ir", self.wid, "-e", f"0,0,0,{width},{height}"],
            check=True,
        )
        time.sleep(0.8)
        return self.origin()

    def db_path(self):
        return pathlib.Path(self.env["XDG_DATA_HOME"]) / "framebridge-rust-studio" / "framebridge.db"

    def db_query(self, sql, params=()):
        conn = sqlite3.connect(str(self.db_path()), timeout=10)
        try:
            return conn.execute(sql, params).fetchall()
        finally:
            conn.close()

    def wait_db(self, sql, predicate, params=(), timeout=180, interval=0.5):
        deadline = time.monotonic() + timeout
        last = None
        last_error = None
        while time.monotonic() < deadline:
            try:
                last = self.db_query(sql, params)
                result = predicate(last)
                if result:
                    return last if result is True else result
            except sqlite3.Error as error:
                last_error = repr(error)
            time.sleep(interval)
        raise TimeoutError(f"DB condition timed out after {timeout}s; last={last!r}; error={last_error}")

    def close_gracefully(self, timeout=12):
        if getattr(self, "_capture_display", None) is not None:
            self._capture_display.close()
            self._capture_display = None
        if not self._log_handle:
            return 0
        if self.proc and self.proc.poll() is None and self.wid:
            subprocess.run(
                ["wmctrl", "-ic", self.wid],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
            try:
                self.proc.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                os.killpg(self.proc.pid, signal.SIGTERM)
                try:
                    self.proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(self.proc.pid, signal.SIGKILL)
                    self.proc.wait(timeout=5)
        status = self.proc.returncode if self.proc else None
        self._log_handle.close()
        self._log_handle = None
        return status

    def kill(self):
        if self.proc and self.proc.poll() is None:
            try:
                os.killpg(self.proc.pid, signal.SIGTERM)
                self.proc.wait(timeout=6)
            except Exception:
                try:
                    os.killpg(self.proc.pid, signal.SIGKILL)
                except Exception:
                    pass
        if self._log_handle:
            self._log_handle.close()
            self._log_handle = None


def xdg_env(profile: pathlib.Path, base: dict | None = None):
    env = dict(base or os.environ)
    for name in ("data", "config", "cache"):
        d = profile / name
        d.mkdir(parents=True, exist_ok=True)
        env[f"XDG_{name.upper()}_HOME"] = str(d)
    env.pop("APPDIR", None)
    env.pop("APPIMAGE", None)
    return env


def extract_deb(deb: pathlib.Path, dest: pathlib.Path):
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True)
    subprocess.run(["dpkg-deb", "-x", str(deb), str(dest)], check=True)
    return dest / "usr/bin/framebridge-rust-studio"


def extract_rpm(rpm: pathlib.Path, dest: pathlib.Path):
    """Extract RPM payload via libarchive (same method as project verification)."""
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True)
    script = pathlib.Path(__file__).with_name("extract_rpm.py")
    subprocess.run([sys.executable, str(script), str(rpm), str(dest)], check=True)
    return dest / "usr/bin/framebridge-rust-studio"


def extract_appimage(appimage: pathlib.Path, dest: pathlib.Path):
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True)
    env = dict(os.environ, APPIMAGE_EXTRACT_AND_RUN="1")
    # --appimage-extract extracts squashfs-root into the current directory.
    subprocess.run(
        [str(appimage), "--appimage-extract"],
        cwd=dest,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=True,
    )
    return dest / "squashfs-root" / "AppRun"
