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
# A generated checkout can advance to a newly checked-in dependency patch,
# but only when its exact old manifest proves that no local edits are present.
verify_sources() {
  local expected=$1 sha path
  [[ -f "$expected" ]] || return 1
  diff -q <(cut -d ' ' -f2- "$expected" | sort) <(git -C "$src" diff --name-only HEAD | sort) >/dev/null || return 1
  [[ -z $(git -C "$src" ls-files --others --exclude-standard) ]] || return 1
  while read -r sha path; do
    [[ $(git -C "$src" hash-object --no-filters "$path") == "$sha" ]] || return 1
  done < "$expected"
}
saved_manifest="$src/.git/listenfree-optics.manifest"
saved_patch="$src/.git/listenfree-optics.patch"
if verify_sources "$manifest"; then
  : # current source already matches
elif [[ -z $(git -C "$src" status --porcelain) ]]; then
  git -C "$src" apply --check "$patch"
  git -C "$src" apply "$patch"
elif [[ -f "$saved_patch" ]] && verify_sources "$saved_manifest"; then
  # Reverse only the exact prior generated patch; never reset a dirty worktree.
  git -C "$src" apply --reverse --check "$saved_patch"
  git -C "$src" apply --reverse "$saved_patch"
  if ! git -C "$src" apply --check "$patch" || ! git -C "$src" apply "$patch"; then
    git -C "$src" apply "$saved_patch"
    echo "New GPUI patch failed; prior generated source restored." >&2; exit 1
  fi
  if ! verify_sources "$manifest"; then
    git -C "$src" apply --reverse "$patch"
    git -C "$src" apply "$saved_patch"
    echo "New GPUI manifest mismatch; prior generated source restored." >&2; exit 1
  fi
else
  echo "GPUI source has independent edits or unknown provenance; preserve it and prepare a fresh generated checkout." >&2
  exit 1
fi
verify_sources "$manifest" || { echo "GPUI source blob verification failed." >&2; exit 1; }
cp -- "$manifest" "$saved_manifest"
cp -- "$patch" "$saved_patch"
echo "GPUI optics source verified at $rev."
