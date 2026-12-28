#!/usr/bin/env python3
"""Generate a valid 512-byte CRC32-signed ``STORM1_CFG.BIN`` for GM-STORM1 Stage 4a.

Matches ``gm1_ui_core::StormConfig::encode()`` / ``decode()`` bit-for-bit:
- Bytes 0..4:   magic ``STM1``
- Byte  4:      version ``1``
- Byte  5:      active_slot (0..4)
- Byte  6:      quick_menu_mode (0=split grid, 1=compact top bar)
- Byte  7:      ui_palette
- Bytes 16..416: 5 custom slots (80 B each, mapped to GM1 Photo Styles 1..5 in Stage 4a)
- Bytes 416..506: AnalogLab tail bytes (5 * 18 B)
- Bytes 508..512: trailing IEEE CRC32 over bytes 0..508
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from pathlib import Path
import struct
import zlib

STORM_CFG_BYTES = 512
CUSTOM_SLOT_COUNT = 5
LUT_NAME_LEN = 24

FILM_RECIPES = [
    "Kodak2383",
    "ClassicChrome",
    "Portra400",
    "AcrosMono",
    "Cinestill800T",
    "ClassicNeg",
    "EternaCinema",
    "KodakGold200",
    "FujiPro400H",
    "FujiVelvia50",
    "TriX400",
    "IlfordHp5",
    "Digicam2003",
    "Mac1984Atkinson",
    "GameBoy1998",
]
RECIPE_BY_LOWER = {name.lower(): idx for idx, name in enumerate(FILM_RECIPES)}


@dataclass
class SlotSpec:
    lut_index: int
    name: str = ""
    opacity_pct: int = 100
    contrast: int = 0
    highlights: int = 0
    shadows: int = 0
    saturation: int = 0
    hue_shift_deg: int = 0
    wb_temp: int = 0
    wb_tint: int = 0
    engine_mode: int = 0  # 0=ModeA_HybridIsp, 1=ModeB_SoftwareNeon, 2=ModeB17_L1Cache


def resolve_recipe(token: str) -> int:
    if token.isdigit():
        idx = int(token)
        if not (0 <= idx < len(FILM_RECIPES)):
            raise ValueError(f"Recipe index out of range 0..14: {idx}")
        return idx
    key = token.strip().lower().replace("-", "").replace("_", "")
    if key in RECIPE_BY_LOWER:
        return RECIPE_BY_LOWER[key]
    raise ValueError(f"Unknown film recipe {token!r}; expected one of {', '.join(FILM_RECIPES)}")


def encode_storm1_cfg(
    slots: list[SlotSpec],
    active_slot: int = 0,
    quick_menu_mode: int = 0,
    ui_palette: int = 0,
) -> bytes:
    if len(slots) != CUSTOM_SLOT_COUNT:
        raise ValueError(f"Expected {CUSTOM_SLOT_COUNT} slots, got {len(slots)}")
    if not (0 <= active_slot < CUSTOM_SLOT_COUNT):
        raise ValueError(f"active_slot must be in 0..4, got {active_slot}")

    buf = bytearray(STORM_CFG_BYTES)
    buf[0:4] = b"STM1"
    buf[4] = 1
    buf[5] = active_slot
    buf[6] = quick_menu_mode & 1
    buf[7] = ui_palette & 0xFF

    for i, s in enumerate(slots):
        pos = 16 + i * 80
        buf[pos] = s.lut_index & 0xFF
        raw_name = (s.name or FILM_RECIPES[s.lut_index]).upper().encode("ascii", "ignore")[:LUT_NAME_LEN]
        buf[pos + 1] = len(raw_name)
        buf[pos + 2 : pos + 2 + len(raw_name)] = raw_name

        p = pos + 2 + LUT_NAME_LEN
        buf[p + 0] = max(0, min(100, s.opacity_pct))
        buf[p + 1] = s.contrast & 0xFF
        buf[p + 2] = s.highlights & 0xFF
        buf[p + 3] = s.shadows & 0xFF
        buf[p + 4] = s.saturation & 0xFF
        struct.pack_into("<h", buf, p + 5, s.hue_shift_deg)
        buf[p + 7] = s.wb_temp & 0xFF
        buf[p + 8] = s.wb_tint & 0xFF
        buf[p + 9] = 0  # dual_blend_pct
        buf[p + 10] = s.engine_mode & 0xFF
        buf[p + 11] = 0  # lut_b_index
        # Default packed 5-bit glitch amounts (55% = code 11 across 22 layers) + explicit flag 0xC0
        packed = bytearray(14)
        bit = 0
        for _ in range(22):
            code = 11  # 55 // 5
            for b in range(5):
                if (code >> b) & 1:
                    packed[(bit + b) // 8] |= 1 << ((bit + b) % 8)
            bit += 5
        buf[p + 17 : p + 29] = packed[:12]
        buf[p + 34 : p + 36] = packed[12:14]
        buf[p + 37] = 0xC0

    crc = zlib.crc32(buf[: STORM_CFG_BYTES - 4]) & 0xFFFFFFFF
    struct.pack_into("<I", buf, STORM_CFG_BYTES - 4, crc)
    return bytes(buf)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--slots",
        nargs=5,
        default=["TriX400", "FujiVelvia50", "KodakGold200", "ClassicNeg", "GameBoy1998"],
        help="5 recipe names or indices for GM1 Photo Styles 1..5 (Vivid..Portrait)",
    )
    parser.add_argument("--active-slot", type=int, default=0)
    parser.add_argument("--contrast", type=int, default=0, help="Contrast tweak applied to slot 0 (-100..100)")
    parser.add_argument("--out", type=Path, required=True, help="Output STORM1_CFG.BIN path")
    args = parser.parse_args()

    specs = [SlotSpec(lut_index=resolve_recipe(tok)) for tok in args.slots]
    specs[0].contrast = args.contrast
    raw = encode_storm1_cfg(specs, active_slot=args.active_slot)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(raw)
    crc = struct.unpack_from("<I", raw, STORM_CFG_BYTES - 4)[0]
    print(f"Wrote {args.out} ({len(raw)} B, CRC32=0x{crc:08x}): {[FILM_RECIPES[s.lut_index] for s in specs]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
