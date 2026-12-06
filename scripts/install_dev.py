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

# Desktop IDs owned by this project. The installers only declare these entries as *able* to
# open image types (desktop `MimeType=`); they never edit the user's default applications.
DESKTOP_IDS = (
    "io.github.tienv2i.Photon.Painter.desktop",
    "io.github.tienv2i.Photon.Painter.Dev.desktop",
)


def run(cmd: list[str]) -> None:
    print("+", " ".join(cmd))
    rc = subprocess.run(cmd, cwd=ROOT, check=False).returncode
    if rc != 0:
        raise SystemExit(rc)


def _run_quiet(cmd: list[str]) -> tuple[int, str]:
    """Run a cache-refresh helper and keep its noise out of the install log."""
    proc = subprocess.run(cmd, cwd=ROOT, check=False, capture_output=True, text=True)
    detail = (proc.stderr or proc.stdout or "").strip()
    return proc.returncode, detail


def refresh_desktop_caches(share_dir: pathlib.Path) -> None:
    apps_dir = share_dir / "applications"
    icons_dir = share_dir / "icons" / "hicolor"
    mime_dir = share_dir / "mime"
    if shutil.which("update-desktop-database") and apps_dir.exists():
        rc, detail = _run_quiet(["update-desktop-database", str(apps_dir)])
        if rc != 0:
            print(f"warning: update-desktop-database failed: {detail}", file=sys.stderr)
    if shutil.which("gtk-update-icon-cache") and icons_dir.exists():
        rc, detail = _run_quiet(["gtk-update-icon-cache", "-f", "-t", str(icons_dir)])
        if rc != 0:
            print(f"warning: gtk-update-icon-cache failed: {detail}", file=sys.stderr)
    if shutil.which("update-mime-database") and (mime_dir / "packages").exists():
        rc, detail = _run_quiet(["update-mime-database", str(mime_dir)])
        if rc != 0:
            print(f"warning: update-mime-database failed: {detail}", file=sys.stderr)


def _system_mime_dirs() -> list[pathlib.Path]:
    dirs = os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(":")
    return [pathlib.Path(d) / "mime" for d in dirs if d]


def system_defines_openraster() -> bool:
    """True when the shared MIME database already knows `image/openraster`."""
    for mime_dir in _system_mime_dirs():
        try:
            globs = mime_dir / "globs2"
            if globs.is_file() and "image/openraster" in globs.read_text(errors="ignore"):
                return True
            packages = mime_dir / "packages"
            if packages.is_dir():
                for entry in packages.glob("*.xml"):
                    if "image/openraster" in entry.read_text(errors="ignore"):
                        return True
        except OSError:
            continue
    return False


def install_mime_package(share_dir: pathlib.Path) -> pathlib.Path | None:
    """Define `image/openraster` for `.ora` only when the system database lacks it.

    This installs a *type definition*, never a default application association, and it never
    shadows a definition that the distribution already ships.
    """
    if system_defines_openraster():
        print("image/openraster already provided by the system; skip user MIME override")
        return None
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


def _mimeapps_list_path() -> pathlib.Path:
    config_home = os.environ.get("XDG_CONFIG_HOME")
    base = pathlib.Path(config_home) if config_home else pathlib.Path.home() / ".config"
    return base / "mimeapps.list"


def remove_default_entries(desktop_ids: tuple[str, ...] = DESKTOP_IDS) -> None:
    """Drop only this project's entries from `mimeapps.list`, preserving everything else.

    The installers no longer write default associations, but older installs did. This keeps an
    uninstall (or the explicit `unset-default` command) from leaving the user's image defaults
    pointing at a desktop file that no longer exists.
    """
    path = _mimeapps_list_path()
    if not path.is_file():
        return
    owned = set(desktop_ids)
    lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
    out: list[str] = []
    changed = False
    for line in lines:
        stripped = line.strip()
        if "=" not in stripped or stripped.startswith(("#", "[")):
            out.append(line)
            continue
        mime, _, value = stripped.partition("=")
        entries = [item for item in value.split(";") if item]
        kept = [item for item in entries if item not in owned]
        if kept == entries:
            out.append(line)
            continue
        changed = True
        if kept:
            out.append(f"{mime}=" + ";".join(kept) + ";\n")
    if changed:
        path.write_text("".join(out), encoding="utf-8")
        print(f"Removed Photon Painter default associations from {path}")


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
    print(f"Installed dev channel: {wrapper_path}")
    print(f"Desktop entry:         {desktop_out}")
    print(f"MIME package:          {mime_out or 'system defined'}")
    print(
        "Default applications were left untouched. Set Photon Painter as the opener for a type "
        "from your file manager (Open With) or with `xdg-mime default` if you want that."
    )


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
    remove_default_entries()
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
    print(f"Installed user release channel into {LOCAL_PREFIX}")
    print(f"MIME package:                  {mime_out or 'system defined'}")
    print(
        "Default applications were left untouched. Set Photon Painter as the opener for a type "
        "from your file manager (Open With) or with `xdg-mime default` if you want that."
    )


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
    remove_default_entries()
    refresh_desktop_caches(LOCAL_PREFIX / "share")


def main() -> int:
    parser = argparse.ArgumentParser(description="Photon Painter installer")
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_dev = sub.add_parser("install-dev", help="Install side-by-side dev channel to ~/.local")
    p_dev.add_argument("--skip-build", action="store_true")
    sub.add_parser("uninstall-dev", help="Remove side-by-side dev channel from ~/.local")
    p_usr = sub.add_parser("install-user", help="Install release channel to ~/.local")
    p_usr.add_argument("--skip-build", action="store_true")
    p_prod = sub.add_parser("install-prod", help="Alias for install-user (release channel)")
    p_prod.add_argument("--skip-build", action="store_true")
    sub.add_parser("uninstall-user", help="Remove release channel from ~/.local")
    sub.add_parser("uninstall-prod", help="Alias for uninstall-user (release channel)")
    sub.add_parser("uninstall-all", help="Remove both dev and release channels from ~/.local")
    sub.add_parser(
        "unset-default",
        help="Remove default-app associations left by older installs (keeps all other entries)",
    )

    args = parser.parse_args()
    if args.cmd == "install-dev":
        install_dev(skip_build=args.skip_build)
    elif args.cmd == "uninstall-dev":
        uninstall_dev()
    elif args.cmd in ("install-user", "install-prod"):
        install_user(skip_build=args.skip_build)
    elif args.cmd in ("uninstall-user", "uninstall-prod"):
        uninstall_user()
    elif args.cmd == "uninstall-all":
        uninstall_dev()
        uninstall_user()
    elif args.cmd == "unset-default":
        remove_default_entries()
    return 0


if __name__ == "__main__":
    sys.exit(main())
