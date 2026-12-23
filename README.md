# GM-STORM1 (`gm-storm1`)

Custom firmware for the **Panasonic Lumix DMC-GM1** (`GM1__V11.bin`) adding real-time in-camera film LUTs, analog film effects, a modular circuit-bend Glitch Rack, and a fast L10-inspired UI — built on [`lumix-firmware-research`](https://github.com/flickering-star/lumix-firmware-research).

> **Status:** Simulator and ARM prototype. Camera integration, physical recovery and on-device measurements remain unverified. See [bring-up and recovery](docs/BRINGUP.md).
> **Warning:** Do not flash current builds. Service-USB program captures alone cannot restore a bricked camera.

## Simulator Demo & Visual Showcase

![GM-STORM1 Interactive UI Demo](docs/media/demo.gif)

*[1080×640 30 fps MP4 walkthrough with highlighted GM1 controls](docs/media/demo.mp4)*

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

Includes calibrated **Fuji X-Trans (`FUJI-X`)** grain, plus **Poisson Boolean**, **Anisotropic Gabor**, and **Tri-Pack CMY** engines (~5–11 ms live view). The Studio `HALATION + GRAIN` page switches Grain Seed between animated **Boil** and locked **Plate** grain.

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

22 stackable circuit-bend, CRT, analog video-synth, and warp effects (wavefolding, Rutt/Etra extrusion, CRT feedback, DCT crush, Trinitron mask, lens warp, ripple, twirl, mirror) with curated patches, live-view `DRIFT`, per-stage sliders, and seed randomization.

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
- **Analog Film & Optical Effects:** 11 film grain profiles (including calibrated **`FUJI-X`**, **`POISSON`**, **`GABOR`**, and **`TRIPACK`**) across three sizes and five strengths with Boil/Plate motion; 9 highlight-optics presets with per-slot halation tuning, 4 light leaks, quartz-date LED stamp, and optional `.nn` Neural Look models.
- **22-Stage Modular Glitch Rack:** Stackable digital circuit-bend, CRT, analog video-synth, and geometric warp stages across `[DIGITAL]`, `[ANALOG]` and `[WARP]` tabs with 11 curated patches and live-view `DRIFT`.
- **Fast Camera UI & Street-Photo Aids:** Two-tab `[GRADE]` | `[FX & HUD]` editor, 1-button Exposure Triangle, L10-inspired Quick Menu, live histogram, battery/shots readout, electronic horizon level, edge-detect Focus Peaking, live Hyperfocal DOF bar (`20mm` default), touch AF reticle, highlight zebras, `[A|B]` split compare, and `Fn1`-hold fallback to stock Panasonic menus.
- **Desktop Film-Lab Simulator:** Interactive macOS simulator supporting `.ARW`/`.RW2`/`.DNG`/JPEG/PNG, loupe zoom, latency HUD, and SD recipe export.

## Technical Details

Recorded video passes through the stock encoder unchanged; see the [video support audit](docs/VIDEO_SUPPORT.md). Developed with AI code assistance; maintainability relies on formal methods and modular boundaries.

- **Architecture:** Modular `#![no_std]` Rust workspace with zero dynamic heap allocation, linked into the DMC-GM1 ARMv7-A firmware code cave (`440 KiB`) with static `.bss`/`LUT_ARENA` scratch and explicit `DCCMVAC`/`DSB`/`ISB` cache maintenance.
- **Latency & Capture:** Live preview uses the hardware-ISP `ModeA` 1D shaper + 10³ residual (`mean ΔE₀₀ < 1.5`) for every mode at 60 fps; full 33³ Q12 NEON grading (`ModeB`/`ModeC`), NEON grain, halation, and glitch run on capture. See [`notes/PERF_LOG.md`](notes/PERF_LOG.md).
- **Verification:** Six-layer `./tools/ci.sh` + GitHub Actions gate covering host color science and simulator E2E, ARMv7-A Unicorn emulation and stack audit, Miri, Lean 4 proofs, Z3/NEON ABI audit, and Anneal MIR verification across 52 kernels. See [VERIFICATION_COVERAGE.md](docs/VERIFICATION_COVERAGE.md).

![ARMv7-A performance history](docs/media/perf_history.svg)
![Verification coverage](docs/media/verification_coverage.svg)
![CI runtime](docs/media/ci_runtime.svg)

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
