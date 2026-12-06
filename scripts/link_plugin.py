#!/usr/bin/env python3
"""Build (or reuse) a plugin package and link it into Photon Painter profiles.

Usage:
    python3 scripts/link_plugin.py gemini-dewatermark dev
    python3 scripts/link_plugin.py remove-background both --archive out.photon-plugin

Each plugin lives in `plugins/<name>/` with a `plugin.json` and a `package.sh`.
The linked package is staged in `plugins/<name>/target/linked-package`, symlinked
from the profile's `plugins/packages/<id>` and enabled in `preferences.json`.
Re-running is safe: an existing link is updated in place, a stale package
directory is replaced, and `--uninstall` removes the link + preference.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent


def load_preferences(path: Path) -> dict:
    try:
        values = json.loads(path.read_text())
    except FileNotFoundError:
        return {}
    if not isinstance(values, dict):
        raise ValueError(f"Expected an object in {path}")
    return values


def write_preferences(path: Path, values: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as output:
        json.dump(values, output, indent=2)
        output.write("\n")
    Path(output.name).replace(path)


def package_files(archive: Path, plugin_id: str) -> tuple[str, list[str]]:
    """Validate a package and return (executable, all entry names)."""
    with zipfile.ZipFile(archive) as package:
        names = package.namelist()
        try:
            manifest = json.loads(package.read("plugin.json"))
        except KeyError as error:
            raise ValueError(f"{archive} has no plugin.json") from error
    if manifest.get("id") != plugin_id:
        raise ValueError(f"Expected package id {plugin_id}, got {manifest.get('id')!r}")
    executable = manifest.get("executable")
    if not isinstance(executable, str) or executable not in names:
        raise ValueError(f"Package is missing executable {executable!r}")
    return executable, names


def stage_package(archive: Path, target: Path, executable: str, names: list[str]) -> None:
    if target.is_symlink():
        # Never write through a profile link: replace it with a real directory below.
        target.unlink()
    target.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive) as package, tempfile.TemporaryDirectory(dir=target) as temporary:
        staging = Path(temporary)
        for name in names:
            if name.endswith("/"):
                continue
            destination = staging / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            with package.open(name) as source, destination.open("wb") as output:
                shutil.copyfileobj(source, output)
        (staging / executable).chmod(0o700)
        for name in names:
            if name.endswith("/"):
                continue
            (target / name).parent.mkdir(parents=True, exist_ok=True)
            (staging / name).replace(target / name)
    # Drop files from previous builds that are no longer packaged.
    wanted = {name for name in names if not name.endswith("/")}
    for existing in sorted(target.rglob("*"), reverse=True):
        relative = existing.relative_to(target).as_posix()
        if existing.is_file() and relative not in wanted:
            existing.unlink()
        elif existing.is_dir() and not any(existing.iterdir()):
            existing.rmdir()


def mime_type(executable: Path) -> str:
    """Mirror the app's packaged MIME entry so the installer can map `.photon-plugin`."""
    try:
        output = subprocess.run(
            ["file", "--brief", "--mime-type", str(executable)],
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()
        if "/" in output:
            return output
    except (OSError, subprocess.CalledProcessError):
        pass
    with executable.open("rb") as handle:
        head = handle.read(4)
    return {
        b"\x7fELF": "application/x-executable",
        b"MZ": "application/vnd.microsoft.portable-executable",
        b"\xcf\xfa\xed\xfe": "application/x-mach-binary",
    }.get(head, "application/octet-stream")


def register_mime(archive: Path, plugin_id: str, profile: str) -> None:
    """Best effort: teach the XDG MIME database that this `.photon-plugin` archive is a
    Photon plugin, so the OS "Open with…" / file dialog can pick it (falls back to zip)."""
    data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share")
    applications = data / "applications"
    mime_dir = data / "mime"
    applications.mkdir(parents=True, exist_ok=True)
    mime_dir.mkdir(parents=True, exist_ok=True)
    mime = mime_type(archive)
    entry = applications / f"photon-plugin-{plugin_id}.xml"
    entry.write_text(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
        '<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">\n'
        "  <mime-type type=\"application/x-photon-plugin\">\n"
        "    <comment>Photon Painter plugin</comment>\n"
        f"    <glob pattern=\"*.photon-plugin\" weight=\"80\"/>\n"
        "  </mime-type>\n"
        "</mime-info>\n"
    )
    magic = mime_dir / f"photon-plugin-{plugin_id}.magic"
    magic.write_text(f"0 string {mime} application/x-photon-plugin\n")
    for command in (
        ["update-mime-database", str(mime_dir)],
        ["update-desktop-database", str(applications)],
    ):
        try:
            subprocess.run(command, check=False, capture_output=True)
        except OSError:
            pass
    if profile not in ("dev", "prod"):
        return
    # Keep the mapping next to the plugin package for the app/installer to read.
    mapping = profile_plugins(profile) / "mime.json"
    values = load_preferences(mapping)
    values[plugin_id] = "application/x-photon-plugin"
    write_preferences(mapping, values)


def profile_plugins(profile: str) -> Path:
    config = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
    return config / ("photon-painter-dev" if profile == "dev" else "photon-painter") / "plugins"


def uninstall(plugin_id: str, profiles: tuple[str, ...]) -> None:
    data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share")
    for path in (
        data / "applications" / f"photon-plugin-{plugin_id}.xml",
        data / "mime" / f"photon-plugin-{plugin_id}.magic",
    ):
        try:
            path.unlink()
        except FileNotFoundError:
            pass
    for profile in profiles:
        root = profile_plugins(profile)
        link = root / "packages" / plugin_id
        if link.is_symlink() or link.exists():
            if link.is_symlink() or link.is_file():
                link.unlink()
            else:
                shutil.rmtree(link)
            print(f"Uninstalled {plugin_id} from {profile}: {link}")
        preferences_file = root / "preferences.json"
        preferences = load_preferences(preferences_file)
        if preferences.pop(plugin_id, None) is not None:
            write_preferences(preferences_file, preferences)
            print(f"Disabled {plugin_id} in {preferences_file}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("name", help="Plugin directory under plugins/ (e.g. gemini-dewatermark)")
    parser.add_argument("profile", choices=("dev", "prod", "both"), nargs="?", default="dev")
    parser.add_argument("--archive", type=Path, help="Reuse an existing .photon-plugin package")
    parser.add_argument("--uninstall", action="store_true", help="Remove the plugin from the selected profiles")
    args = parser.parse_args()

    plugin = ROOT / "plugins" / args.name
    manifest_path = plugin / "plugin.json"
    if not manifest_path.is_file():
        raise SystemExit(f"No plugin at {plugin} (missing plugin.json)")
    plugin_id = json.loads(manifest_path.read_text())["id"]
    profiles = ("dev", "prod") if args.profile == "both" else (args.profile,)

    if args.uninstall:
        uninstall(plugin_id, profiles)
        return 0

    target = plugin / "target" / "linked-package"
    archive = args.archive
    if archive is None:
        archive = plugin / "target" / "linked.photon-plugin"
        subprocess.run([plugin / "package.sh", archive], check=True)

    executable, names = package_files(archive, plugin_id)
    stage_package(archive, target, executable, names)
    try:
        register_mime(archive, plugin_id, args.profile)
    except OSError as error:
        print(f"MIME registration skipped: {error}")

    for profile in profiles:
        root = profile_plugins(profile)
        link = root / "packages" / plugin_id
        link.parent.mkdir(parents=True, exist_ok=True)
        if link.is_symlink() or link.is_file():
            link.unlink()
        elif link.exists():
            shutil.rmtree(link)
        link.symlink_to(target, target_is_directory=True)
        preferences_file = root / "preferences.json"
        preferences = load_preferences(preferences_file)
        preferences.setdefault(plugin_id, {})["enabled"] = True
        write_preferences(preferences_file, preferences)
        print(f"{profile}: {link} → {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
