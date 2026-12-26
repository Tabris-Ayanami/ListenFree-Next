#!/usr/bin/env bash
# Test the product's actual WGPU shader with a headless Vulkan device after a dev build.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
app="$root/rust/listenfree"
target=$(realpath "${1:-${CARGO_TARGET_DIR:-$app/target}}")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
find_rlib(){ local p; p=$(find "$target/debug" -name "lib$1-*.rlib" -printf '%T@ %p\n' | sort -nr | sed -n '1s/^[^ ]* //p'); [[ -n $p ]]; printf '%s\n' "$p"; }
mapfile -t libdirs < <(find "$target/debug" -type d \( -name out -o -name deps \) | sort -u)
args=(); for d in "${libdirs[@]}"; do args+=(-L "dependency=$d"); done
rustc --edition=2024 "$root/scripts/gpui-projective-probe.rs" --extern "gpui=$(find_rlib gpui)" --extern "wgpu=$(find_rlib wgpu)" --extern "pollster=$(find_rlib pollster)" "${args[@]}" -o "$tmp/probe"
mkdir "$tmp/cache" "$tmp/runtime"; chmod 700 "$tmp/runtime"
export XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-$tmp/runtime}"
"$tmp/probe" "$app/vendor/gpui-ce/crates/gpui_wgpu/src/shaders.wgsl"
