#!/usr/bin/env bash
# Linux x64 -> Windows GNU x64 developer verification only. Does not run or distribute the PE.
set -euo pipefail

usage() {
  printf 'Usage: CARGO_HOME=ISOLATED_CACHE bash %s PREPARED_SOURCE NEW_OUTPUT [dev|release] [local|http|source-smoke]\n' "${0##*/}" >&2
  printf 'Requires Rust 1.100.1, x86_64-pc-windows-gnu target, MinGW-w64 POSIX, Git, CMake, Python, flock. Fetch locked dependencies independently first.\n' >&2
}
if [[ $# -lt 2 || $# -gt 4 ]]; then usage; exit 2; fi
profile=${3:-dev}
case "$profile" in dev|release) ;; *) usage; exit 2;; esac
mode=${4:-local}
feature_args=(--no-default-features)
case "$mode" in
  local) ;;
  http) feature_args+=(--features online_sources) ;;
  source-smoke) [[ "$profile" == dev ]] || { echo "SourceHost fixture is dev only." >&2; exit 2; }; feature_args+=(--features listenfree_source_smoke) ;;
  *) usage; exit 2 ;;
esac
for tool in git rustc cargo python3 sha256sum flock file cmake realpath; do
  command -v "$tool" >/dev/null || { printf 'Missing tool: %s\n' "$tool" >&2; exit 2; }
done
source_dir=$(cd -- "$1" && pwd -P)
output_dir=$(realpath -m -- "$2")
upstream=d536f5d405ef69b8b800bfb32e76700fbb10d9e4
lock_sha=5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2
if [[ -f "$source_dir/crates/meliora-core/src/online_sources/lx_host.rs" ]]; then
  lock_sha=9e6bb38b6cc8a39dd4ad046134ff779fc39b7a72c65968b3efa5c12623cbff0d
fi
header_sha=e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6
target=x86_64-pc-windows-gnu
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || { echo 'Linux x64 required.' >&2; exit 2; }
[[ -n ${CARGO_HOME:-} && -d "$CARGO_HOME" ]] || { echo 'Set CARGO_HOME to a dedicated build-only cache.' >&2; exit 2; }
export CARGO_HOME=$(cd -- "$CARGO_HOME" && pwd -P)
home_cargo=$(realpath -m -- "$HOME/.cargo")
[[ "$CARGO_HOME" != "$home_cargo" ]] || { echo 'Refusing default shared Cargo home.' >&2; exit 2; }
case "$output_dir/" in "$source_dir/"*|"$CARGO_HOME/"*) echo 'Output must be outside prepared source and Cargo cache.' >&2; exit 2;; esac
[[ ! -e "$output_dir" && ! -L "$output_dir" ]] || { echo 'Output exists; refusing overwrite.' >&2; exit 2; }
[[ ! -e "$source_dir/.env" && ! -L "$source_dir/.env" ]] || { echo 'Refusing source with .env: build.rs may embed secrets.' >&2; exit 2; }
[[ $(git -C "$source_dir" rev-parse HEAD) == "$upstream" ]] || { echo 'Unexpected Meliora revision.' >&2; exit 2; }
[[ $(sha256sum "$source_dir/Cargo.lock" | cut -d' ' -f1) == "$lock_sha" ]] || { echo 'Unexpected Cargo.lock.' >&2; exit 2; }
git -C "$source_dir" diff --check
git -C "$source_dir" diff --cached --quiet || { echo 'Refusing staged changes in prepared source.' >&2; exit 2; }
# Generated translations are not valid inputs to an evidence build. Restore the
# pinned versions in the isolated source and keep generated products out of Git.
git -C "$source_dir" diff --quiet -- translations/en.json translations/meta.json || { echo 'Generated translations changed; restore pinned files in the isolated checkout before evidence build.' >&2; exit 2; }

export RUSTUP_TOOLCHAIN=1.100.1
[[ $(rustc --version) == 'rustc 1.100.1 '* ]] || { echo 'Unexpected Rust toolchain.' >&2; exit 2; }
[[ $(rustc --print target-libdir --target "$target") && -d $(rustc --print target-libdir --target "$target") ]] || { echo 'Rust Windows target must be installed.' >&2; exit 2; }
resolve_tool() { local p; p=$(command -v -- "$1") || { printf 'Missing MinGW tool: %s\n' "$1" >&2; return 1; }; realpath -- "$p"; }
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(resolve_tool x86_64-w64-mingw32-gcc-posix)
export CC_x86_64_pc_windows_gnu="$CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER"
export CXX_x86_64_pc_windows_gnu=$(resolve_tool x86_64-w64-mingw32-g++-posix)
export AR_x86_64_pc_windows_gnu=$(resolve_tool x86_64-w64-mingw32-ar)
export RC_x86_64_pc_windows_gnu=$(resolve_tool x86_64-w64-mingw32-windres)
objdump=$(resolve_tool x86_64-w64-mingw32-objdump)
unset CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH OBJC_INCLUDE_PATH PKG_CONFIG_SYSROOT_DIR PKG_CONFIG_PATH BINDGEN_EXTRA_CLANG_ARGS
# Match validated developer profile; release uses Meliora's unmodified upstream profile.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR="$source_dir/target"
# An exclusive lock coordinates invocations of this script on the dedicated cache.
# Do not use this cache with unrelated builds during this operation.
exec 9>"$CARGO_HOME/listenfree-gnu-build.lock"
flock -n 9 || { echo 'Another preview build is using the isolated cache.' >&2; exit 1; }
mapfile -t headers < <(find "$CARGO_HOME/registry/src" -type f -path '*/fdk-aac-sys-0.5.0/aac/libFDK/include/common_fix.h')
[[ ${#headers[@]} -eq 1 ]] || { echo 'Expected one cached fdk-aac-sys 0.5.0; fetch locked dependencies first.' >&2; exit 1; }
header=$(realpath -- "${headers[0]}")
case "$header" in "$CARGO_HOME/registry/src/"*) ;; *) echo 'FDK header outside dedicated cache.' >&2; exit 1;; esac
[[ $(sha256sum "$header" | cut -d' ' -f1) == "$header_sha" ]] || { echo 'FDK header differs from pinned original; refusing modification.' >&2; exit 1; }

mkdir -- "$output_dir"
# Record only relative changed input paths and SHA-256, not private env or host paths.
python3 - "$source_dir" "$output_dir/source-fingerprints.json" <<'PY'
import hashlib,json,subprocess,sys
from pathlib import Path
root=Path(sys.argv[1])
def names(args):
    return subprocess.check_output(["git","-C",str(root),*args,"-z"]).decode("utf-8").split("\0")
paths=sorted(set(names(["diff","--name-only"])+names(["ls-files","--others","--exclude-standard"]))-{""})
records=[]
for name in paths:
    p=root/name
    if not p.resolve().is_relative_to(root) or p.is_symlink() or not p.is_file():
        raise SystemExit(f"Refusing unexpected input path: {name}")
    records.append({"path": name,"sha256":hashlib.sha256(p.read_bytes()).hexdigest()})
Path(sys.argv[2]).write_text(json.dumps(records,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
PY
{
  rustc --version
  cargo --version
  "$CC_x86_64_pc_windows_gnu" --version | head -1
  printf 'upstream=%s\nlock_sha256=%s\nprofile=%s\ntarget=%s\nfeatures=%s\nverification-only=true\n' "$upstream" "$lock_sha" "$profile" "$target" "${feature_args[*]}"
} > "$output_dir/toolchain.txt"

# Scope the LLP64 compatibility patch to the exact known header and restore it on every
# normal/error/interrupt exit. Save original bytes in a private temporary directory.
backup=$(mktemp -d "$CARGO_HOME/listenfree-fdk.XXXXXXXX")
cp -- "$header" "$backup/original.h"
restore() {
  status=$?
  trap - EXIT HUP INT TERM
  cp -- "$backup/original.h" "$header" || exit 1
  cmp -- "$backup/original.h" "$header" || exit 1
  sha256sum "$header" | cut -d' ' -f1 > "$output_dir/fdk-restored.sha256"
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
p=Path(sys.argv[1])
s=p.read_bytes()
block=b'#if !defined(_MSC_VER) && defined(__x86_64__)\nFDK_INLINE SHORT fMax(SHORT a, SHORT b) { return fixmax_S(a, b); }\nFDK_INLINE SHORT fMin(SHORT a, SHORT b) { return fixmin_S(a, b); }\n#endif\n'
if s.count(block)!=1:
    raise SystemExit("Unexpected FDK header contents")
p.write_bytes(s.replace(block,b""))
PY
printf 'Removed only the duplicate two SHORT overloads from original header %s (temporary; no decoder feature changes).\n' "$header_sha" > "$output_dir/fdk-modification.txt"
cd -- "$source_dir"
# One job: earlier higher parallelism was killed while compiling Windows bindings.
cargo build --offline --locked "${feature_args[@]}" --bin meliora --target "$target" --profile "$profile" -j1 2>&1 | tee "$output_dir/build.log"
directory=$profile
[[ $profile == dev ]] && directory=debug
exe="$CARGO_TARGET_DIR/$target/$directory/meliora.exe"
[[ -f "$exe" ]]
desc=$(file -b "$exe")
[[ "$desc" == *PE32+* && "$desc" == *x86-64* ]] || { echo 'Expected AMD64 PE32+ file.' >&2; exit 1; }
cp -- "$exe" "$output_dir/meliora.exe"
( cd -- "$output_dir"; sha256sum meliora.exe > executable.sha256 )
printf '%s\n' "$desc" > "$output_dir/executable.txt"
stat -c '%s' "$output_dir/meliora.exe" > "$output_dir/executable.bytes"
"$objdump" -p "$output_dir/meliora.exe" | grep 'DLL Name' > "$output_dir/imports.txt"
[[ $(sha256sum Cargo.lock | cut -d' ' -f1) == "$lock_sha" ]]
# Newer source includes the marker-gated portable profile. Emit exactly the
# tested LF-terminated marker only for source with this entry point, not the
# historical isolation-only build. No data directory is pre-created.
if grep -Fq 'pub const PORTABLE_MARKER_FILE: &str = "ListenFreeNext.portable";' crates/meliora-core/src/paths.rs \
  && grep -Fq 'initialize_preview_paths(&std::env::current_exe()?)?' src/main.rs; then
  printf 'ListenFree Next Preview portable v1\n' > "$output_dir/ListenFreeNext.portable"
  printf 'portable-marker=present\n' >> "$output_dir/toolchain.txt"
else
  printf 'portable-marker=absent (historical source)\n' >> "$output_dir/toolchain.txt"
fi
echo 'Windows GNU x64 PE linked: developer verification only; not executed or cleared for distribution.'
