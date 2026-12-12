# GM-STORM1 (`gm-storm1`)

Custom `#![no_std]` Rust LUT engine, Fuji-style film grain simulator, and L10-inspired UI firmware for the **Panasonic Lumix DMC-GM1** (`GM1__V11.bin`), built on [`lumix-firmware-research`](https://github.com/flickering-star/lumix-firmware-research).

> **Status:** Pre-hardware development & verification complete (color-science tests, simulator E2E, ARMv7-A Unicorn emulation, Lean 4 / Z3 proofs, and Panasonic v2 container packaging). Hardware bring-up checklists are tracked in [`notes/`](notes/).
> **Warning:** Flashing camera firmware carries brick risk. Always capture a Service-USB backup and verify stock restore on a fully charged battery before flashing custom builds.

## Simulator Demo & Film Grading Showcase

![GM-STORM1 Interactive UI Demo](docs/media/demo.gif)

*[Full-res 720×480 30 fps MP4 (3-scene RAW walkthrough)](docs/media/demo.mp4)*

### In-Camera Grading Styles Across 3 Sony `.ARW` RAW Scenes
![In-Camera Grading Styles Showcase Grid](docs/media/styles_showcase_grid.png)

| Live View HUD (1-Button Exposure Triangle) | L10 Quick Menu (Mode 1 Split View) |
| :---: | :---: |
| ![Live View HUD](docs/media/hud_live_view.png) | ![L10 Quick Menu](docs/media/qmenu_l10.png) |

| In-Camera LUT Editor (`KODAK_GOLD_200` + `DYECLOUD`) | Before / After Split-Screen Compare |
| :---: | :---: |
| ![LUT Editor](docs/media/lut_editor.png) | ![Before / After Split Compare](docs/media/split_compare.png) |

### All 12 Curated Built-In Film Recipes
![12 Curated Film Recipes](docs/media/recipes_12_sheet.png)

### All 5 Film Grain Modes (Full Frame + 1:1 Full-Res Crop)
![All 5 Film Grain Modes](docs/media/grain_modes_showcase.png)

### Analog Film Halation (`OFF` / `SUBTLE` / `CINE800T` / `STRONG`, Full Frame + 1:1 Full-Res Crop)
![Analog Film Halation Showcase](docs/media/halation_showcase.png)

Selectable in the LUT Editor (`HALATION`): **Option 2** runs a zero-allocation dual-scale exponential IIR scatter filter directly on the in-camera YUYV buffer (`.bss` scratch, 0 B stack), while **Option 3** injects additive red-orange optical scatter in linear RAW light *before* the filmic sRGB OETF and 3D LUT so bright speculars bloom authentically around dark edges.

### Modular Glitch Rack (`CHROMA BEND` / `BIT BEND` / `SYNC TEAR` / `PIXEL SORT` / `BLOCK MOSH` + Multi-Layer Stacking, Full Frame + 1:1 Full-Res Crop)
![Circuit-Bend and Datamosh Glitch Showcase](docs/media/glitch_showcase.png)

![Modular Glitch Rack Sub-Screen](docs/media/glitch_rack_ui.png)

Press `SET` on `GLITCH RACK` in the LUT Editor to open the dedicated 5-stage modular rack (`SORT -> MOSH -> TEAR -> BIT -> CHRM`) with independent per-layer ON/OFF toggles, `0–100%` intensity sliders, and one-tap `[REROLL SEED]` randomization — zero-allocation `#![no_std]` on both `YUYV` and full-res stills.

### In-Camera Live View vs. Final Captured Still (`ModeC_DualPipeline`)
![In-Camera Live View vs Final Captured Still](docs/media/live_vs_capture_comparison.png)

**Why the dual-pipeline split?** Running a full `33³` software tetrahedral LUT on every live-view frame would starve the GM1's Cortex-A9. Instead, **`ModeC_DualPipeline`** decomposes the `.cube` into a hardware-ISP 1D Shaper + 10³ Residual LUT (`ModeA_HybridIsp`, mean $\Delta E_{00} < 1.5$) for smooth 60 fps live view alongside NEON film grain, then runs exact `33³` Q12 NEON tetrahedral interpolation (`ModeB_SoftwareNeon`) once per shot on the pre-JPEG YUYV buffer.

## Key Features
- **Zero-Allocation `#![no_std]` LUT Engine (`gm1-lut`):** Supports `.cube` (1D & 3D), Panasonic `.vlt`, and `.3dl`, 12 built-in film recipes, `ModeA_HybridIsp`, `ModeB_SoftwareNeon`, `ModeC_DualPipeline`, Dual-LUT A/B blending, and `DCCMVAC` + `DSB` + `ISB` DMA cache cleans.
- **ARMv7-A NEON Film Grain, Halation & Circuit-Bend Glitch (`gm1-lut`):** 5 selectable grain modes (`FastHashLuma`, `OrganicHalide`, `BlueNoiseDither`, zero-tiling coprime `HalideCoprime`, and 3-layer `ColorDyeCloud`), selectable remjet-free analog halation (`Off`, `Subtle`, `Cine800T`, `Strong`), and 5 zero-allocation circuit-bend/datamosh modes (`ChromaBend`, `BitBend`, `SyncTear`, `PixelSort`, `BlockMosh`) with `0–100%` intensity control.
- **Decoupled Camera UI (`gm1-ui-core`, `gm1-ui-theme`):** Selectable `StormTwilight` (default) & `ClassicHighContrast` palettes, 1-button Exposure Triangle, L10-inspired Quick Menu, touch-to-place AF reticle, 95% IRE highlight zebras, in-camera LUT editor (`[A|B]` split compare, `[RST]` reset, custom slot names, `C1`–`C5` persistence in `STORM1_CFG.BIN`), data-driven `KeymapTable`, and `Fn1`-hold `StockFallbackMode`.
- **Formal-Methods-Backed Superoptimization (`formal/`, `tools/superopt/`):** Aggressive ARMv7-A NEON and branchless bit-twiddling optimizations are paired with machine-checked Lean 4 `bv_decide` proofs, a Z3 CEGIS superoptimizer + caller-saved NEON ABI register auditor, and a `cargo-anneal` MIR verification scaffold (native `x86_64-unknown-linux-gnu`). Commit-by-commit ARMv7-A instruction counts and latency estimates are tracked in [`notes/PERF_LOG.md`](notes/PERF_LOG.md).
- **Desktop Film-Lab Simulator & Bring-Up Tooling (`gm1-sim`, `tools/`):** Interactive macOS simulator (`.ARW`/`.RW2`/`.DNG`/JPEG/PNG, loupe zoom, latency HUD, SD export), 13 headless Playwright-style E2E journeys, Unicorn ARMv7-A profiler, Ghidra 12+ extractor, Day-1 `gm1_bringup.py`, and Panasonic v2 `GM1__V11.bin` packager.

## Workspace Layout
```text
crates/
├── gm1-hal/        # #![no_std] HAL traits (CacheControl, OSD, Exposure, Storage)
├── gm1-lut/        # #![no_std] LUT parsers, ModeA/B/C pipelines, NEON film grain
├── gm1-ui-core/    # #![no_std] headless UI state machine, KeymapTable, STORM1_CFG.BIN
├── gm1-ui-theme/   # #![no_std] embedded-graphics 720×480 MinimalHighContrastTheme
├── gm1-firmware/   # #![no_std] ARMv7-A C-ABI payload (linked to 0x002d2000 code cave)
└── gm1-sim/        # macOS interactive GUI simulator & headless E2E harness
formal/
├── Gm1Formal/      # Lean 4 bv_decide bit-vector proofs
└── anneal/         # cargo-anneal MIR verification request & Dockerfile (x86_64 Linux)
tools/
├── ci.sh           # Full 6-layer CI gate (fmt, clippy, tests, ARMv7 build, Unicorn/Z3, Lean 4)
├── superopt/       # Z3 CEGIS ARMv7 superoptimizer & NEON ABI auditor
├── ghidra/         # Ghidra 12+ headless ARMv7-A extractor
├── patcher/        # Panasonic v2 GM1__V11.bin packager & CRC32/SHA-256 verifier
└── perf_bench.py   # Unicorn ARMv7-A instruction-count & latency profiler
```

## Quickstart (macOS)
```sh
# 1. Run the interactive desktop simulator on a sample photo (JPEG, PNG, .ARW, or .RW2)
cargo run -p gm1-sim --release -- --image tests/testImage.jpeg

# 2. Run the full 6-layer CI gate
./tools/ci.sh

# 3. Install the pre-commit hook (runs CI + appends ARMv7-A metrics to notes/PERF_LOG.md)
./tools/install_hooks.sh
```

## Documentation
- [docs/VERIFICATION_COVERAGE.md](docs/VERIFICATION_COVERAGE.md) — 3-layer coverage (LLVM line/path, Unicorn ARMv7-A, Anneal/Lean4/Z3 formal matrix)
- [docs/DAY1_HOOK_MAP.md](docs/DAY1_HOOK_MAP.md) — Confirmed GM1 SDRAM windows, hook sites & Day-1 bring-up checklist
- [notes/PERF_LOG.md](notes/PERF_LOG.md) — Commit-indexed ARMv7-A instruction-count & latency log
- [AGENTS.md](AGENTS.md) — Architecture boundaries, CI stack, and workflow rules
- [notes/20261208.md](notes/20261208.md) — Archived initial design spec
