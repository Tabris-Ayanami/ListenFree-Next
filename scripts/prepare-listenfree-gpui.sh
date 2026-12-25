#!/usr/bin/env bash
# Hydrate the single pinned GPUI dependency, isolated under the app workspace.
# Never modifies Cargo's global cache or the user's original project.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
vendor="$root/rust/listenfree/vendor"
src="$vendor/gpui-ce"
patch="$vendor/gpui-ce-optics/optics.patch"
manifest="$vendor/gpui-ce-optics/files.gitsha"
rev=ae7c41157feb180ce096cd1afdb2d6b48850b539
if [[ ! -e "$src" ]]; then
  [[ "${1:-}" != "--offline" ]] || { echo "GPUI source not prepared; run $0 once online." >&2; exit 1; }
  tmp=$(mktemp -d "$vendor/.gpui-fetch.XXXXXXXX")
  trap 'rm -rf -- "$tmp"' EXIT
  git -C "$tmp" init -q --template=
  git -C "$tmp" -c core.autocrlf=false fetch --quiet --depth=1 --no-tags https://github.com/gpui-ce/gpui-ce "$rev"
  [[ $(git -C "$tmp" rev-parse FETCH_HEAD) == "$rev" ]]
  git -C "$tmp" -c core.autocrlf=false checkout --quiet --detach FETCH_HEAD
  git -C "$tmp" config core.autocrlf false
  mv -T -n -- "$tmp" "$src"
  [[ ! -d "$tmp" ]]
fi
[[ ! -L "$src" && -d "$src/.git" && $(git -C "$src" rev-parse HEAD) == "$rev" ]] || { echo "Unexpected GPUI checkout; preserve it." >&2; exit 1; }
if [[ -z $(git -C "$src" status --porcelain) ]]; then
  git -C "$src" apply --check "$patch"
  git -C "$src" apply "$patch"
fi
# Check every modified source blob, not merely whether the patch reverses.
diff -u <(cut -d ' ' -f2- "$manifest" | sort) <(git -C "$src" diff --name-only HEAD | sort)
[[ -z $(git -C "$src" ls-files --others --exclude-standard) ]]
while read -r sha path; do
  [[ $(git -C "$src" hash-object --no-filters "$path") == "$sha" ]] || {
    echo "GPUI source differs at $path; preserve it and prepare a fresh generated checkout." >&2; exit 1; }
done < "$manifest"
echo "GPUI optics source verified at $rev."
