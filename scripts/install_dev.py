#!/usr/bin/env python3
"""Side-by-side Dev (`install-dev`) and User (`install-user`) installer for Photon Painter."""

from __future__ import annotations

import argparse
import os
import pathlib
import shutil
import stat
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PACKAGING_DIR = ROOT / "packaging" / "linux"
LOCAL_PREFIX = pathlib.Path.home() / ".local"

# File types Photon Painter opens from the OS (desktop MimeType= + defaults).
MIME_TYPES = (
    "image/openraster",
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/bmp",
    "image/tiff",
    "image/gif",
    "image/qoi",
    "image/x-tga",
    "image/x-icon",
    "image/vnd.adobe.photoshop",
    "image/jxl",
    "image/avif",
    "image/heic",
    "image/heif",
    "image/svg+xml",
)


def run(cmd: list[str]) -> None:
    print("+", " ".join(cmd))
    rc = subprocess.run(cmd, cwd=ROOT, check=False).returncode
    if rc != 0:
        raise SystemExit(rc)


def refresh_desktop_caches(share_dir: pathlib.Path) -> None:
    apps_dir = share_dir / "applications"
    icons_dir = share_dir / "icons" / "hicolor"
    mime_dir = share_dir / "mime"
    if shutil.which("update-desktop-database") and apps_dir.exists():
        subprocess.run(["update-desktop-database", str(apps_dir)], check=False)
    if shutil.which("gtk-update-icon-cache") and icons_dir.exists():
        subprocess.run(["gtk-update-icon-cache", "-f", "-t", str(icons_dir)], check=False)
    if shutil.which("update-mime-database") and (mime_dir / "packages").exists():
        subprocess.run(["update-mime-database", str(mime_dir)], check=False)


def install_mime_package(share_dir: pathlib.Path) -> pathlib.Path:
    """Install the shared-mime-info package (notably `image/openraster` for `.ora`)."""
    packages_dir = share_dir / "mime" / "packages"
    packages_dir.mkdir(parents=True, exist_ok=True)
    src = PACKAGING_DIR / "io.github.tienv2i.Photon.Painter.mime.xml"
    dst = packages_dir / src.name
    shutil.copy2(src, dst)
    return dst


def remove_mime_package(share_dir: pathlib.Path) -> None:
    dst = share_dir / "mime" / "packages" / "io.github.tienv2i.Photon.Painter.mime.xml"
    if dst.exists() or dst.is_symlink():
        dst.unlink()
        print(f"Removed: {dst}")


def register_default_handler(desktop_id: str) -> None:
    """Make this channel the default opener for every supported file type."""
    if not shutil.which("xdg-mime"):
        print("xdg-mime not found; skip default handler registration", file=sys.stderr)
        return
    for mime in MIME_TYPES:
        subprocess.run(["xdg-mime", "default", desktop_id, mime], check=False)


def install_dev(skip_build: bool) -> None:
    if not skip_build:
        run(["cargo", "build", "-p", "painter-gui", "-p", "painter-cli", "-p", "painter-mcp"])

    bin_dir = LOCAL_PREFIX / "bin"
    apps_dir = LOCAL_PREFIX / "share" / "applications"
    icons_dir = LOCAL_PREFIX / "share" / "icons" / "hicolor" / "scalable" / "apps"
    for d in (bin_dir, apps_dir, icons_dir):
        d.mkdir(parents=True, exist_ok=True)

    debug_bin = ROOT / "target" / "debug" / "photon-painter"
    wrapper_path = bin_dir / "photon-painter-dev"
    wrapper_script = f"""#!/usr/bin/env bash
set -euo pipefail
export PHOTON_PAINTER_PROFILE="${{PHOTON_PAINTER_PROFILE:-dev}}"
exec "{debug_bin}" --profile "$PHOTON_PAINTER_PROFILE" "$@"
"""
    wrapper_path.write_text(wrapper_script, encoding="utf-8")
    wrapper_path.chmod(wrapper_path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

    # Also symlink CLI and MCP dev binaries
    for name in ("photon-painter-ctl", "photon-painter-mcp"):
        src = ROOT / "target" / "debug" / name
        dst = bin_dir / f"{name}-dev"
        if dst.exists() or dst.is_symlink():
            dst.unlink()
        if src.exists():
            dst.symlink_to(src)

    # Install Dev icon
    icon_src = PACKAGING_DIR / "io.github.tienv2i.Photon.Painter.Dev.svg"
    shutil.copy2(icon_src, icons_dir / icon_src.name)

    # Install Dev .desktop file
    desktop_tpl = (PACKAGING_DIR / "io.github.tienv2i.Photon.Painter.Dev.desktop.in").read_text(
        encoding="utf-8"
    )
    desktop_out = apps_dir / "io.github.tienv2i.Photon.Painter.Dev.desktop"
    desktop_out.write_text(desktop_tpl.replace("@EXEC@", str(wrapper_path)), encoding="utf-8")

    mime_out = install_mime_package(LOCAL_PREFIX / "share")
    refresh_desktop_caches(LOCAL_PREFIX / "share")
    register_default_handler(desktop_out.name)
    print(f"Installed dev channel: {wrapper_path}")
    print(f"Desktop entry:         {desktop_out}")
    print(f"MIME package:          {mime_out}")


def uninstall_dev() -> None:
    targets = [
        LOCAL_PREFIX / "bin" / "photon-painter-dev",
        LOCAL_PREFIX / "bin" / "photon-painter-ctl-dev",
        LOCAL_PREFIX / "bin" / "photon-painter-mcp-dev",
        LOCAL_PREFIX / "share" / "applications" / "io.github.tienv2i.Photon.Painter.Dev.desktop",
        LOCAL_PREFIX
        / "share"
        / "icons"
        / "hicolor"
        / "scalable"
        / "apps"
        / "io.github.tienv2i.Photon.Painter.Dev.svg",
    ]
    for p in targets:
        if p.exists() or p.is_symlink():
            p.unlink()
            print(f"Removed: {p}")
    remove_mime_package(LOCAL_PREFIX / "share")
    refresh_desktop_caches(LOCAL_PREFIX / "share")


def install_user(skip_build: bool) -> None:
    if not skip_build:
        run(
            [
                "cargo",
                "build",
                "--release",
                "-p",
                "painter-gui",
                "-p",
                "painter-cli",
                "-p",
                "painter-mcp",
            ]
        )

    bin_dir = LOCAL_PREFIX / "bin"
    apps_dir = LOCAL_PREFIX / "share" / "applications"
    icons_dir = LOCAL_PREFIX / "share" / "icons" / "hicolor" / "scalable" / "apps"
    for d in (bin_dir, apps_dir, icons_dir):
        d.mkdir(parents=True, exist_ok=True)

    for name in ("photon-painter", "photon-painter-ctl", "photon-painter-mcp"):
        src = ROOT / "target" / "release" / name
        if src.exists():
            shutil.copy2(src, bin_dir / name)

    icon_src = PACKAGING_DIR / "io.github.tienv2i.Photon.Painter.svg"
    shutil.copy2(icon_src, icons_dir / icon_src.name)

    desktop_tpl = (PACKAGING_DIR / "io.github.tienv2i.Photon.Painter.desktop.in").read_text(
        encoding="utf-8"
    )
    desktop_out = apps_dir / "io.github.tienv2i.Photon.Painter.desktop"
    desktop_out.write_text(
        desktop_tpl.replace("@EXEC@", str(bin_dir / "photon-painter")), encoding="utf-8"
    )
    mime_out = install_mime_package(LOCAL_PREFIX / "share")
    refresh_desktop_caches(LOCAL_PREFIX / "share")
    register_default_handler(desktop_out.name)
    print(f"Installed user release channel into {LOCAL_PREFIX}")
    print(f"MIME package:                  {mime_out}")


def uninstall_user() -> None:
    targets = [
        LOCAL_PREFIX / "bin" / "photon-painter",
        LOCAL_PREFIX / "bin" / "photon-painter-ctl",
        LOCAL_PREFIX / "bin" / "photon-painter-mcp",
        LOCAL_PREFIX / "share" / "applications" / "io.github.tienv2i.Photon.Painter.desktop",
        LOCAL_PREFIX
        / "share"
        / "icons"
        / "hicolor"
        / "scalable"
        / "apps"
        / "io.github.tienv2i.Photon.Painter.svg",
    ]
    for p in targets:
        if p.exists() or p.is_symlink():
            p.unlink()
            print(f"Removed: {p}")
    remove_mime_package(LOCAL_PREFIX / "share")
    refresh_desktop_caches(LOCAL_PREFIX / "share")


def main() -> int:
    parser = argparse.ArgumentParser(description="Photon Painter installer")
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_dev = sub.add_parser("install-dev", help="Install side-by-side dev channel to ~/.local")
    p_dev.add_argument("--skip-build", action="store_true")
    sub.add_parser("uninstall-dev", help="Remove side-by-side dev channel from ~/.local")
    p_usr = sub.add_parser("install-user", help="Install release channel to ~/.local")
    p_usr.add_argument("--skip-build", action="store_true")
    sub.add_parser("uninstall-user", help="Remove release channel from ~/.local")

    args = parser.parse_args()
    if args.cmd == "install-dev":
        install_dev(skip_build=args.skip_build)
    elif args.cmd == "uninstall-dev":
        uninstall_dev()
    elif args.cmd == "install-user":
        install_user(skip_build=args.skip_build)
    elif args.cmd == "uninstall-user":
        uninstall_user()
    return 0


if __name__ == "__main__":
    sys.exit(main())
