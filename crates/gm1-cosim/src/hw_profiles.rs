//! Sanitized DMC-GM1 v1.1 hardware ground-truth profiles for 1:1 dual-CPU co-simulation.
//!
//! Derived from read-only Service-USB (`04da:2370`, `tools/cosim/capture_hw_snapshot.py`)
//! measurements across 16 physical-camera states (P/A/S/M modes, Histogram ON/OFF, Quick HUD,
//! Q.MENU, Playback, Stock Menu, Video, AF Lock, and 4:3/RAW+Fine/16:9/1:1/ESHTR captures).
//! Contains only register/struct contracts and synthetic test geometry — zero private user data.

/// UniPhier AVIO hardware display controller MMIO (`0x9C01_6C00..0x9C01_6F00`).
pub const AVIO_MMIO_BASE: u32 = 0x9C01_6C00;
/// Bit 1 (`0x0002`): live Histogram / overlay active.
pub const AVIO_REG_CTRL: u32 = 0x9C01_6C00;
/// Active Plane 6 front buffer `>> 16` (`0x117C` / `0x1192`).
pub const AVIO_REG_PLANE6_FB_HI: u32 = 0x9C01_6D20;
/// Histogram hardware plane source word.
pub const AVIO_REG_HISTO_SRC: u32 = 0x9C01_6E60;
/// Histogram hardware plane size (`0x0040_0040` = 64×64 when ON).
pub const AVIO_REG_HISTO_SIZE: u32 = 0x9C01_6E74;
/// Bit 29 (`0x2000_0000`) = Histogram plane, Bit 26 (`0x0400_0000`) = Video plane.
pub const AVIO_REG_PLANE_MASK: u32 = 0x9C01_6EAC;

pub const AVIO_HISTO_ENABLE_BIT: u32 = 1 << 29;
pub const AVIO_VIDEO_ENABLE_BIT: u32 = 1 << 26;
/// `1` = Stock Histogram ON, `0` = OFF.
pub const MN103_HISTO_SETTING_ADDR: u32 = 0x7010_2BAB;
/// `1` = Playback mode, `0` = Live View / Menu.
pub const MN103_PLAYBACK_FLAG_ADDR: u32 = 0x7092_EB8C;
/// `1` = Playback Layer 1 active, `0xFFFFFFFF` = Live View.
pub const MN103_LAYER1_ENABLE_ADDR: u32 = 0x7092_EBD4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvioMmioProfile {
    pub name: &'static str,
    pub ctrl: u32,
    pub plane6_fb_hi: u32,
    pub histo_src: u32,
    pub histo_size: u32,
    pub plane_mask: u32,
}

/// Silicon-verified AVIO MMIO register snapshots across camera states.
pub const AVIO_MMIO_PROFILES: &[AvioMmioProfile] = &[
    AvioMmioProfile {
        name: "mode_p_histo_on",
        ctrl: 0x6D00_1142,
        plane6_fb_hi: 0x0000_1192,
        histo_src: 0xE0FC_1026,
        histo_size: 0x0040_0040,
        plane_mask: 0x2393_0000,
    },
    AvioMmioProfile {
        name: "mode_p_histo_off",
        ctrl: 0x6D00_1140,
        plane6_fb_hi: 0x0000_117C,
        histo_src: 0x0000_7000,
        histo_size: 0x01E0_0280,
        plane_mask: 0x0393_0000,
    },
    AvioMmioProfile {
        name: "mode_m_hud",
        ctrl: 0x6D00_1140,
        plane6_fb_hi: 0x0000_117C,
        histo_src: 0x0000_7000,
        histo_size: 0x01E0_0280,
        plane_mask: 0x0393_0000,
    },
    AvioMmioProfile {
        name: "mode_playback",
        ctrl: 0x6D00_1140,
        plane6_fb_hi: 0x0000_1192,
        histo_src: 0xFE00_1A66,
        histo_size: 0x00F0_0168,
        plane_mask: 0x0393_0000,
    },
    AvioMmioProfile {
        name: "mode_video",
        ctrl: 0x6D00_1142,
        plane6_fb_hi: 0x0000_1192,
        histo_src: 0x0000_1A40,
        histo_size: 0x00F0_0168,
        plane_mask: 0x0793_0000,
    },
];

pub fn avio_profile(name: &str) -> &'static AvioMmioProfile {
    AVIO_MMIO_PROFILES
        .iter()
        .find(|p| p.name == name)
        .expect("unknown AVIO profile")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShootingModeProfile {
    pub name: &'static str,
    /// `0x7010_1224` (`P = 0x0B`, `A = 0x10`, `S = 0x11`, `M = 0x12`).
    pub mode_byte: u8,
    /// `0x7010_156C`.
    pub const_preview: u8,
    /// `0x7092_EB8C`.
    pub playback_flag: u32,
    /// `0x7092_EBD4`.
    pub layer1_enable: u32,
    /// `0x7010_2BAB`.
    pub histo_setting: u8,
    /// `0x700F_C710`.
    pub tv_raw: u16,
    /// `0x700F_C70E`.
    pub av_raw: u16,
    /// `0x700F_C724`.
    pub iso_direct: u16,
}

pub const SHOOTING_MODE_PROFILES: &[ShootingModeProfile] = &[
    ShootingModeProfile {
        name: "P_histo_on",
        mode_byte: 0x0B,
        const_preview: 0,
        playback_flag: 0,
        layer1_enable: 0xFFFF_FFFF,
        histo_setting: 1,
        tv_raw: 2185,
        av_raw: 853,
        iso_direct: 400,
    },
    ShootingModeProfile {
        name: "P_histo_off",
        mode_byte: 0x0B,
        const_preview: 0,
        playback_flag: 0,
        layer1_enable: 0xFFFF_FFFF,
        histo_setting: 0,
        tv_raw: 2156,
        av_raw: 853,
        iso_direct: 400,
    },
    ShootingModeProfile {
        name: "A",
        mode_byte: 0x10,
        const_preview: 0,
        playback_flag: 0,
        layer1_enable: 0xFFFF_FFFF,
        histo_setting: 0,
        tv_raw: 2639,
        av_raw: 512,
        iso_direct: 400,
    },
    ShootingModeProfile {
        name: "S",
        mode_byte: 0x11,
        const_preview: 0,
        playback_flag: 0,
        layer1_enable: 0xFFFF_FFFF,
        histo_setting: 0,
        tv_raw: 1451,
        av_raw: 1621,
        iso_direct: 400,
    },
    ShootingModeProfile {
        name: "M",
        mode_byte: 0x12,
        const_preview: 1,
        playback_flag: 0,
        layer1_enable: 0xFFFF_FFFF,
        histo_setting: 0,
        tv_raw: 1451,
        av_raw: 512,
        iso_direct: 400,
    },
    ShootingModeProfile {
        name: "Playback",
        mode_byte: 0x12,
        const_preview: 0,
        playback_flag: 1,
        layer1_enable: 1,
        histo_setting: 0,
        tv_raw: 1451,
        av_raw: 512,
        iso_direct: 400,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stage5CaptureProfile {
    pub name: &'static str,
    pub src_y_mn103: u32,
    pub y_stride: u32,
    pub width: u32,
    pub height: u32,
    pub fmt: u32,
    /// Scaled height for fast Unicorn co-sim keeping exact width/stride/src_y.
    pub cosim_height: u32,
}

/// All 6 silicon-verified Stage 5 `0x7bd2e505` capture geometries observed via Service-USB.
pub const STAGE5_CAPTURE_PROFILES: &[Stage5CaptureProfile] = &[
    Stage5CaptureProfile {
        name: "fine_4_3_fullres",
        src_y_mn103: 0x9200_0040,
        y_stride: 4736,
        width: 4592,
        height: 3448,
        fmt: 3,
        cosim_height: 128,
    },
    Stage5CaptureProfile {
        name: "fine_4_3_screennail",
        src_y_mn103: 0x9380_0000,
        y_stride: 1472,
        width: 1440,
        height: 1080,
        fmt: 1,
        cosim_height: 128,
    },
    Stage5CaptureProfile {
        name: "raw_fine_rw2_preview",
        src_y_mn103: 0x9200_0000,
        y_stride: 1920,
        width: 1920,
        height: 1440,
        fmt: 1,
        cosim_height: 128,
    },
    Stage5CaptureProfile {
        name: "aspect_16_9_screennail",
        src_y_mn103: 0x9380_0000,
        y_stride: 1920,
        width: 1920,
        height: 1080,
        fmt: 1,
        cosim_height: 128,
    },
    Stage5CaptureProfile {
        name: "aspect_1_1_screennail",
        src_y_mn103: 0x9380_0000,
        y_stride: 1088,
        width: 1080,
        height: 1080,
        fmt: 1,
        cosim_height: 128,
    },
    Stage5CaptureProfile {
        name: "eshtr_4_3_screennail",
        src_y_mn103: 0x9380_0000,
        y_stride: 1472,
        width: 1440,
        height: 1080,
        fmt: 1,
        cosim_height: 128,
    },
];

/// Silicon-verified UniPhier `0x9C02_A000` default state (`bank_sel = 7`, pages `16..31` unlocked).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemprotSiliconDefaults {
    pub bank_sel: u16,
    pub page_16_31_value: u16,
    pub locked_pages_bit8: &'static [u8],
}

pub const MEMPROT_SILICON_DEFAULTS: MemprotSiliconDefaults = MemprotSiliconDefaults {
    bank_sel: 7,
    page_16_31_value: 0x0012,
    locked_pages_bit8: &[0],
};

/// Silicon-verified AF lock & touch-coordinate bounds from `af_lock` vs `mode_p_histo_on`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AfBoxSiliconFixture {
    pub lock_addr: u32,
    pub lock_idle: u32,
    pub lock_active: u32,
    pub x0_addr: u32,
    pub y0_addr: u32,
    pub x1_addr: u32,
    pub y1_addr: u32,
    pub box_rect: (u32, u32, u32, u32),
    pub lcd_bounds_addr: u32,
    pub lcd_bounds_val: u32,
}

pub const AF_BOX_SILICON_FIXTURE: AfBoxSiliconFixture = AfBoxSiliconFixture {
    lock_addr: 0x700F_C5C4,
    lock_idle: 0,
    lock_active: 3,
    x0_addr: 0x700F_C5DC,
    y0_addr: 0x700F_C5E0,
    x1_addr: 0x700F_C5E4,
    y1_addr: 0x700F_C5E8,
    box_rect: (464, 324, 562, 414),
    lcd_bounds_addr: 0x7010_2A80,
    lcd_bounds_val: (479 << 16) | 639,
};
