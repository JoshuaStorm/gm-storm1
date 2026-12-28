# DMC-GM1 (`GM1__V11.bin`) Day-1 Hardware Hook Map & Verification Checklist

These are static findings and emulator observations. Stock hardware callback contracts remain unverified. Do not flash these builds.

## 1. Candidate Memory Map & Address Windows

| Region | MN103 Address | ARMv7-A Address | Size | Source / Verification |
| --- | --- | --- | --- | --- |
| `CODE_CAVE` (`03_armcode.decoded.bin`) | — | `0x002d2000` | `440 KiB` (`0x6e000`) | Ghidra + `build_fw.py` (see `build/firmware-report.json` for usage and `GM1_DISPATCH` at `+0x00`) |
| `pool10` (low 128 KiB, `gm1-v11-luts`) | `0x13000000` | `0x33000000` | `128 KiB` (`0x20000`) | Upstream `gm1_lut_pool10_backing.S` child of native `pool10` (`0x702d2a14`) |
| `pool10` / `LUT_ARENA` (upper 1 MiB) | `0x13100000` | `0x33100000` | `1 MiB` (`0x100000`) | `memory.x` WBWA cached view (`0x00015c06`), 896 KiB above `gm1-v11-luts` child & below `movie_pool1` |
| `movie_pool1` | `0x13200000` | `0x33200000` | `84 MiB` | Upstream `gm1-v11-luts.json` |
| ISP LUT Hardware Banks | `0x80880000` (Bank A) / `0x808a0000` (Bank B) | — | `9×9×9` 6-bit | Upstream `gm1_lut_*.S` |
| MN103 Opacity Cache Hook / Routine | `0x407f434a` / `0x40740000` | — | `2,188 B` table | Upstream `gm1-v11-luts.json` |
| Unsigned Update Policy Flag (RAM) | `0x70903814` | — | 4 B | Upstream `lumix_updater` |

## 1b. Memory Ownership, ARMv7-A MMU Page Table & Boot Loader (`0x0000..0x0880`)

Disassembly of the stock ARMv7-A boot sequence in `03_armcode.decoded.bin` (`0x0020` → `0x0268` MMU init, `0x0024` → `0x020c` NOR→RAM copy + `.bss` zeroing, `0x0050` → `0x0120` single-threaded C init) resolves the `0x13000000` vs. `0x33000000` MMU cacheability question and proves `CODE_CAVE` (`0x002d2000..0x00340000`) sits strictly before stock `.bss`:

- **Verified ARMv7-A L1 Section Table (`TTBR0 = 0x01000000`, `DACR = 0xFFFFFFFF` Manager, VFP/NEON enabled via `CPACR`/`FPEXC`, Cortex-A9 SMP `MPIDR` at `0x344`, MMU+D-cache enabled at `0x860`):**
  - `0x00000000..0x0fffffff` (256 MiB) & **`0x30000000..0x3fffffff`** (256 MiB, includes **`0x33000000`**): L1 flags `0x00015c06` (`TEX=101, C=0, B=1, S=1, AP=011, XN=0`) → **Normal Memory, Inner + Outer Write-Back Write-Allocate (FULLY CACHED), Shareable, RWX**.
  - `0x10000000..0x2fffffff` (512 MiB, includes **`0x13000000`**): L1 flags `0x00011c02` (`TEX=001, C=0, B=0, S=1, AP=011, XN=0`) → **Normal Memory, Inner + Outer Non-Cacheable (UNCACHED), Shareable, RWX**.
  - `0x40000000..0x60000000+` (NOR flash + MMIO): L1 flags `0x00002002` (`TEX=010, C=0, B=0`) → Non-shareable Device.
  - **`memory.x` is therefore linked at `0x33100000`** (upper 1 MiB of `pool10` in the cached WBWA ARM view, `0x33100000..0x33200000`) rather than uncached `0x13000000` or the lower `0x33000000..0x33020000` window already allocated by `gm1-v11-luts.json`'s `128 KiB` `pool10` child.
- **Verified Stock ARMv7-A NOR→RAM Loader (`0x020c..0x0264`, NOR base `0x41760000` at `[0x244]`):**
  - `.text`: `0x00005d68..0x00212e04` (`[0x248]..[0x24c]`)
  - `.rodata`: `0x00212e04..0x00294d94` (`[0x250]..[0x254]`)
  - `.data`: `0x002c0684..0x002d16b8` (`[0x258]..[0x25c]`) — **critical:** stock `[0x25c] = 0x002d16b8` stops *before* `CODE_CAVE` (`0x002d2000`), so `build_fw.py` extends `[0x25c]` to `0x002d2000 + aligned_payload_len` (`<= 0x00340000`, verified via Unicorn replay of `0x020c`).
  - `.bss` zeroed: `0x00340000..0x00436d3c` (`[0x260]..[0x264]`), followed by µITRON kernel objects (`0x00436d40`) and **8 KiB (`0x2000`) task stacks** (`0x00437640`, `0x00439640`, `0x0043b640`, ... via `cre_tsk` at `0x19abc0` — validating our `< 8 KiB` stack budget!).
- **Verified Single-Threaded Cold-Boot Hook (`0x00005d68`, `main()`, hardware-proven 2026-12-27):** Called from `_start` (`0x0000012a: bl 0x5d68`) after MMU, NEON, NOR→RAM copy, `.bss` zeroing, and C-runtime init (`0x00e4`) complete, immediately before IRQ setup (`0x5f5e`), µITRON init (`0x19a1e0`), task creation (`0x60a6`), and scheduler start (`0x19a244`). *(Note: `0x00000118` / `0x00003faa` is only the post-`main()` `exit()` stream-flush helper.)*
  - **Hardware-proven cache-coherent Stage 0 (`cold_boot_passthrough`, `80 B`) & Stage 1 (`cold_boot_init`, `92 B`) trampolines (`tools/patcher/trampoline.py`):** Patch `0x00005d68` (`10b500f0f8f80849`) to a bridge stub in unused stock `.rodata` (`0x00293674..0x002936d0`, `92 B`, zero refs — already copied by stock `0x020c` and evicted to unified L2) that executes **`DCCMVAU` over `0x002d2000..0x00340000` + `DSB` + `ICIALLU` + `DSB` + `ISB`** before branching into `CODE_CAVE` (`gm1_cold_start`), then replays `push {r4, lr}`, calls stock `0x00005f5e | 1`, loads `r1 = 0x00199fa8`, and resumes Thumb `0x00005d70 | 1`.
  - **Physical DMC-GM1 hardware bring-up verified (2026-12-27):**
    - Stage 0a (`--arm-only`, `hooks: []`), `0x00293674` `DCCMVAU`+`ICIALLU` → Rust `gm1_ipc_dispatch(PING)` in `CODE_CAVE`, Stage 1 (`cold_boot_init` zeroing/initializing `LUT_ARENA` at `0x33100000..0x33200000` + Task 1 `0x00007fb0` registering `0x8013`), and Stage 2 (full 4-component `gm1-v11-luts` low `pool10` + live GM-STORM1 ARM runtime upper `pool10`) all flashed, booted, shot, recorded video, and powered off cleanly on physical hardware (`ADVERTISED_VERSION = 0x0111`).
    - Demonstrated `GM1.upd` (`Q.MENU/DELETE + UP + PLAYBACK` on power-on) cleanly recovers stalled `--arm-only` `03_armcode` builds on physical hardware.
- **Dual-Core Split & Native MN103 → ARM IPC (`03_armcode.decoded.bin`):**
  - **MN103 (`00_program`)** owns primary shooting live view, main LCD OSD/menus, physical buttons/dial/touch, ISP LUT banks (`0x80880000`/`0x808a0000`), shutter/AF/AE, still capture, JPEG encode, and SD FAT32.
  - **ARMv7-A (`03_armcode`)** runs SMP Cortex-A9 + NEON + µITRON (`12` tasks at `0x60d4`) for Wi-Fi/DLNA/playback and MN103→ARM image-processing RPCs (e.g., `0x0000a04c`, translating MN103 pointers via `(addr & 0x0fffffff) + 0x30000000` and invalidating D-cache via `0x30ac8`).
  - **Native IPC stack (verified end-to-end in Unicorn via `0x8013`):**
    - `0x0000607c` (`ipc_init`) stores `IPC_CTX = 0x003a4290` at `*0x002c4dc0` and initializes callback table `0x003a4708` (`IPC_CTX + 0x474`).
    - Shared MN103↔ARM ring header at `0x93f01000` (`+0x0c`: class-2 service bitmask; `0x93f01110`: ring 0; `0x93f01510`: ring 1); MN103 doorbell MMIO at `0x9c013006`.
    - `0x00024244` validates class-2 service IDs `0x8001..=0x8013` (19 slots). Stock `03_armcode` registers `0x8002`, `0x8005..0x800d`, `0x800f..0x8012`, leaving **`0x8013` (index 19)** unused.
    - `0x00024028` (`ring_poll`) dequeues `(u16 msg_id, u16 len, u8 payload[len])` from `0x93f01110`/`0x93f01510` and dispatches via `0x00024376` (`blx handler(payload_ptr, payload_len)`), directly supporting ARM-mode `word 45` (`gm1_ipc_native_callback`).
    - **Opt-in `ipc_register_0x8013` trampoline (`0x00007fb0` → `0x0033fe40`, `40 B`):** Patches µITRON Task 1's tail (`bde81040 02f044b8`: `pop.w {r4, lr}; b.w 0xa040`, right after stock `0x8012` registration) to call stock `0x000154ac(0x8013, gm1_ipc_native_callback)` before resuming `0x0000a040`. Composes cleanly with `cold_boot_passthrough` / `cold_boot_init` (`0x0033fe00..0x0033fe2c`) and is verified end-to-end in Unicorn with zero `LUT_ARENA` touch.
    - **MN103-side IPC driver (`02_program2.decoded.bin`, loaded at `0x7BC00000`):**
      - Shared ring map `0x93F01000..0x93F01E10`: header `0x93F01000` (`+0x0C` class-2 mask), MN103→ARM rings `0x93F01110` (768 B) & `0x93F01510` (768 B), ARM→MN103 rings `0x93F01810` & `0x93F01B10`; doorbell MMIO `0x9C013002..0x9C013008` (`0x7BC153E2..0x7BC1545B`; `00_program` MMIO init table at `0x403A5CA8..0x403A5CF8`).
      - Public MN103 IPC entry points called from `00_program`: `0x7BC15224` (`mn103_ipc_ring_init`, caller `0x40051368`), `0x7BC15B49` (`mn103_ipc_ctx_init`, caller `0x40051376`), `0x7BC152DB` (`service_destination`: `0x8000` → `2`), `0x7BC152FE` (`validate_service_id`: `cmp 0x8013, d2` at `0x7BC15334`, matching ARM `0x00024244` `0x8001..=0x8013` bit-for-bit), `0x7BC15D14` (reply/channel register, 8 callers in `00_program`), and **`0x7BC15CD5`** (`mn103_ipc_send(service_id, payload, len, timeout)` → `0x7BC15C43` → `0x7BC1574B`, 14 callers in `00_program`, e.g. `0x40299BBC` sending `0x800F`, len `8`, timeout `-1`).
    - **MN103 preview / still-capture producer & dispatcher hooks (`02_program2.decoded.bin`, bit-verified against GM1 v1.1):**
      - Preview producer entry: `0x7BCFC5C4` (`82fcace4b32770`) — already hooked by `gm1-v11-luts.json` (chain through its `0xDC <rel32>` target when adding Stage-3 MN103→ARM capture calls)
      - Still-capture producer entry: `0x7BCFC625` (`82fcac00b52770`) — already hooked by `gm1-v11-luts.json`; free 4 KiB MN103 NOR envelope verified at **`0x40830000..0x40831000`** (`0xFF` in stock `00_program` and 100% disjoint from `gm1-v11-luts.json`, below `0x880000` saved LUT banks)
      - Task 29 request dispatch / constructor tail: `0x7BCDEB37` (`cd0700002c`) / `0x7BD9BEAB` (`ddd7950000f024`)
      - Still-capture dimensions decoder: `0x7BD6D5C1` (`82fcccffff0000`)
    - **Phase-C staged packaging (`tools/patcher/build_fw.py --stage {0a,0b,1,2}`):**
      - `0a`: ARM-only (`armcode` only), inert `CODE_CAVE` + `[0x025c]` copy, `hooks: []`.
      - `0b`: ARM-only, `cold_boot_passthrough` + `ipc_register_0x8013` (zero `LUT_ARENA` touch).
      - `1`: ARM-only, `cold_boot_init` + `ipc_register_0x8013` (initializes upper `pool10` `0x33100000..0x33200000`).
      - `2`: Full 4-component (`program` + `guires` + `program2` + `armcode`) combining `gm1-v11-luts.json` (low `pool10` `0x13000000..0x13020000`) with live GM-STORM1 ARM runtime (upper `pool10` `0x33100000..0x33200000`).
    - **MN103-side IPC driver (`02_program2.decoded.bin`):** References shared ring `0x93f01000` (`0x00015227`, `0x00015afa`), ring 0 `0x93f01110` (`0x0001527e`, `0x0001556e`), and doorbell `0x9c013006` (`0x000153f3`); `00_program` MMIO init table lists `0x9c013000..0x9c013012` at `0x403a5ca8..0x403a5cf8`.

> **REMAINING BLOCKER BEFORE `gm1_cold_start`:** Although ARMv7-A MMU cacheability (`0x33000000` WBWA) and `CODE_CAVE` non-overlap with `.bss`/`stacks` are now proven from stock boot disassembly (and `0x002d2000..0x00340000` was confirmed 100% `0x00` in the 2026-12-27 physical 32 MiB flash dump), **live runtime exclusive ownership of `pool10` (`0x13000000` / `0x33000000`) across MN103 + ARM modes** still requires hardware/MN103 verification.

| Region / Resource | Linked / Verified Address | Boot | Still Shooting | Movie Mode | Standby / Wake | Ownership Status |
|---|---|---|---|---|---|---|
| `LUT_ARENA` (`.bss`, `1 MiB`) | **`0x33100000`** (`memory.x`, upper 1 MiB of `pool10` WBWA) | MMU WBWA mapped (`0x00015c06`); disjoint from `gm1-v11-luts` `0x13000000..0x13020000` | **Pending HW check** (other MN103 `pool10` consumers) | Separate from `movie_pool1` (`0x13200000`) | **Unknown** (DRAM retention / re-init untraced) | **MMU & `gm1-v11-luts` DISJOINTNESS PROVEN / HW RUNTIME UNPROVEN** |
| `CODE_CAVE` (`440 KiB`) | `0x002d2000..0x00340000` in `03_armcode` | Confirmed 100% `0x00` on physical body; copied via `[0x25c]` before `.bss` (`0x00340000`) | Static cached code region (`0x00015c06`) | Static cached code region | Outside `.bss` (`0x00340000..0x00436d3c`) & stacks (`0x00437640+`) | **BOOT & STATIC LAYOUT PROVEN** |
| Separate RTOS Stack (`>= 8 KiB`) | µITRON `0x2000`-byte task stacks (`0x00437640+`) | Single-threaded `main()` at `0x00005d68` | Max static callchain `6,504 B` (`< 8 KiB` budget) | Video hook uses separate lock/stats | Stack lifetime across wake untraced | **STACK SIZE PROVEN (`8 KiB`) / RUNTIME CALLER UNWIRED** |

- **Same-ELF size & stack provenance:** `tests/test_arm_stack.py` regenerates `build/firmware-report.json` with `elf_sha256`, `payload_sha256`, `bss_linked_origin` (`0x33100000`), `candidate_arm_view` (`0x33100000`), `arm_mmu_cached_wbwa_verified: true`, `bss_bytes`, `code_cave_free_bytes`, and `max_static_callchain_bytes` from the exact same unstripped ELF and extracted binary.

## 2. Candidate `03_armcode.decoded.bin` Hook Candidates

| Role | Address | Mode / Alignment | Call Graph & Verified Behavior | Trampoline Size |
| --- | --- | --- | --- | --- |
| **YUV Address Converter** (`Segment_YCIn_AdrConv`) | `0x0000823a` | Thumb-2 (2B aligned) | Converts MN103 `ulSrcAdrY`/`ulSrcAdrC` into `0x30000000..0x3fffffff` ARM window. Verified live in Unicorn. | 10 B (`NOP` + `LDR.W PC`) |
| **Table initializer** | `0x00026b1a` | Thumb-2 | Mode 1 calls this without a demonstrated frame pointer or length. Preserve the entire routine. | Disabled |
| **JPEG Memory Arrange** (`Arrange JPEG memory OK!`) | `0x000130e8` | Thumb-2 (4B aligned) | Calls 11 helpers (`FUN_000112fc`..`FUN_00027c66`); also logs `TOUCH RELEASE`, `TOUCH FLICK`, `KEY RELEASED`. | 8 B (`LDR.W PC`) |
| **Touch Hitbox Check** | `0x0001371c` | Thumb-2 (4B aligned) | Checks `x ∈ [132, 509], y ∈ [390, 430]` on `720×480` panel; called by `FUN_0001197a` & `FUN_00012330`. Stock Thumb caller at `0x11a42` replayed through the branch after return in Unicorn. | 8 B (`LDR.W PC`) |
| **ARM UI / Tile Event Loop** | `0x0011e2cc` | Thumb-2 (4B aligned) | Iterates `0x13c` (316) UI/tile slots (`DAT_0011e3cc`), logs `TOUCH RELEASE`/`FLICK` & `LEFT`/`RIGHT`/`KEY RELEASED`. | 8 B (`LDR.W PC`) |
| **SD / File Open & Read** (`netmw_wlv_dlna_file_open` / `_data`) | `0x000285b4` | Thumb-2 (4B aligned) | 10 callees (`FUN_000284f2`, `FUN_0010c49c`, `FUN_00110154`, etc.); ARM-side SD file open/read path paired with `arm - init sdcard` in `FUN_00026b1a`. | 8 B (`LDR.W PC`) |
| **Display Mode Controller** (`netmw_clear_wlv_disp_mode`) | `0x001144ca` | Thumb-2 (2B aligned) | Called by `FUN_000249e0` & `FUN_00024a32`; fans out to 27 display/OSD helpers (`FUN_00104dbc`..`FUN_0011868e`). | 10 B (`NOP` + `LDR.W PC`) |
| **Screen Startup Dispatcher** (`startup screen %d`) | `0x00013bfe` | Thumb-2 (2B aligned) | Called by `FUN_000273ac`; dispatches screen init (`FUN_001a76ac`, `thunk_FUN_00015424`). | 10 B (`NOP` + `LDR.W PC`) |
| **IPC Message Receiver** (`recv msg=0x%x`) | `0x00049224` | Thumb-2 (4B aligned) | Called by `FUN_0003702e`; receives MN103 ↔ ARM IPC command words. | 8 B (`LDR.W PC`) |

## 2c. Video Recording Boundary (Task 15 — Passive Observer Only)

The word 43 entry is a lifecycle observer, not an effect-processing video hook. It never writes frame pixels or calls `process_frame`; no stock movie caller is installed and the UI has no recording screen. See the [Video Support Audit](VIDEO_SUPPORT.md) for the still-effect inventory and parity prerequisites.

Preview word 36 (`gm1_preview_frame`) and still capture word 33 (`gm1_capture_frame`) do **not** establish a movie callback. Stock firmware retains recording, encoding, audio, and file ownership.

| Boundary property | Status | Evidence / Constraint |
| --- | --- | --- |
| Start / Stop / Cancel lifecycle | **Unknown on physical body** (offline contract defined) | Modeled via opt-in dispatch word 43 (`gm1_video_hook` events `1=START`, `3=STOP`, `4=ABORT`). No stock movie trampoline installed by default. |
| Frame handoff format & stride | **Inferred** (`YUYV` 4:2:2 or `NV12` 4:2:0) | Adapter validates `owner == 1`, even `width >= 2`, `stride >= min_stride`, and `bytes >= min_bytes`; rejects unknown fourCCs (`INVALID`) without mutating pixels. |
| Timestamps & audio sync | **Unknown on physical body** | Stock firmware owns encoder timestamps and audio track muxing; observer never delays or buffers frames. |
| Buffer ownership & release | **Contract-enforced** | Borrowed read-only `CameraFrame` pointer is handed synchronously to stock `VideoFrameSink` at most once per valid frame and never retained after return. |
| Still-shot isolation | **Verified offline (host + Unicorn)** | Uses dedicated `VIDEO_IN_USE` lock and `VideoStats` (`36 B`); never touches `RUNTIME_IN_USE`, `shot_counter`, roll counters, or settings sectors. |

## 2b. Inferred `03_armcode.decoded.bin` Runtime RAM Structs (Ghidra Literal-Pool Trace)

| Symbol / Role | Literal Pool Site | Resolved RAM Address | Candidate Field Offsets (from `build/ghidra_armcode_decompiled.c`) |
| --- | --- | --- | --- |
| **UI State Struct** (`FUN_0011e2cc`) | `DAT_0011e3b0` | `0x002c4cc0` | `+0x1c`: active tile count (`uint`); `+0x58`/`+0x5c`: current screen/input state words |
| **UI Tile Descriptor Array** (`FUN_0011e2cc`) | `DAT_0011e3c8` | `0x003a3534` | `0x10`-byte stride per tile: `*(tile + 0x14) + 0x28` = tile visibility flag; `*(*(tile + 0x1c) + 0xc) + 8` = OSD pixel buffer pointer |
| **Shared UI / YUV Pool Descriptor** (`FUN_0011e2cc` & `FUN_00026b1a`) | `DAT_0011e3cc` / `DAT_00026e74` | `0x0039f374` | Cross-referenced by both the UI event loop and table initializer |
| **SD / File I/O Context & Mount State** (`FUN_000285b4`) | `DAT_0002868c` / `DAT_00028690` | `0x002cf7d4` / `0x003dd384` | `*(0x003dd384 + 0x88)` = SD card mounted flag (`!= 0`); `0x003dd350` (`DAT_00028b84`) = SD I/O buffer base; path prefix `0x5c 0x44 0x4c` (`\DL...`) |
| **MN103 ↔ ARM IPC Mailbox** (`FUN_00049224`) | `DAT_00049230` | `0x002b85dc` | `+0x24`: `param_1` command word; `+0x28`: `param_2` payload word; `+0x2c`: `0` ACK/ready flag |

## 3. Platform adapter contract

Default packages install no hooks. The opt-in patcher redirects only the touch hitbox for emulator experiments. No stock path currently supplies the following calls. Do not enable touch before platform initialization.

| Dispatch word | Platform responsibility |
| --- | --- |
| 30 | Call cold start once with interrupts and other workers excluded, a separate stack and a reserved arena. Require STR1. Establish ARM visibility of the linked address first. |
| 31 | Submit a LiveFrame with CPU-owned packed YUYV, a dedicated back plane, normalized telemetry and at most one decoded input. On success present the custom plane or restore stock if bit 0 is set. Keep stock visible on errors. Consume bits 8–15 for side effects. Effect 5 already cloned the current frame. |
| 32 | Supply a synchronous SD service on a worker. Use for configuration-only transfers. For a saved custom grade use words 34 and 35. Require exact 512-byte transfers and atomic file replacement. Load external LUT and neural model bytes via words 23 and 24. |
| 33 | Submit a CameraFrame after producer completion and cache synchronization, before encoder ownership. Return the stage mask, then resume the normal encoder path exactly once. Mode A assumes ISP grading upstream. Bit 9 reports a lab pass. Bit 10 requests a deferred word 32 configuration write for an advanced film roll. |
| 34 | On effect 4 submit the zero-based slot in bits 5–7, an SD service and 431,256 bytes of aligned caller scratch before further edits. The snapshot includes the baked cube, editable source, configuration and bound Studio sector. |
| 35 | At mount, before UI edits, restore the active configuration, paired source and bound Studio sector through the read service with 215,634 bytes of scratch. A missing or mismatched set returns 1 without changing the runtime. Version 1 sidecars retain the legacy configuration-only binding and use word 37 for Studio settings. |
| 36 | Grade a disposable CPU-owned YUYV preview copy using the word 33 descriptor. Drop it on contention. Never pass the stock front plane or active producer buffer. See [Analog Lab](ANALOG_LAB.md). |
| 37–41 | Studio persistence, audio, brackets, metadata and snap focus. See the [Studio adapter contract](STUDIO.md#capture-adapter). |
| 42 | Optional synchronous [save acknowledgement](STUDIO.md#save-acknowledgement) in place of word 33. Do not call both for one exposure. |
| 43 | Opt-in passive video recording observer (`gm1_video_hook`). Observes `START`/`FRAME`/`STOP`/`ABORT` with bounded `VideoStats`, passes valid `YUYV`/`NV12` frames through unchanged to `VideoFrameSink` once without retaining pointers, and leaves still-shot state untouched. Keep disabled until physical recording qualification under [BRINGUP.md](BRINGUP.md). |
| 44 | Strict MN103 → ARMv7-A IPC command dispatcher (`gm1_ipc_dispatch(cmd, arg)`). Allowlists `0=PING` (returns `STR1` with zero `LUT_ARENA` touch), `1=COLD_START`, `2=LIVE_FRAME`, `3=CAPTURE_FRAME`, `4=PREVIEW_FRAME`, `5=SELECT_SLOT` (`0..14`), `6=SET_FALLBACK` (`0=CustomShellActive`, `1=StockFallbackMode`), `7=EXPORT_GM1_ISP_LUT` (2,284-byte canonical 8-bank `9×9×9` table), `8=RELOAD_STAGE3B_CONFIG` (decodes 512 B `STORM1_CFG.BIN` from `0xB31F_EA00` via stock `0x0003_0AC9` L1+UniPhier-L2 invalidate, re-bakes Photo Styles `1..5`, flushes via `0x0003_0AF3`), and `9=RENDER_OSD_BUFFER` (renders 720×480 ARGB8888 HUD into external SDRAM + `0x0003_0AF3` flush for `AVIO_PLANE_SetGfxDisplaySource` `0x7bce16a7`). Commands `2`/`3`/`4` wrap reads with `0x0003_0AC9` invalidate and writes with `0x0003_0AF3` clean-invalidate. |
| 45 | Native GM1 `03_armcode` IPC callback adapter (`gm1_ipc_native_callback(payload_ptr, payload_len)`). Matches stock `0x00024376` `blx` ABI for unused service ID `0x8013`, unpacking 8-byte `[cmd, arg]` or 12-byte `[cmd, arg, reply_ptr_mn103]` into `gm1_ipc_dispatch`. When `reply_ptr_mn103 != 0`, validates & translates it, writes `[status, 0x53545231]`, and executes `DCCMVAC` (`clean_dcache_range`) so MN103 sees synchronous completion in SDRAM. Verified end-to-end through stock `0x0000607c`, `0x0002428a`, `0x00024028`, and `0x00024376` in Unicorn. |

The worker must reserve its scratch separately from the arena, live frame, capture and display buffers. The SD driver receives synchronous operations. Begin (0) creates a private transaction for the slot path. Append (1) writes cube chunks of up to 512 bytes. Stage config (2) stores the configuration, stage source (5) stores the Q12 file and stage tools (6) stores the Studio sector. Commit (3) publishes all four together and abort (4) discards them. Return exact byte counts on transfers and zero on successful control operations. Keep every previous file recoverable until commit succeeds. The driver is responsible for recovery after power loss. No real camera driver has been verified.

The .q12 file contains four magic bytes, a little-endian look digest, 35,937 little-endian RGB u16 triples and a trailing IEEE CRC32 over all preceding bytes. Version 2 magic (51 33 33 02) binds the first 508 config bytes with the five roll counters zeroed and all five Studio banks with mutable roll state bytes 170–173 excluded. Version 1 magic (51 33 33 01) remains readable with its configuration-only digest. Restoring the source applies the saved slider and Studio settings once. The exported .cube already includes the grade. Roll counter changes alone do not invalidate the bound digest and may still be saved through words 32 and 37.

Use the C layouts in [camera.rs](../crates/gm1-firmware/src/camera.rs). Bytes and stride must exactly match packed YUYV. Reject padded or planar sources until adapted. BUSY (0xfffffffe) means no ownership was acquired. Drop a busy preview and retry pending input or SD work. INVALID (0xffffffff) means reject the descriptor. Both require checking before decoding bitfields. The emulator injects synthetic camera events and an SD service. Its separate mappings do not prove physical aliasing or exclusive DMA access.

The vendor USB window probe reads a program prefix. Runtime traces require an independently established live memory source. Verify actual input codes, RTC layout, sensor units, LCD format and buffer rotation, encoder handoff and mounted filesystem API before binding these calls.
