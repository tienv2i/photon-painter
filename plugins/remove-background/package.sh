#!/usr/bin/env bash
set -euo pipefail

plugin_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
target_dir="${PHOTON_PLUGIN_TARGET_DIR:-$plugin_dir/target}"
package="${1:-$target_dir/photon-remove-background-$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m).photon-plugin}"
mkdir -p -- "$target_dir" "$(dirname -- "$package")"
target_dir="$(cd -- "$target_dir" && pwd)"
package="$(cd -- "$(dirname -- "$package")" && pwd)/$(basename -- "$package")"

stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
cargo build --locked --release --manifest-path "$plugin_dir/Cargo.toml" --target-dir "$target_dir"
cp -- "$plugin_dir/plugin.json" "$target_dir/release/photon-remove-background" "$plugin_dir/MODEL-NOTICE.md" "$plugin_dir/MODEL-LICENSE" "$plugin_dir/REMBG-LICENSE" "$stage/"
# Model manager: the host asks the worker for cached-model state and writes the report here.
: > "$stage/model-status.jsonl"
bsdtar --format=zip -cf "$package" -C "$stage" plugin.json photon-remove-background model-status.jsonl MODEL-NOTICE.md MODEL-LICENSE REMBG-LICENSE
printf '%s\n' "$package"
