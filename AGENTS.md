# AGENTS.md — GM-STORM1 Development & Testing Guide

## Architecture & Boundaries
- **Core `#![no_std]` crates** (`gm1-hal`, `gm1-lut`, `gm1-ui-core`, `gm1-ui-theme`, `gm1-firmware`): zero dynamic heap allocation; static `LUT_ARENA` (`1 MiB` at `0x13000000`) and `CODE_CAVE` (`440 KiB` at `0x002d2000` in `03_armcode.decoded.bin`).
- **Host crates & tools**: `gm1-mn103` (AM33-2 hook emitter + pure-Rust MN103 & ARMv7-A firmware binary patcher + 32 kHz PCM WAV resampler), `gm1-cosim` (pure-Rust dual-CPU GNU AM33-2 + Unicorn ARMv7-A hardware co-simulator & 16 MP silicon qualification suite), `gm1-sim` (macOS GUI + headless Playwright-style E2E harness), `formal/` (Lean 4.36 `bv_decide` proofs + `cargo-anneal` MIR scaffold), `tools/superopt/cegis_arm.py` (Z3 CEGIS ARMv7 superoptimizer & NEON ABI auditor), `tools/ghidra/` (Ghidra 12+ headless extractor), `tools/patcher/build_fw.py` (thin Panasonic v2 AES5 container wrapper delegating binary patching to Rust `gm1-mn103`).
- **Rust-First / Thin-Python Rule:** Use Python strictly for thin CLI/container tooling that wraps Rust (e.g., invoking `panasonic-aes5` or external vendor scripts) — **never** put substantial logical code, binary patch offset loops, untyped struct/config byte-poking, or hardware protocol state machines in Python. Push firmware patching (`gm1-mn103`), config serialization (`gm1-ui-core`), and dual-CPU co-simulation (`gm1-cosim`) into typed Rust to maximize compile-time safety and `cargo test --workspace` coverage.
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

## End-to-end testing
- For shooting controls, extend a simulator journey through the same input action the photographer uses. Include a disabled or legacy case. For fixes, record the failing behavior before applying the fix.
- For rendering changes, assert on the clean shutter image independently of the HUD. Decode the saved file when testing export. For persistent settings, save, reboot, reload and capture again with the same source and seed.
- Compare deterministic outputs exactly. For different pixel formats or encoders, document the metric and tolerance. On visual failures, preserve the expected, actual and difference images with the scene, settings, seed and replay steps under `build/`.
- Run `cargo test -p gm1-sim --lib e2e_journey_` for quick feedback. Keep the full pre-commit gate. Register required example tests explicitly in both `tools/ci.sh` and hosted CI with `cargo test -p gm1-sim --example <name>`. Verify the intended tests ran in the log.
- Report skipped private suites. Use `./tools/ci.sh --require-firmware` for local firmware qualification with the required inputs. Distinguish simulator results, Unicorn measurements and physical-camera observations.
- **Hardware Co-Sim Structural Qualification (`gm1-cosim`):** Before staging firmware for physical flashing, enforce all four silicon invariants in pure Rust (`GM1_REQUIRE_FIRMWARE=1 cargo test -p gm1-cosim`):
  1. **Parent-loop multi-frame stepping + negative-control repro:** Step enclosing 60 Hz parent loops across alternating dirty and idle ticks (with an unhooked negative control proving the harness reproduces the pre-fix failure).
  2. **True hardware execution context (`FPEXC = 0` in GIC IRQs):** Dispatch ARM IPC/ISR hooks on `SP_irq` with `*(0x002C_F984) = 1`, `FPEXC = 0`, and `D0..D31` + `FPSCR` canaries so any illegal VFP/NEON op traps immediately, waking Task 1 via `iwup_tsk(1)` -> `os_tslp_ms`.
  3. **Time-coupled dual-CPU watchdogs at true 16 MP (`4592×3448`) scale:** Convert measured ARMv7-A instruction counts + SDRAM DMA overhead into 240 MHz AM33-2 cycles and fail with an AM33-2 `wait_loop` timeout if ARM exceeds MN103's watchdog budget.
  4. **Typed Rust config & 128 B UniPhier L2 coherency:** Mutate `StormConfig` / `ExtToolkit` via `gm1-ui-core` (never raw byte offsets) and assert zero 32 B L1 / 128 B UniPhier SSC L2 stale-read, dirty-DMA, or cross-CPU L2 writeback false-sharing violations.

## GitHub Issues
- Open a GitHub issue for a newly discovered bug or feature gap in code already merged into `main` when the work will be deferred. Confirm the behavior on the latest `origin/main` by reproducing it or inspecting the affected code. This applies even if you first noticed it while working on a branch.
- **Skip filing** if you are fixing the problem in the current task or if it exists only on an unmerged feature branch. If an immediate fix is later deferred and the problem is present on `main`, file it then.
- Search existing issues first. Reuse a matching issue and link it in the relevant workbook or PR. Do not bulk-file older workbook entries.
- Give new issues a specific title and explain **how you discovered the problem**. Identify the `main` commit and the test, user action or code path that revealed it. Include expected and observed behavior, impact, and reproduction steps or supporting evidence. For a feature gap, describe the blocked workflow and what would satisfy it. Keep private inputs out of public reports.
- Link the issue in the dated notes and reference it in the eventual fix PR. If filing is blocked, record the evidence and the blocker in the handoff.

## Pull request media & Contributing Guidelines
- Follow [CONTRIBUTING.md](CONTRIBUTING.md) for succinct issue/PR templates, labels (`Bug Report`, `Feature Request`, `Question`), and **baseline-first commits for performance PRs** (commit baseline benchmark/budget values in a distinct commit before the optimization commit within the same PR).
- Every PR must include images, a video, or GIFs demonstrating the added features or visible changes in the PR description. Only backend-only, testing-only, or combined backend and testing changes are exempt.
- Prefer media from the passing journey. Show controls in a playable clip or GIF and photographic output in a clean saved image. Label direct algorithm demos, simulator output and physical-camera captures. The [comparison sheet example](crates/gm1-sim/examples/render_pr_media.rs) calls renderers directly and writes tracked images under `docs/media/`.
- For subtle changes, show matched before/after crops. Hold the source, scale, seed and unrelated settings constant. Include the tested revision and a reproduction command or input sequence.
- Use synthetic or publication-cleared inputs. Keep private captures, personal metadata, firmware and build directories out of public examples. Embed reviewer-accessible media in the PR description, verify it renders after pushing and refresh it when results change. Local paths, raw RGB streams and expiring CI artifacts alone are insufficient.

## Iterative Cleanup & Workflow Rules
- **Commit after every phase/milestone** (or more often) only when `./tools/ci.sh` is green.
- **Cleanup pass between phases:**
  - Reduce cyclomatic complexity; factor out repetitive rendering/logic helpers.
  - Favor cohesive, well-scoped domain files (e.g., `cube.rs`, `pipeline.rs`, `harness.rs`) over fragmented single-class files.
  - Remove dead code, obsolete placeholders, and compiler/clippy warnings (`-D warnings`).
- **Dated Notes (`notes/YYYYMMDD.md`):** Update after each milestone with what was achieved, what remains, and physical-camera verification items to run once hardware arrives.
- **README.md Style Rule:** Keep all feature highlights and visual showcase subsections strictly user-facing (clear feature highlights, with at most latency or framerate — no implementation details). Consolidate all architecture, performance strategy, and verification notes into the single short `## Technical Details` section.
