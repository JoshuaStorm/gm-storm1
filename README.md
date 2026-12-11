# GM-STORM1 (`gm-storm1`)

Custom `#![no_std]` Rust LUT engine, Fuji-style film grain simulator, and L10-inspired UI firmware for the **Panasonic Lumix DMC-GM1** (`GM1__V11.bin`), built on top of [`lumix-firmware-research`](https://github.com/flickering-star/lumix-firmware-research).

> **Status:** Pre-hardware development & verification complete (host color-science, Playwright-style simulator E2E, ARMv7-A Unicorn emulation, and Panasonic v2 container packaging). Physical-camera flashing tests are tracked in [`notes/`](notes/).
> **Warning:** Flashing camera firmware carries brick risk. Always capture a Service-USB backup and verify stock restore on a fully charged battery before flashing custom builds.

## Simulator Demo & Multi-Scene Film Grading Showcase

![GM-STORM1 Interactive UI Demo](docs/media/demo.gif)

*[Download / watch full-res 720×480 30 fps H.264 MP4 (22.6 s 3-scene RAW walkthrough: Matsumoto Castle, Narai-juku Street & Cedar Forest)](docs/media/demo.mp4)*

### In-Camera Grading Styles Across 3 Sony `.ARW` RAW Scenes (Natural → Warm Film → Bold Stylistic)
![In-Camera Grading Styles Showcase Grid](docs/media/styles_showcase_grid.png)

| Live View HUD (1-Button Exposure Triangle) | L10 Quick Menu (Mode 1 Split View) |
| :---: | :---: |
| ![Live View HUD](docs/media/hud_live_view.png) | ![L10 Quick Menu](docs/media/qmenu_l10.png) |

| In-Camera LUT Editor (`KODAK_GOLD_200` + `DYECLOUD`) | Before / After Split-Screen Compare |
| :---: | :---: |
| ![LUT Editor](docs/media/lut_editor.png) | ![Before / After Split Compare](docs/media/split_compare.png) |

### All 12 Curated Built-In Film Recipes
![12 Curated Film Recipes](docs/media/recipes_12_sheet.png)

### All 5 Film Grain Modes (Full Frame + 2× Crop & ARMv7-A Throughput)
![All 5 Film Grain Modes](docs/media/grain_modes_showcase.png)

### In-Camera Live View vs. Final Captured Still (`ModeC_DualPipeline`)
![In-Camera Live View vs Final Captured Still](docs/media/live_vs_capture_comparison.png)

**Why the dual-pipeline split?** Running a full `33³` tetrahedral LUT (`101.7 insns/px`) + 3-layer `DYECLOUD` grain (`15.7 insns/px`) on every live-view frame would drop the GM1's ~250–400 MHz Cortex-A9 to ~4–8 fps. Instead, **`ModeC_DualPipeline`** decomposes the `33³` `.cube` into a **pure-integer 1D Shaper + 10³ Residual LUT (`ModeA_HybridIsp`, mean $\Delta E_{00} < 1.5$)** uploaded to the hardware ISP in `0.1–0.2 ms` alongside a fast `4.8 insns/px` NEON live grain preview (`~9–20 ms` total with HUD = smooth **60 fps** live view). On shutter press, the pre-JPEG YUYV hook renders the final 16 MP still through **`ModeB_SoftwareNeon` (`33³` Q12 NEON tetrahedral, $\pm 1$ LSB exact)** + full zero-tiling `HALIDE+` or 3-layer `DYECLOUD` grain (`~5.5–12.5 s` once per shot) for uncompromised final JPEG accuracy.

## Key Features
- **Zero-Allocation `#![no_std]` LUT Pipeline (`gm1-lut`):** Broad LUT parser supporting Adobe `.cube` (arbitrary `2³..=65³` 3D & `2..=4096` 1D), Panasonic `.vlt` (Lumix Lab Real Time LUT), and Autodesk `.3dl`, 12 curated built-in film recipes, `ModeA_HybridIsp` (pure integer Q16 1D shaper + 10³ residual, mean $\Delta E_{00} < 1.5$, `6.2–13.2 ms` rebake), `ModeB_SoftwareNeon` (`101.7 insns/px` NEON Q12 tetrahedral within $\pm 1$ LSB), `ModeC_DualPipeline`, Dual-LUT A/B blending, and mandatory `DCCMVAC` + `DSB` + `ISB` cache cleans.
- **Hardware NEON Fuji & Analog Film Grain (`gm1-lut`):** 5 selectable algorithms (`FastHashLuma`, `OrganicHalide`, `BlueNoiseDither` @ `4.8 insns/px` / `5.6–11.8 ms` live view; plus high-accuracy zero-tiling `HalideCoprime` `HALIDE+` @ `9.2 insns/px` and 3-layer `ColorDyeCloud` `DYECLOUD` @ `15.7 insns/px`) with static `LUT_ARENA` tile caching (`0` per-frame setup overhead).
- **Decoupled UI & Theme (`gm1-ui-core`, `gm1-ui-theme`):** 1-button direct Exposure Triangle with analog EV meter, Lumix L10-inspired dual Quick Menu, touch-tap LUT editor sliders, in-camera `[A|B]` split-compare pill, 3-stage Clean Viewfinder (`Full`/`Minimal`/`Clean`), `C1`–`C5` 1-tap cycling (`STORM1_CFG.BIN`), data-driven `KeymapTable`, `Fn1`-hold `StockFallbackMode`, and `3.6–7.7 ms` full HUD rendering (`> 130 fps`).
- **Desktop Film-Lab Studio & ARMv7-A Emulation (`gm1-sim`, `tools/`):** Interactive macOS simulator (linear-light `.ARW`/`.RW2`/`.DNG` RAW & JPEG/PNG, live `N`/`P` photo switcher, `Z` 2× loupe zoom, `H` live GM1 latency HUD, `X` PNG export, `E` SD export), 12 Playwright-style headless E2E journeys (including multi-slot `C1`–`C5` disk cold-boot & corrupt-SD recovery), opt-in `--patch-hooks` Thumb-2 trampoline patcher, Day-1 `gm1_bringup.py` (`stage-sd --with-recipes` + `inspect-window`), Ghidra 12+ extractor, Unicorn ARMv7-A profiler, and Panasonic v2 `GM1__V11.bin` packager.

## Workspace Layout
```text
crates/
├── gm1-hal/        # #![no_std] HAL traits (CacheControl, OSD, Exposure, Storage)
├── gm1-lut/        # #![no_std] .cube parser, ModeA/B/C LUT pipelines, film grain
├── gm1-ui-core/    # #![no_std] headless UI state machine, KeymapTable, STORM1_CFG.BIN
├── gm1-ui-theme/   # #![no_std] embedded-graphics 720×480 MinimalHighContrastTheme
├── gm1-firmware/   # #![no_std] ARMv7-A C-ABI payload (linked to 0x002d2000 code cave)
└── gm1-sim/        # macOS interactive GUI simulator & headless E2E test harness
tools/
├── ci.sh           # Full 5-layer CI gate (fmt, clippy, tests, ARMv7 build, Unicorn)
├── ghidra/         # Ghidra 12+ headless ARMv7-A symbol & C decompiler extractor
├── patcher/        # Panasonic v2 GM1__V11.bin packager & CRC32/SHA-256 verifier
└── perf_bench.py   # Unicorn ARMv7-A instruction-count & GM1 latency profiler
```

## Quickstart (macOS)
```sh
# 1. Run the interactive desktop Recipe Studio on a sample photo (JPEG, PNG, or .RW2)
cargo run -p gm1-sim --release -- --image tests/testImage.jpeg

#    Load a custom .cube LUT and export SD-ready STORM1_CFG.BIN + baked .cube files:
cargo run -p gm1-sim --release -- --image tests/testImage.jpeg --load-cube my_film.cube --export-sd build/sd_export --headless

# 2. Run the full CI gate (fmt, clippy, unit/E2E tests, ARMv7-A NEON build, Unicorn, patcher)
./tools/ci.sh

# 3. Install the pre-commit hook (runs CI + appends ARMv7-A perf metrics to notes/PERF_LOG.md)
./tools/install_hooks.sh
```

## Documentation
- [SPEC.md](SPEC.md) — Full engineering specification & verification checklist
- [AGENTS.md](AGENTS.md) — Architecture boundaries, testing stack, and cleanup workflow
- [docs/DAY1_HOOK_MAP.md](docs/DAY1_HOOK_MAP.md) — Confirmed GM1 SDRAM windows, Thumb-2 hook sites & Day-1 bring-up checklist
- [notes/PERF_LOG.md](notes/PERF_LOG.md) — Append-only ARMv7-A instruction-count & latency log
