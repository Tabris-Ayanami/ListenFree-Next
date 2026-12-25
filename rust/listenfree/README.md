# ListenFree Next Rust workspace

Directly maintained Rust + GPUI source. The product is direct Rust source. The single pinned gpui-ce dependency needs the verified optical-source companion once: on Linux run `bash ../../scripts/prepare-listenfree-gpui.sh` before `cargo build --locked --no-default-features --features online_sources --bin meliora`. On Windows use `../../scripts/build-listenfree-windows.ps1` (MSVC x64; prepares the pinned dependency automatically). No product UI patch replay. See [GPU dependency notes](vendor/gpui-ce-optics/README.md).

See [upstream provenance and changes](UPSTREAM.md), [upstream Apache-2.0 license](LICENSE), [font notices](assets/fonts/ATTRIBUTION.md), [vendored notices](vendor/ATTRIBUTION.md) and [Windows acceptance](../../docs/windows-local-acceptance.md). Original README documentation is archival: [中文](UPSTREAM-README.md) / [English](UPSTREAM-README_EN.md). Build is for private developer validation, not an official release.
