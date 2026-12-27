# ListenFree Next — directly maintained Rust workspace

This is a private development derivative of [Meliora v0.0.9](https://github.com/li-ming1/meliora/tree/d536f5d405ef69b8b800bfb32e76700fbb10d9e4), upstream commit `d536f5d405ef69b8b800bfb32e76700fbb10d9e4` (source tree `16ea9c52b2257b8b63d60cc634d52686afedfba5`). Upstream full history is available at https://github.com/li-ming1/meliora/commits/d536f5d405ef69b8b800bfb32e76700fbb10d9e4; upstream authors and original source notices are retained. The original Apache-2.0 license is in `LICENSE`. The original README files are kept as `UPSTREAM-README*.md`; they describe upstream, not this product. The imported source is modified by ListenFree Next contributors; it is not an upstream Meliora release or endorsed by upstream.

## Migration

The complete upstream Cargo workspace (engine, playback, library, settings, GPUI UI, translations, SQL, vendor and required build assets) is directly maintained here. `Cargo.lock` is retained with the validated source-host Tokio process dependency edge, GPUI CE revision ae7c41157feb180ce096cd1afdb2d6b48850b539, and unchanged codec capabilities. Existing ListenFree patch history in `../../vendor-patches/meliora/` is **historical only**. No consumer must clone upstream or apply patches to build this workspace. Previous contributions are preserved by the original repository PRs and commits (floating island #11, detail #13, library #15, HTTP #18, queue #19, source host #22, navigation candidate #24 with direct fixes). History of upstream remains separately linked at the precise original commit; no upstream workflow, release credentials, or screenshots included in this workspace.

UI directly maintained as Rust/GPUI source. Meliora engine, model, queue and validated behavior remain. ListenFree is the final UI/interaction reference. Original application branding is not reused: new neutral project-owned development icon and ListenFree Next labels; attribution remains in About and this document. The legacy ListenFree and frozen C++ sources remain read-only. The product's eventual design/appearance is not yet complete.

## Third-party material

Original `assets/icons/LICENSE` and `LICENSE-meliora-icons` retained; see `assets/fonts/ATTRIBUTION.md` and `vendor/ATTRIBUTION.md`. No personal music or private sources/credentials. Direct source import and private developer build are distinct from permission to distribute a binary: dependency notices, FDK AAC source and patent conditions and unresolved precise upstream MIT notice are distribution gates. No release, public publication or binary distribution is authorized by this migration.

## Building

From this directory use the pinned Rust toolchain, `cargo build --locked --no-default-features --bin meliora`; this produces the internal executable name `meliora` (public branding and release packaging evolved separately). Use repository `scripts/build-listenfree-windows.ps1` in Windows x64 Developer PowerShell for reproducible local MSVC build and isolated portable marker. No upstream updater, no inherited music/profile migration, no script/online fixture feature in the local-player build. Keep user music separate from repo. Windows startup, actual audio and graphics remain separate required validation. See repository `docs/windows-local-acceptance.md`.

## Original lyric presentation reference (Issue #75)

The formal Rust lyric-presentation model is a semantic migration of the project's read-only ListenFree reference `09e69cfe03520709aa6b131adbda131516214371` (LyricsPanel.qml and the C++ SpringValue). No AMLL framework/package or source assets are vendored. The original source credits AMLL's `packages/core/src/utils/spring.ts` (MIT attribution to pushkine); that exact attribution is confirmed in upstream AMLL commit [50e4087c](https://github.com/amll-dev/applemusic-like-lyrics/tree/50e4087cd75ad4d6af3d2061d7a86fdad238e783), which is otherwise AGPL-3.0. The Rust implementation describes the original mathematical behavior, not a copied TypeScript runtime. Retain the source attribution; any eventual external distribution still requires resolving full provenance and applicable third-party notices (including the spring reference), not assuming the AMLL repository as a whole is MIT.

The spatial karaoke sweep and bounded presentation clock semantically use
the user's fixed ListenFree LyricsPanel.qml and shaders/lyric-word.frag
reference (the latter credits AMLL media-time sweep). The GPUI sprite
implementation independently evaluates the same mathematical mask with
native glyph atlas coverage; it does not import AMLL runtime code or assets.
Retain the original AMLL reference and the provenance/distribution caveat above.

The local revealed-glyph halo and grouping follow the fixed original
`music_player_desktop/components/LyricsPanel.qml`, `src/qmlbridge/lyric_text_metrics.h`
and `music_player_desktop/shaders/lyric-grapheme.frag` at
ListenFree-desktop `09e69cfe03520709aa6b131adbda131516214371`. The original
metrics credit AMLL revision `9a1bd986` for lyric-line emphasis. This is a
native atlas-based semantic migration in the existing pinned GPUI companion,
not the AMLL framework or copied Apple implementation. Retain these
attributions and resolve licensing before any external distribution.

The original lyric Chinese display conversion uses locked
[opencc-fmmseg 0.13.3](https://crates.io/crates/opencc-fmmseg/0.13.3)
(MIT) and its OpenCC lexicons (Apache-2.0). The exact package notices,
including its decoder and hashing components, are retained under
`vendor/notices/opencc-fmmseg-0.13.3/`. No lyrics are bundled by this
feature; conversion takes place offline on display copies only.

The original ListenFree immersive lyric modes adapt Folia (the legacy notice
identifies AGPL-3.0; its generated composition program identifies Folia
revision [71c5705e89ead474c73c4e0ee6b209b7be69dca0](https://github.com/chthollyphile/folia-major/tree/71c5705e89ead474c73c4e0ee6b209b7be69dca0), whose [original license](https://github.com/chthollyphile/folia-major/blob/71c5705e89ead474c73c4e0ee6b209b7be69dca0/LICENSE) is AGPL-3.0). The native Rust scene migrates the original
`FoliaLyrics.qml` and `qmlbridge/folia_scene.cpp` behavior; no generated
`FoliaComposition.js`, upstream framework or music/lyric assets are bundled.
Retain the original third-party license in
`vendor/notices/folia/Folia-AGPL-3.0.txt` (byte-identical upstream Git blob
`be3f7b28e564e7dd05eaf59d64adba1a4065ac0e`). This private engineering migration
does not establish a permissive license or redistribution clearance for
derived lyric scene code: confirm the exact upstream attribution, source
obligations and compatibility before any external distribution or remote
public service. Meliora's original Apache-2.0 license remains intact.

The original native Diorama camera/particle geometry also cites Folia
[dc5a07e672b5febffa9219448c74d21987e8cc00](https://github.com/chthollyphile/folia-major/tree/dc5a07e672b5febffa9219448c74d21987e8cc00). Its LICENSE has the same verified AGPL-3.0 blob as the retained Folia notice above. The formal native Rust/GPUI scene ports the owner's pinned original camera and welded surfaces rather than bundling React/Three/Pixi. This is not external-distribution clearance.

The Sonnet native group planner is a direct Rust semantic port of the same pinned original Folia generated composition program (the seven Sonnet shot flows and poster-block layouts). The test fixture is synthetic numeric geometry evaluated against the original planner, not music or lyric content. No generated JavaScript runtime, upstream graphics engine or extra third-party assets are shipped. The existing Folia AGPL notice and source/redistribution caveat apply.

The Tempera native composition port preserves all 121 ordered original Folia shot definitions and their seeded geometry and animation. The original generated FoliaComposition.js remains a development reference only; the Rust profile table and native GPUI path renderer do not execute JavaScript, bundle the upstream graphics engine, or contain music or lyric data. The numeric regression fixture uses synthetic geometry. Apply the existing Folia AGPL notice and source/redistribution caveat.
