#!/usr/bin/env bash
# Requires Bash (including Git Bash on Windows) and Git.
set -euo pipefail

baseline_only=false
if [[ ${1:-} == --baseline-only ]]; then
  baseline_only=true
  shift
fi
if [[ $# -ne 1 || -z ${1:-} ]]; then
  printf 'Usage: bash %s [--baseline-only] NEW_DIRECTORY\n' "${0##*/}" >&2
  exit 2
fi

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
patches=("$root/vendor-patches/meliora/0001-local-preview-isolation.patch")
if [[ $baseline_only == false ]]; then
  patches+=("$root/vendor-patches/meliora/0002-listenfree-playback-island.patch")
  patches+=("$root/vendor-patches/meliora/0003-listenfree-now-playing.patch")
  patches+=("$root/vendor-patches/meliora/0004-shared-slider-interaction.patch")
  patches+=("$root/vendor-patches/meliora/0005-portable-preview-profile.patch")
  patches+=("$root/vendor-patches/meliora/0006-listenfree-local-songs.patch")
  patches+=("$root/vendor-patches/meliora/0007-now-playing-backdrop-fallback.patch")
  patches+=("$root/vendor-patches/meliora/0008-listenfree-queue-panel.patch")
  patches+=("$root/vendor-patches/meliora/0010-http-range-live-regression.patch")
  patches+=("$root/vendor-patches/meliora/0011-listenfree-clear-queue.patch")
  patches+=("$root/vendor-patches/meliora/0012-root-test-entry.patch")
  patches+=("$root/vendor-patches/meliora/0013-sourcehost-parent-broker.patch")
  patches+=("$root/vendor-patches/meliora/0014-lx-word-lyrics.patch")
  patches+=("$root/vendor-patches/meliora/0016-lx-provider-queue-and-https-policy.patch")
fi
upstream=https://github.com/li-ming1/meliora.git
revision=d536f5d405ef69b8b800bfb32e76700fbb10d9e4
dest=$1
case "$dest" in /*) ;; *) dest="$PWD/$dest" ;; esac
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR

for patch in "${patches[@]}"; do
  [[ -f "$patch" ]] || { printf 'Patch not found: %s\n' "$patch" >&2; exit 1; }
done
# Claim a fresh directory. Do not reuse, clean, or overwrite an existing checkout.
mkdir -- "$dest"
cd -- "$dest"

git init --quiet --template=
git config --local core.autocrlf false
git fetch --quiet --no-tags --depth=1 "$upstream" "$revision"
[[ $(git rev-parse FETCH_HEAD) == "$revision" ]]
git -c advice.detachedHead=false checkout --quiet --detach "$revision"
for patch in "${patches[@]}"; do
  git apply --check -- "$patch"
  git apply -- "$patch"
  git diff --check
  git apply --reverse --check -- "$patch"
  printf 'Applied %s\n' "${patch##*/}"
done

printf 'Isolated Meliora preview source prepared at %s (%s + selected patches).\n' "$PWD" "$revision"
printf 'Source only: no executable was built, run, or packaged.\n'
