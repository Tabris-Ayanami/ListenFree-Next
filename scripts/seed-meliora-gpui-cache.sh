#!/usr/bin/env bash
# Rootless pinned GPUI git-cache seed for cold Debian cloud builds. Run before
# cargo fetch; does not install tools, alter the app source, or replace any cache.
set -euo pipefail
if [[ $# != 1 ]]; then
  printf 'Usage: CARGO_HOME=NEW_DEDICATED_CACHE bash %s PREPARED_MELIORA_SOURCE\n' "${0##*/}" >&2
  exit 2
fi
: "${CARGO_HOME:?Set an isolated Cargo cache.}"
cache=$(realpath -m "$CARGO_HOME")
[[ "$cache" != "$(realpath -m "$HOME/.cargo")" ]] || { echo 'Refusing shared default cache.' >&2; exit 2; }
source_root=$(cd -- "$1" && pwd -P)
if grep -Fq 'gpui_platform = { path = "vendor/gpui-ce/crates/gpui_platform"' "$source_root/Cargo.toml"; then
  root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
  [[ "$source_root" == "$root/rust/listenfree" ]] || { echo 'Use the formal source workspace.' >&2; exit 2; }
  exec bash "$root/scripts/prepare-listenfree-gpui.sh"
fi
revision=ae7c41157feb180ce096cd1afdb2d6b48850b539
remote=https://github.com/gpui-ce/gpui-ce
# Cargo's source cache key for this exact pinned HTTPS URL in Rust 1.100.1.
# If Cargo's own key changes in another version, fall back to its normal fetch.
cache_name=gpui-ce-866ba02453e968cb
grep -Fq "git+$remote?rev=$revision#$revision" "$source_root/Cargo.lock" || { echo 'Pinned GPUI lock not found; refusing seed.' >&2; exit 2; }
[[ $(rustc --version) == 'rustc 1.100.1 '* ]] || { echo 'Expected pinned Rust 1.100.1.' >&2; exit 2; }
db="$cache/git/db"
target="$db/$cache_name"
mkdir -p "$db"
if [[ -d "$target" ]] && git -C "$target" cat-file -e "$revision^{commit}" 2>/dev/null; then
  echo 'Pinned GPUI commit already available.'; exit 0
fi
[[ ! -e "$target" && ! -L "$target" ]] || { echo 'Existing cache differs; leave it untouched, use Cargo fetch or a fresh cache.' >&2; exit 1; }
tmp=$(mktemp -d "$db/.listenfree-gpui-seed.XXXXXXXX")
cleanup(){ rm -rf -- "$tmp"; }
trap cleanup EXIT
git -C "$tmp" init --bare -q --template=
git -C "$tmp" fetch --quiet --depth=1 --no-tags "$remote" "$revision"
[[ $(git -C "$tmp" rev-parse FETCH_HEAD) == "$revision" ]]
git -C "$tmp" update-ref "refs/commit/$revision" "$revision"
git -C "$tmp" cat-file -e "$revision^{commit}"
# Do not overwrite another cache created concurrently.
mv -T -n -- "$tmp" "$target"
[[ ! -e "$tmp" ]] || { echo 'Cache target appeared concurrently; preserved.' >&2; exit 1; }
git -C "$target" cat-file -e "$revision^{commit}"
echo "Seeded pinned GPUI commit $revision; proceed with Cargo locked fetch."
