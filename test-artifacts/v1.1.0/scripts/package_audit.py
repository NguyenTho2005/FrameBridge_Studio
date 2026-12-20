#!/usr/bin/env python3
"""Package metadata, payload, dependency, and secret-content audit for 1.1.0."""
from __future__ import annotations

import hashlib
import json
import os
import pathlib
import re
import shutil
import struct
import subprocess
import sys

sys.path.insert(0, str(pathlib.Path(__file__).with_name("scripts")))
from fb_native import extract_deb, extract_rpm, extract_appimage  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[3]
ART = ROOT / "test-artifacts/v1.1.0/packages"
WORK = pathlib.Path("/tmp/fb110/packages")
PKG = ROOT / "dist-packages"
FILES = {
    "AppImage": PKG / "framebridge-rust-studio_1.1.0_amd64.AppImage",
    "DEB": PKG / "framebridge-rust-studio_1.1.0_amd64.deb",
    "RPM": PKG / "framebridge-rust-studio-1.1.0-1.x86_64.rpm",
}


def sha(path: pathlib.Path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def parse_rpm_header(data: bytes):
    def parse_at(offset: int):
        assert data[offset : offset + 4] == b"\x8e\xad\xe8\x01"
        nindex, hsize = struct.unpack(">II", data[offset + 8 : offset + 16])
        store = offset + 16 + nindex * 16
        tags = {}
        for i in range(nindex):
            tag, typ, off, count = struct.unpack(
                ">IIII", data[offset + 16 + i * 16 : offset + 32 + i * 16]
            )
            pos = store + off
            if typ in (6, 8, 9):  # string / string array / i18n string
                if typ == 6:
                    end = data.index(b"\x00", pos)
                    val = data[pos:end].decode("utf-8", "replace")
                else:
                    vals = []
                    for _ in range(count):
                        end = data.index(b"\x00", pos)
                        vals.append(data[pos:end].decode("utf-8", "replace"))
                        pos = end + 1
                    val = vals
            elif typ == 4:
                val = list(struct.unpack(f">{count}I", data[pos : pos + 4 * count]))
                if count == 1:
                    val = val[0]
            elif typ == 3:
                val = list(struct.unpack(f">{count}H", data[pos : pos + 2 * count]))
                if count == 1:
                    val = val[0]
            elif typ == 5:
                val = list(struct.unpack(f">{count}Q", data[pos : pos + 8 * count]))
                if count == 1:
                    val = val[0]
            else:
                val = data[pos : pos + count].hex()
            tags[tag] = val
        end = store + hsize
        return tags, end

    sig, sig_end = parse_at(96)
    offset = (sig_end + 7) & ~7
    header, _ = parse_at(offset)
    return header


def scan_tree(root: pathlib.Path):
    files = []
    suspicious = []
    forbidden_names = re.compile(
        r"(^|/)(\.git|node_modules|target/debug|test-artifacts|fixtures?|screenshots?)(/|$)|"
        r"(^|/)(framebridge\.db|secrets\.json|\.env|auth\.json|credentials\.json)$|"
        r"\.(log|map|xwd|tmp|bak)$",
        re.I,
    )
    secret_value_patterns = [
        re.compile(rb"sk-[A-Za-z0-9_-]{20,}"),
        re.compile(rb"BEGIN (RSA |EC |OPENSSH )?PRIVATE KEY"),
        re.compile(rb"AIza[0-9A-Za-z_-]{35}"),
    ]
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not path.is_file():
            continue
        rel = str(path.relative_to(root))
        files.append((rel, path.stat().st_size))
        if forbidden_names.search(rel):
            suspicious.append({"path": rel, "reason": "forbidden filename pattern"})
        if path.stat().st_size <= 20 * 1024 * 1024 and path.suffix in {
            ".json", ".toml", ".yaml", ".yml", ".txt", ".html", ".js", ".ts", ".py", ".sh", ".desktop", ".xml"
        }:
            blob = path.read_bytes()
            for pat in secret_value_patterns:
                if pat.search(blob):
                    suspicious.append({"path": rel, "reason": "credential-like pattern"})
    return files, suspicious


def main():
    ART.mkdir(parents=True, exist_ok=True)
    if WORK.exists():
        shutil.rmtree(WORK)
    WORK.mkdir(parents=True)
    report = {"packages": {}, "shared_libs": {}, "DEB": {}, "RPM": {}, "AppImage": {}}

    # SHA256SUMS manifest verification.
    manifest = (PKG / "SHA256SUMS").read_text().strip().splitlines()
    manifest_entries = {}
    for line in manifest:
        digest, name = line.split(None, 1)
        manifest_entries[name.strip()] = digest
        assert sha(PKG / name.strip()) == digest, f"Checksum mismatch: {name}"
    report["sha256sums"] = manifest_entries

    for kind, path in FILES.items():
        report["packages"][kind] = {
            "file": path.name,
            "bytes": path.stat().st_size,
            "sha256": sha(path),
        }

    # DEB metadata and extraction.
    debs = WORK / "deb"
    deb_bin = extract_deb(FILES["DEB"], debs)
    info = subprocess.run(["dpkg-deb", "-I", str(FILES["DEB"])], capture_output=True, text=True, check=True).stdout
    fields = {}
    for key in ("Package", "Version", "Architecture", "Installed-Size", "Depends", "Maintainer", "Priority", "Description"):
        result = subprocess.run(["dpkg-deb", "-f", str(FILES["DEB"]), key], capture_output=True, text=True, check=True)
        fields[key] = result.stdout.strip()
    contents = subprocess.run(["dpkg-deb", "-c", str(FILES["DEB"])], capture_output=True, text=True, check=True).stdout.splitlines()
    deb_files, deb_sus = scan_tree(debs)
    report["DEB"].update({
        "metadata": fields,
        "installed_size_kib": int(fields.get("Installed-Size", "0")),
        "entries": contents,
        "payload_files": deb_files,
        "suspicious": deb_sus,
        "desktop_validate": subprocess.run(
            ["desktop-file-validate", str(next((debs / "usr/share/applications").glob("*.desktop")))],
            capture_output=True, text=True,
        ).stdout.strip(),
        "appstream_validate": subprocess.run(
            ["appstreamcli", "validate", str(debs / "usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml")],
            capture_output=True, text=True,
        ).stdout.strip(),
    })

    # RPM metadata and extraction.
    rpms = WORK / "rpm"
    rpm_bin = extract_rpm(FILES["RPM"], rpms)
    tags = parse_rpm_header(FILES["RPM"].read_bytes())
    rpm_files, rpm_sus = scan_tree(rpms)
    def mget(tag, default=None):
        return tags.get(tag, default)
    report["RPM"].update({
        "name": mget(1000), "version": mget(1001), "release": mget(1002),
        "architecture": mget(1022), "summary": mget(1004), "license": mget(1014),
        "url": mget(1020), "installed_size_bytes": mget(1009),
        "requires": mget(1049, []), "provides": mget(1047, []),
        "payload_files": rpm_files, "suspicious": rpm_sus,
        "all_tags_present": sorted(tags)[:80],
    })

    # AppImage extraction and metadata.
    appdir = WORK / "appimage/squashfs-root"
    apprun = extract_appimage(FILES["AppImage"], WORK / "appimage")
    app_bin = appdir / "usr/bin/framebridge-rust-studio"
    app_bin.chmod(app_bin.stat().st_mode | 0o111)
    app_files, app_sus = scan_tree(squashfs := WORK / "appimage")
    report["AppImage"].update({
        "payload_files_count": len(app_files),
        "installed_size_bytes": sum(size for _, size in app_files),
        "desktop": (appdir / "framebridge-rust-studio.desktop").read_text() if (appdir / "framebridge-rust-studio.desktop").exists() else next((p.read_text() for p in appdir.glob("*.desktop")), ""),
        "apprun_bytes": apprun.stat().st_size,
        "suspicious": app_sus,
        "gstreamer": {
            rel: (appdir / rel).exists()
            for rel in [
                "usr/lib/gstreamer-1.0/libgstapp.so",
                "usr/lib/gstreamer-1.0/libgstlibav.so",
                "usr/lib/gstreamer-1.0/libgstcoreelements.so",
                "usr/lib/gstreamer-1.0/libgstplayback.so",
                "usr/lib/libgstreamer-1.0.so.0",
                "usr/lib/libgstapp-1.0.so.0",
            ]
        },
    })
    gst_plugins = sorted(p.name for p in appdir.rglob("libgst*.so"))
    report["AppImage"]["gstreamer_plugins"] = gst_plugins
    report["AppImage"]["appsink_present"] = any("app" in n for n in gst_plugins)

    # Architecture, binary hashes, and shared libraries.
    release_bin = ROOT / "src-tauri/target/release/framebridge-rust-studio"
    report["binary_hashes"] = {
        "release": sha(release_bin),
        "deb": sha(deb_bin),
        "rpm": sha(rpm_bin),
        "appimage": sha(app_bin),
    }
    for label, binary, env in [
        ("deb", deb_bin, dict(os.environ)),
        ("rpm", rpm_bin, dict(os.environ)),
        ("appimage", app_bin, dict(os.environ, LD_LIBRARY_PATH=str(appdir / "usr/lib"), APPDIR=str(appdir))),
    ]:
        file_out = subprocess.run(["file", str(binary)], capture_output=True, text=True, check=True).stdout.strip()
        ldd = subprocess.run(["ldd", str(binary)], capture_output=True, text=True, env=env)
        version = subprocess.run([str(binary), "--version"], capture_output=True, text=True, env=env)
        report["shared_libs"][label] = {
            "file": file_out,
            "version": version.stdout.strip(),
            "ldd": ldd.stdout.strip().splitlines(),
            "missing": [line for line in ldd.stdout.splitlines() if "not found" in line],
            "sysroot_leaks": [line for line in ldd.stdout.splitlines() if ".sysroot" in line],
            "build_path_strings": [],
        }
        # Check for temporary build environment paths embedded in the executable.
        leaks = []
        blob = binary.read_bytes()
        for pattern in (b"/home/tho/VIDEO-EDITOR", b"/tmp/framebridge", b"/home/tho/.cargo"):
            if pattern in blob:
                leaks.append(pattern.decode())
        report["shared_libs"][label]["build_path_strings"] = leaks

    # ELF architecture and stripped status via readelf.
    for label, binary in [("deb", deb_bin), ("rpm", rpm_bin), ("appimage", app_bin)]:
        header = subprocess.run(["readelf", "-h", str(binary)], capture_output=True, text=True, check=True).stdout
        sections = subprocess.run(["readelf", "-S", str(binary)], capture_output=True, text=True, check=True).stdout
        report["shared_libs"][label]["elf_class"] = next((l.split(":", 1)[1].strip() for l in header.splitlines() if "Class:" in l), "")
        report["shared_libs"][label]["elf_machine"] = next((l.split(":", 1)[1].strip() for l in header.splitlines() if "Machine:" in l), "")
        report["shared_libs"][label]["stripped"] = ".symtab" not in sections

    # Installed sizes.
    report["installed_sizes"] = {
        "deb_kib": report["DEB"]["installed_size_kib"],
        "rpm_bytes": report["RPM"]["installed_size_bytes"],
        "appimage_uncompressed_bytes": report["AppImage"]["installed_size_bytes"],
        "deb_payload_bytes": sum(size for _, size in deb_files),
        "rpm_payload_bytes": sum(size for _, size in rpm_files),
    }

    # Tauri appends a tiny per-format bundle metadata marker to the binary, so the
    # payload hashes differ by package format while the ELF build ID and size match.
    deb_size = deb_bin.stat().st_size
    rpm_size = rpm_bin.stat().st_size
    app_size = app_bin.stat().st_size
    report["payload_sizes"] = {"release": release_bin.stat().st_size, "deb": deb_size, "rpm": rpm_size, "appimage": app_size}
    report["pass"] = (
        all(p["bytes"] > 0 for p in report["packages"].values())
        and report["DEB"]["metadata"].get("Version") == "1.1.0"
        and report["RPM"]["version"] == "1.1.0"
        and report["RPM"]["name"] == "frame-bridge-studio"
        and deb_size == rpm_size == release_bin.stat().st_size
        and app_size >= release_bin.stat().st_size
        and all(not v["suspicious"] for v in (report["DEB"], report["RPM"], report["AppImage"]))
        and all(not v["missing"] and not v["sysroot_leaks"] and v["stripped"] for v in report["shared_libs"].values())
        and report["AppImage"]["gstreamer"]["usr/lib/gstreamer-1.0/libgstapp.so"]
        and all(v["version"] == "framebridge-rust-studio 1.1.0" for v in report["shared_libs"].values())
    )
    (ART / "audit.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps({
        "pass": report["pass"],
        "packages": report["packages"],
        "deb_meta": {k: report["DEB"]["metadata"].get(k) for k in ("Package", "Version", "Architecture", "Installed-Size", "Depends")},
        "rpm_meta": {k: report["RPM"][k] for k in ("name", "version", "release", "architecture", "installed_size_bytes", "requires")},
        "binary_hashes": report["binary_hashes"],
        "suspicious": {"deb": report["DEB"]["suspicious"], "rpm": report["RPM"]["suspicious"], "appimage": report["AppImage"]["suspicious"]},
        "gstreamer_appsink": report["AppImage"]["appsink_present"],
        "gstreamer_plugins_count": len(gst_plugins),
        "shared_libs": report["shared_libs"],
        "desktop_validate": report["DEB"]["desktop_validate"],
        "appstream_validate": report["DEB"]["appstream_validate"][:500],
        "installed_sizes": report["installed_sizes"],
    }, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
