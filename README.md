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

**Why the dual-pipeline split?** Running a full `33³` tetrahedral LUT (`88.2 insns/px`) + 3-layer `DYECLOUD` grain (`5.2 insns/px`) on every live-view frame would drop the GM1's ~250–400 MHz Cortex-A9 to ~4–10 fps. Instead, **`ModeC_DualPipeline`** decomposes the `33³` `.cube` into a **pure-integer 1D Shaper + 10³ Residual LUT (`ModeA_HybridIsp`, mean $\Delta E_{00} < 1.5$)** uploaded to the hardware ISP in `0.1–0.2 ms` alongside a fast `2.3 insns/px` 16-px NEON live grain preview (`~6.5–13.8 ms` total with HUD = smooth **60 fps** live view; even full 3-layer `DYECLOUD` grain now runs at `6.0–12.8 ms` / **> 60 fps**!). On shutter press, the pre-JPEG YUYV hook renders the final 16 MP still through **`ModeB_SoftwareNeon` (`33³` Q12 packed-stride branchless + fused 2-px NEON tetrahedral, $\pm 1$ LSB exact)** + full zero-tiling `HALIDE+` (`3.4 insns/px`) or 3-layer `DYECLOUD` (`5.2 insns/px`) grain (`~4.7–9.9 s` once per shot) for uncompromised final JPEG accuracy.

## Key Features
- **Zero-Allocation `#![no_std]` LUT Pipeline (`gm1-lut`):** Broad LUT parser supporting Adobe `.cube` (arbitrary `2³..=65³` 3D & `2..=4096` 1D), Panasonic `.vlt` (Lumix Lab Real Time LUT), and Autodesk `.3dl`, 12 curated built-in film recipes, `ModeA_HybridIsp` (pure integer Q16 1D shaper + 10³ residual, mean $\Delta E_{00} < 1.5$, **`1.84–3.92 ms`** full `33³` NEON rebake + solve, **`0.19–0.40 ms`** 10³ live slider tick), `ModeB_SoftwareNeon` (**`88.2 insns/px`** packed-stride branchless + fused 2-px NEON Q12 tetrahedral & RGB→YUYV within $\pm 1$ LSB, zero NEON→ARM stalls), `ModeC_DualPipeline`, Dual-LUT A/B blending, and mandatory `DCCMVAC` + `DSB` + `ISB` cache cleans.
- **Hardware NEON Fuji & Analog Film Grain (`gm1-lut`):** 5 selectable 16-pixel unrolled Q-register NEON algorithms with pre-doubled `GRAIN_CACHE` rows (zero per-scanline `memcpy`): `FastHashLuma`, `OrganicHalide`, `BlueNoiseDither` @ **`2.3 insns/px`** (`2.9–6.1 ms` LV, `132–278 ms` @ 16 MP); zero-tiling `HalideCoprime` `HALIDE+` @ **`3.4 insns/px`** (`4.1–8.6 ms` LV, `186–394 ms` @ 16 MP); and 3-layer `ColorDyeCloud` `DYECLOUD` @ **`5.2 insns/px`** (`6.0–12.8 ms` LV, `276–586 ms` @ 16 MP).
- **Decoupled UI & Theme (`gm1-ui-core`, `gm1-ui-theme`):** 1-button direct Exposure Triangle with analog EV meter, Lumix L10-inspired dual Quick Menu, touch-to-place AF focus point reticle, 95% IRE highlight zebras, touch-tap LUT editor sliders (`[RST]` reset + custom slot naming), in-camera `[A|B]` split-compare pill, 3-stage Clean Viewfinder (`Full`/`Minimal`/`Clean`), `C1`–`C5` 1-tap cycling (`STORM1_CFG.BIN`), data-driven `KeymapTable`, `Fn1`-hold `StockFallbackMode`, and **`3.65–7.74 ms`** full HUD rendering (`> 130 fps`).
- **Formal Verification & CEGIS Superoptimization (`formal/`, `tools/superopt/`):**
  - **Lean 4 `bv_decide` Proofs (`formal/Gm1Formal/`):** 13 machine-checked bit-vector theorems verifying bit-exact equivalence of the branchless 3-bit `select_tetrahedron_33` table, packed-stride 3-comparison tetrahedron sort, unconditional `33³` LUT memory safety (`base + 1123 ≤ 35936`), NEON tetrahedral & `bake_working_lut` parity, ARMv7 `USAT #12` `to_q12` equivalence, BT.601 YUV↔RGB tight bounds (which caught & eliminated a real `U/V = 256` pure-red/blue wraparound corner case), and NEON grain overflow-freedom + `Y ∈ {0, 255}` highlight/shadow cleanliness.
  - **Z3 CEGIS Superoptimizer & NEON ABI Auditor (`tools/superopt/cegis_arm.py`):** Synthesizes minimal-instruction ARMv7-A bit-vector sequences (`to_q12`, branchless `TET_OFFSETS_33`) and statically audits every `.fpu neon` inline `asm!` block across `gm1-lut` and `gm1-firmware` to guarantee zero callee-saved VFP/NEON register (`d8..d15` / `q4..q7`) clobbers.
  - **`cargo-anneal` MIR Verification (`formal/anneal/`):** `request.json`, `Spec.lean`, `Proof.lean`, and `Dockerfile` targeting `crates/gm1-lut/src/verified_kernels.rs` on native `x86_64-unknown-linux-gnu` (Apple Silicon Docker Rosetta 2 maps `/run/rosetta/rosetta`, which `cargo-anneal`'s strict `/proc/self/maps` integrity guard intentionally rejects; `.github/workflows/formal-verify.yml` runs Lean 4 + Z3 CEGIS on native `ubuntu-latest`).
- **Desktop Film-Lab Studio & ARMv7-A Emulation (`gm1-sim`, `tools/`):** Interactive macOS simulator (linear-light `.ARW`/`.RW2`/`.DNG` RAW & JPEG/PNG, live `N`/`P` photo switcher, `Z` 2× loupe zoom, `H` live GM1 latency HUD, `X` PNG export, `E` SD export), 13 Playwright-style headless E2E journeys, opt-in `--patch-hooks` Thumb-2 trampoline patcher, Day-1 `gm1_bringup.py` (`stage-sd --with-recipes` + `inspect-window`), `tools/lut_pack.py` external LUT batch validator, Ghidra 12+ extractor, Unicorn ARMv7-A profiler, and Panasonic v2 `GM1__V11.bin` packager.

## Workspace Layout
```text
crates/
├── gm1-hal/        # #![no_std] HAL traits (CacheControl, OSD, Exposure, Storage)
├── gm1-lut/        # #![no_std] .cube/.vlt/.3dl parser, ModeA/B/C LUT pipelines, 16-px NEON film grain
├── gm1-ui-core/    # #![no_std] headless UI state machine, KeymapTable, STORM1_CFG.BIN
├── gm1-ui-theme/   # #![no_std] embedded-graphics 720×480 MinimalHighContrastTheme
├── gm1-firmware/   # #![no_std] ARMv7-A C-ABI payload (linked to 0x002d2000 code cave)
└── gm1-sim/        # macOS interactive GUI simulator & headless E2E test harness
formal/
├── Gm1Formal/      # Lean 4.36 bv_decide proofs (Armv7Neon, Tetrahedron, GrainNeon, YuvRgb)
└── anneal/         # cargo-anneal MIR verification scaffold + linux/amd64 Dockerfile
tools/
├── ci.sh           # Full 6-layer CI gate (fmt, clippy, tests, ARMv7 build, Unicorn/Z3, Lean 4)
├── superopt/       # Z3 CEGIS ARMv7 superoptimizer & NEON ABI register auditor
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
