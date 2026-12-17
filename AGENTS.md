# AGENTS.md — GM-STORM1 Development & Testing Guide

## Architecture & Boundaries
- **Core `#![no_std]` crates** (`gm1-hal`, `gm1-lut`, `gm1-ui-core`, `gm1-ui-theme`, `gm1-firmware`): zero dynamic heap allocation; static `LUT_ARENA` (`1 MiB` at `0x13000000`) and `CODE_CAVE` (`440 KiB` at `0x002d2000` in `03_armcode.decoded.bin`).
- **Host crates & tools**: `gm1-sim` (macOS GUI + headless Playwright-style E2E harness), `formal/` (Lean 4.36 `bv_decide` proofs + `cargo-anneal` MIR scaffold), `tools/superopt/cegis_arm.py` (Z3 CEGIS ARMv7 superoptimizer & NEON ABI auditor), `tools/ghidra/` (Ghidra 12+ headless extractor), `tools/patcher/build_fw.py` (Panasonic v2 container packager).
- **Gitignored local directories**: `vendor/` (`lumix-firmware-research`), `firmware/` (stock `GM1__V11.bin`), `build/` (decoded components, Ghidra DB, screenshots, `dist/GM1__V11.bin`), `formal/.lake/`, `.venv/` (`unicorn`, `z3-solver`, `imageio-ffmpeg`).

## Testing & Validation Approach
Run the full CI gate before every commit:
```sh
./tools/ci.sh
```
This enforces six layers:
1. **Formatting & Linting:** `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
2. **Host Unit & Color-Science Tests (`cargo test --workspace`):**
   - `gm1-lut`: `ModeA_HybridIsp` mean $\Delta E_{00} < 1.5$ on 24 Macbeth ColorChecker patches across diverse LUTs; `ModeB_SoftwareNeon` Q12 tetrahedral parity within $\pm 1$ LSB of `f64`; branchless `TET_OFFSETS_33` parity & BT.601 `U/V` saturation; strict `.cube`/`.vlt`/`.3dl` parser tests.
   - `gm1-ui-core` & `gm1-ui-theme`: decoupled `KeymapTable`, 1-button exposure triangle, `STORM1_CFG.BIN` CRC32 round-trip, `StockFallbackMode` (0 OSD pixels).
3. **Playwright-Style Headless E2E (`gm1-sim`):** Scripted journeys (`press_button`, `hold_button`, `rotate_dial`, `tap`, `reboot`) with `VirtualSdCard`, deterministic pixel hashes, and PNG captures (`build/e2e_screenshots/`). Record visual UI demos via:
   ```sh
   cargo run -p gm1-sim --release -- --image tests/testImage.jpeg --record-demo build/demo.rgb24
   ```
4. **ARMv7-A Cross-Compilation & Unicorn Emulation (`tests/e2e/test_unicorn_arm_payload.py`):**
   - Compiles `gm1-firmware` (`--target armv7a-none-eabi --release --bin gm1-payload`), extracts flat `build/gm1-payload.bin`, verifies code-cave fit, and executes C-ABI hooks in Unicorn (`UC_ARCH_ARM`, `UC_MODE_ARM`) asserting OSD render, ISP shaper/10³ writes, YUYV capture, and `DCCMVAC` + `DSB` + `ISB` cache cleans.
5. **Patcher, Symbol, Z3 CEGIS & Perf Budget Verification (`tests/test_patcher.py`, `tests/test_symbols.py`, `tests/test_superopt.py`, `tests/e2e/test_perf_budgets.py`):** Enforces code-cave bounds, outer IEEE CRC32, directory SHA-256 digests, round-trip 5-round AES-128-CBC decryption, Z3 CEGIS synthesis + NEON caller-saved ABI register audit (zero `d8..d15`/`q4..q7` clobbers), and ARMv7-A workflow instruction-count budgets.
6. **Lean 4 Formal Proofs & Pre-Commit Performance Logging (`formal/`, `tools/perf_bench.py`, `tools/install_hooks.sh`):**
   - `cd formal && lake build` verifies all `Gm1Formal` `bv_decide` theorems (`Armv7Neon`, `Tetrahedron`, `GrainNeon`, `YuvRgb`) with 0 `sorry`s; `formal/anneal/` provides the `cargo-anneal` MIR verification scaffold + `linux/amd64` Dockerfile (`cargo anneal setup` requires `x86_64-unknown-linux-gnu`).
   - `.git/hooks/pre-commit` runs `./tools/ci.sh` and appends one section per commit (one line per metric) to append-only `notes/PERF_LOG.md`.
   - **Rule for aggressive ARMv7/NEON optimizations:** Any new inline `asm!` or branchless bit-twiddling optimization MUST have a corresponding Lean 4 `bv_decide` proof (or Z3 CEGIS check), pass `cegis_arm.py`'s caller-saved NEON ABI audit, and show a measurable Unicorn `perf_bench.py` win with zero image-fidelity loss.

## Pull request media
- Every PR must include images, a video, or GIFs demonstrating the added features or visible changes in the PR description. Only backend-only, testing-only, or combined backend and testing changes are exempt.
- Use matched before/after images for subtle rendering changes and a clip or GIF for motion or interactions. Label simulator output and physical-camera captures clearly.

## Iterative Cleanup & Workflow Rules
- **Commit after every phase/milestone** (or more often) only when `./tools/ci.sh` is green.
- **Cleanup pass between phases:**
  - Reduce cyclomatic complexity; factor out repetitive rendering/logic helpers.
  - Favor cohesive, well-scoped domain files (e.g., `cube.rs`, `pipeline.rs`, `harness.rs`) over fragmented single-class files.
  - Remove dead code, obsolete placeholders, and compiler/clippy warnings (`-D warnings`).
- **Dated Notes (`notes/YYYYMMDD.md`):** Update after each milestone with what was achieved, what remains, and physical-camera verification items to run once hardware arrives.
- **README.md Style Rule:** Keep all feature highlights and visual showcase subsections strictly user-facing (clear feature highlights, with at most latency or framerate — no implementation details). Consolidate all architecture, performance strategy, and verification notes into the single short `## Technical Details` section.
