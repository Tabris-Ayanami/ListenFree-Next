# ListenFree original SVG assets

The 23 original `listenfree-*.svg` files are copied byte-for-byte from the project owner's original [ListenFree-desktop, v0.3.8, commit 09e69cfe03520709aa6b131adbda131516214371](https://github.com/Tabris-Ayanami/ListenFree-desktop/tree/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/assets/icons), per the owner's 2026-12-22 QML migration and reuse instruction.

- Navigation (PR #30): `navDiscover.svg`, `navPlaylists.svg`, `radio.svg`, `navSongs.svg`, `navAlbums.svg`, `navArtists.svg`, `heart.svg`, and `sidebar.svg`.
- Floating player (Issue #35): `previous.svg`, `play.svg`, `pause.svg`, `next.svg`, `heartFilled.svg`, `sequential.svg`, `repeat.svg`, `repeatOne.svg`, `shuffle.svg`, `queue.svg`, `volume0.svg`, `volume1.svg`, `volume2.svg`, `chevronDown.svg`, and `chevronRight.svg`. The floating player unfavorited state reuses the existing `listenfree-heart.svg` without duplication; The static original `chevronRight.svg` is geometrically identical to `chevronDown.svg` rotated −90° about (12,12). `listenfree-chevronLeft.svg` is a derived asset, obtained by mapping each path vertex of the original `chevronDown.svg` through +90° about (12,12), retaining the original viewBox, stroke and joins. Both match `FloatingPlayer.qml`; static geometry avoids a known upstream DirectX runtime SVG-transform defect.

- ArtworkTile missing cover (#41): byte-exact original `music.svg` in `listenfree-music.svg`, used by both artist and album tiles as the original `CoverArt.qml` fallback.

They are used through the existing GPUI SVG tint path as QML `IconGlyph` did through `MultiEffect` colorization. Existing Meliora/Tabler assets and their separate licenses are unchanged. This private project reuse is not a general redistribution license or a clearance of unrelated assets.
