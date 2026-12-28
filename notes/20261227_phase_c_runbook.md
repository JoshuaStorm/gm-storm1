# DMC-GM1 Phase-C Staged Hardware Bring-Up Runbook (2026-12-27)

> **Operator Risk Acknowledgement:** No independent external NOR-programmer or donor-body unbricking route exists yet ([RECOVERY_RECORD.md](../docs/RECOVERY_RECORD.md)). The body owner has explicitly accepted single-body risk to proceed through the staged Phase-C ladder below.
>
> **Hard Safety Rules Before Every Stage:**
> 1. Battery at **full 3/3 bars** (never flash on < 2 bars).
> 2. Clean FAT32 SD card formatted in-camera, containing **only** the single target `GM1__V11.bin` at root (delete `GM1__V11.bin` immediately after each stage completes!).
> 3. Never skip a stage. Only advance to the next stage after the current stage passes every check (cold boot without card, still shoot, movie record/stop, playback, Wi-Fi menu open, power off/on).
> 4. Keep both offline copies of your verified 32 MiB `flash32m.bin` backup untouched (`build/arrival_20261224/flash32m_backup/flash32m.bin` and `~/Documents/gm1_backup/`).

---

## Pre-Flight Verification (Run Once Before Stage 0a)

```sh
./tools/ci.sh --require-firmware
python3 tools/bringup/gm1_bringup.py verify-archive \
  build/arrival_20261224/flash32m_backup \
  ~/Documents/gm1_backup/flash32m_backup
```

---

## Stage 0a — ARM-Only Inert Payload (`hooks: []`, 1 Component)

**Goal:** Prove the camera's unsigned updater (`0x5c5b40 == 0x00`) accepts our 1-component `GM1__V11.bin`, flashes `03_armcode` with `CODE_CAVE` + extended `[0x025c]` cleanly, and boots identically to stock while leaving MN103 (`00_program`, `01_guires`, `02_program2`, `04_other`, `05_eep`) 100% untouched.

```sh
python3 tools/patcher/build_fw.py --stage 0a --out-dir build/dist_stage0a
python3 tools/bringup/gm1_bringup.py stage-sd --fw build/dist_stage0a/GM1__V11.bin --sd /Volumes/<SD_NAME>
python3 tools/bringup/gm1_bringup.py verify-sd --fw build/dist_stage0a/GM1__V11.bin --sd /Volumes/<SD_NAME>
```

**On-camera procedure:**
1. Eject SD cleanly, insert into GM1, Mode dial `P`, power ON, press **PLAYBACK** (`▶`) → confirm firmware update prompt (`Ver. 1.1` → `Ver. 1.1`) → **YES**.
2. Wait until update completes and camera reboots normally (do not touch battery/switches during flash).
3. Power OFF, remove SD card, delete `GM1__V11.bin` on Mac.
4. **Pass criteria:** Cold boot without SD, take 3 stills, record/stop a 5 s movie, open playback & Wi-Fi menu, power OFF/ON cleanly.

---

## Stage 0b — ARM-Only `cold_boot_passthrough` + `ipc_register_0x8013` (Zero `LUT_ARENA` Touch)

**Goal:** Prove our `0x00005d68` (`main()`) and `0x00007fb0` (µITRON Task 1 → `0x000154ac(0x8013, gm1_ipc_native_callback)`) trampolines execute cleanly on physical Cortex-A9 silicon with **zero reads or writes to `LUT_ARENA` (`0x33100000`)**.

```sh
python3 tools/patcher/build_fw.py --stage 0b --out-dir build/dist_stage0b
python3 tools/bringup/gm1_bringup.py stage-sd --fw build/dist_stage0b/GM1__V11.bin --sd /Volumes/<SD_NAME>
python3 tools/bringup/gm1_bringup.py verify-sd --fw build/dist_stage0b/GM1__V11.bin --sd /Volumes/<SD_NAME>
```

**Pass criteria:** Same as Stage 0a + confirm Wi-Fi / playback (ARM µITRON tasks) operate with zero hangs or reboots.

---

## Stage 1 — ARM-Only `cold_boot_init` + `ipc_register_0x8013` (Upper `pool10` `0x33100000`)

**Goal:** Prove `gm1_cold_start()` initializing `LUT_ARENA` (`0x33100000..0x33200000`, upper 1 MiB of `pool10`) is conflict-free across still shooting, burst, movie recording, playback, Wi-Fi, and sleep/wake.

```sh
python3 tools/patcher/build_fw.py --stage 1 --out-dir build/dist_stage1
python3 tools/bringup/gm1_bringup.py stage-sd --fw build/dist_stage1/GM1__V11.bin --sd /Volumes/<SD_NAME>
python3 tools/bringup/gm1_bringup.py verify-sd --fw build/dist_stage1/GM1__V11.bin --sd /Volumes/<SD_NAME>
```

**Pass criteria:**
- Cold boot, 10 stills (including high-speed burst), 30 s 1080p movie record/stop, playback zoom, Wi-Fi menu, sleep + wake, power OFF/ON.
- **If any anomaly occurs:** Immediately flash stock `firmware/official-gm1-v11/GM1__V11.bin` (or Stage 0b) via PLAYBACK update — MN103 is still 100% stock!

---

## Stage 2 — Full 4-Component Build (`gm1-v11-luts` + Live GM-STORM1 ARM Runtime)

**Goal:** Run the full 4-component package (`program` + `guires` + `program2` + `armcode`) combining `gm1-v11-luts.json` (10 saved LUTs + Opacity in `pool10` low `0x13000000..0x13020000`) with live GM-STORM1 ARM runtime in `pool10` upper `0x33100000..0x33200000` listening on native IPC `0x8013` (dispatch words `44` & `45`, supporting 12-byte synchronous reply mailbox + `DCCMVAC`).

```sh
python3 tools/patcher/build_fw.py --stage 2 --out-dir build/dist_stage2
python3 tools/bringup/gm1_bringup.py stage-sd --fw build/dist_stage2/GM1__V11.bin --sd /Volumes/<SD_NAME>
python3 tools/bringup/gm1_bringup.py verify-sd --fw build/dist_stage2/GM1__V11.bin --sd /Volumes/<SD_NAME>
```

**Pass criteria:**
- All Stage 1 checks pass.
- Native Photo Style / LUT slots and Opacity controls work cleanly with zero corruption (proving low `pool10` `0x13000000..0x13020000` and upper `pool10` `0x33100000..0x33200000` coexist cleanly on live silicon).
- Ready for Stage 3 (chaining the MN103 `0x7BCFC625` still-capture hook at `0x40830000` to send `0x8013` `CAPTURE_FRAME` commands to ARM).

---

## Stock Restore Procedure (Anytime MN103 Is Bootable)

Copy `firmware/official-gm1-v11/GM1__V11.bin` (or a 4-component exact-body stock restore with `0x0111` advertised) to the root of a clean SD card as **`GM1.upd`** and hold **`Q.MENU/DELETE + UP + PLAYBACK`** while powering ON (verified live on physical DMC-GM1 on 2026-12-27).

---

## Physical DMC-GM1 Bring-Up Results (2026-12-27)

| Stage | Result | Key Observation |
| --- | --- | --- |
| **Stage 0a** (`--stage 0a`, `0x0111` advertised) | **PASS** | Unsigned 1-component `armcode` flash accepted via PLAYBACK (`▶`); cold boot without SD normal. |
| **Stage 0b** (initial `0x0033FE00` stub, no `DCCMVAU`/`ICIALLU`) | **STALL → RECOVERED** | ARM stalled (no UI, power-off hung); **proved `GM1.upd` (`Q.MENU/DELETE + UP + PLAYBACK`) restores stock `03_armcode` cleanly**. Bisect via `0x002936a0` proved missing `DCCMVAU`+`ICIALLU` cache sync after stock `0x020c` copy. |
| **Cache-Coherent Rust `PING`** (`0x00293674` → `gm1_ipc_dispatch(0, 0)`) | **PASS** | First live execution of compiled Rust code in `CODE_CAVE` (`0x002db2c0`) on physical Cortex-A9 silicon; full UI, shooting, and power-off normal. |
| **Stage 1** (`--stage 1`: `cold_boot_init` + `ipc_register_0x8013`) | **PASS** | `gm1_cold_start()` initialized `LUT_ARENA` (`0x33100000..0x33200000`) + Task 1 registered `0x8013`; stills, movie, UI, power-off all clean. |
| **Stage 2** (`--stage 2`: full 4-component `gm1-v11-luts` + GM-STORM1 ARM) | **PASS** | Full 4-component `27.4 MiB` flash succeeded (`0x5c5b40 == 0x00` preserved); low `pool10` (`gm1-v11-luts`) and upper `pool10` (`LUT_ARENA`) coexist cleanly. Ready for Stage 3a (MN103 → ARM `0x8013` capture bridge). |
