# DMC-GM1 Update Acceptance vs. Packaging Matrix (P0.4)

> **Rule:** Container integrity (`CRC32`, `SHA-256`, AES-5 round-trip) proves **packaging only**. It does **not** prove that a physical DMC-GM1 will accept, flash, boot, or safely run the candidate image. Every item marked **UNKNOWN (BLOCKING)** or **INFERRED (BLOCKING)** must be resolved with GM1-specific evidence before any physical write is considered.

Sources reviewed offline:
- `vendor/lumix-firmware-research/docs/gm1-reproduction.md`
- `vendor/lumix-firmware-research/docs/gm1-program-analysis.md`
- `vendor/lumix-firmware-research/docs/factory-programming.md`
- `tools/patcher/build_fw.py` & `docs/DAY1_HOOK_MAP.md`

| Dimension | Assumption / Mechanism | Classification | Evidence & Scope | Blocking? |
|---|---|---|---|---|
| **Model & Variant** | Target is `DMC-GM1` (`v1.1`, official `GM1__V11.bin` SHA-256 `3e8b4aab...30d90`), excluding `GM1S` and `GM1EF-A` mismatch | **DEMONSTRATED** (offline) / **UNKNOWN** (arriving body) | Official `GM1__V11.bin` verified locally; arriving body's exact variant/region not yet inspected. | **YES** (verify on arrival) |
| **Outer Container Integrity** | Outer digest selector `3` is IEEE CRC32 over bytes `0x200..` stored at `0x40` | **DEMONSTRATED** | Independently reproduced on official `GM1__V11.bin` and verified in `build_fw.py` / `test_patcher.py`. | No (packaging only) |
| **Component Cipher** | Cipher selector `3` is 5-round AES-128-CBC with per-entry IV at entry offset `60` and key at flash `0x405ab460` (`RAM 0x70007bdc`) | **DEMONSTRATED** | All 6 official components decode to their exact directory SHA-256s; `program` & `program2` match physical USB captures byte-for-byte. | No (packaging only) |
| **Component Digest Check** | Native updater verifies SHA-256 of each decoded component against directory offset `28` (`0x7bd49ba5` -> `0x402885a1`) | **DEMONSTRATED** (static) | Traced in `program2` and reproduced offline by `panasonic_v2_decode.py`. | No (packaging only) |
| **Directory ECDSA P-256 Signature** | Directory `0x2a0..0x514` is signed with little-endian ECDSA P-256 (`0x220..0x260`, pubkey `0x7be1ce64`); failed sig aborts before decode | **DEMONSTRATED** | Verified in Python & LibreSSL 3.3.6; **no private signing key exists**, so `build_fw.py` emits an **unsigned** image (`marker[0] = 0`). | **YES (BLOCKING)** |
| **Unsigned Marker Policy (`0x70903814`)** | Updater skips ECDSA check when inner marker first byte is `0` AND runtime byte `0x70903814 == 0` (`0x7bd4a2ef`) | **INFERRED** (static) / **UNKNOWN** (physical GM1) | Statically traced in `program2`; complete lifetime/writers of `0x70903814` and physical GM1 acceptance on a stock unmodified body are **not demonstrated** (GM1S AHX flip is a different model). | **YES (BLOCKING)** |
| **Component Omissions (`other`, `eep`)** | `build_fw.py` emits **4 components** (`program`, `guires`, `program2`, `armcode`) from a **6-component** official source, omitting `other` (`3.67 MB`) and `eep` (`393 KB`) | **UNKNOWN** | Offline packager emits valid v2 directory for 4 entries; how the physical GM1 updater treats omitted `other`/`eep` entries (skip vs error vs partial erase) is **unverified**. | **YES (BLOCKING)** |
| **Program Length Shortening (`0x880000` vs `0x900000`)** | `build_fw.py` truncates `program` by `0x80000` bytes (512 KiB tail) compared to official 9 MiB `program` | **UNKNOWN** | Zero-hook candidate still differs from stock in `program` length and rebuilt LUTs (`program`, `guires`, `program2`); updater erase boundaries and tail bank preservation are **unverified**. | **YES (BLOCKING)** |
| **Erase Boundaries & Preserved Banks** | Updater erases only declared component ranges without disturbing calibration / EEP / unreferenced banks | **UNKNOWN** | Static NOR erase/program routines (`0x7bd1b0b0` / `0x7bd1b116`) identified for AHX, but full normal-updater erase granularity and partial-component safety are **unverified** on GM1. | **YES (BLOCKING)** |
| **ARM Code Cave & Boot/Callback Execution** | Injecting ARM payload at `0x002d2000` in `armcode` boots cleanly and reaches stock init / callbacks safely | **INFERRED** (Unicorn) / **UNKNOWN** (physical GM1) | Verified in Unicorn ARMv7-A emulator only; physical addressability (`0x13000000` vs `0x33000000`), watchdog, cache coherency, and verified stock init path remain **unproven**. | **YES (BLOCKING)** |

## Summary Gate
- **Packaging checks passed offline:** Outer CRC32, 5-round AES-128-CBC round-trip, component SHA-256s, and official ECDSA P-256 verification.
- **Physical acceptance status:** **BLOCKED** by 7 unresolved items above (unsigned policy byte on stock GM1, 4-vs-6 component omission policy, `0x80000` program tail erase policy, bank preservation, arriving variant confirmation, and unverified recovery route). **Do not use the arriving camera to discover whether a modified package is accepted.**
