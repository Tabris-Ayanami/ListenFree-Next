# ListenFree Classic Now Playing original SVG attribution

This file records the asset added for Issue #42 without modifying the shared `ATTRIBUTION-ListenFree.md`.

- `listenfree-settings.svg`: copied byte-for-byte from the project owner's original [ListenFree-desktop, v0.3.8, commit `09e69cfe03520709aa6b131adbda131516214371`, `music_player_desktop/assets/icons/settings.svg`](https://github.com/Tabris-Ayanami/ListenFree-desktop/blob/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/assets/icons/settings.svg), per the owner's 2026-12-22 QML migration and reuse instruction.
  - Size: 242 bytes
  - Git blob SHA-1: `0c12f1e7bb496b8cb24c58642ca5aa6fe15de612`
  - SHA-256: `4a726b9d0cf3ebd5cf2c90947e981d09484651d86976accafad213054e8ad24a`
  - Used by: `rust/listenfree/src/ui/immersive.rs` (`render_classic_stage`, `classic-np-eq-button`) via `!bundled:icons/listenfree-settings.svg` and the existing GPUI SVG tint path (matching QML `IconGlyph` `MultiEffect` colorization).

The other Classic transport and volume icons reuse the already-attributed `listenfree-previous.svg`, `listenfree-play.svg`, `listenfree-pause.svg`, `listenfree-next.svg`, `listenfree-sequential.svg`, `listenfree-repeat.svg`, `listenfree-repeatOne.svg`, `listenfree-shuffle.svg`, `listenfree-volume0.svg`, `listenfree-volume1.svg`, and `listenfree-volume2.svg` files documented in `ATTRIBUTION-ListenFree.md`.

Existing Meliora/Tabler assets (including `settings.svg`) and their separate licenses are unchanged. This private project reuse is not a general redistribution license or a clearance of unrelated assets.
