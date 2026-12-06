#!/usr/bin/env python3
"""Build Linux packages (.deb, .pkg.tar.zst, .rpm, .AppImage, .flatpak) for Photon Painter."""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path

APP_ID = "io.github.tienv2i.Photon.Painter"
PKG_NAME = "photon-painter"
SUMMARY = "Fast native Rust/egui raster & vector painting studio"
HOMEPAGE = "https://github.com/tienv2i/photon-painter"
MAINTAINER = "Photon Painter Contributors <noreply@github.com>"
LICENSE = "Apache-2.0"


def run(cmd: list[str], cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
    print(f"+ {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def read_workspace_version(repo_root: Path) -> str:
    cargo_toml = (repo_root / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', cargo_toml)
    if not m:
        raise RuntimeError("Could not find workspace version in Cargo.toml")
    return m.group(1)


def render_desktop(repo_root: Path, exec_cmd: str) -> str:
    tpl = (repo_root / "packaging" / "linux" / f"{APP_ID}.desktop.in").read_text(encoding="utf-8")
    return tpl.replace("@EXEC@", exec_cmd)


def make_executable(path: Path) -> None:
    mode = path.stat().st_mode
    path.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def stage_fhs_tree(repo_root: Path, binary: Path, root: Path, prefix: str = "usr") -> None:
    bin_dir = root / prefix / "bin"
    apps_dir = root / prefix / "share" / "applications"
    icons_dir = root / prefix / "share" / "icons" / "hicolor" / "scalable" / "apps"
    mime_dir = root / prefix / "share" / "mime" / "packages"
    for d in (bin_dir, apps_dir, icons_dir, mime_dir):
        d.mkdir(parents=True, exist_ok=True)

    dst_bin = bin_dir / PKG_NAME
    shutil.copy2(binary, dst_bin)
    make_executable(dst_bin)

    exec_path = f"/{prefix}/bin/{PKG_NAME}" if prefix == "usr" else PKG_NAME
    (apps_dir / f"{APP_ID}.desktop").write_text(
        render_desktop(repo_root, exec_path), encoding="utf-8"
    )
    shutil.copy2(
        repo_root / "packaging" / "linux" / f"{APP_ID}.svg",
        icons_dir / f"{APP_ID}.svg",
    )
    shutil.copy2(
        repo_root / "packaging" / "linux" / f"{APP_ID}.mime.xml",
        mime_dir / f"{APP_ID}.mime.xml",
    )


def dir_size_bytes(root: Path) -> int:
    total = 0
    for p in root.rglob("*"):
        if p.is_file() and not p.is_symlink():
            total += p.stat().st_size
    return total


def build_deb(repo_root: Path, binary: Path, version: str, out_dir: Path) -> Path:
    deb_ver = version.replace("-", "~")
    out_file = out_dir / f"{PKG_NAME}_{deb_ver}_amd64.deb"
    with tempfile.TemporaryDirectory(prefix="pp-deb-") as tmp:
        stage = Path(tmp) / "pkg"
        stage_fhs_tree(repo_root, binary, stage, "usr")
        installed_kb = max(1, (dir_size_bytes(stage) + 1023) // 1024)

        debian_dir = stage / "DEBIAN"
        debian_dir.mkdir(parents=True, exist_ok=True)
        (debian_dir / "control").write_text(
            "\n".join(
                [
                    f"Package: {PKG_NAME}",
                    f"Version: {deb_ver}",
                    "Section: graphics",
                    "Priority: optional",
                    "Architecture: amd64",
                    f"Installed-Size: {installed_kb}",
                    "Depends: libc6, libgcc-s1, libgl1, libegl1, libx11-6, libxcb1, libxkbcommon0, libgtk-3-0, libdav1d7 | libdav1d6",
                    f"Maintainer: {MAINTAINER}",
                    f"Homepage: {HOMEPAGE}",
                    f"Description: {SUMMARY}",
                    " Native Rust/egui painting studio with non-destructive layers,",
                    " vector paths, filters, and plugin support.",
                    "",
                ]
            ),
            encoding="utf-8",
        )
        post_script = (
            "#!/bin/sh\n"
            "set -e\n"
            "command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true\n"
            "command -v update-mime-database >/dev/null 2>&1 && update-mime-database /usr/share/mime || true\n"
            "command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true\n"
            "exit 0\n"
        )
        for name in ("postinst", "postrm"):
            script = debian_dir / name
            script.write_text(post_script, encoding="utf-8")
            script.chmod(0o755)

        run(["dpkg-deb", "--build", "--root-owner-group", str(stage), str(out_file)])
    return out_file


def build_zst(repo_root: Path, binary: Path, version: str, out_dir: Path) -> Path:
    arch_ver = version.replace("-", ".")
    out_file = out_dir / f"{PKG_NAME}-{arch_ver}-1-x86_64.pkg.tar.zst"
    with tempfile.TemporaryDirectory(prefix="pp-zst-") as tmp:
        stage = Path(tmp) / "pkg"
        stage_fhs_tree(repo_root, binary, stage, "usr")
        total_size = dir_size_bytes(stage)
        builddate = int(time.time())

        (stage / ".PKGINFO").write_text(
            "\n".join(
                [
                    f"pkgname = {PKG_NAME}",
                    f"pkgbase = {PKG_NAME}",
                    f"pkgver = {arch_ver}-1",
                    f"pkgdesc = {SUMMARY}",
                    f"url = {HOMEPAGE}",
                    f"builddate = {builddate}",
                    f"packager = {MAINTAINER}",
                    f"size = {total_size}",
                    "arch = x86_64",
                    f"license = {LICENSE}",
                    "depend = glibc",
                    "depend = gcc-libs",
                    "depend = libglvnd",
                    "depend = libx11",
                    "depend = libxcb",
                    "depend = libxkbcommon",
                    "depend = gtk3",
                    "depend = dav1d",
                    "",
                ]
            ),
            encoding="utf-8",
        )
        run(
            [
                "tar",
                "--owner=0",
                "--group=0",
                "--zstd",
                "-cf",
                str(out_file),
                "-C",
                str(stage),
                ".PKGINFO",
                "usr",
            ]
        )
    return out_file


def build_rpm(repo_root: Path, binary: Path, version: str, out_dir: Path) -> Path:
    if "-" in version:
        base_ver, pre = version.split("-", 1)
        rpm_ver = base_ver
        rpm_rel = f"0.{re.sub(r'[^0-9A-Za-z._]', '', pre) or 'dev'}"
    else:
        rpm_ver = version
        rpm_rel = "1"

    with tempfile.TemporaryDirectory(prefix="pp-rpm-") as tmp:
        topdir = Path(tmp) / "rpmbuild"
        for sub in ("BUILD", "RPMS", "SOURCES", "SPECS", "SRPMS"):
            (topdir / sub).mkdir(parents=True, exist_ok=True)

        desktop_src = topdir / "SOURCES" / f"{APP_ID}.desktop"
        desktop_src.write_text(
            render_desktop(repo_root, f"/usr/bin/{PKG_NAME}"), encoding="utf-8"
        )
        shutil.copy2(binary, topdir / "SOURCES" / PKG_NAME)
        shutil.copy2(
            repo_root / "packaging" / "linux" / f"{APP_ID}.svg",
            topdir / "SOURCES" / f"{APP_ID}.svg",
        )
        shutil.copy2(
            repo_root / "packaging" / "linux" / f"{APP_ID}.mime.xml",
            topdir / "SOURCES" / f"{APP_ID}.mime.xml",
        )

        spec_path = topdir / "SPECS" / f"{PKG_NAME}.spec"
        spec_path.write_text(
            f"""%global debug_package %{{nil}}
Name:           {PKG_NAME}
Version:        {rpm_ver}
Release:        {rpm_rel}
Summary:        {SUMMARY}
License:        {LICENSE}
URL:            {HOMEPAGE}
BuildArch:      x86_64
AutoReqProv:    no

%description
{SUMMARY}. Native Rust/egui painting studio with non-destructive layers,
vector paths, filters, and plugin support.

%install
install -Dm755 %{{_sourcedir}}/{PKG_NAME} %{{buildroot}}/usr/bin/{PKG_NAME}
install -Dm644 %{{_sourcedir}}/{APP_ID}.desktop %{{buildroot}}/usr/share/applications/{APP_ID}.desktop
install -Dm644 %{{_sourcedir}}/{APP_ID}.svg %{{buildroot}}/usr/share/icons/hicolor/scalable/apps/{APP_ID}.svg
install -Dm644 %{{_sourcedir}}/{APP_ID}.mime.xml %{{buildroot}}/usr/share/mime/packages/{APP_ID}.mime.xml

%files
/usr/bin/{PKG_NAME}
/usr/share/applications/{APP_ID}.desktop
/usr/share/icons/hicolor/scalable/apps/{APP_ID}.svg
/usr/share/mime/packages/{APP_ID}.mime.xml
""",
            encoding="utf-8",
        )
        run(["rpmbuild", "--define", f"_topdir {topdir}", "-bb", str(spec_path)])
        rpms = list((topdir / "RPMS").rglob("*.rpm"))
        if not rpms:
            raise RuntimeError("rpmbuild completed but produced no .rpm file")
        out_file = out_dir / rpms[0].name
        shutil.copy2(rpms[0], out_file)
    return out_file


def build_appimage(
    repo_root: Path, binary: Path, version: str, out_dir: Path, appimagetool: Path | None
) -> Path:
    tool = appimagetool or Path(shutil.which("appimagetool") or "appimagetool")
    out_file = out_dir / f"{PKG_NAME}-{version}-x86_64.AppImage"
    with tempfile.TemporaryDirectory(prefix="pp-appimage-") as tmp:
        appdir = Path(tmp) / "AppDir"
        stage_fhs_tree(repo_root, binary, appdir, "usr")

        # Root AppDir desktop, icon, and AppRun
        desktop_txt = render_desktop(repo_root, PKG_NAME)
        (appdir / f"{APP_ID}.desktop").write_text(desktop_txt, encoding="utf-8")
        shutil.copy2(
            repo_root / "packaging" / "linux" / f"{APP_ID}.svg",
            appdir / f"{APP_ID}.svg",
        )
        shutil.copy2(
            repo_root / "packaging" / "linux" / f"{APP_ID}.svg",
            appdir / ".DirIcon",
        )
        apprun = appdir / "AppRun"
        apprun.write_text(
            "#!/bin/sh\n"
            'HERE="$(dirname "$(readlink -f "$0")")"\n'
            f'exec "$HERE/usr/bin/{PKG_NAME}" "$@"\n',
            encoding="utf-8",
        )
        apprun.chmod(0o755)

        env = os.environ.copy()
        env["ARCH"] = "x86_64"
        cmd = [str(tool)]
        if tool.suffix == ".AppImage":
            cmd.append("--appimage-extract-and-run")
        cmd.extend([str(appdir), str(out_file)])
        run(cmd, env=env)
    return out_file


def build_flatpak(repo_root: Path, binary: Path, version: str, out_dir: Path) -> Path:
    out_file = out_dir / f"{PKG_NAME}-{version}-x86_64.flatpak"
    with tempfile.TemporaryDirectory(prefix="pp-flatpak-") as tmp:
        work = Path(tmp)
        shutil.copy2(binary, work / PKG_NAME)
        (work / f"{APP_ID}.desktop").write_text(
            render_desktop(repo_root, PKG_NAME), encoding="utf-8"
        )
        shutil.copy2(
            repo_root / "packaging" / "linux" / f"{APP_ID}.svg",
            work / f"{APP_ID}.svg",
        )
        shutil.copy2(
            repo_root / "packaging" / "linux" / f"{APP_ID}.mime.xml",
            work / f"{APP_ID}.mime.xml",
        )

        manifest = work / f"{APP_ID}.yml"
        manifest.write_text(
            f"""app-id: {APP_ID}
runtime: org.freedesktop.Platform
runtime-version: '24.08'
sdk: org.freedesktop.Sdk
command: {PKG_NAME}
finish-args:
  - --share=ipc
  - --socket=fallback-x11
  - --socket=wayland
  - --device=dri
  - --filesystem=home
  - --talk-name=org.freedesktop.portal.Desktop
modules:
  - name: {PKG_NAME}
    buildsystem: simple
    build-commands:
      - install -Dm755 {PKG_NAME} /app/bin/{PKG_NAME}
      - install -Dm644 {APP_ID}.desktop /app/share/applications/{APP_ID}.desktop
      - install -Dm644 {APP_ID}.svg /app/share/icons/hicolor/scalable/apps/{APP_ID}.svg
      - install -Dm644 {APP_ID}.mime.xml /app/share/mime/packages/{APP_ID}.mime.xml
    sources:
      - type: file
        path: {PKG_NAME}
      - type: file
        path: {APP_ID}.desktop
      - type: file
        path: {APP_ID}.svg
      - type: file
        path: {APP_ID}.mime.xml
""",
            encoding="utf-8",
        )

        build_dir = work / "build-dir"
        repo_dir = work / "repo"
        run(
            [
                "flatpak-builder",
                "--user",
                "--force-clean",
                f"--repo={repo_dir}",
                str(build_dir),
                str(manifest),
            ],
            cwd=work,
        )
        run(
            [
                "flatpak",
                "build-bundle",
                str(repo_dir),
                str(out_file),
                APP_ID,
            ],
            cwd=work,
        )
    return out_file


def write_checksums(out_dir: Path, files: list[Path]) -> Path:
    sums = out_dir / "SHA256SUMS.txt"
    lines = []
    for f in sorted(files, key=lambda p: p.name):
        h = hashlib.sha256(f.read_bytes()).hexdigest()
        lines.append(f"{h}  {f.name}")
    sums.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return sums


def main() -> int:
    parser = argparse.ArgumentParser(description="Package Photon Painter for Linux distributions.")
    parser.add_argument("--binary", required=True, type=Path, help="Path to release photon-painter binary")
    parser.add_argument("--out-dir", default=Path("dist"), type=Path, help="Output directory for packages")
    parser.add_argument(
        "--formats",
        default="deb,zst,rpm,appimage,flatpak",
        help="Comma-separated list of formats: deb,zst,rpm,appimage,flatpak",
    )
    parser.add_argument(
        "--appimagetool",
        type=Path,
        default=None,
        help="Optional path to appimagetool binary or .AppImage",
    )
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    binary = args.binary.resolve()
    if not binary.is_file():
        print(f"Error: binary not found at {binary}", file=sys.stderr)
        return 1

    out_dir = args.out_dir.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    version = read_workspace_version(repo_root)
    formats = [f.strip().lower() for f in args.formats.split(",") if f.strip()]

    produced: list[Path] = []
    for fmt in formats:
        if fmt == "deb":
            produced.append(build_deb(repo_root, binary, version, out_dir))
        elif fmt == "zst":
            produced.append(build_zst(repo_root, binary, version, out_dir))
        elif fmt == "rpm":
            produced.append(build_rpm(repo_root, binary, version, out_dir))
        elif fmt == "appimage":
            produced.append(build_appimage(repo_root, binary, version, out_dir, args.appimagetool))
        elif fmt == "flatpak":
            produced.append(build_flatpak(repo_root, binary, version, out_dir))
        else:
            print(f"Unknown format: {fmt}", file=sys.stderr)
            return 2

    sums = write_checksums(out_dir, produced)
    print("\nProduced Linux packages:")
    for f in produced + [sums]:
        print(f"  - {f.name} ({f.stat().st_size:,} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
