# Photon Painter — Build, Dev, Install-Dev & Verification Entrypoint

_default:
    @just --list

build *args:
    cargo build --workspace {{args}}

build-release *args:
    cargo build --workspace --release {{args}}

dev *args:
    cargo run -p painter-gui -- --profile dev {{args}}

run *args:
    cargo run -p painter-gui -- {{args}}

headless *args:
    cargo run -p painter-headless -- --profile dev {{args}}

mcp *args:
    cargo run -p painter-mcp -- --profile dev {{args}}

# Build and link a plugin from plugins/<name> into dev, prod, or both profiles.
# Example: `just plugin-dev gemini-dewatermark`, `just plugin-dev remove-background both`.
plugin-dev name profile="dev" *args:
    python3 scripts/link_plugin.py {{quote(name)}} {{quote(profile)}} {{args}}

# Remove a plugin (link + enable flag) from dev, prod, or both profiles.
plugin-uninstall name profile="dev":
    python3 scripts/link_plugin.py {{quote(name)}} {{quote(profile)}} --uninstall

# Fast side-by-side Dev install (`photon-painter-dev` + Dev icon + .desktop) into ~/.local
install-dev *args:
    python3 scripts/install_dev.py install-dev {{args}}

# Instant re-stage of dev wrapper, icon, and .desktop without cargo build
relink-dev:
    python3 scripts/install_dev.py install-dev --skip-build

uninstall-dev:
    python3 scripts/install_dev.py uninstall-dev

# Release install into ~/.local (no sudo)
install-user *args:
    python3 scripts/install_dev.py install-user {{args}}

uninstall-user:
    python3 scripts/install_dev.py uninstall-user

test *args:
    cargo test --workspace {{args}}

check:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
