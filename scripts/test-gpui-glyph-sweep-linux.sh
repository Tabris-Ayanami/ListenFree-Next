#!/usr/bin/env bash
# GPU shader regression against the actual pinned WGPU module, no music,
# account, audio device, desktop capture, or performance claim.
# Run after building the formal Linux Rust app, in its compiler environment.
# LISTENFREE_SHADER_VALIDATE_ONLY=1 parses/validates shaders without a GPU;
# that mode deliberately does not claim pixel-output regression.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
app="$root/rust/listenfree"
gpui="$app/vendor/gpui-ce/crates"
target="$(realpath "${1:-${CARGO_TARGET_DIR:-$app/target}}")"
[[ -d "$target/debug" ]] || { echo "Build the formal app in dev mode first." >&2; exit 2; }
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
# Exact Rust source of the packed scene ABI used by the production renderer.
python3 - "$gpui/gpui/src/scene.rs" "$tmp/sweep.rs" <<'PY'
from pathlib import Path
import sys
src=Path(sys.argv[1]).read_text()
a=src.index('// Horizontal glyph alpha sweep')
b=src.index('#[derive(Copy, Clone, Debug)]\n#[repr(C)]\n#[expect(missing_docs)]\npub struct MonochromeSprite',a)
Path(sys.argv[2]).write_text(src[a:b])
PY
export LISTENFREE_SWEEP_PACK_SOURCE="$tmp/sweep.rs"
find_rlib() {
    local path
    path=$(find "$target/debug" -name "lib$1-*.rlib" -printf '%T@ %p\n' | sort -nr | sed -n '1s/^[^ ]* //p')
    [[ -n "$path" ]] || { echo "Missing built $1 library." >&2; return 2; }
    printf '%s\n' "$path"
}
mapfile -t libdirs < <(find "$target/debug" -type d \( -name out -o -name deps \) | sort -u)
args=()
for d in "${libdirs[@]}"; do args+=(-L "dependency=$d"); done
rustc --edition=2024 --test "$tmp/sweep.rs" -o "$tmp/packing-test"
"$tmp/packing-test"
rustc --edition=2024 "$root/scripts/gpui-glyph-sweep-probe.rs" \
    --extern "wgpu=$(find_rlib wgpu)" --extern "pollster=$(find_rlib pollster)" \
    "${args[@]}" -o "$tmp/shader-probe"
mkdir "$tmp/cache" "$tmp/runtime"
chmod 700 "$tmp/runtime"
export XDG_CACHE_HOME="$tmp/cache"
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-$tmp/runtime}"
"$tmp/shader-probe" "$gpui/gpui_wgpu/src/shaders.wgsl" "$gpui/gpui_wgpu/src/shaders_subpixel.wgsl"
