#!/usr/bin/env bash
# Requires Bash (including Git Bash on Windows) and Git.
set -euo pipefail

if [[ $# -ne 1 || -z ${1:-} ]]; then
  printf 'Usage: bash %s NEW_DIRECTORY\n' "${0##*/}" >&2
  exit 2
fi

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
patch="$root/vendor-patches/meliora/0001-local-preview-isolation.patch"
upstream=https://github.com/li-ming1/meliora.git
revision=d536f5d405ef69b8b800bfb32e76700fbb10d9e4
dest=$1
case "$dest" in /*) ;; *) dest="$PWD/$dest" ;; esac
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR

[[ -f "$patch" ]] || { printf 'Patch not found: %s\n' "$patch" >&2; exit 1; }
# Claim a fresh directory. Do not reuse, clean, or overwrite an existing checkout.
mkdir -- "$dest"
cd -- "$dest"

git init --quiet --template=
git config --local core.autocrlf false
git fetch --quiet --no-tags --depth=1 "$upstream" "$revision"
[[ $(git rev-parse FETCH_HEAD) == "$revision" ]]
git -c advice.detachedHead=false checkout --quiet --detach "$revision"
git apply --check -- "$patch"
git apply -- "$patch"
git diff --check
git apply --reverse --check -- "$patch"

printf 'Local-only Meliora preview source prepared at %s (%s + isolation patch).\n' "$PWD" "$revision"
printf 'Source only: no executable was built, run, or packaged.\n'
