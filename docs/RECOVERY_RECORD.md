# DMC-GM1 Recovery Route Record (P0.1)

> **Status: BLOCKED — NO INDEPENDENT RECOVERY ROUTE DEMONSTRATED.**
> Until an independent stock restore is demonstrated on a matching test body (or qualified service recovery is confirmed), **all physical camera work remains strictly read-only**. Do not stage or flash experimental images to the arriving body.

## 1. Target Body Identification (Observed 2026-12-25 — Read-Only)
| Field | Value | Rule |
|---|---|---|
| Model | `DMC-GM1` (confirmed physically on bottom plate; not `DMC-GM1S` or `DMC-GM5`) | Matches [Panasonic GM1 download listing](https://av.jpn.support.panasonic.com/support/global/cs/dsc/download/fts/dl/gm1.html) (not `GM1EF-A`) |
| Region / Variant | Japanese domestic body (Japanese bottom-plate labeling & stock menus) | Same market variant studied by `vendor/lumix-firmware-research` |
| Installed Firmware | Displayed `Ver. 1.1` (internal revision `0110` vs. `0111` pending `DMW-USBC1` readback) | Pinned official `GM1__V11.bin` SHA-256 `3e8b4aab...30d90` |
| Service State | Normal consumer mode (clean Lumix-logo shutdown, no persistent yellow `!` triangle) | Temporary service-mode entry required for `04da:2370` once USB cable arrives |
| Serial / Body ID | *Kept private offline (never committed to git)* | Never commit identifiers or dumps |

## 2. Independent Recovery & Service Options
| Option | Status | What Must Already Work | Evidence / Blocker |
|---|---|---|---|
| **Panasonic Authorized Service** | **Unconfirmed** | Nothing (board swap or factory jig) | GM1 is discontinued; verify mainboard/reprogramming availability and turnaround cost before risking any body. |
| **External NOR Flash Programmer (desolder / test-pad clip)** | **Not established** | Hardware access to 32 MiB NOR flash + verified 32 MiB same-body dump | Board pinout, flash part number, and in-circuit clip feasibility are unverified for this body revision. |
| **Processor ROM Bootloader (USB / UART strap)** | **Unknown** | Processor mask ROM only | No documented Panasonic MN103/ARM ROM loader strap or protocol has been established ([factory-programming.md](../vendor/lumix-firmware-research/docs/factory-programming.md)). |
| **Firmware-Resident `GM1.AHX` / `GM1E.AHX` S3 Loader** | **Insufficient for boot failure** | Intact startup code, SD reader, and NOR writer (`0x40158fe8` / `0x7bd235f9`) | Firmware-resident: cannot recover corrupted startup firmware. GM5 owner-reported AHX restore and GM1S policy flip do **not** establish GM1 recovery. |
| **Firmware-Resident Startup `GM1.upd` (Q.Menu + UP + Playback)** | **Insufficient for boot failure** | Intact startup wrapper, SD reader, and unsigned-update policy byte (`0x70903814 == 0`) | Requires working startup firmware and prior policy unlock; actual unbricking via `.upd` is untested. |
| **Service-USB (`04da:2370`) Probe / Capture** | **Read-only (not a writer)** | Booted camera + live Service-USB interface | `run_gm1_usb_probe.sh` reads `program` (9 MiB) and `secondary` (3.375 MiB) only; cannot write flash or recover a dead body. |

## 3. What Survives a Failed Boot & Calibration Preservation
- **After a failed boot:** If the main startup bank (`0x40000000`) or secondary updater (`0x41400000`) is corrupted, neither Service-USB (`04da:2370`), normal SD playback update, `GM1.upd`, nor `GM1.AHX` is guaranteed to remain reachable.
- **Calibration & individual settings:** Total flash is **32 MiB**. Per-body sensor/AF/shutter calibration, serial identity, and user settings live in flash sectors **not** present in the official `GM1__V11.bin` update and **omitted** by the 9 MiB + 3.375 MiB Service-USB reads.
- **Required backup before any write trial:** A **complete, verified 32 MiB same-body flash backup** archived in two independent locations (distinct from the 9 MiB `program` + 3.375 MiB `secondary` reads). Note that `GM1.AHX` mode 0 and `GM1E.AHX` mode 3 overwrite the final data/calibration sectors unless excluded by an internal writer mode.

## 4. Sourcing a Matching Test Body
- Before any target flash write is ever attempted, acquire a separate, expendable **DMC-GM1** (matching exact body revision & region, **not** GM1S/GM5) from used camera marketplaces (e.g., KEH, MPB, Map Camera / Japanese used listings — cosmetic/LCD-wear bodies are acceptable if mainboard, USB, and SD slot work).
- Rehearse a full stock restoration independent of normal boot on that test body, verifying cold boot without card, firmware version, preserved calibration, settings, and repeated `verify-backup` readbacks.

## 5. Open Blockers (Must Close Before Any Write)
1. No verified 32 MiB full-flash readback/backup method is implemented in this repository.
2. No processor-ROM or external-programmer recovery route has been demonstrated on a DMC-GM1.
3. No matching spare DMC-GM1 test body is currently on hand for recovery rehearsal.
4. **Decision:** Keep the arriving DMC-GM1 strictly **stock and read-only**.
