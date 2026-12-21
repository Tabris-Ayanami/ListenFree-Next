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

## Playback progress dirty strip

For a pure clock tick, the renderer restores only the full-width progress
strip from the immutable glass cache, redraws the progress fill and times,
and submits the strip as a DXGI dirty rectangle. Every pixel in the
reported region is repainted (including overlap with previous strip
updates), following [DXGI flip-model guidance](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/dxgi-1-2-presentation-improvements).
No new persistent viewport-sized surface is introduced. A collapsed island
does not repaint for clock ticks. Layout/size/DPI, track, controls, scroll,
seek dragging and ordinary paints continue using the old full path. A
rejected dirty-present call disables that path for the current renderer.

At 2560 × 1600 and 100% DPI the application copy rectangle is 2560 × 17
pixels instead of 2560 × 1600 for a progress tick. This is code-derived
geometry, not measured graphics work, power or present latency. Windows
visual checks should compare alternating complete/strip updates, resize,
100/125/150% DPI, and list/cover/volume state before recording GPU timings.


## Island foreground and protected text

The dark theme roles now set the island title, artist/album, clocks and
progress track colors/sizes in the native renderer. No new assets, font
downloads, layouts, or control-order changes. Light and system high
contrast themes remain future work.

The cached glass shader limits **composited** relative luminance only
under the island text and clock strip, fading the correction outside
those areas. It does not guess from average album art, darken the whole
window, or run the CPU adaptive solver on draw. Outside the protected
areas and below the luminance cap the material is unchanged. No new
texture or readback; work occurs when rebuilding the existing glass cache.
An 8-bit software regression checks the opaque text and progress roles
against their modeled backgrounds. This is not a Windows rendering,
Liquid Glass fidelity or accessibility conformance result.

Windows acceptance still needs actual screenshot comparisons during
scroll and resize and at 100/125/150% scale, including very bright
background, narrow window and progress-only presentation. In the
current shell the backdrop is procedural; actual scrolling album art is
not sampled by the shader.