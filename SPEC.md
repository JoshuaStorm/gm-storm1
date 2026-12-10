# Engineering Specification: GM-STORM1 (`gm-storm1`)

**Target Hardware:** Panasonic Lumix DMC-GM1 (`GM1__V11.bin`, ARMv7-A + MN103)  
**Base Patch Reference:** `lumix-firmware-research` (GM1 LUT + ShawnMayer Opacity Blend Cache recipes)  
**Host Development Environment:** macOS (Apple Silicon / Intel), Rust (`stable` + `armv7a-none-eabi`), Python 3.10+, Ghidra 11+ (Headless), Unicorn Engine (`unicorn` Python/Rust bindings).

---

## 1. System Architecture & Crate Topology

The `gm-storm1` codebase MUST be structured as a Cargo workspace that enforces strict separation between portable `#![no_std]` domain logic, visual theming, UI state machines, and target-specific hardware shims.

```text
gm-storm1/
├── Cargo.toml                  # Workspace definition & shared dependencies
├── .cargo/config.toml          # Cross-compilation target & linker defaults
├── memory.x                    # GM1 RAM/Code-Cave memory layout
├── crates/
│   ├── gm1-hal/                # Hardware Abstraction Layer traits (OSD, ISP, Input, Storage)
│   ├── gm1-lut/                # #![no_std] 3D .cube parser, 1D+10³ solver, NEON Q12 interpolator
│   ├── gm1-ui-core/            # #![no_std] Headless UI state machine, input remapper, L10 LUT editor model
│   ├── gm1-ui-theme/           # Pluggable visual renderer (embedded-graphics) decoupled from state
│   ├── gm1-firmware/           # #![no_std] ARMv7-A C-ABI entry points, cache flush, RTOS hooks
│   └── gm1-sim/                # Desktop GUI + Headless E2E Playwright-style test runner
├── tools/
│   ├── ghidra/                 # Automated Jython/Python Ghidra headless symbol extractors
│   └── patcher/                # Python packaging, binary injection & checksum verification
└── tests/
    └── e2e/                    # Automated E2E UI & Unicorn CPU emulation test suites
```

---

## 2. Subsystem Specifications

### 2.1 Dense LUT Pipeline (`crates/gm1-lut`)

* **Memory Budget:** Configurable compile-time constant `MAX_LUT_ARENA_BYTES` defaulting to `1_048_576` (1 MB), backed by a static bump/pool arena (`heapless` / custom arena) with zero dynamic heap allocation.
* **Input Format (Phase 1):** Strict 3D Adobe `.cube` ASCII parser supporting `LUT_3D_SIZE` of `17`, `33`, and `65`, `DOMAIN_MIN`, and `DOMAIN_MAX`.
* **Selectable Processing Modes (`LutEngineMode`):**
  * `ModeA_HybridIsp`: Decomposes a 33³ or 65³ `.cube` table on load into:
    1. Three 256-entry (or 1024-entry) **1D Shaper Curves** (R, G, B) capturing non-linear contrast, lift, and shoulder roll-off for the Venus Engine gamma registers.
    2. A **10×10×10 Residual 3D Core** capturing cross-channel hue/saturation shifts after inverse-shaper normalization, packed into the GM1's native ten-cell ISP buffer.
  * `ModeB_SoftwareNeon`: Bypasses the 10³ hardware table and runs **33³ fixed-point `Q12` tetrahedral interpolation** using ARM NEON intrinsics (`core::arch::arm`) across live-view YUV and post-capture YUV buffers (with scalar fallback for `x86_64`/`aarch64` host tests).
  * `ModeC_DualPipeline` *(Default)*: Uses `ModeA_HybridIsp` for zero-latency 60fps EVF/LCD live preview and video, and executes `ModeB_SoftwareNeon` on the uncompressed YUV buffer right before hardware JPEG encoding for still captures.
* **Cache Coherency Fix:** Every write to the ISP 10³ LUT buffer or opacity cache MUST invoke an explicit ARMv7 data cache clean (`DCCMVAC`) + `DSB` + `ISB` barrier via `gm1-hal` to eliminate the brief colored-line artifact present in the upstream GM1 LUT port.

### 2.2 In-Camera LUT Editor & Storage (`gm1-lut` + `gm1-ui-core`)

* **Lumix L10-Inspired Quick Menu & Photo Style Editor:**
  * Replicate the Lumix L10's dual-mode Quick Menu (`Mode 1`: live image preview on the left, parameter grid on the right; `Mode 2`: compact top bar) and customizable `My Menu` / `Custom Mode` (`C1`–`C5`) workflow.
  * **In-Camera LUT Adjustment Parameters:**
    * Base `.cube` LUT selector (browsing `/PRIVATE/LUMIX/LUTS/*.cube` on SD).
    * LUT Opacity / Intensity (`0%` to `100%` in `5%` increments, feeding ShawnMayer's blend cache).
    * Contrast, Highlights, Shadows, Saturation, Hue Shift, and White Balance Tint/Temp offsets.
    * Dual-LUT A/B Blend ratio (mixing two `.cube` files into a single working table).
* **Persistence:** Serialize custom LUT recipes and baked `.cube` files back to `/PRIVATE/LUMIX/LUTS/CUSTOM/` on the SD card, plus persist active `C1`–`C5` slot assignments in a small binary config file (`STORM1_CFG.BIN`).

### 2.3 Full UI Replacement & Remappable Input Engine (`gm1-ui-core` + `gm1-ui-theme`)

* **Activation & Safety Fallback:**
  * Default boot enters the `GM-STORM1` custom UI shell (`CustomShellActive`), suppressing Panasonic's stock OSD draw routines while leaving underlying AE/AF/Shutter RTOS tasks intact.
  * Holding the **Fn / Wi-Fi button** (or a configurable hardware chord) toggles `StockFallbackMode`, immediately restoring native Panasonic menus for safety and recovery.
* **Decoupled Input Action Router (`InputMapper`):**
  * Physical hardware events (`RearDial`, `DpadUp/Down/Left/Right`, `MenuSet`, `Display`, `Playback`, `Fn1`, `TouchPoint`) are translated through a data-driven `KeymapTable` into semantic `CameraAction` enums (`AdjustExposureComp`, `AdjustAperture`, `AdjustIso`, `OpenLutEditor`, `NavigateNext`, etc.).
  * **Direct 1-Button Exposure Triangle Controls:** Include dedicated single-press direct-access bindings for **Exposure Compensation**, **Aperture**, and **ISO** so each can be adjusted immediately via the rear dial without diving into submenus.
  * Changing button mappings requires modifying only the `KeymapTable` struct—zero changes to UI state or rendering logic.
* **Decoupled Theme Engine (`gm1-ui-theme`):**
  * `gm1-ui-core` outputs a pure, immutable `UiViewModel` snapshot every frame.
  * `gm1-ui-theme` implements a `ThemeRenderer` trait over `embedded-graphics` (`720×480` ARGB8888 / indexed OSD buffer). Swapping themes (starting with a clean, high-contrast minimal HUD theme) only requires implementing `ThemeRenderer` without touching `gm1-ui-core`.

---

## 3. Execution Plan for Implementation Agent

The agent MUST execute the following 5 phases sequentially, verifying automated tests at the end of each phase.

### Phase 1: Repository & Ghidra Reverse-Engineering Automation

1. **Fetch Upstream Reference & Firmware:**
   * Clone `lumix-firmware-research` (`flickering-star/lumix-firmware-research`) into `vendor/lumix-firmware-research`.
   * Locate the GM1 `0.2.14` / latest GM1 LUT + opacity blend cache patch recipes and extract all documented ROM/RAM offsets, code-cave bounds, and SD card I/O function pointers.
2. **Write Ghidra Headless Analysis Script (`tools/ghidra/extract_gm1_symbols.py`):**
   * Configure a macOS headless script invoking `analyzeHeadless` on the decrypted `GM1__V11.bin` ARMv7 binary.
   * Automatically locate, verify, and export a JSON symbol map (`build/gm1_v11_symbols.json`) containing:
     * OSD framebuffer base pointers (double-buffer A/B) and VSYNC swap routine.
     * Touchscreen coordinate struct address and physical button/dial RTOS message queue handler.
     * Native Photo Style / 10³ LUT buffer address, gamma table registers, and ShawnMayer's opacity blend cache address.
     * Pre-JPEG YUV buffer pointer (for `ModeB` / `ModeC` software NEON baking).
     * Free code-cave ranges and unused RAM arenas (verifying ≥1 MB contiguous or chunked availability).

### Phase 2: `#![no_std]` Core LUT Engine (`crates/gm1-lut`)

1. Implement zero-allocation `.cube` parser (`17³`, `33³`, `65³`) with strict bounds checking and error reporting.
2. Implement `ModeA_HybridIsp`:
   * Iterative 1D shaper curve extraction + 10³ residual grid solver.
   * Verification benchmark proving Delta-E ($\Delta E_{00}$) accuracy against full `f64` 33³ trilinear/tetrahedral interpolation on standard color checker patches.
3. Implement `ModeB_SoftwareNeon`:
   * Fixed-point `Q12` tetrahedral 3D LUT interpolator with `#[cfg(target_arch = "arm")]` NEON SIMD intrinsics and portable scalar fallback.
4. Implement in-camera LUT parameter stack (Opacity, Lift/Gamma/Gain/Contrast/Sat/Hue, Dual-LUT blend) and `.cube` serializer.

### Phase 3: Headless UI State Machine & Theme Renderer (`gm1-ui-core`, `gm1-ui-theme`)

1. Build `gm1-ui-core` with full state transitions:
   * `LiveViewHud` (showing shutter, aperture, ISO, EV, active LUT badge, live histogram/clipping indicators, and 1-button direct exposure controls).
   * `LutQuickMenu` (L10-inspired `Mode 1` split preview/grid and `Mode 2` top bar).
   * `LutEditorScreen` (real-time parameter adjustment + save to `C1`–`C5` / SD card).
   * `StockFallbackMode` toggle.
2. Build `gm1-ui-theme` v1 (Minimalist High-Contrast Theme) rendering `UiViewModel` onto a `720×480` `DrawTarget` framebuffer.

### Phase 4: Desktop Simulator & E2E Test Harness (`crates/gm1-sim`, `tests/e2e`)

1. **Interactive Desktop App (`gm1-sim`):**
   * Load sample `.RW2` (via `rawloader` / `image`) or JPEG test photos.
   * Run the exact `gm1-lut` pipeline (`ModeA`, `ModeB`, or `ModeC`) on the sample image in real time as sliders move in the simulated `720×480` OSD overlay.
   * Map macOS keyboard/mouse events through `InputMapper` to simulate the GM1's rear dial, D-pad, Fn buttons, and touchscreen.
2. **Playwright-Style Headless E2E Test Runner:**
   * Build a deterministic E2E test harness in `gm1-sim` that drives simulated user journeys via scripted actions (`tap(x, y)`, `rotate_dial(steps)`, `press_button(Btn::Fn1)`, `wait_frames(n)`), asserts `UiViewModel` states, captures PNG screenshots of the OSD + processed image, and compares pixel hashes against golden baselines.
3. **Unicorn ARMv7 CPU Emulation Tests:**
   * Following the Unicorn verification pattern in `lumix-firmware-research`, compile `gm1-firmware` to `armv7a-none-eabi` machine code, load the binary into Unicorn Engine (`UC_ARCH_ARM`, `UC_MODE_ARM`), mock the GM1's OSD/LUT RAM addresses, execute the compiled Rust hooks, and assert exact memory writes and cache-flush instructions.

### Phase 5: Binary Patcher & Packaging (`tools/patcher`)

1. Build `tools/patcher/build_fw.py` to compile `gm1-firmware` (`--release`, `panic = "abort"`, stripped `.bin`), verify exact byte size fits within `gm1_v11_symbols.json` code-cave bounds, inject trampolines onto the base GM1 LUT patch, and output a valid, checksum-verified `GM1__V11.bin` ready for SD card flashing when the camera arrives.

---

## 4. Definition of Done (Verification Checklist)

Before the camera arrives, CI on macOS (`cargo test --workspace && python3 -m unittest discover -s tests`) MUST pass all of the following:

* **Cross-Compilation Clean:** `cargo build -p gm1-firmware --target armv7a-none-eabi --release` succeeds with zero `std` dependencies and payload size strictly within code-cave limits.
* **Color Accuracy:** `ModeA_HybridIsp` achieves mean $\Delta E_{00} < 1.5$ vs. `f64` reference across 24 Macbeth ColorChecker patches; `ModeB_SoftwareNeon` achieves bit-exact `Q12` parity with `f64` within $\pm 1$ LSB.
* **E2E UI Flows:** Automated Playwright-style E2E tests verify:
  1. Boot into `GM-STORM1` custom HUD -> 1-button ISO/Aperture/Exposure adjustment -> dial rotation updates exposure values.
  2. Open L10 Quick Menu -> browse & load a 33³ `.cube` file -> adjust opacity & contrast -> save custom LUT to virtual SD card -> reload after simulated reboot.
  3. Toggle `StockFallbackMode` via Fn button and verify OSD suppression lifts cleanly.
* **Unicorn ARM Execution:** Compiled `armv7a-none-eabi` binary runs in Unicorn without invalid memory accesses, correctly populates the simulated 10³ ISP buffer and 1D shaper registers, and executes `DCCMVAC` cache clean instructions.
