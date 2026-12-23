# GM-STORM1 (`gm-storm1`)

Custom firmware for the **Panasonic Lumix DMC-GM1** (`GM1__V11.bin`) adding real-time in-camera film LUTs, analog film effects, a modular circuit-bend Glitch Rack, and a fast L10-inspired UI — built on [`lumix-firmware-research`](https://github.com/flickering-star/lumix-firmware-research).

> **Status:** Simulator and ARM prototype. Camera integration, physical recovery and on-device measurements remain unverified. See [bring-up and recovery](docs/BRINGUP.md).
> **Warning:** Do not flash current builds. Service-USB program captures alone cannot restore a bricked camera.

## Simulator Demo & Visual Showcase

![GM-STORM1 Interactive UI Demo](docs/media/demo.gif)

*[Full-res 720×480 30 fps MP4 walkthrough](docs/media/demo.mp4)*

### In-Camera Grading Styles
![In-Camera Grading Styles Showcase Grid](docs/media/styles_showcase_grid.png)

| Live View HUD (Exposure Triangle + Hyperfocal Bar) | L10 Quick Menu |
| :---: | :---: |
| ![Live View HUD](docs/media/hud_live_view.png) | ![L10 Quick Menu](docs/media/qmenu_l10.png) |

| LUT Editor — `[GRADE]` Tab | LUT Editor — `[FX & HUD]` Tab |
| :---: | :---: |
| ![LUT Editor Grade Tab](docs/media/lut_editor.png) | ![LUT Editor FX and HUD Tab](docs/media/lut_editor_fx_tab.png) |

### Before / After Split-Screen Compare
![Before / After Split Compare](docs/media/split_compare.png)

### Built-In Film & Retro Recipes
![Built-In Film Recipes](docs/media/recipes_12_sheet.png)

15 curated presets spanning classic 35mm color and B&W film stocks, early-2000s CCD digicams, and vintage monochrome hardware looks.

### Analog FX & Retro Looks
![Analog FX Showcase](docs/media/analog_fx_showcase.png)

In-camera Color Chrome Effect, organic film-door light leaks, and a 1990s quartz-date LED stamp with film-emulsion halation (shown full frame and 1:1 crop).

### Film Grain
![Core Film Grain Modes](docs/media/grain_modes_showcase.png)

![T-Grain and Print/Scan Grain Profiles](docs/media/grain_profiles_showcase.png)

![Medium Grain and Extra Strength Levels](docs/media/grain_levels_showcase.png)

![Animated Grain Boil](docs/media/grain_boil.gif)

![Fuji X-Trans Calibrated Grain Replica](docs/media/pr_fuji_xtrans_grain_replica.png)

![Novel Film Grain Engines: Poisson Boolean, Anisotropic Gabor, and Tri-Pack CMY](docs/media/pr_novel_grain_engines.png)

Includes **Fuji X-Trans (`FUJI-X`)** calibrated directly from Fujifilm X-T30 III Weak/Strong × Small/Large captures, plus three novel physically-inspired engines: **Poisson Boolean (`POISSON`)** overlapping silver-halide micro-crystals, **Anisotropic Gabor (`GABOR`)** directional tabular-crystal & film-gate texture, and **Tri-Pack CMY (`TRIPACK`)** multi-layer color-negative dye clouds (~5–11 ms live view). The final Studio `HALATION + GRAIN` page also includes a Grain Seed control to switch between animated **Boil** (default, matching film emulsion per-frame redevelopment) and a locked **Plate** grain field for repeatable stills or compositing.

### Film Halation, Black Pro-Mist & Anamorphic Flares
![Analog Film Halation Showcase](docs/media/halation_showcase.png)

Remjet-free highlight halation, neutral Black Pro-Mist highlight diffusion, and horizontal cinema anamorphic streak flares (blue and vintage gold).

![Halation Tuning and New Modes](docs/media/halation_tuning_showcase.png)

Adds a dedicated Studio `HALATION` page with gain, spread, threshold, tint/remjet and streak tuning, plus Ektachrome blue, vertical anamorphic and infrared-style halation modes.

### Modular Glitch Rack
![Circuit-Bend and Datamosh Glitch Showcase](docs/media/glitch_showcase.png)

| Glitch Rack — `[DIGITAL]` Tab | Glitch Rack — `[ANALOG]` Tab |
| :---: | :---: |
| ![Modular Glitch Rack Digital Tab](docs/media/glitch_rack_ui.png) | ![Modular Glitch Rack Analog Tab](docs/media/glitch_rack_analog_ui.png) |

22 stackable circuit-bend, datamosh, CRT, analog video-synth, and geometric warp effects (including diode wavefolding, Rutt/Etra scanline extrusion, camcorder feedback, iso-contours, 8×8 DCT crush, Trinitron phosphor masks, lens warp, liquid ripple, vortex twirl and kaleidoscope mirror) with 1-tap curated patches, live-view `DRIFT` auto-mutation, per-stage intensity sliders, and seed randomization.

![Glitch Rack Warp and Distortion Showcase](docs/media/warp_showcase.png)

The third `[WARP]` tab adds lens squeeze, liquid ripple, block vortex twirl and mirror-fold stages, plus the new `LENS BEND` and `KALEIDO` patches.

### Analog Lab

![Analog Lab showing VHS phase controls and the graded photo](docs/media/analog_lab.png)

Hold **DISP** or press **A** in the simulator. Shape the film response, try a worn tape deck, or mix lens flare with fixed sensor defects. Link effects to motion, light or the shutter, then shoot a 24- or 36-frame roll. [Try six starting looks](docs/ANALOG_LAB.md).

### Photographic Studio

Hold **DISP** twice to open [Studio](docs/STUDIO.md). Check a face with spot RGB, compare highlights on an RGB parade, then shape the grade with curves, selective color and split toning. Tap the picture to dodge or burn a small area.

### Experimental shooting

Compare six looks on the same scene and save two or three versions from one exposure. Mix a negative and paper, add clustered grain, or turn motion into colored trails with delayed channels. For a slower pace, limit the roll and wait until the last frame to review the sheet. [Try the shooting tools](docs/STUDIO.md#recipes-and-shooting).

### Live View vs. Final Captured Still
![In-Camera Live View vs Final Captured Still](docs/media/live_vs_capture_comparison.png)

Live preview while framing, paired with full-precision grading and grain on captured stills.

## Simulator Features
- **In-Camera Film Grading & Color Clone:** Import `.cube`, `.vlt`, or `.3dl` LUTs alongside 15 built-in recipes, point-and-shoot **`[CLN]` Color Clone**, dual-LUT A/B blending, Color Chrome Effect, and 5 custom slots (`C1`–`C5`) with live post-shot latency readout.
- **Analog Film & Optical Effects:** 11 film grain profiles — including a Fujifilm X-Trans calibrated **`FUJI-X`** replica, **`POISSON`** stochastic silver-halide micro-crystals, **`GABOR`** anisotropic directional grain, **`TRIPACK`** multi-layer CMY color-negative dye clouds, fine T-Grain, and coarse Print/Scan grain — across Small/Medium/Large grain sizes and Trace/Fine/Weak/Strong/Extra strengths with natural non-repeating tiling and selectable Boil/Plate grain motion, 9 highlight-optics presets with per-slot halation tuning (remjet-free halation, Black Pro-Mist diffusion, blue/gold/vertical anamorphic flares, Ektachrome blue and infrared), 4 film-door light leaks, a 1990s quartz-date LED stamp, and an optional spatial Neural Look engine (with drop-in SD `.nn` models).
- **22-Stage Modular Glitch Rack:** Stackable digital circuit-bend, CRT, analog video-synth, and geometric warp stages across `[DIGITAL]`, `[ANALOG]` and `[WARP]` tabs with 11 curated patches and live-view `DRIFT`.
- **Fast Camera UI & Street-Photo Aids:** Two-tab `[GRADE]` | `[FX & HUD]` editor, 1-button Exposure Triangle, L10-inspired Quick Menu, live histogram, battery/shots readout, electronic horizon level, edge-detect Focus Peaking, live Hyperfocal DOF bar (`20mm` default), touch AF reticle, highlight zebras, `[A|B]` split compare, and `Fn1`-hold fallback to stock Panasonic menus.
- **Desktop Film-Lab Simulator:** Interactive macOS simulator supporting `.ARW`/`.RW2`/`.DNG`/JPEG/PNG, loupe zoom, latency HUD, and SD recipe export.

## Technical Details

Recorded video currently passes through the stock encoder unchanged. The exported firmware hook is a passive observer; see the [video support audit](docs/VIDEO_SUPPORT.md) for the effect inventory and hardware prerequisites.
This project was developed with AI code assistance by a professional low-latency developer. Feature choice was human driven. While I am a professional developer, this is a hobby project so I did not focus on code readability, and instead aimed to achieve maintainability with Formal Methods and general modularization rather than close review of every line of implementation code.

- **Architecture:** Modular `#![no_std]` Rust workspace (`gm1-hal`, `gm1-lut`, `gm1-ui-core`, `gm1-ui-theme`, `gm1-firmware`) with zero dynamic heap allocation, linked into the DMC-GM1 ARMv7-A firmware code cave (`440 KiB`) with static `.bss` / `LUT_ARENA` scratch buffers and explicit `DCCMVAC` + `DSB` + `ISB` DMA cache maintenance.
- **Low Latency & High Framerate:** The 60 fps live-view target relies on decomposing 33³ LUTs into a hardware-ISP 1D shaper + 10³ residual (`ModeA_HybridIsp`, mean ΔE₀₀ < 1.5) for every slot mode; `ModeB` (`17³`/`33³`) and `ModeC` software tetrahedral grading are capture-only. Full-precision 33³ Q12 NEON tetrahedral interpolation (`ModeB_SoftwareNeon`), four-coprime anti-aliased tile-cached ARMv7 NEON grain (including `FujiXTrans` band-pass DoG kernels calibrated from X-T30 III differential RAW-conversion pairs, `PoissonBoolean` stochastic crystal disks, `AnisoGabor` directional wavelets, and `TripackCmy` multi-scale U/V dye layers at `4.2–9.8 insns/px`), dual-scale exponential IIR halation, and in-place glitch kernels run on capture. Commit-by-commit ARMv7-A instruction counts and latency estimates (profiled under Unicorn) are logged in [`notes/PERF_LOG.md`](notes/PERF_LOG.md) and auto-plotted below via [`tools/plot_perf_log.py`](tools/plot_perf_log.py):

![ARMv7-A performance history, including full HUD and focus peaking estimates against 60 fps and 30 fps frame targets](docs/media/perf_history.svg)
- **Correctness & Verification:** Enforced via a 6-layer CI gate (`./tools/ci.sh` + GitHub Actions): host color-science & 15 Playwright-style simulator E2E journeys, ARMv7-A Unicorn emulation + static RTOS stack-depth auditing, Miri UB checks, Lean 4 `bv_decide` proofs, a Z3 CEGIS superoptimizer + NEON caller-saved ABI register auditor, and Google `cargo-anneal` MIR verification across 27 production kernels (auto-plotted via [`tools/plot_verification_coverage.py`](tools/plot_verification_coverage.py)):

![Formal Methods & Testing Coverage](docs/media/verification_coverage.svg)

**CI runtime on main** tracks elapsed time from the first job starting to the last finishing. The [plot generator](tools/update_plots.sh) updates all three charts after CI succeeds on main. Blue shows individual runs and green shows the trailing five-run median. Only successful first attempts with all five required jobs count. Review [runtime history](notes/CI_RUNTIME.json) alongside coverage and test scope before treating a faster run as an improvement.

![GitHub Actions CI runtime on main](docs/media/ci_runtime.svg)

## Quickstart (macOS)
```sh
# 1. Run the interactive desktop simulator on a sample photo (JPEG, PNG, .ARW, or .RW2)
cargo run -p gm1-sim --release -- --image tests/testImage.jpeg

# 2. Run the full CI gate
./tools/ci.sh

# 3. Install the pre-commit hook (runs CI + logs ARMv7-A performance metrics)
./tools/install_hooks.sh
```

## Documentation
- [docs/lut-accuracy/README.md](docs/lut-accuracy/README.md) — `ModeA` (`0 ms`) vs `17³` L1-cache vs `33³` LUT error analysis & `AutoHybrid` rationale
- [docs/VERIFICATION_COVERAGE.md](docs/VERIFICATION_COVERAGE.md) — 3-layer coverage & formal verification blind-spot report
- [docs/DAY1_HOOK_MAP.md](docs/DAY1_HOOK_MAP.md) — GM1 address candidates and camera adapter contract
- [notes/PERF_LOG.md](notes/PERF_LOG.md) — Commit-indexed ARMv7-A instruction-count & latency log
- [AGENTS.md](AGENTS.md) — Architecture boundaries, CI stack, and workflow rules
- [notes/20261208.md](notes/20261208.md) — Archived initial design spec

## License
Licensed under the [PolyForm Noncommercial License 1.0.0](LICENSE) — free for personal, hobby, and non-commercial use; commercial use and resale are prohibited.
