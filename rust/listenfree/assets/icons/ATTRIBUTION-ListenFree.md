# ListenFree original SVG assets

The 23 original `listenfree-*.svg` files are copied byte-for-byte from the project owner's original [ListenFree-desktop, v0.3.8, commit 09e69cfe03520709aa6b131adbda131516214371](https://github.com/Tabris-Ayanami/ListenFree-desktop/tree/09e69cfe03520709aa6b131adbda131516214371/music_player_desktop/assets/icons), per the owner's 2026-12-22 QML migration and reuse instruction.

- Navigation (PR #30): `navDiscover.svg`, `navPlaylists.svg`, `radio.svg`, `navSongs.svg`, `navAlbums.svg`, `navArtists.svg`, `heart.svg`, and `sidebar.svg`.
- Floating player (Issue #35): `previous.svg`, `play.svg`, `pause.svg`, `next.svg`, `heartFilled.svg`, `sequential.svg`, `repeat.svg`, `repeatOne.svg`, `shuffle.svg`, `queue.svg`, `volume0.svg`, `volume1.svg`, `volume2.svg`, `chevronDown.svg`, and `chevronRight.svg`. The floating player unfavorited state reuses the existing `listenfree-heart.svg` without duplication; The static original `chevronRight.svg` is geometrically identical to `chevronDown.svg` rotated −90° about (12,12). `listenfree-chevronLeft.svg` is a derived asset, obtained by mapping each path vertex of the original `chevronDown.svg` through +90° about (12,12), retaining the original viewBox, stroke and joins. Both match `FloatingPlayer.qml`; static geometry avoids a known upstream DirectX runtime SVG-transform defect.

- ArtworkTile missing cover (#41): byte-exact original `music.svg` in `listenfree-music.svg`, used by both artist and album tiles as the original `CoverArt.qml` fallback.

- Playlist detail header (#48): byte-exact original `download.svg` (203 bytes, SHA-256 `7d8b20f9d82ec65f8d6587bd64d25c4dc4fd3a0f09ad5ee804a8b9b87f7da00a`) in `listenfree-download.svg`, used by `PlaylistView` header's disabled download button slot; unfavorited/favorited heart and placeholder note icons reuse existing `listenfree-heart.svg`, `listenfree-heartFilled.svg`, and `listenfree-music.svg` without duplication.

- Playlist detail song table (#50): byte-exact original `playNext.svg` (323 bytes, SHA-256 `b20348c1499de0d74f7392fde6f4e819a5895c5482f39aa4ff1f247de4f01d3f`) in `listenfree-playNext.svg`, used by `PlaylistSongRow`'s "Play next" hover action; download, favorite, play, and placeholder note icons reuse existing `listenfree-download.svg`, `listenfree-heart.svg`, `listenfree-heartFilled.svg`, `listenfree-play.svg`, and `listenfree-music.svg` without duplication.

They are used through the existing GPUI SVG tint path as QML `IconGlyph` did through `MultiEffect` colorization. Existing Meliora/Tabler assets and their separate licenses are unchanged. This private project reuse is not a general redistribution license or a clearance of unrelated assets.

- `listenfree-sourceSwap.svg`: original `music_player_desktop/assets/icons/sourceSwap.svg`, ListenFree-desktop commit `09e69cfe03520709aa6b131adbda131516214371`, SHA-256 `0fe6eabfb81994096444292b8f3a1907dc072ed58fe8d72f7d7a277b778a4f0f`; exact bytes, used for local source management.

- Track information editor (#64): byte-exact original `close.svg` from the same pinned ListenFree-desktop asset directory, copied as `listenfree-close.svg` for MusicEditorDialog.qml. SHA-256 `4b8ea134c8592913c3fe53c2832766c9e5af786b34043ae860c1d9fd59d73760`.

- Now Playing editor entry (#64): byte-exact original `info.svg`, copied as `listenfree-info.svg` for the local track media action, SHA-256 `14a8940f19da578d7cdb873732c62326476043d206b6cf663de41c095b715fd7`.

- Original playback-mode control (#66): byte-exact `infinity.svg` and `stop.svg` from the same owner's pinned ListenFree-desktop asset directory, copied to `listenfree-infinity.svg` / `listenfree-stop.svg`. They correspond to AppTheme.qml playbackModes and RoundIconButton.qml, used by the existing floating and classic Now Playing mode button. No third-party artwork or fonts added.
- Online PlaylistPage (#109): byte-exact original owner `filter.svg` from the pinned ListenFree-desktop icon directory, stored as `listenfree-filter.svg`. SHA-256 `60082f333fbbbc9397c2e1b66e9aaa8bd781c152f53768b646159c7342c3f493`.

- Original Overflow player: byte-exact owner icons `comments.svg`, `immersive.svg`, `star.svg` from ListenFree-desktop `09e69cfe03520709aa6b131adbda131516214371`, reused as the corresponding `listenfree-*.svg` controls. SHA-256:
  - 711b938eac3b10c6f0c2a29af7da9c9817c43e3ebd76e8e0e77c79326f047a7b  listenfree-comments.svg
  - 732a65ab464f1b9ac8782c1487faa89b20d48f532661953a42ec6c806f6ad0dd  listenfree-immersive.svg
  - 76dd772d406ad7109076625522ef6e6643a420620354edc67361c983ed8882e3  listenfree-star.svg

- Now Playing HeaderGlyph: byte-exact owner `moon.svg` / `sun.svg` from the same pinned icon directory; used in the original 32px theme control. SHA-256:
  - 32af755c4b7be1095239f0e4a178e239d72c5740f9f09aea443814494ebbcd61  listenfree-moon.svg
  - 382bc414334d94e68365c9d4467bf565853db2ee3e16ef3cf35bc696b5a3bf95  listenfree-sun.svg

- Original immersive footer: byte-exact owner `equalizer.svg` and `adjustments.svg` from ListenFree-desktop `09e69cfe03520709aa6b131adbda131516214371`; `listenfree-equalizer.svg` SHA-256 `98bff31311a0fea031749711271b3c9d1cb00475e33ec3a277bc12ba0cee027a`, `listenfree-adjustments.svg` SHA-256 `59c7a8be8bd96c02893c6ef8a40b1f9244f2e47118524635b74b35a2ff7e9cfb`.
