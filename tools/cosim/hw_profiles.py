"""Sanitized DMC-GM1 v1.1 hardware ground-truth profiles for 1:1 dual-CPU co-simulation.

Derived from read-only Service-USB (`04da:2370`, `tools/cosim/capture_hw_snapshot.py`)
measurements across 16 physical-camera states (P/A/S/M modes, Histogram ON/OFF, Quick HUD,
Q.MENU, Playback, Stock Menu, Video, AF Lock, and 4:3/RAW+Fine/16:9/1:1/ESHTR captures).
Contains only register/struct contracts and synthetic test geometry — zero private user data.
"""
from __future__ import annotations

from dataclasses import dataclass


# UniPhier AVIO hardware display controller MMIO (`0x9C01_6C00..0x9C01_6F00`)
AVIO_MMIO_BASE = 0x9C016C00
AVIO_REG_CTRL = 0x9C016C00         # Bit 1 (0x0002): live Histogram / overlay active
AVIO_REG_PLANE6_FB_HI = 0x9C016D20 # Active Plane 6 front buffer >> 16 (0x117C / 0x1192)
AVIO_REG_HISTO_SRC = 0x9C016E60    # Histogram hardware plane source word
AVIO_REG_HISTO_SIZE = 0x9C016E74   # Histogram hardware plane size (0x00400040 = 64x64 when ON)
AVIO_REG_PLANE_MASK = 0x9C016EAC   # Bit 29 (0x2000_0000) = Histogram plane, Bit 26 (0x0400_0000) = Video plane

AVIO_HISTO_ENABLE_BIT = 1 << 29
AVIO_VIDEO_ENABLE_BIT = 1 << 26
MN103_HISTO_SETTING_ADDR = 0x70102BAB  # 1 = Stock Histogram ON, 0 = OFF
MN103_PLAYBACK_FLAG_ADDR = 0x7092EB8C  # 1 = Playback mode, 0 = Live View / Menu
MN103_LAYER1_ENABLE_ADDR = 0x7092EBD4  # 1 = Playback Layer 1 active, 0xFFFFFFFF = Live View

# Silicon-verified AVIO MMIO register snapshots across camera states
AVIO_MMIO_PROFILES: dict[str, dict[int, int]] = {
    "mode_p_histo_on": {
        AVIO_REG_CTRL: 0x6D001142,
        AVIO_REG_PLANE6_FB_HI: 0x00001192,
        AVIO_REG_HISTO_SRC: 0xE0FC1026,
        AVIO_REG_HISTO_SIZE: 0x00400040,
        AVIO_REG_PLANE_MASK: 0x23930000,
    },
    "mode_p_histo_off": {
        AVIO_REG_CTRL: 0x6D001140,
        AVIO_REG_PLANE6_FB_HI: 0x0000117C,
        AVIO_REG_HISTO_SRC: 0x00007000,
        AVIO_REG_HISTO_SIZE: 0x01E00280,
        AVIO_REG_PLANE_MASK: 0x03930000,
    },
    "mode_m_hud": {
        AVIO_REG_CTRL: 0x6D001140,
        AVIO_REG_PLANE6_FB_HI: 0x0000117C,
        AVIO_REG_HISTO_SRC: 0x00007000,
        AVIO_REG_HISTO_SIZE: 0x01E00280,
        AVIO_REG_PLANE_MASK: 0x03930000,
    },
    "mode_playback": {
        AVIO_REG_CTRL: 0x6D001140,
        AVIO_REG_PLANE6_FB_HI: 0x00001192,
        AVIO_REG_HISTO_SRC: 0xFE001A66,
        AVIO_REG_HISTO_SIZE: 0x00F00168,
        AVIO_REG_PLANE_MASK: 0x03930000,
    },
    "mode_video": {
        AVIO_REG_CTRL: 0x6D001142,
        AVIO_REG_PLANE6_FB_HI: 0x00001192,
        AVIO_REG_HISTO_SRC: 0x00001A40,
        AVIO_REG_HISTO_SIZE: 0x00F00168,
        AVIO_REG_PLANE_MASK: 0x07930000,
    },
}


@dataclass(frozen=True)
class ShootingModeProfile:
    name: str
    mode_byte: int       # 0x70101224 (P=11, A=16, S=17, M=18)
    const_preview: int   # 0x7010156C
    playback_flag: int   # 0x7092EB8C
    layer1_enable: int   # 0x7092EBD4
    histo_setting: int   # 0x70102BAB
    tv_raw: int          # 0x700FC710
    av_raw: int          # 0x700FC70E
    iso_direct: int      # 0x700FC724


SHOOTING_MODE_PROFILES: dict[str, ShootingModeProfile] = {
    "P_histo_on": ShootingModeProfile("P_histo_on", 0x0B, 0, 0, 0xFFFFFFFF, 1, 2185, 853, 400),
    "P_histo_off": ShootingModeProfile("P_histo_off", 0x0B, 0, 0, 0xFFFFFFFF, 0, 2156, 853, 400),
    "A": ShootingModeProfile("A", 0x10, 0, 0, 0xFFFFFFFF, 0, 2639, 512, 400),
    "S": ShootingModeProfile("S", 0x11, 0, 0, 0xFFFFFFFF, 0, 1451, 1621, 400),
    "M": ShootingModeProfile("M", 0x12, 1, 0, 0xFFFFFFFF, 0, 1451, 512, 400),
    "Playback": ShootingModeProfile("Playback", 0x12, 0, 1, 1, 0, 1451, 512, 400),
}


@dataclass(frozen=True)
class Stage5CaptureProfile:
    name: str
    src_y_mn103: int
    y_stride: int
    width: int
    height: int
    fmt: int
    cosim_height: int  # Scaled height for fast Unicorn co-sim keeping exact width/stride/src_y


# All 6 silicon-verified Stage 5 `0x7bd2e505` capture geometries observed via Service-USB
STAGE5_CAPTURE_PROFILES: tuple[Stage5CaptureProfile, ...] = (
    Stage5CaptureProfile("fine_4_3_fullres", 0x92000040, 4736, 4592, 3448, 3, 128),
    Stage5CaptureProfile("fine_4_3_screennail", 0x93800000, 1472, 1440, 1080, 1, 128),
    Stage5CaptureProfile("raw_fine_rw2_preview", 0x92000000, 1920, 1920, 1440, 1, 128),
    Stage5CaptureProfile("aspect_16_9_screennail", 0x93800000, 1920, 1920, 1080, 1, 128),
    Stage5CaptureProfile("aspect_1_1_screennail", 0x93800000, 1088, 1080, 1080, 1, 128),
    Stage5CaptureProfile("eshtr_4_3_screennail", 0x93800000, 1472, 1440, 1080, 1, 128),
)


# Silicon-verified UniPhier `0x9C02_A000` default state (bank_sel=7, pages 16..31 unlocked, bit 8 = 0)
MEMPROT_SILICON_DEFAULTS = {
    "bank_sel": 7,
    "page_16_31_value": 0x0012,
    "locked_pages_bit8": (0,),
}


# Silicon-verified AF lock & touch-coordinate bounds from `af_lock` vs `mode_p_histo_on` capture:
#   - 0x700FC5C4: AF lock active state (`0` idle -> `3` locked)
#   - 0x700FC5DC..0x700FC5E8: AF box corners `(x0, y0, x1, y1) = (464, 324, 562, 414)`
#   - 0x70102A80: 640x480 touch/LCD coordinate bounds `(479 << 16) | 639`
AF_BOX_SILICON_FIXTURE = {
    "lock_addr": 0x700FC5C4,
    "lock_idle": 0,
    "lock_active": 3,
    "x0_addr": 0x700FC5DC,
    "y0_addr": 0x700FC5E0,
    "x1_addr": 0x700FC5E4,
    "y1_addr": 0x700FC5E8,
    "box_rect": (464, 324, 562, 414),
    "lcd_bounds_addr": 0x70102A80,
    "lcd_bounds_val": (479 << 16) | 639,
}
