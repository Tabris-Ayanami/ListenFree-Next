# Native rendering checkpoints

## First cache and text separation

The previous backdrop included song text and selection rectangles. The
glass shader sampled that same full-resolution image below the floating
island, which can refract list glyphs into visible ghosts. The native paint
pipeline now caches a glass pass over the decorative field only. Layout
size/DPI changes rebuild the cache; playhead and scroll updates reuse it.
List text and controls are drawn once, at native resolution, above it.
The list viewport and hit testing both stop above the island. The floating
island control order and keyboard behavior are unchanged.

There is still a full-surface GPU copy to the flip-chain buffer and the
immediate-mode front layer is still redrawn. This is not a claim of partial
updates or measured GPU cost reduction. The temporary shader input is
released after cache generation; the output cache is one BGRA8 surface
(15.625 MiB at 2560×1600, excluding backend padding). A later regional
renderer should test scroll, progress, hot controls, animated expansion and
mixed DPI separately. It must distinguish actual visible-window GPU work
and presentation timing from hidden-window draws.

The owner's f43e4d6f observations are a baseline, not new test results:
RTX 4060 Laptop at 2560×1600, hidden-window GPU drawing p95 5.94, 6.07,
and 7.21 ms across three runs. At 165 Hz, one display interval is 6.06 ms;
it is not a measured render budget or an observed refresh rate.

## Visual references

- [Apple Support, macOS 26 Music MiniPlayer](https://support.apple.com/guide/music/use-music-miniplayer-mus71d7dcfce/1.6/mac/26): artwork-led expansion and compact, high-contrast controls.
- [Apple Support, iPad Music playback controls](https://support.apple.com/guide/ipad/use-the-music-player-controls-ipad9a4ba1e8/ipados): album grid, bottom MiniPlayer and its transition to Now Playing.

Use the actual product illustrations as reference, not assets to ship. Keep
the old ListenFree order: artwork/title, previous/play/next, then
favorite/mode/queue/volume/collapse. Cache separation is not final Liquid
Glass parity; responsive artwork, media metadata, icons and Now Playing
need their own acceptance passes.

Previous/play/pause/next are now drawn as fixed vector shapes rather than
font symbols, retaining hit rectangles. Actual Windows appearance and DPI
alignment still need review.

## Floating-island vector controls

The five tail controls now use the paths from PR #6; Direct2D path geometry
and its shared round stroke are created once for the renderer. Drawing
selects a cached variant for favorite, existing list/shuffle mode, queue,
volume and collapsed state; it does not create paths per frame or change
hit rectangles, keyboard routes or playback behavior. The icon model also
provides variants for playback modes not exposed by this wiring. Linux
Release CTest 9/9 and Windows x64 MinGW cross-build passed; Windows DPI,
actual appearance and GPU cost remain unmeasured.
