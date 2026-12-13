# GM-STORM1 (`gm-storm1`)

Custom firmware for the **Panasonic Lumix DMC-GM1** (`GM1__V11.bin`) adding real-time in-camera film LUTs, analog film grain & halation, a modular circuit-bend/datamosh Glitch Rack, and a modern L10-inspired UI — built on [`lumix-firmware-research`](https://github.com/flickering-star/lumix-firmware-research).

> **Status:** Pre-hardware development & verification complete. Hardware bring-up checklists are tracked in [`notes/`](notes/).
> **Warning:** Flashing camera firmware carries brick risk. Always capture a Service-USB backup and verify stock restore on a fully charged battery before flashing custom builds.

## Simulator Demo & Film Grading Showcase

![GM-STORM1 Interactive UI Demo](docs/media/demo.gif)

*[Full-res 720×480 30 fps MP4 (3-scene RAW walkthrough)](docs/media/demo.mp4)*

### In-Camera Grading Styles Across 3 Sony `.ARW` RAW Scenes
![In-Camera Grading Styles Showcase Grid](docs/media/styles_showcase_grid.png)

| Live View HUD (Exposure Triangle + 20mm Hyperfocal Bar) | L10 Quick Menu (Split View) |
| :---: | :---: |
| ![Live View HUD](docs/media/hud_live_view.png) | ![L10 Quick Menu](docs/media/qmenu_l10.png) |

| LUT Editor — `[GRADE]` Tab | LUT Editor — `[FX & HUD]` Tab |
| :---: | :---: |
| ![LUT Editor Grade Tab](docs/media/lut_editor.png) | ![LUT Editor FX and HUD Tab](docs/media/lut_editor_fx_tab.png) |

### Before / After Split-Screen Compare
![Before / After Split Compare](docs/media/split_compare.png)

### Built-In Film Recipes (15 Presets Including 2003 CCD, 1984 Mac 1-Bit & 1998 Game Boy Camera)
![12 Curated Film Recipes](docs/media/recipes_12_sheet.png)

### Retro CCD, Color Chrome, Analog Light Leaks & Quartz Date Stamp (Full Frame + 1:1 Full-Res Crop)
![Analog FX Showcase](docs/media/analog_fx_showcase.png)

Early-2000s CCD digicam look (`DIGICAM_2003`), Fuji-style **Color Chrome Effect** (`0 ms` shot latency), organic film-door **Analog Light Leaks** (`LEFT WARM`, `RIGHT AMBER`, `DUAL EDGE`, and `RANDOM` per-shot mode), and a 1990s **Quartz-Date LED Stamp** (`'26 12 12`, `2026.12.12`, or `12 12 21:10`) with glowing red-orange film-emulsion halation.

### All 5 Film Grain Modes (Full Frame + 1:1 Full-Res Crop)
![All 5 Film Grain Modes](docs/media/grain_modes_showcase.png)

### Analog Film Halation (`OFF` / `SUBTLE` / `CINE800T` / `STRONG`, Full Frame + 1:1 Full-Res Crop)
![Analog Film Halation Showcase](docs/media/halation_showcase.png)

Remjet-free highlight bloom selectable directly in the LUT Editor — from subtle Portra/Vision3 edge warmth to dramatic CineStill 800T red-orange glow around bright speculars.

### 12-Stage Modular Glitch Rack & Circuit-Bend Suite (Full-Res Showcase)
![Circuit-Bend and Datamosh Glitch Showcase](docs/media/glitch_showcase.png)

| Glitch Rack — `[DIGITAL]` Tab (`PATCH: BENT CMOS` + `DRIFT ON`) | Glitch Rack — `[ANALOG]` Tab (`PATCH: VHS DRIFT`) |
| :---: | :---: |
| ![Modular Glitch Rack Digital Tab](docs/media/glitch_rack_ui.png) | ![Modular Glitch Rack Analog Tab](docs/media/glitch_rack_analog_ui.png) |

A dedicated two-tab **12-stage** circuit-bend & video-synth rack (`PIXEL SORT`, `BLOCK MOSH`, `SYNC TEAR`, `STAIR ECHO`, `BIT BEND`, `PIN MATRIX` + `CHROMA BEND`, `RGB SPLIT`, `BAYER SLIP`, `NTSC / VHS`, `V-HOLD ROLL`, `WAVE FOLD`) with 1-tap curated patches (`BENT CMOS`, `VHS DRIFT`, `LIQUID SYNTH`, `CYBER MELT`, `BROKEN CRT`), live-view `DRIFT` auto-mutation, independent `0–100%` sliders, and one-tap seed randomization.

### Live View vs. Final Captured Still
![In-Camera Live View vs Final Captured Still](docs/media/live_vs_capture_comparison.png)

Smooth 60 fps live view while framing, paired with full-precision grading and grain on every captured still.

## Key Features
- **In-Camera Film Grading & Live `COLOR CLONE`:** Import `.cube`, `.vlt`, or `.3dl` LUTs alongside 15 built-in film & retro recipes (including `DIGICAM_2003`, `MAC_1984_1BIT` Atkinson 1-bit, and `GAMEBOY_1998`), live **`[CLN]` Color Clone** (point at any scene/photo to synthesize a `0 ms` `.cube` LUT on-camera), dual-LUT A/B blending, `0 ms` **Color Chrome Effect**, live post-shot latency readout, and full tone/color sliders saved across 5 custom slots (`C1`–`C5`).
- **Analog Film Grain, Halation, Light Leaks, Quartz Date Stamp & Spatial Neural Looks:** 5 selectable film grain textures, 4 remjet-free analog halation presets, 4 organic film-door light leak modes, a 1990s **Quartz-Date LED Stamp** (`'90s QUARTZ`, `FULL DATE`, `DATE+TIME`) with red-orange film halation, and an optional spatial **Neural Look** engine (`GOLDEN HR`, `CINEMA`, `NOIR`, `CLONED NN`, plus drop-in SD `.nn` models).
- **12-Stage Modular Glitch Rack:** 12 stackable hardware circuit-bend, datamosh, and analog video-synth effects across `[DIGITAL]` and `[ANALOG]` tabs with 1-tap curated patches, live-view `DRIFT` auto-mutation, per-stage `0–100%` sliders, and instant pattern rerolling.
- **Fast Camera UI & Street-Photo Aids:** Two-tab `[GRADE]` | `[FX & HUD]` editor, 1-button Exposure Triangle, L10-inspired Quick Menu, edge-detect **Focus Peaking** (`CYAN`/`AMBER`/`RED`), live **Hyperfocal / Zone-Focus DOF bar** (default `20mm` pancake lens), touch-to-place AF reticle, 95% IRE highlight zebras, live `[A|B]` split compare, and instant `Fn1`-hold fallback to stock Panasonic menus.
- **Desktop Film-Lab Simulator:** Interactive macOS simulator supporting `.ARW`/`.RW2`/`.DNG`/JPEG/PNG, loupe zoom, latency HUD, and SD card recipe export.

## Technical Details
This project was developed with AI code assistance by a professional low-latency developer. Feature choice was human driven. While I am a professional developer, this is a hobby project so I did not focus on code readability, and instead aimed to achieve maintainability with Formal Methods and general modularization rather than close review of every line of implementation code.

- **Architecture:** Modular `#![no_std]` Rust workspace (`gm1-hal`, `gm1-lut`, `gm1-ui-core`, `gm1-ui-theme`, `gm1-firmware`) with zero dynamic heap allocation, linked into the DMC-GM1 ARMv7-A firmware code cave (`440 KiB`) with static `.bss` / `LUT_ARENA` scratch buffers and explicit `DCCMVAC` + `DSB` + `ISB` DMA cache maintenance.
- **Low Latency & High Framerate:** 60 fps live view is achieved by decomposing 33³ LUTs into a hardware-ISP 1D shaper + 10³ residual (`ModeA_HybridIsp`, mean ΔE₀₀ < 1.5), while full-precision 33³ Q12 NEON tetrahedral interpolation (`ModeB_SoftwareNeon`), tile-cached ARMv7 NEON grain, dual-scale exponential IIR halation, and in-place glitch kernels run on capture. Commit-by-commit ARMv7-A instruction counts and latency estimates (profiled under Unicorn) are logged in [`notes/PERF_LOG.md`](notes/PERF_LOG.md).
- **Correctness & Verification:** Enforced via a 6-layer CI gate (`./tools/ci.sh` + GitHub Actions): host color-science & 14 Playwright-style simulator E2E journeys, ARMv7-A Unicorn emulation + static RTOS stack-depth auditing, Miri UB checks, Lean 4 `bv_decide` proofs, a Z3 CEGIS superoptimizer + NEON caller-saved ABI register auditor, and Google `cargo-anneal` MIR verification across 24 production kernels.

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
- [docs/DAY1_HOOK_MAP.md](docs/DAY1_HOOK_MAP.md) — Confirmed GM1 SDRAM windows, hook sites & Day-1 bring-up checklist
- [notes/PERF_LOG.md](notes/PERF_LOG.md) — Commit-indexed ARMv7-A instruction-count & latency log
- [AGENTS.md](AGENTS.md) — Architecture boundaries, CI stack, and workflow rules
- [notes/20261208.md](notes/20261208.md) — Archived initial design spec

## License
Licensed under the [PolyForm Noncommercial License 1.0.0](LICENSE) — free for personal, hobby, and non-commercial use; commercial use and resale are prohibited.
