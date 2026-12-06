#!/usr/bin/env bash
set -euo pipefail

plugin_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
target_dir="${PHOTON_PLUGIN_TARGET_DIR:-$plugin_dir/target}"
package="${1:-$target_dir/photon-gemini-dewatermark-$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m).photon-plugin}"
mkdir -p -- "$target_dir" "$(dirname -- "$package")"
target_dir="$(cd -- "$target_dir" && pwd)"
package="$(cd -- "$(dirname -- "$package")" && pwd)/$(basename -- "$package")"

stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
cargo build --locked --release --manifest-path "$plugin_dir/Cargo.toml" --target-dir "$target_dir"
mkdir -p -- "$stage/assets"
cp -- "$plugin_dir/plugin.json" "$target_dir/release/photon-gemini-dewatermark" "$plugin_dir/README.md" "$stage/"
cp -- "$plugin_dir"/assets/*.png "$stage/assets/"
bsdtar --format=zip -cf "$package" -C "$stage" plugin.json photon-gemini-dewatermark README.md assets
printf '%s\n' "$package"
