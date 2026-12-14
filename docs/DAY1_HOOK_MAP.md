# DMC-GM1 (`GM1__V11.bin`) Day-1 Hardware Hook Map & Verification Checklist

This document summarizes every firmware symbol, SDRAM address window, and Thumb-2 → ARMv7-A trampoline hook site extracted from stock `GM1__V11.bin` (`00_program.decoded.bin` + `03_armcode.decoded.bin`) via Ghidra 12.2 (`tools/ghidra/extract_gm1_symbols.py`) and verified in Unicorn (`tests/e2e/test_real_firmware_trampoline.py`).

## 1. Confirmed Memory Map & Address Windows

| Region | MN103 Address | ARMv7-A Address | Size | Source / Verification |
| --- | --- | --- | --- | --- |
| `CODE_CAVE` (`03_armcode.decoded.bin`) | — | `0x002d2000` | `440 KiB` (`0x6e000`) | Ghidra + `build_fw.py` (`~120 KiB` used = ~27%, 28-entry `GM1_DISPATCH` at `+0x00`) |
| `pool10` / `LUT_ARENA` | `0x13000000` | `0x33000000` | `2 MiB` (`1 MiB` used) | Verified by stock `FUN_0000823a` (`(addr & 0x0fffffff) + 0x30000000`) |
| `movie_pool1` | `0x13200000` | `0x33200000` | `84 MiB` | Upstream `gm1-v11-luts.json` |
| ISP LUT Hardware Banks | `0x80880000` (Bank A) / `0x808a0000` (Bank B) | — | `9×9×9` 6-bit | Upstream `gm1_lut_*.S` |
| MN103 Opacity Cache Hook / Routine | `0x407f434a` / `0x40740000` | — | `2,188 B` table | Upstream `gm1-v11-luts.json` |
| Unsigned Update Policy Flag (RAM) | `0x70903814` | — | 4 B | Upstream `lumix_updater` |

## 2. Confirmed `03_armcode.decoded.bin` Hook Candidates

| Role | Address | Mode / Alignment | Call Graph & Verified Behavior | Trampoline Size |
| --- | --- | --- | --- | --- |
| **YUV Address Converter** (`Segment_YCIn_AdrConv`) | `0x0000823a` | Thumb-2 (2B aligned) | Converts MN103 `ulSrcAdrY`/`ulSrcAdrC` into `0x30000000..0x3fffffff` ARM window. Verified live in Unicorn. | 10 B (`NOP` + `LDR.W PC`) |
| **Pre-JPEG YUV Hook** (`arm - make yc` / `arm - update cache`) | `0x00026b1a` | Thumb-2 (2B aligned) | Called by mode dispatcher `FUN_0011bcc8 @ 0x0011bcc8` when mode == `1`; calls `FUN_00026ae2`. Verified live with `gm1_process_yuv_capture` + `DCCMVAC` over `0x33080000`. | 10 B (`NOP` + `LDR.W PC`) |
| **JPEG Memory Arrange** (`Arrange JPEG memory OK!`) | `0x000130e8` | Thumb-2 (4B aligned) | Calls 11 helpers (`FUN_000112fc`..`FUN_00027c66`); also logs `TOUCH RELEASE`, `TOUCH FLICK`, `KEY RELEASED`. | 8 B (`LDR.W PC`) |
| **Touch Hitbox Check** | `0x0001371c` | Thumb-2 (4B aligned) | Checks `x ∈ [132, 510], y ∈ [389, 431]` on `720×480` panel; called by `FUN_0001197a` & `FUN_00012330`. Verified live with `gm1_storm1_entry`. | 8 B (`LDR.W PC`) |
| **ARM UI / Tile Event Loop** | `0x0011e2cc` | Thumb-2 (4B aligned) | Iterates `0x13c` (316) UI/tile slots (`DAT_0011e3cc`), logs `TOUCH RELEASE`/`FLICK` & `LEFT`/`RIGHT`/`KEY RELEASED`. | 8 B (`LDR.W PC`) |
| **SD / File Open & Read** (`netmw_wlv_dlna_file_open` / `_data`) | `0x000285b4` | Thumb-2 (4B aligned) | 10 callees (`FUN_000284f2`, `FUN_0010c49c`, `FUN_00110154`, etc.); ARM-side SD file open/read path paired with `arm - init sdcard` in `FUN_00026b1a`. | 8 B (`LDR.W PC`) |
| **Display Mode Controller** (`netmw_clear_wlv_disp_mode`) | `0x001144ca` | Thumb-2 (2B aligned) | Called by `FUN_000249e0` & `FUN_00024a32`; fans out to 27 display/OSD helpers (`FUN_00104dbc`..`FUN_0011868e`). | 10 B (`NOP` + `LDR.W PC`) |
| **Screen Startup Dispatcher** (`startup screen %d`) | `0x00013bfe` | Thumb-2 (2B aligned) | Called by `FUN_000273ac`; dispatches screen init (`FUN_001a76ac`, `thunk_FUN_00015424`). | 10 B (`NOP` + `LDR.W PC`) |
| **IPC Message Receiver** (`recv msg=0x%x`) | `0x00049224` | Thumb-2 (4B aligned) | Called by `FUN_0003702e`; receives MN103 ↔ ARM IPC command words. | 8 B (`LDR.W PC`) |

## 2b. Resolved `03_armcode.decoded.bin` Runtime RAM Structs (Ghidra Literal-Pool Trace)

| Symbol / Role | Literal Pool Site | Resolved RAM Address | Verified Field Offsets (from `build/ghidra_armcode_decompiled.c`) |
| --- | --- | --- | --- |
| **UI State Struct** (`FUN_0011e2cc`) | `DAT_0011e3b0` | `0x002c4cc0` | `+0x1c`: active tile count (`uint`); `+0x58`/`+0x5c`: current screen/input state words |
| **UI Tile Descriptor Array** (`FUN_0011e2cc`) | `DAT_0011e3c8` | `0x003a3534` | `0x10`-byte stride per tile: `*(tile + 0x14) + 0x28` = tile visibility flag; `*(*(tile + 0x1c) + 0xc) + 8` = OSD pixel buffer pointer |
| **Shared UI / YUV Pool Descriptor** (`FUN_0011e2cc` & `FUN_00026b1a`) | `DAT_0011e3cc` / `DAT_00026e74` | `0x0039f374` | Cross-referenced by both the UI event loop and pre-JPEG YUV path |
| **SD / File I/O Context & Mount State** (`FUN_000285b4`) | `DAT_0002868c` / `DAT_00028690` | `0x002cf7d4` / `0x003dd384` | `*(0x003dd384 + 0x88)` = SD card mounted flag (`!= 0`); `0x003dd350` (`DAT_00028b84`) = SD I/O buffer base; path prefix `0x5c 0x44 0x4c` (`\DL...`) |
| **MN103 ↔ ARM IPC Mailbox** (`FUN_00049224`) | `DAT_00049230` | `0x002b85dc` | `+0x24`: `param_1` command word; `+0x28`: `param_2` payload word; `+0x2c`: `0` ACK/ready flag |

## 3. Day-1 Physical Camera Verification Checklist (Service-USB First!)

Run these **read-only** steps before flashing any custom image:

1. **Offline preflight:**
   ```sh
   python3 tools/bringup/gm1_bringup.py preflight
   ```
2. **Read-only Service-USB probe & full NOR/RAM backup:**
   ```sh
   python3 tools/bringup/gm1_bringup.py probe --execute
   python3 tools/bringup/gm1_bringup.py backup --execute
   ```
   Verify `program` (`a96fb6da...`) and `program2` (`7e8c7d96...`) SHA-256 hashes match stock `GM1__V11.bin`.
3. **Confirm 3 runtime RAM pointers from the `window` dump:**
   - **OSD ARGB8888 Framebuffer Base:** Inspect `DAT_0011e3cc` / `DAT_00026e74` (`0x13c` tile table) to confirm the exact active `720×480×4` OSD draw buffer address in `0x30000000..0x3fffffff`.
   - **Stock OSD Suppression Flag:** Confirm the visibility/alpha byte in the `0x34`-byte slot descriptor (`FUN_0011bcc8`) so `StockFallbackMode` (hold `Fn1`) lifts cleanly with zero artifacts.
   - **Hardware Key/Dial Event Word:** Confirm the `KEY RELEASED` / `LEFT`/`RIGHT` event queue struct read by `FUN_0011e2cc` and `FUN_000130e8`.
4. **Stage SD card & flash:**
   ```sh
   python3 tools/bringup/gm1_bringup.py stage-sd /Volumes/LUMIX_SD
   ```
