#!/usr/bin/env bash
# Remote-agent dependency preflight. Does not change account settings or download a large cache by default.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
source_dir="$root/rust/listenfree"
[[ -f "$source_dir/Cargo.toml" ]] || { echo 'formal workspace missing'; exit 2; }
command -v cargo >/dev/null && command -v rustc >/dev/null || { echo 'Rust unavailable; use an independently testable task or ask Dot for integration'; exit 2; }
if grep -Fq 'gpui_platform = { path = "vendor/gpui-ce/crates/gpui_platform"' "$source_dir/Cargo.toml"; then
    if [[ ${1:-} == --fetch ]]; then bash "$root/scripts/prepare-listenfree-gpui.sh"; else bash "$root/scripts/prepare-listenfree-gpui.sh" --offline || { echo 'Run --fetch once online to prepare the pinned optical GPUI source.'; exit 2; }; fi
fi
cd "$source_dir"
host=$(rustc -vV | sed -n 's/^host: //p')
[[ -n "$host" ]] || { echo "Unable to identify Rust host target"; exit 2; }
# Resolved dependency metadata (not --no-deps): actual offline availability, never a compile claim.
if cargo metadata --locked --offline --filter-platform "$host" --format-version 1 >/dev/null 2>&1; then
    echo 'Locked dependencies resolve offline; proceed with actual cargo check/test (where OS toolchain permits).'; exit 0
fi
if ! command -v curl >/dev/null; then echo 'No cache and no curl network preflight; request independent standard-library task.'; exit 2; fi
probe(){ local label=$1 url=$2; if curl -fsS -L --max-time 10 --retry 0 -o /dev/null "$url"; then echo "$label reachable"; return 0; else echo "$label unavailable"; return 1; fi; }
status=0
probe crates-index 'https://index.crates.io/config.json' || status=2
# Probe a tiny exact crate from the lock, not an unrelated mirror.
probe crates-archive 'https://static.crates.io/crates/anyhow/anyhow-1.0.104.crate' || status=2
if command -v git >/dev/null && GIT_TERMINAL_PROMPT=0 timeout 15 git ls-remote https://github.com/gpui-ce/gpui-ce HEAD >/dev/null 2>&1; then echo 'Pinned GPUI remote reachable'; else echo 'GPUI remote unavailable'; status=2; fi
if [[ $status -ne 0 ]]; then echo 'No usable dependency cache and blocked official source. Do not repeatedly run cargo check or submit a large uncompiled UI change. Report these three statuses once; choose a scoped standard-library task.'; exit 2; fi
if [[ ${1:-} != --fetch ]]; then echo 'Official sources reachable. Run this script with --fetch once to build the locked host dependency cache.'; exit 0; fi
CARGO_NET_RETRY=1 CARGO_HTTP_TIMEOUT=20 CARGO_NET_GIT_FETCH_WITH_CLI=true cargo fetch --locked --target "$host"
cargo metadata --locked --offline --filter-platform "$host" --format-version 1 >/dev/null
printf 'Locked metadata resolves offline. No compilation has been performed.\n'
