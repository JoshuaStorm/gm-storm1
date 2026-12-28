# Video Support Audit

![Current firmware frame paths: stills enter the effects pipeline, recording frames pass through unchanged, and live view draws overlays](media/video_path_audit.svg)

## Current firmware path

The repository does not currently process effects into recorded video. Dispatch word 43 exports `gm1_video_hook`, but that hook is an opt-in lifecycle observer: it validates a frame descriptor, updates counters, and calls the stock sink with the same frame. It accepts packed YUYV and NV12 descriptors for pass-through. It does not acquire writable image ownership, call the photo pipeline, or change pixels. The dispatch table entry is not a stock movie trampoline; no recording caller is installed by default. The contract is documented in [DAY1_HOOK_MAP.md](DAY1_HOOK_MAP.md#2c-video-recording-boundary-task-15--passive-observer-only).

There is also no video recording screen, record control, or video-specific effect control in `gm1-ui-core` or `gm1-ui-theme`. Existing per-slot effect settings are used by photo capture and can be used by a disposable enhanced preview copy, but that does not connect them to an encoder.

The other video-adjacent paths have narrower roles:

- `gm1_live_frame` updates telemetry, histogram data, and OSD overlays. It leaves the camera image read-only.
- `gm1_preview_frame` grades a CPU-owned disposable YUYV copy through the frame pipeline when preview quality enables processing. The adapter contract says not to pass the stock live plane.
- `gm1_process_still_frame_yuyv` runs the full effects pipeline on a writable still frame before JPEG encoding.
- `gm1_video_hook` only observes recording events and passes frames through unchanged.

## Effects implemented for YUYV still processing

`gm1_process_still_frame_yuyv` reads the active slot and extended settings and applies enabled stages. These implementations are exercised by host and Unicorn tests, but are not called from the recording observer.

| Effect family | Still pipeline support |
| --- | --- |
| Halation | 9 non-off modes: Subtle, Cine800T, Strong, ProMist, AnamBlue, AnamGold, EktachromeBlue, AnamVertical, and Infrared. Studio tuning controls also adjust gain, spread, threshold, tint, and streak. |
| Film grain | 11 non-off grain algorithms: FastHashLuma, OrganicHalide, BlueNoiseDither, HalideCoprime, ColorDyeCloud, TabularTGrain, PrintScanGrain, FujiXTrans, PoissonBoolean, AnisoGabor, and TripackCmy. Eight named grain textures are also supported: Silk, Pearl, DoubleCoat, Opal, Chrome, Velvet, Paper, and Pushed. Strength and size controls are available. |
| Glitch | 22 direct YUYV modes and a 22-layer modular rack. A separate six-stage ExtremeRack has 40 non-empty effect IDs across digital corruption, geometry, analog video synthesis, organic destruction, and image-driven synthesis, with 12 curated patches. |
| Light leak | LeftWarm, RightAmber, DualEdge, and seeded Random, plus Off. |

Other still pipeline stages include the selected 17³/33³ LUT, retro dithering, Neural Look, local adjustments, diffusion, lens character, signal processing, and date stamping. This inventory describes current firmware still processing, not a promise that all stages meet real-time video budgets.

## Requirements before recorded-video parity

1. Establish a real movie callback and frame-buffer handoff from the stock firmware. The current repository has no installed movie trampoline, and offline descriptor tests do not prove the physical call site.
2. Verify format, stride, ownership, DMA/cache transitions, callback lifetime, and encoder timing on the camera. The existing observer accepts packed YUYV and NV12 descriptors, while the photo pipeline requires writable packed YUYV with `stride == width * 2`.
3. Add a recording UI state and an explicit effect policy. Current settings are per-slot photo settings; the UI has no record lifecycle or video processing toggle.
4. Build a recording-safe mutable frame path with per-frame motion seeds, failure/pass-through behavior, and state isolation from still counters and roll state.
5. Measure each effect and combinations against a 33.3 ms frame budget. Current Unicorn estimates at 720×480 include 5.0–23.5 ms for selected grain paths, 10.6–22.6 ms for Cine800T halation (within 60 fps on the optimistic 320 MIPS projection; conservative 150 MIPS is ~22.6 ms), 37.6–80.2 ms for dual light leak, and 30.7–65.4 ms for a representative glitch effect. These are instruction-count estimates, not physical camera timings. Light leak and the representative glitch exceed 30 fps at the conservative end before encoder work or combining effects.

## Test evidence and limits

`test_video_hook_lifecycle_contention_passthrough_and_still_isolation` and `test_video_hook_lifecycle_passthrough_guard_bytes_and_still_isolation` verify the observer lifecycle, invalid descriptor handling, unchanged pass-through, and separation from still state. They do not demonstrate recorded image effects. Effect YUYV parity and guard-byte coverage live in the individual LUT and firmware suites. No physical camera video capture has been run.

The video effects gap is tracked in [issue #83](https://github.com/JoshuaStorm/gm-storm1/issues/83). The first safe implementation milestone is binding and validating the actual movie callback and ownership contract; effect parity follows that evidence.
