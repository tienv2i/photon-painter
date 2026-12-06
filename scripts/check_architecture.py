#!/usr/bin/env python3
"""Architecture guardrail checker for Photon Painter's two-plane CLI-first split.

Enforces hard invariants:
1. Tier 1 CLI (`crates/cli`) has 0% `painter-core`, `fw-runtime`, image decoders, and GUI deps.
2. Tier 1 crates (`protocol`, `core`, `host`, `headless`, `cli`, `mcp`, `plugin-*`) have 0% GUI deps.
3. Tier 2 crate (`crates/ui-components`) has 0% `painter-core` and 0% `fw-*`.
4. Zero `pending_gui_commands` regression across `crates/`.

Also prints live Stage 5 migration metrics (`crates/gui` direct `painter_core::engine` refs).
Pass `--strict-gui` to fail unless `crates/gui` has 0 `painter_core::engine` calls.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

TIER1_CRATES = [
    "protocol",
    "core",
    "host",
    "headless",
    "cli",
    "mcp",
    "plugin-api",
    "plugin-runtime",
]

GUI_FORBIDDEN_DEPS = [
    "egui",
    "eframe",
    "glow",
    "winit",
    "rfd",
    "comp-egui-kit",
    "comp-egui-viewport",
    "painter-ui-components",
    "painter-gui",
]

CLI_FORBIDDEN_DEPS = [
    *GUI_FORBIDDEN_DEPS,
    "painter-core",
    "fw-runtime",
    "image",
    "resvg",
    "usvg",
]

UI_COMPONENT_FORBIDDEN_DEPS = [
    "painter-core",
    "painter-gui",
    "fw-runtime",
    "fw-storage",
    "fw-protocol",
    "fw-ipc",
    "fw-observe",
    "fw-cli",
]


def parse_dependencies(cargo_toml: pathlib.Path) -> set[str]:
    deps: set[str] = set()
    in_deps = False
    for raw in cargo_toml.read_text(encoding="utf-8").splitlines():
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        if line.startswith("["):
            in_deps = line in {"[dependencies]", "[dev-dependencies]", "[build-dependencies]"}
            continue
        if in_deps and "=" in line:
            pkg = line.split("=", 1)[0].strip().strip('"').strip("'")
            deps.add(pkg)
    return deps


def iter_rs_files(crate_dir: pathlib.Path) -> list[pathlib.Path]:
    src = crate_dir / "src"
    if not src.exists():
        return []
    return sorted(src.rglob("*.rs"))


def code_without_comments(text: str) -> str:
    """Strip Rust `//` comments and string literals containing doc notes when scanning imports."""
    lines = []
    for raw in text.splitlines():
        # Strip standard `//` line comments (preserving code before `//`).
        code = raw.split("//", 1)[0]
        if code.strip():
            lines.append(code)
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--strict-gui",
        action="store_true",
        help="Fail if crates/gui still contains direct painter_core::engine references.",
    )
    args = parser.parse_args()

    violations: list[str] = []

    # 1. Check Tier 1 Cargo.toml & source invariants
    for crate in TIER1_CRATES:
        crate_dir = ROOT / "crates" / crate
        cargo = crate_dir / "Cargo.toml"
        deps = parse_dependencies(cargo)
        forbidden = CLI_FORBIDDEN_DEPS if crate == "cli" else GUI_FORBIDDEN_DEPS
        for dep in forbidden:
            if dep in deps:
                violations.append(f"crates/{crate}/Cargo.toml forbids dependency '{dep}'")

        for rs in iter_rs_files(crate_dir):
            code = code_without_comments(rs.read_text(encoding="utf-8"))
            rel = rs.relative_to(ROOT)
            if crate == "cli":
                for mod in ("painter_core", "fw_runtime", "egui", "eframe"):
                    if re.search(rf"\b{mod}\b", code):
                        violations.append(f"{rel} references forbidden module '{mod}'")
            else:
                for mod in ("egui", "eframe", "painter_ui_components", "painter_gui"):
                    if re.search(rf"\b{mod}\b", code):
                        violations.append(f"{rel} references forbidden GUI crate '{mod}'")

    # 2. Check Tier 2 (`crates/ui-components`) isolation
    ui_dir = ROOT / "crates" / "ui-components"
    ui_deps = parse_dependencies(ui_dir / "Cargo.toml")
    for dep in UI_COMPONENT_FORBIDDEN_DEPS:
        if dep in ui_deps:
            violations.append(f"crates/ui-components/Cargo.toml forbids dependency '{dep}'")
    for rs in iter_rs_files(ui_dir):
        code = code_without_comments(rs.read_text(encoding="utf-8"))
        rel = rs.relative_to(ROOT)
        for mod in ("painter_core", "fw_"):
            if mod in code:
                violations.append(f"{rel} references forbidden dependency '{mod}'")

    # 3. Forbid pending_gui_commands anywhere in code
    for rs in (ROOT / "crates").rglob("*.rs"):
        code = code_without_comments(rs.read_text(encoding="utf-8"))
        if "pending_gui_commands" in code:
            violations.append(f"{rs.relative_to(ROOT)} mentions forbidden 'pending_gui_commands'")

    # 4. Measure Tier 3 (`crates/gui`) migration progress
    gui_engine_refs: list[str] = []
    for rs in iter_rs_files(ROOT / "crates" / "gui"):
        for lineno, line in enumerate(rs.read_text(encoding="utf-8").splitlines(), start=1):
            if "painter_core::engine" in line:
                gui_engine_refs.append(f"{rs.relative_to(ROOT)}:{lineno}")

    print(
        f"[check_architecture] Tier 1 & Tier 2 hard checks: "
        f"{'PASS' if not violations else f'FAIL ({len(violations)} issues)'}"
    )
    print(
        f"[check_architecture] Stage 5 metric — direct `painter_core::engine` refs in `crates/gui`: "
        f"{len(gui_engine_refs)}"
    )

    if args.strict_gui and gui_engine_refs:
        violations.extend(f"--strict-gui: {loc}" for loc in gui_engine_refs)

    if violations:
        for v in violations:
            print(f"ERROR: {v}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
