# GM-STORM1 (`gm-storm1`)

Custom `#![no_std]` Rust LUT engine, Fuji-style film grain simulator, and L10-inspired UI firmware for the **Panasonic Lumix DMC-GM1** (`GM1__V11.bin`), built on top of [`lumix-firmware-research`](https://github.com/flickering-star/lumix-firmware-research).

> **Status:** Pre-hardware development & verification complete (host color-science, Playwright-style simulator E2E, ARMv7-A Unicorn emulation, and Panasonic v2 container packaging). Physical-camera flashing tests are tracked in [`notes/`](notes/).
> **Warning:** Flashing camera firmware carries brick risk. Always capture a Service-USB backup and verify stock restore on a fully charged battery before flashing custom builds.

## Simulator Demo & UI Previews

![GM-STORM1 Interactive UI Demo](docs/media/demo.gif)

*[Download / watch full-res 720×480 30 fps H.264 MP4 (30.5 s extended walkthrough)](docs/media/demo.mp4)*

| Live View HUD (1-Button Exposure Triangle) | L10 Quick Menu (Mode 1 Split View) |
| :---: | :---: |
| ![Live View HUD](docs/media/hud_live_view.png) | ![L10 Quick Menu](docs/media/qmenu_l10.png) |

| In-Camera LUT Editor (Visual Sliders + Fuji Grain) | Before / After Split-Screen Compare |
| :---: | :---: |
| ![LUT Editor](docs/media/lut_editor.png) | ![Before / After Split Compare](docs/media/split_compare.png) |

## Key Features
- **Zero-Allocation `#![no_std]` LUT Pipeline (`gm1-lut`):** Strict `.cube` (`17³`/`33³`/`65³`) parser & serializer, `ModeA_HybridIsp` (1D shaper + 10³ residual, mean $\Delta E_{00} < 1.5$), `ModeB_SoftwareNeon` (Q12 tetrahedral within $\pm 1$ LSB), `ModeC_DualPipeline`, Dual-LUT A/B blending, and mandatory ARMv7 `DCCMVAC` + `DSB` + `ISB` cache cleans.
- **Fuji-Style Film Grain (`gm1-lut`):** `FastHashLuma`, `OrganicHalide`, and `BlueNoiseDither` algorithms with `Weak`/`Strong` strength and `Small`/`Large` particle sizes.
- **Decoupled UI & Theme (`gm1-ui-core`, `gm1-ui-theme`):** 1-button direct Exposure Triangle (ISO / Aperture / EV Comp), Lumix L10-inspired dual Quick Menu (`Mode 1` split view, `Mode 2` top bar), `C1`–`C5` persistence (`STORM1_CFG.BIN`), data-driven `KeymapTable`, and `Fn1`-hold `StockFallbackMode`.
- **Desktop Simulator & ARMv7-A Emulation (`gm1-sim`, `tools/`):** Interactive macOS simulator (JPEG/PNG/`.RW2` RAW), Playwright-style headless E2E journeys, Ghidra 12+ headless extractor, Unicorn ARMv7-A profiler, and Panasonic v2 `GM1__V11.bin` packager.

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
