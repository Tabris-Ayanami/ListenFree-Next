# ListenFree optical GPUI dependency

The Windows patch now requests a shader-readable DXGI back buffer and
keeps an offscreen fallback. Set `GPUI_FORCE_OFFSCREEN=1` before launch
to exercise the latter. Bind the destination before reading any source
that was previously bound as a render target. On resize, release both
views and clear the relevant context bindings before `ResizeBuffers`.

Path targets and nested filter groups follow actual use, with a two-second
grace period evaluated on subsequent draws. Large BGRA images (both sides
at least 768 pixels) can occupy an exact-size immutable texture. Glyphs and
smaller images start with a 512px page when they fit and grow onto ordinary
1024px or larger pages. The frame profiler retains at
most 32,768 entries across windows. See the [Windows evaluation](../../../../docs/windows-render-performance.md)
for the workload, measurements, fallback checks and remaining limitations.

Static artwork can opt into `RenderImage::new_recoverable`. The first atlas
upload consumes the worker's pixels. Re-upload after eviction or device loss
uses the same in-memory source. Explicit CPU reads pin a buffer, so account
cache entries by size and avoid calling `as_bytes` for bookkeeping.

On Windows, isolated projections can borrow a blur target between passes.
The staging viewport uses the original pixel scale. Nested filters, unsupported
primitives and out-of-bounds groups use the ordinary full-size path. See
[residency and validation](../../../../docs/windows-residency.md).

Single upstream revision: https://github.com/gpui-ce/gpui-ce/tree/ae7c41157feb180ce096cd1afdb2d6b48850b539 (upstream license retained verbatim from its checkout). The checked-in dependency diff adds typed backdrop-only optical parameters, HLSL/WGSL compositing, and virtual-list trailing clearance. It is a narrowly scoped dependency companion, not a product-page patch replay system. The product UI is directly maintained Rust code.

Optical formulation is independently authored in this project: rounded SDF gradient, convex bevel, Snell refraction with glass IOR, small edge dispersion, Schlick Fresnel and directional reflection. Apple Liquid Glass is the experiential reference, not copied Apple source. GPUI Fusion and its documentation were consulted for architectural context; no Fusion or Apple shader/assets incorporated. macOS Metal deliberately retains ordinary blur; target here is Windows D3D11 and Linux WGPU.

Run `scripts/prepare-listenfree-gpui.sh` on Linux or `scripts/prepare-listenfree-gpui.ps1` on Windows (automatically invoked by the Windows build script). The single isolated checkout is ignored and verified against the committed exact source blob manifest. Offline mode requires the hydrated source. No modification of shared Cargo cache or legacy ListenFree. A later patch revision is applied only if the stored exact prior manifest proves the generated checkout has no independent edits; otherwise preparation fails safely without overwriting local changes. With `Cargo.lock` pinned, build from `rust/listenfree/`.

GPU renderer tests must distinguish actual Linux WGPU and Windows hardware/native HLSL runtime; cross-linking does not certify Windows runtime. Initial optical implementation uses half-resolution blur and full-resolution refractive composite; further raw/blur mix, material adaptation and local GPU resource reuse will be driven by real viewport and image evidence.

The Now Playing ambient field uses the same GPU color-quad ABI with a separate procedural tag: a small album-derived palette, slow playback-clock phase, soft moving lobes, no moving or enlarged artwork texture, no extra render pass or timer. Reduced-motion mode fixes phase. The original layout and selectable background setting remain product code; the optical implementation is independent of the earlier QML shader.

## Clear optical rim and environmental reflection

For the Windows D3D11 and WGPU optical path, the new variant retains the original
half-resolution downsample in one lazy reusable capture texture; horizontal and
vertical diffusion still use the existing pong/ping targets. No extra render pass,
desktop capture, or full-resolution copy. Rounded SDF/Snell refraction samples
the higher-frequency capture only in the bevel, mixing into the frosted body.
Reflection also samples the actual surrounding scene and retains a directional
component, rather than using an exclusively white edge. Normal blur uses the
original two targets; the macOS material continues its existing blur fallback.
At 2560×1600 the additional BGRA8/RGBA8 half-resolution allocation is about
3.91 MiB per optical window (calculation, not measured GPU memory).

Visual reference (not copied code or proprietary shader): Apple's
[Meet Liquid Glass WWDC25 session](https://developer.apple.com/videos/play/wwdc2025/219/)
emphasizes edge lensing, environmental color and preserving content focus;
[Human Interface Guidelines: Materials](https://developer.apple.com/design/human-interface-guidelines/materials)
distinguishes optical controls/navigation from denser content materials.
Accordingly the player uses a clearer curved bevel over a regular/frosted body,
and a more protective optical sheet/popup tint for dense text. Existing
ListenFree QML geometry, controls and interaction remain the product baseline.

## Atlas edge isolation for filtered artwork

The application intentionally magnifies a small, correctly prefiltered image when the configured background blur is large. Native linear atlas sampling previously mixed transparent padding into roughly half a magnified source texel along each image edge. Polychrome sprite shaders now clamp sampling to the tile's half-texel centers across D3D11, WGPU and Metal, leaving ordinary interpolation in the interior unchanged and avoiding a full-screen oversize copy. No extra texture or render pass.

Linux WGPU runtime verification (1120×720, actual diagnostic local image,
174 px blur, 49% black mask): at (600,0) before the fix RGB was (69,71,74)
versus (28,34,46) at (600,8), mean absolute channel difference 35.33/255.
After the fix both displayed pixels are (28,34,46), so that artificial edge
difference is zero. This is a visual pixel measurement, not a GPU-time or
Windows hardware performance claim. The original pinned checkout plus the
updated single patch was reconstructed and every changed blob verified.

## Original animation-only refresh limit

The product's existing 60 / 90 / 120 Hz setting controls GPUI's animation
requests, not the monitor mode. Mandatory next-frame work and independent
input/data/resize invalidations continue through their existing path. Pending
animation view IDs are coalesced per window, with a phase-preserving monotonic
deadline (small jitter tolerance, missed ticks skipped, no catch-up burst);
the four actual lyric/Now Playing/queue follow callbacks use the same pacing.
Idle queues schedule no redraw, and no UI-thread sleep, new polling timer,
or audio clock is introduced. The existing frame profiler also emits bounded
[animation cadence] eligible/held counts in active sampled intervals, without
requesting additional frames. The original Elegant/Bright duration setting
remains separately disabled until every original animation can use it.

The pacer's unit tests drive a 165 Hz timing sequence for all three limits and
cover idle, settings changes, jitter and stalls. These are scheduler tests, not
physical 165 Hz or GPU/CPU measurements; the actual Windows monitor, renderer,
audio and final performance comparison remain independent acceptance gates.

## Environment-relative opposing bevel

The bright-side Fresnel and real refracted scene remain unchanged. A second
opposing-edge transmission attenuation uses the luminance of the already sampled
scene, the signed bevel normal and smooth edge depth. This avoids a flat white
outline on a light canvas without imposing a dark ring on dark glass. The
additional math needs no new texture sample, pass, constant, or allocation.
HLSL and WGSL use the same formula.

Actual Linux WGPU screenshots of the formal 1120×720 player with 36 synthetic
FLAC rows, same light canvas, scroll position and viewport: before/after lower
rim region x630–834, y699–704 had mean RGB difference −11.06/255; upper rim,
central body, foreground title/subtitle region and the scene above the island
were pixel-identical. The same dark scrolling scene was pixel-identical in
full. Expanded and collapsed actual controls were exercised; no GPU timing,
Windows physical renderer or Apple equivalence is claimed by this image test.

## Collapsed cover disc

The original FloatingPlayer.qml:124–149 uses a 30-second revolution, frozen when paused and reset when expanded, in the artwork transition, or reduced-motion. The product's current artwork remains one 256px decode and one existing atlas tile; an existing 32-bit padding slot now carries a UV rotation angle, applied only at the four sprite vertices. Unchanged rounded geometry and texel-center clamping preserve the circular crop. No new texture, shader pass, per-frame image decode, or timer. Actual Linux WGPU showed roughly a quarter turn across 7.5 seconds and unchanged pixels when paused, expanded, or reduced-motion. D3D11 and Metal use the same inverse UV rotation; Windows physical GPU execution remains a separate acceptance test.

## Content-blur region for lyrics

The original non-current lyric setting uses isolated GPUI content filters.
D3D11 now scissors the three half-resolution passes to the content bounds
with the full composite bleed, kernel reach and bilinear apron; WGPU expands
its existing region by the same margin. Backdrop optics retain their existing
region and material. This is a bounded dispatch change, not a hardware timing
measurement; actual Windows D3D11 quality and cost remain to be verified.

## Word-shaped karaoke sweep

The original ListenFree lyric-word shader uses a horizontal half-em soft edge.
The pinned renderer now applies that alpha gradient directly to ordinary
monochrome and dual-source subpixel glyph sprites, using their existing
32-bit padding field. Colored glyphs (including emoji) use a tagged unused
corner tuple in the glyph-only path. Unswept glyphs and ordinary images keep
their original rendering; no additional texture, vertex stride, glyph atlas
key, or render pass is introduced. D3D11, WGPU and Metal implement the same
packed edge and opacity formula. The real shaped token keeps its advance;
movement begins with device-pixel-snapped vertical lift and uses paint-time geometry (below), not animated font size.

The Linux headless regression script scripts/test-gpui-glyph-sweep-linux.sh
runs the exact production WGPU module against synthetic atlas coverage and
asserts swept/unswept, translated, monochrome, color and (when supported)
dual-source subpixel samples. Actual Vulkan llvmpipe at this revision returned
left/center/right 255/186/102 across all three glyph paths and solid 255 for
ordinary sprites. This verifies shader pixels, not Windows physical GPU,
player screenshot, HLSL execution, frame time or power.


## Revealed lyric glyph halo

The original QML sustained-note and short-token accent timing is migrated
from `LyricsPanel.qml` and `lyric_text_metrics.h`: adjacent non-CJK syllables
share one real timing group, grapheme ordinals stagger the envelope, and
the last sung group retains its duration/glow boost. The primary glyph
layout and native shape remain unchanged. Only active revealed glyphs emit
a halo; color emoji keep sharp native paint without a new halo.

The renderer adds an opt-in halo-only sprite using the same existing glyph
atlas tile, instance layout and 32-bit tagged padding. The shader evaluates
a 25-tap local rotated binomial kernel bounded to the exact tile, masks the
unrevealed region and excludes the original ink. It is drawn behind the
ordinary crisp glyph, without a new atlas, framebuffer blur, or per-word
render target. Normal text and the existing sweep retain their exact pixel
outputs. WGPU, D3D11 and Metal share the same bounded support and mask.

Actual Linux WGPU Vulkan llvmpipe regression in the existing
`scripts/test-gpui-glyph-sweep-linux.sh` sampled a synthetic halo exterior,
near-rim/inner region, ink center and unrevealed side as 0/8/57/0/0 alpha
(8-bit). Changing the neighboring atlas texels from zero to opaque left
all rendered pixels identical; mono and dual-source coverage matched. The
existing sweep remained 255/186/102. These are actual shader output pixels,
not a full player screenshot, Windows physical GPU, frame-time or power
measurement. Native D3D11/HLSL and Metal runtime remain unverified here.


## Paint-time lyric glyph geometry

The same real, once-shaped glyph and its halo now share the original
short-token scale envelope (up to 1.015×) or staggered sustained-note
grapheme envelope (up to 1.12× plus center-out offset and vertical lift).
Transforms preserve layout advance, raster font size, glyph atlas keys, and
sweep coordinates; colored emoji retain their native texture and their
transformed sweep. Geometry is clamped against malformed long-token spread,
and culling/order uses the transformed device-space sprite bounds.

The actual WGPU transformed ink regression reproduces a 1.125× paint
scale and offset on synthetic glyphs. Linear filtering of mono/subpixel
ink must clamp to its own atlas allocation (as color glyphs already do).
With adjacent texels changed from transparent to fully opaque the complete
regression image is identical, and the transformed stroke samples
outside/center/right at 0/255/0. Previous sweep and halo samples remain
unchanged. This is real GPU pipeline output on software Vulkan; actual
Windows HLSL, native shaping appearance and motion cost remain local tests.

## Interactive optical light on the player island

The actual floating island samples pointer movement over its existing
ListenFree hitbox. Its upper-hemisphere specular direction eases toward the
pointer's left/right region and back to its original direction when the
pointer leaves. There are no extra texture samples, render passes, assets or
glow overlay; it changes the existing Fresnel/environment-reflection term on
the convex bevel only. The geometry, refraction, captured backdrop and sharp
foreground remain fixed. The shared cover/detail shell starts with the
sampled light and settles while travelling, including reversals. Reduced
motion snaps to the fixed light; no new animation frame is requested once
the light settles.

WGPU and Windows D3D11 reuse the existing four-float optical uniform: W is
zero for blur, otherwise `2 + light_x` for bounded upper-hemisphere light.
The existing Linux shader regression renders the same captured synthetic
scene with the actual pointer extrema (-0.78, +0.78). At the left bevel the
RGB sum changed 374→344, and the right bevel changed 347→377. All alpha
coverage and the central body remained pixel-identical. This verifies
actual software-Vulkan shader output, not the full player's appearance,
Windows physical rendering, frame timing or power. Native Windows visual
acceptance is still required.

## Original Overflow artwork alpha ramp

The GPUI image path now supports the original full-height artwork's horizontal alpha ramp in the existing polychrome sprite. The distinct `-2` marker keeps the pre-existing sprite layout and color-glyph `-1` sweep unchanged. The GPU evaluates 1 at 60%, 2/3 at 80%, and 0 at the right edge, with continuous strength throughout the shared cover morph and existing rounded coverage. D3D11, WGPU and Metal composite the same single atlas sample over the real blurred artwork; no separate mask texture, framebuffer capture, or per-frame image decode. The product's large current-only cover is prepared asynchronously, retaining the identity-bound existing small artwork during handoff. The extended existing pixel probe ran on Mesa 25.0.7 llvmpipe Vulkan (CPU software device): full and half-strength artwork ramps were monotonic and matched their expected alpha endpoints; ordinary/color-glyph and halo regressions passed, as did the existing directional glass test (left RGB sum 374→344, right 347→377, center and alpha unchanged). The test uses the current 160-byte composite uniform and independent viewport. On a host without an adapter, its explicitly selected Naga-only mode validates the actual WGSL modules without claiming pixel output or hardware timing. This is shader regression evidence, not a whole-player screenshot or physical GPU performance measurement.

## Now Playing lyric/comment door

A dedicated `with_flip_layer` path permits a safe near-edge-on ±89.5° Y-axis plane using the existing projective layer and shader, while the ordinary carousel keeps its original ±60° defensive clamp. The real product swaps front/back at 90°, follows the original 280ms spline, and composites only during motion; settled faces paint directly. The Vulkan llvmpipe software-device probe exercised both near-edge directions and the existing inverse projection, clipping, reflection/fade and region-only clear. This is actual shader output, not a physical GPU performance or whole-player screenshot claim.

## Original immersive article and atmospheric light

`with_article_glyphs` applies the camera's affine scale and optional clockwise quarter-turn to native text atlas sprites; color glyph tiles use the corresponding inverse UV rotation, preserving rectangular emoji and ordinary text. The article shapes only visible runs and current/recent glyph marks, with two raster tiers to keep zoomed type sharp. The original atmosphere shader (`ListenFree-desktop` pinned `09e69cfe03520709aa6b131adbda131516214371`, `music_player_desktop/shaders/immersive-atmosphere.frag`) is translated into the existing D3D11/WGPU/Metal quad background ABI as two tags, with no extra offscreen texture: the 12-logical-pixel FFT-driven rim and paper fog. The GPU probe checks edge cutoffs at DPR 1/2 and moving fog; actual Windows visual and power acceptance remains separate.

The native Folia poses extend the same glyph affine geometry to arbitrary
angle, without a new atlas or instance layout. Monochrome sprites rotate
their geometry; the color-glyph `-3` reserved corner marker carries the
original physical width and height so the shader inverse-rotates a
rectangular atlas tile within its enclosing viewport bounds and clips the
four corners. The existing quarter-turn, `-1` sweep, `-2` artwork mask
and regular images remain unchanged. The full-body glyph defocus uses
a separate packed marker from the exterior-only halo; the mixing-status
shimmer changes ink rather than coverage. These local GPU paths are not
whole-screen blur passes. The existing production WGSL probe exercises
30-degree non-square RGBA and monochrome glyphs, full-body defocus and
symmetric shimmer; Windows D3D11 and Metal visual/runtime acceptance is
separate.

## Native Diorama particle scene

The 3D lyric stage uses one bounded shared DioramaBatch and 32-byte static particle records; each backend caches the geometry and updates only the small camera uniform between line-window changes. Closing the scene releases its cache. The original vertex camera projection, ripple, audio response, focus clearance and radial core/halo are translated into native WGPU, D3D11 and Metal shaders. General affine lyric planes reuse existing monochrome matrices; the disjoint -4 color-glyph marker encodes inverse UV gradients and clips the projected rectangle with pixel coverage. The existing software Vulkan probe checks non-square shear/color orientation, particle projection/time/energy, focus attenuation and clipping as well as prior optics. Physical Windows shader runtime and frame timing still require native acceptance.

## Continuous corners and restored Windows outline

The common SDF now uses an independently authored fourth-order superellipse with a bounded tangent-region extension and a smooth quadratic blend near a full-radius capsule. Curvature tends to zero where the quartic joins a straight edge. The same contour feeds ordinary quads and borders, atlas artwork, backdrop clipping and optical normals, and the horizontal Gaussian shadow integral (analytically solved in the squared coordinate). True circles and semicircular capsules, sharp corners, and existing layout metrics retain their original geometry. WGPU, D3D11 and Metal share the formulation; this is not Apple's private Bezier implementation.

A restored opaque Windows client-decorated main window on DirectComposition receives a final premultiplied alpha mask drawn as four small instanced quads, not a full-window copy, compositor screenshot, window region or extra texture. It retains the existing DWM corner preference/frame, and disables custom masking on maximize, fullscreen, conservative work-area tiling detection or the non-DirectComposition fallback. Native DWM/DirectComposition appearance still needs user Windows validation.
