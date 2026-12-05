#!/usr/bin/env python3
"""Build or reuse a Remove Background package and link it into Painter profiles."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile


def load_preferences(path):
    try:
        values = json.loads(path.read_text())
    except FileNotFoundError:
        return {}
    if not isinstance(values, dict):
        raise ValueError(f"Expected an object in {path}")
    return values


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", choices=("dev", "prod", "both"), nargs="?", default="dev")
    parser.add_argument("--archive", type=Path, help="Reuse an existing .photon-plugin package")
    args = parser.parse_args()

    plugin = Path(__file__).resolve().parent
    manifest = json.loads((plugin / "plugin.json").read_text())
    plugin_id = manifest["id"]
    target = plugin / "target" / "linked-package"
    config = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
    profiles = ("dev", "prod") if args.profile == "both" else (args.profile,)
    registrations = []
    for profile in profiles:
        root = config / ("photon-painter-dev" if profile == "dev" else "photon-painter") / "plugins"
        link = root / "packages" / plugin_id
        if link.is_symlink():
            if link.resolve() != target:
                raise FileExistsError(f"Plugin already points to a different package: {link}")
        elif link.exists():
            raise FileExistsError(f"Plugin already installed in this profile: {link}")
        preferences_file = root / "preferences.json"
        preferences = load_preferences(preferences_file)
        preferences.setdefault(plugin_id, {})["enabled"] = True
        registrations.append((link, preferences_file, preferences))

    archive = args.archive
    if archive is None:
        archive = plugin / "target" / "linked.photon-plugin"
        subprocess.run([plugin / "package.sh", archive], check=True)

    files = ("photon-remove-background", "MODEL-NOTICE.md", "MODEL-LICENSE", "REMBG-LICENSE", "plugin.json")
    target.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive) as package, tempfile.TemporaryDirectory(dir=target) as temporary:
        staging = Path(temporary)
        packaged_manifest = json.loads(package.read("plugin.json"))
        if packaged_manifest["id"] != plugin_id or packaged_manifest["executable"] != files[0]:
            raise ValueError("Expected a Remove Background package for this platform")
        for name in files:
            with package.open(name) as source, (staging / name).open("wb") as output:
                shutil.copyfileobj(source, output)
        (staging / files[0]).chmod(0o700)
        for name in files:
            (staging / name).replace(target / name)

    for link, preferences_file, preferences in registrations:
        link.parent.mkdir(parents=True, exist_ok=True)
        if not link.is_symlink():
            link.symlink_to(target, target_is_directory=True)
        with tempfile.NamedTemporaryFile(mode="w", dir=preferences_file.parent, delete=False) as output:
            json.dump(preferences, output, indent=2)
            output.write("\n")
        Path(output.name).replace(preferences_file)
        print(f"{link} → {target}")


if __name__ == "__main__":
    main()
