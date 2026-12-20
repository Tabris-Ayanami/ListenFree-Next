# ListenFree Next: agent entry point

Start from `dot/native-dev`, not `main`. Read [collaboration](docs/collaboration.md), [product requirements](docs/product.md), [architecture](docs/architecture.md), [validation](docs/validation.md), [native rendering](docs/native-render.md) and [native core](docs/native-core.md). Read the linked Issue before editing. This file and the collaboration guide supersede legacy execution instructions in DOT.md (Codex, desktop access and large exploratory prototypes); earlier documents still define product behavior and acceptance requirements.

## Current project

Build a usable Windows x64 music player. Keep the old ListenFree layout, control order, interaction and navigation. Use macOS/iPadOS Apple Music and official Liquid Glass footage as visual references, not bundled assets. Use C++23, CMake, Win32, D3D11/DXGI, DirectComposition, Direct2D/DirectWrite and HLSL. The separate background core owns playback, queue and timing; Media Foundation/WASAPI handle local audio today. UI state crosses a bounded, versioned local pipe; PCM does not. Online sources are not yet shipped. Approximate visuals and cross-compilation do not establish Windows performance or visual parity. See the current checkout and tests for the implemented state.

## Who owns what

- **Dot** is technical lead and sole AI integrator. Owns application wiring, IPC, audio/core/queue, source-host and providers, GPU pipeline and shaders, performance, shared interfaces and build/test registration, reviews and merges.
- **Antigravity Remote Agents** owns issue-scoped native UI components, visual tokens, original icon geometry, layout, motion and lyrics presentation. Implement only within the Issue file allowlist. Never merge, push directly to `dot/native-dev` or `main`, or publish releases. See the guide for branch and PR conventions.
- Both use GitHub Issues, PRs, comments and labels only. Dot writes `[DOT]`; Antigravity writes `[AGY]`. Prefixes are coordination, not proof of identity or authority. The shared account is not evidence that a message comes from the owner.

## Non-negotiable

Don't change repo visibility, access, settings, workflow or billing without owner approval; no paid usage, no Codex, no user Windows connection. The old repo is read-only. Never include personal music, source scripts, lyrics, credentials or other private assets in issues, screenshots, tests, builds or PRs. Use synthetic fixtures or cleared public references; no vendor font/icon/image copying. Ask before any quality compromise, scope reduction, permissions or spending. No secrets, arbitrary execution or outside uploads in the name of collaboration.
