#!/usr/bin/env bash
# Private Linux x64 -> Windows GNU x64 developer link check. No installation,
# execution, publishing, or product settings changes. Native MSVC and hardware
# acceptance remain a separate Windows test.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
source_dir="$root/rust/listenfree"
host_dir="$root/rust/sourcehost"
target=x86_64-pc-windows-gnu
profile=${1:-dev}
jobs=${2:-1}
[[ $# -le 2 && "$profile" =~ ^(dev|release)$ && "$jobs" =~ ^[1-4]$ ]] || { echo "Usage: $0 [dev|release] [jobs:1-4]" >&2; exit 2; }
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]]
: "${CARGO_HOME:?Set a dedicated, populated Cargo cache}"
export CARGO_HOME=$(cd -- "$CARGO_HOME" && pwd -P)
[[ "$CARGO_HOME" != "$(realpath -m -- "$HOME/.cargo")" ]] || { echo 'Refusing shared default cache.' >&2; exit 2; }
[[ ! -e "$source_dir/.env" && ! -L "$source_dir/.env" ]] || { echo 'Refusing source with .env.' >&2; exit 2; }
export RUSTUP_TOOLCHAIN=1.100.1
[[ $(rustc --version) == 'rustc 1.100.1 '* ]]
[[ -d $(rustc --print target-libdir --target "$target") ]]
# Verify the current tracked optical-source manifest, rather than replaying
# the historical preview application patches or silently changing dependencies.
bash "$root/scripts/prepare-listenfree-gpui.sh" --offline
resolve_tool() { command -v "$1" || command -v "$2"; }
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(resolve_tool x86_64-w64-mingw32-gcc-posix x86_64-w64-mingw32-gcc)
export CC_x86_64_pc_windows_gnu="$CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER"
export CXX_x86_64_pc_windows_gnu=$(resolve_tool x86_64-w64-mingw32-g++-posix x86_64-w64-mingw32-g++)
export AR_x86_64_pc_windows_gnu=$(command -v x86_64-w64-mingw32-ar)
export RC_x86_64_pc_windows_gnu=$(command -v x86_64-w64-mingw32-windres)
unset CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH OBJC_INCLUDE_PATH PKG_CONFIG_SYSROOT_DIR PKG_CONFIG_PATH BINDGEN_EXTRA_CLANG_ARGS LIBRARY_PATH
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
# All three binaries use the same verified dependency cache. Never overlap
# any other Cargo build using it while the exact FDK header is modified.
exec 9>"$CARGO_HOME/listenfree-gnu-build.lock"
flock -n 9 || { echo 'Dedicated cache already in use by a GNU link check.' >&2; exit 1; }
lock_before=$(sha256sum "$source_dir/Cargo.lock" | cut -d' ' -f1)
host_lock_before=$(sha256sum "$host_dir/Cargo.lock" | cut -d' ' -f1)
export CARGO_TARGET_DIR="$source_dir/target"
common=(--offline --locked --target "$target" --profile "$profile" -j "$jobs")
# SourceHost has an independent lock and never needs the FDK workaround.
(cd "$host_dir"; cargo build "${common[@]}" --bin listenfree-sourcehost)
mapfile -t headers < <(find "$CARGO_HOME/registry/src" -type f -path '*/fdk-aac-sys-0.5.0/aac/libFDK/include/common_fix.h')
[[ ${#headers[@]} -eq 1 ]] || { echo 'Expected one cached locked FDK header.' >&2; exit 1; }
header=$(realpath -- "${headers[0]}")
case "$header" in "$CARGO_HOME/registry/src/"*) ;; *) exit 1;; esac
expected=e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6
[[ $(sha256sum "$header" | cut -d' ' -f1) == "$expected" ]] || { echo 'FDK header differs from the pinned original; preserve it and recover the dedicated cache.' >&2; exit 1; }
backup=$(mktemp -d "$CARGO_HOME/listenfree-fdk.XXXXXXXX")
cp -- "$header" "$backup/original.h"
restore() {
    status=$?
    trap - EXIT HUP INT TERM
    cp -- "$backup/original.h" "$header" || exit 1
    cmp -- "$backup/original.h" "$header" || exit 1
    [[ $(sha256sum "$header" | cut -d' ' -f1) == "$expected" ]] || exit 1
    printf 'FDK original restored: %s\n' "$expected"
    rm -f -- "$backup/original.h"
    rmdir -- "$backup"
    exit "$status"
}
trap restore EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
python3 - "$header" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1]); s=p.read_bytes()
block=b'#if !defined(_MSC_VER) && defined(__x86_64__)\nFDK_INLINE SHORT fMax(SHORT a, SHORT b) { return fixmax_S(a, b); }\nFDK_INLINE SHORT fMin(SHORT a, SHORT b) { return fixmin_S(a, b); }\n#endif\n'
if s.count(block) != 1:
    raise SystemExit('Unexpected pinned FDK source')
p.write_bytes(s.replace(block,b''))
PY
# Temporary two-overload LLP64 compatibility change only. No codecs disabled.
# The original FDK notice and source companion remain required for distribution.
(cd "$source_dir"; cargo build "${common[@]}" --no-default-features --features online_sources --bin meliora)
(cd "$source_dir"; cargo build "${common[@]}" -p meliora-playback --features online_sources --bin listenfree-core)
folder=$profile
[[ $profile == dev ]] && folder=debug
for name in meliora listenfree-sourcehost listenfree-core; do
    exe="$CARGO_TARGET_DIR/$target/$folder/$name.exe"
    description=$(file -b "$exe")
    [[ "$description" == *PE32+* && "$description" == *x86-64* ]]
    printf '%s: %s\n' "$name.exe" "$description"
done
[[ $(sha256sum "$source_dir/Cargo.lock" | cut -d' ' -f1) == "$lock_before" ]]
[[ $(sha256sum "$host_dir/Cargo.lock" | cut -d' ' -f1) == "$host_lock_before" ]]
echo 'Windows GNU x64 developer links verified only; native execution/visual/audio/power not tested.'
