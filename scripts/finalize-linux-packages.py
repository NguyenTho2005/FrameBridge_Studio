#!/usr/bin/env python3
"""Canonicalize Linux desktop entry metadata in built Tauri DEB/RPM packages.

Tauri 2.13.x names the installed desktop entry after ``productName``
(``FrameBridge Studio.desktop``), which contains a space and does not match the
application identifier / AppStream ``launchable`` (``io.framebridge.ruststudio.desktop``).
This post-bundle step renames the desktop entry inside the DEB and RPM packages
without changing package names, versions, binaries or the
application identifier, so upgrades from earlier releases keep working.
"""
from __future__ import annotations

import argparse
import hashlib
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile

CANONICAL_DESKTOP = "io.framebridge.ruststudio.desktop"
LEGACY_DESKTOP = "FrameBridge Studio.desktop"


def run(cmd, env=None, cwd=None, input_bytes=None, check=True):
    return subprocess.run(
        cmd,
        env=env,
        cwd=cwd,
        input=input_bytes,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=check,
    )


def normalize_tree(root: pathlib.Path) -> None:
    for dirpath, _dirnames, filenames in os.walk(root):
        os.chmod(dirpath, 0o755)
        for name in filenames:
            p = pathlib.Path(dirpath) / name
            if p.is_symlink():
                continue
            mode = p.stat().st_mode
            os.chmod(p, 0o755 if (mode & stat.S_IXUSR) else 0o644)


def rename_desktop(root: pathlib.Path) -> pathlib.Path:
    app_dir = root / "usr/share/applications"
    canonical = app_dir / CANONICAL_DESKTOP
    legacy = app_dir / LEGACY_DESKTOP
    if legacy.is_file():
        if canonical.exists():
            canonical.unlink()
        legacy.rename(canonical)
    elif not canonical.is_file():
        # Fall back to the only installed desktop file, if Tauri's naming changes.
        candidates = sorted(app_dir.glob("*.desktop")) if app_dir.is_dir() else []
        if len(candidates) != 1:
            raise RuntimeError(f"Expected one desktop entry in {app_dir}, found {candidates}")
        candidates[0].rename(canonical)
    return canonical


def normalized_name(source: pathlib.Path, kind: str) -> str:
    name = source.name
    if name.startswith("FrameBridge Studio"):
        name = "framebridge-rust-studio" + name[len("FrameBridge Studio"):]
    name = name.replace(" ", "-")
    if kind == "deb" and not name.startswith("framebridge-rust-studio_"):
        raise RuntimeError(f"Unexpected DEB artifact name: {source.name}")
    if kind == "rpm" and not name.startswith("framebridge-rust-studio-"):
        raise RuntimeError(f"Unexpected RPM artifact name: {source.name}")
    return name


def rebuild_deb(source: pathlib.Path, output: pathlib.Path) -> dict:
    work = pathlib.Path(tempfile.mkdtemp(prefix="fb-finalize-deb-"))
    try:
        root = work / "root"
        run(["dpkg-deb", "-R", str(source), str(root)])
        desktop = rename_desktop(root)
        # Recompute DEBIAN/md5sums so package verification stays clean after the rename.
        sums = []
        for p in sorted(root.rglob("*")):
            if p.is_file() and not p.is_symlink() and "DEBIAN" not in p.relative_to(root).parts[:1]:
                rel = p.relative_to(root).as_posix()
                digest = hashlib.md5(p.read_bytes()).hexdigest()
                sums.append(f"{digest}  {rel}\n")
        (root / "DEBIAN/md5sums").write_text("".join(sums), encoding="utf-8")
        out = work / output.name
        run(["dpkg-deb", "--root-owner-group", "-Zxz", "-b", str(root), str(out)])
        output.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(out, output)
        os.chmod(output, 0o644)
        return {"artifact": str(output), "sizeBytes": output.stat().st_size, "desktopEntry": str(desktop.relative_to(root))}
    finally:
        shutil.rmtree(work, ignore_errors=True)


def rpm_env(rpm_tool_root: pathlib.Path | None, extra_env: dict | None) -> dict:
    env = dict(os.environ)
    if extra_env:
        env.update(extra_env)
    if rpm_tool_root:
        libdir = rpm_tool_root / "usr/lib/x86_64-linux-gnu"
        env["LD_LIBRARY_PATH"] = f"{libdir}:{env.get('LD_LIBRARY_PATH', '')}".rstrip(":")
        env["RPM_CONFIGDIR"] = str(rpm_tool_root / "usr/lib/rpm")
        env["PATH"] = f"{rpm_tool_root / 'usr/bin'}:{env.get('PATH', '')}"
    return env


def find_rpm_bin(name: str, rpm_tool_root: pathlib.Path | None, env: dict) -> str:
    if rpm_tool_root:
        cand = rpm_tool_root / "usr/bin" / name
        if cand.is_file():
            return str(cand)
    found = shutil.which(name, path=env.get("PATH"))
    if not found:
        raise RuntimeError(f"{name} not found. Install rpm tools or pass --rpm-tool-root.")
    return found


def rebuild_rpm(
    source: pathlib.Path,
    output: pathlib.Path,
    rpm_tool_root: pathlib.Path | None,
    extra_env: dict | None,
) -> dict:
    env = rpm_env(rpm_tool_root, extra_env)
    rpm = find_rpm_bin("rpm", rpm_tool_root, env)
    rpmbuild = find_rpm_bin("rpmbuild", rpm_tool_root, env)
    work = pathlib.Path(tempfile.mkdtemp(prefix="fb-finalize-rpm-"))
    try:
        # Extract source RPM payload.
        raw = work / "raw"
        raw.mkdir()
        run(["7z", "x", "-y", str(source), f"-o{raw}"], env=env)
        cpio_files = sorted(raw.glob("*.cpio")) or sorted(raw.glob("*.cpio.gz"))
        if not cpio_files:
            raise RuntimeError(f"No cpio payload found after RPM extraction: {list(raw.iterdir())}")
        cpio_payload = cpio_files[0]
        if cpio_payload.suffix == ".gz":
            cpio_bytes = subprocess.run(["gzip", "-dc", str(cpio_payload)], check=True, stdout=subprocess.PIPE).stdout
        else:
            cpio_bytes = cpio_payload.read_bytes()
        root = work / "root"
        root.mkdir()
        subprocess.run(["cpio", "-idm", "--quiet"], cwd=root, input=cpio_bytes, check=True)
        desktop = rename_desktop(root)
        normalize_tree(root)

        def qf(fmt: str) -> str:
            return run(
                [rpm, "-qp", "--nosignature", "--nodigest", "--qf", fmt, str(source)],
                env=env,
            ).stdout.decode().strip()

        name = qf("%{NAME}")
        # Preserve the installed RPM identity used by the 1.6.0 release.
        if name == "frame-bridge-studio":
            name = "framebridge-rust-studio"
        version = qf("%{VERSION}")
        release = qf("%{RELEASE}")
        summary = qf("%{SUMMARY}")
        license_ = qf("%{LICENSE}")
        description = qf("%{DESCRIPTION}") or summary
        url = qf("%{URL}")
        requires_raw = run(
            [rpm, "-qp", "--nosignature", "--nodigest", "--requires", str(source)], env=env
        ).stdout.decode().splitlines()
        requires = [r for r in (line.strip() for line in requires_raw) if r and not r.startswith("rpmlib(")]

        # Fedora ships these tools in ffmpeg-free. Require both binaries
        # regardless of which package provides them.
        requires = [r for r in requires if r != "ffmpeg"]
        for tool in ("/usr/bin/ffmpeg", "/usr/bin/ffprobe"):
            if tool not in requires:
                requires.append(tool)

        top = work / "rpmbuild"
        for sub in ("BUILD", "BUILDROOT", "RPMS", "SOURCES", "SPECS", "SRPMS"):
            (top / sub).mkdir(parents=True)
        payload = top / "SOURCES/payload"
        shutil.copytree(root, payload, symlinks=True)

        files_lines = []
        for p in sorted(root.rglob("*")):
            rel = "/" + p.relative_to(root).as_posix()
            if p.is_dir():
                continue  # Shared system directories belong to the distribution.
            else:
                mode = "0755" if (p.stat().st_mode & stat.S_IXUSR) else "0644"
                files_lines.append(f'%attr({mode},root,root) "{rel}"')

        spec_lines = [
            "%global debug_package %{nil}",
            "%global __os_install_post %{nil}",
            "%global _build_id_links none",
            "%define _binary_payload w6.gzdio",
            "%define _source_payload w6.gzdio",
            f"Name: {name}",
            f"Version: {version}",
            f"Release: {release}",
            f"Summary: {summary}",
            f"License: {license_}",
            "Group: Unspecified",
            "AutoReqProv: no",
        ]
        if url and url != "(none)":
            spec_lines.append(f"URL: {url}")
        for req in requires:
            spec_lines.append(f"Requires: {req}")
        spec_lines += [
            "",
            "%description",
            description,
            "",
            "%install",
            "rm -rf %{buildroot}",
            "mkdir -p %{buildroot}",
            "cp -a %{_sourcedir}/payload/. %{buildroot}/",
            "",
            "%files",
            *files_lines,
            "",
        ]
        spec = top / "SPECS/frame-bridge-studio.spec"
        spec.write_text("\n".join(spec_lines), encoding="utf-8")
        result = run(
            [
                rpmbuild,
                "-bb",
                "--define",
                f"_topdir {top}",
                "--define",
                "_buildhost none",
                str(spec),
            ],
            env=env,
        )
        built = sorted((top / "RPMS").rglob("*.rpm"), key=lambda p: p.stat().st_mtime)
        if not built:
            raise RuntimeError("rpmbuild produced no RPM: " + result.stderr.decode(errors="replace")[-2000:])
        output.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(built[-1], output)
        os.chmod(output, 0o644)
        return {
            "artifact": str(output),
            "sizeBytes": output.stat().st_size,
            "desktopEntry": str(desktop.relative_to(root)),
            "requires": requires,
        }
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--deb", type=pathlib.Path)
    ap.add_argument("--rpm", type=pathlib.Path)
    ap.add_argument("--out-dir", type=pathlib.Path, required=True)
    ap.add_argument("--rpm-tool-root", type=pathlib.Path)
    args = ap.parse_args()
    if not args.deb and not args.rpm:
        ap.error("provide --deb and/or --rpm")
    import json

    result = {}
    if args.deb:
        result["deb"] = rebuild_deb(args.deb, (args.out_dir / normalized_name(args.deb, "deb")).resolve())
    if args.rpm:
        result["rpm"] = rebuild_rpm(
            args.rpm, (args.out_dir / normalized_name(args.rpm, "rpm")).resolve(), args.rpm_tool_root, None
        )
    print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
