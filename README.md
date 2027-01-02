# GM-STORM1 (`gm-storm1`)

Custom firmware for the **Panasonic Lumix DMC-GM1** (`GM1__V11.bin`) adding real-time in-camera film LUTs, analog film effects, a modular circuit-bend Glitch Rack, and a fast camera UI — built on [`lumix-firmware-research`](https://github.com/flickering-star/lumix-firmware-research).

> **Status: FLASHED but VERY BUGGY -** Actively iterating on a flashed camera. We have confirmed we can successfully flash and recover on physical hardware, and are actively debugging and fixing gaps where software emulation did not match real hardware. See [`notes/`](notes/) (`notes/<date>.md`) for dated progress logs (beware: unedited AI-written prose).
> **Warning — Flash AT YOUR OWN RISK:** Custom camera firmware can brick hardware. Always keep a verified stock `GM1.upd` recovery file on the SD card root and read [bring-up and recovery](docs/BRINGUP.md) before flashing.

## Simulator Demo & Visual Showcase

![GM-STORM1 Interactive UI Demo](docs/media/demo.gif)

*[1080×640 30 fps MP4 walkthrough with highlighted GM1 controls](docs/media/demo.mp4)*

### In-Camera Grading Styles
![In-Camera Grading Styles Showcase Grid](docs/media/styles_showcase_grid.png)

| Live View HUD (Exposure Controls + Hyperfocal Bar) | Quick Menu |
| :---: | :---: |
| ![Live View HUD](docs/media/hud_live_view.png) | ![Quick Menu](docs/media/quick_menu.png) |

| LUT Editor — `[GRADE]` Tab | LUT Editor — `[FX & HUD]` Tab |
| :---: | :---: |
| ![LUT Editor Grade Tab](docs/media/lut_editor.png) | ![LUT Editor FX and HUD Tab](docs/media/lut_editor_fx_tab.png) |

### Before / After Split-Screen Compare
![Before / After Split Compare](docs/media/split_compare.png)

### Built-In Film & Retro Recipes
![Built-In Film Recipes](docs/media/recipes_12_sheet.png)

### Analog FX & Retro Looks
![Analog FX Showcase](docs/media/analog_fx_showcase.png)

### Film Grain
![Core Film Grain Modes](docs/media/grain_modes_showcase.png)

![T-Grain and Print/Scan Grain Profiles](docs/media/grain_profiles_showcase.png)

![Medium Grain and Extra Strength Levels](docs/media/grain_levels_showcase.png)

![Animated Grain Boil](docs/media/grain_boil.gif)

![Fuji X-Trans Calibrated Grain Replica](docs/media/pr_fuji_xtrans_grain_replica.png)

![Novel Film Grain Engines: Poisson Boolean, Anisotropic Gabor, and Tri-Pack CMY](docs/media/pr_novel_grain_engines.png)

### Film Halation, Black Pro-Mist & Anamorphic Flares
![Analog Film Halation Showcase](docs/media/halation_showcase.png)

![Halation Tuning and New Modes](docs/media/halation_tuning_showcase.png)

### Modular Glitch Rack
![Circuit-Bend and Datamosh Glitch Showcase](docs/media/glitch_showcase.png)

| Glitch Rack — `[DIGITAL]` Tab | Glitch Rack — `[ANALOG]` Tab |
| :---: | :---: |
| ![Modular Glitch Rack Digital Tab](docs/media/glitch_rack_ui.png) | ![Modular Glitch Rack Analog Tab](docs/media/glitch_rack_analog_ui.png) |

![Glitch Rack Warp and Distortion Showcase](docs/media/warp_showcase.png)

### Analog Lab

![Analog Lab showing VHS phase controls and the graded photo](docs/media/analog_lab.png)

### Live View vs. Final Captured Still
![In-Camera Live View vs Final Captured Still](docs/media/live_vs_capture_comparison.png)

Live preview while framing, paired with full-precision grading and grain on captured stills.

## Technical Details

This project was developed with AI code assistance by a professional software engineer. While I am an engineer by trade, this is a hobby project, so I am relying more
on formal methods and well-isolated modules to ensure correctness and maintainability rather than high-effort code review. A nice consequence of this is I have been able to aggressively optimize with the formal methods giving confidence that the outputs are the same.

- **Architecture:** Modular `#![no_std]` Rust workspace with zero dynamic heap allocation, linked into the DMC-GM1 ARMv7-A firmware code cave (`440 KiB`) with static `.bss`/`LUT_ARENA` scratch and explicit `DCCMVAC`/`DSB`/`ISB` cache maintenance.
- **Latency & Capture:** Live preview uses the hardware-ISP `ModeA` 1D shaper + 10³ residual (`mean ΔE₀₀ < 1.5`) for every mode at 60 fps; full 33³ Q12 NEON grading (`ModeB`/`ModeC`), NEON grain, halation, and glitch run on capture. See [`notes/PERF_LOG.md`](notes/PERF_LOG.md).
- **Verification:** Six-layer `./tools/ci.sh` + GitHub Actions gate covering host color science and simulator E2E, ARMv7-A Unicorn + AM33-2 dual-CPU co-simulation and stack audit, Miri, Lean 4 proofs, Z3/NEON ABI audit, and Anneal MIR verification across 52 kernels; the Camera Validation Matrix below explicitly documents remaining co-sim and hardware testing blind spots as an ongoing engineering roadmap (details in [VERIFICATION_COVERAGE.md](docs/VERIFICATION_COVERAGE.md)).

![ARMv7-A performance history](docs/media/perf_history.svg)
![UI interaction latency](docs/media/ui_latency.svg)
![Verification coverage](docs/media/verification_coverage.svg)
![Camera hardware validation matrix](docs/media/camera_hw_validation.svg)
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

## Flashing (AT YOUR OWN RISK) & Contributing
> **AT YOUR OWN RISK:** Flashing modified firmware can permanently brick a camera. Keep a verified stock `GM1.upd` recovery image on the SD card root at all times and review [docs/BRINGUP.md](docs/BRINGUP.md) first.

- **Prerequisites:**
  - Pull the `lumix-firmware-research` submodule (`git submodule update --init vendor/lumix-firmware-research`) and place your own stock Panasonic `GM1__V11.bin` at `firmware/official-gm1-v11/GM1__V11.bin` (gitignored; see [docs/BRINGUP.md](docs/BRINGUP.md#establish-a-baseline)).
  - Set up the local Python venv and ARM target:
    ```sh
    python3 -m venv .venv && .venv/bin/pip install unicorn z3-solver
    rustup target add armv7a-none-eabi
    ```
- **Build & preflight:**
  ```sh
  .venv/bin/python tools/patcher/build_fw.py --stage latest
  .venv/bin/python tools/bringup/gm1_bringup.py preflight --fw build/dist/GM1__V11.bin
  ```
- **Stage to SD:** copy `build/dist/GM1__V11.bin` to the SD root alongside `GM1.upd`, verify SHA-256 readback, remove macOS `._*` files, eject cleanly, and run the camera's firmware updater by hitting `Playback` once and it should prompt to update (note you must have near-full-charge on the battery).
- **Contributing:** we track scoped tasks open for external contributors via GitHub Issues labeled [`good first issue`](https://github.com/JoshuaStorm/gm-storm1/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) — see [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md), and run `./tools/ci.sh` before opening a PR.

## Documentation
- [docs/lut-accuracy/README.md](docs/lut-accuracy/README.md) — `ModeA` (`0 ms`) vs `17³` L1-cache vs `33³` LUT error analysis & `AutoHybrid` rationale
- [docs/VERIFICATION_COVERAGE.md](docs/VERIFICATION_COVERAGE.md) — 3-layer coverage & formal verification blind-spot report
- [docs/DAY1_HOOK_MAP.md](docs/DAY1_HOOK_MAP.md) — GM1 address candidates and camera adapter contract
- [notes/PERF_LOG.md](notes/PERF_LOG.md) — Commit-indexed ARMv7-A instruction-count & latency log
- [AGENTS.md](AGENTS.md) — Architecture boundaries, CI stack, and workflow rules
- [notes/20261208.md](notes/20261208.md) — Archived initial design spec

## License
Licensed under the [PolyForm Noncommercial License 1.0.0](LICENSE) — free for personal, hobby, and non-commercial use; commercial use and resale are prohibited.
