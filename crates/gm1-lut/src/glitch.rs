//! Zero-allocation `#![no_std]` circuit-bend & datamosh glitch suite for GM-STORM1.
//!
//! Operates in-place on both `YUYV` (`ModeB`/`ModeC` still capture and ARMv7-A live view)
//! and `RGB888` (`gm1-sim` live preview and full-res RAW still export) with zero heap
//! allocation and minimal stack footprint (<= 512 B on ARMv7-A).

/// Selectable circuit-bend / datamosh glitch mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GlitchMode {
    /// Clean image — bit-exact no-op.
    #[default]
    Off = 0,
    /// YUYV chroma-byte desync & analog composite phase bleed across fault bands.
    ChromaBend = 1,
    /// ADC bit-crush, shorted data-pin MSB XOR solarization, and stuck-bit scanlines.
    BitBend = 2,
    /// Horizontal sync-loss slab tearing, wavy tracking drift, and held-edge smear.
    SyncTear = 3,
    /// Thresholded vertical luminance pixel-sorting ("melting" highlights/midtones).
    PixelSort = 4,
    /// 16×16 macroblock displacement & luma/chroma block header desync.
    BlockMosh = 5,
    /// CMOS parallel data-bus pin shorting (`D0..D7` cross-wired bit-line faults).
    PinMatrix = 6,
    /// Sensor Bayer CFA clock slip (`RGGB` phase flip) + vertical column-amp streaks.
    BayerSlip = 7,
    /// Independent R/G/B channel bus skew with sinusoidal drift.
    RgbSplit = 8,
    /// DMA line-stride buffer overflow: diagonal cascading stair-step echoes.
    StairEcho = 9,
    /// Analog NTSC/VHS composite rightward chroma bleed, dot-crawl & CRT scanlines.
    NtscVhs = 10,
    /// CRT vertical-hold sync failure: in-place vertical roll + blanking bar + top skew.
    VHoldRoll = 11,
    /// Overloaded analog dirty video mixer: triangle wavefolder + luma-to-chroma bleed.
    WaveFold = 12,
    /// Brutal stepped-on multi-stage wavefolder + diode comparator + S&H analog sludge.
    SludgeFold = 13,
    /// 1973 Rutt/Etra V4 analog CRT scanline luminance Z-extrusion synthesizer.
    RuttEtra = 14,
}

impl GlitchMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ChromaBend,
            2 => Self::BitBend,
            3 => Self::SyncTear,
            4 => Self::PixelSort,
            5 => Self::BlockMosh,
            6 => Self::PinMatrix,
            7 => Self::BayerSlip,
            8 => Self::RgbSplit,
            9 => Self::StairEcho,
            10 => Self::NtscVhs,
            11 => Self::VHoldRoll,
            12 => Self::WaveFold,
            13 => Self::SludgeFold,
            14 => Self::RuttEtra,
            _ => Self::Off,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        let idx = (self as i8 + delta).rem_euclid(15) as u8;
        Self::from_u8(idx)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::ChromaBend => "CHROMA BEND",
            Self::BitBend => "BIT BEND",
            Self::SyncTear => "SYNC TEAR",
            Self::PixelSort => "PIXEL SORT",
            Self::BlockMosh => "BLOCK MOSH",
            Self::PinMatrix => "PIN MATRIX",
            Self::BayerSlip => "BAYER SLIP",
            Self::RgbSplit => "RGB SPLIT",
            Self::StairEcho => "STAIR ECHO",
            Self::NtscVhs => "NTSC / VHS",
            Self::VHoldRoll => "V-HOLD ROLL",
            Self::WaveFold => "WAVE FOLD",
            Self::SludgeFold => "ACID FOLD",
            Self::RuttEtra => "RUTT ETRA",
        }
    }
}

/// Individual layer in the 14-stage modular Glitch Rack (ordered in execution sequence).
/// Organized into two tabs in the UI: `[DIGITAL]` (6 stages) and `[ANALOG]` (8 stages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GlitchLayer {
    // --- Tab 0: DIGITAL & BUS ---
    PixelSort = 0,
    BlockMosh = 1,
    SyncTear = 2,
    StairEcho = 3,
    BitBend = 4,
    PinMatrix = 5,
    // --- Tab 1: ANALOG & VIDEO SYNTH ---
    ChromaBend = 6,
    RgbSplit = 7,
    BayerSlip = 8,
    NtscVhs = 9,
    VHoldRoll = 10,
    WaveFold = 11,
    SludgeFold = 12,
    RuttEtra = 13,
}

impl GlitchLayer {
    pub const COUNT: usize = 14;

    pub const ALL: [Self; 14] = [
        Self::PixelSort,
        Self::BlockMosh,
        Self::SyncTear,
        Self::StairEcho,
        Self::BitBend,
        Self::PinMatrix,
        Self::ChromaBend,
        Self::RgbSplit,
        Self::BayerSlip,
        Self::NtscVhs,
        Self::VHoldRoll,
        Self::WaveFold,
        Self::SludgeFold,
        Self::RuttEtra,
    ];

    pub const DIGITAL_TAB: [Self; 6] = [
        Self::PixelSort,
        Self::BlockMosh,
        Self::SyncTear,
        Self::StairEcho,
        Self::BitBend,
        Self::PinMatrix,
    ];

    pub const ANALOG_TAB: [Self; 8] = [
        Self::ChromaBend,
        Self::RgbSplit,
        Self::BayerSlip,
        Self::NtscVhs,
        Self::VHoldRoll,
        Self::WaveFold,
        Self::SludgeFold,
        Self::RuttEtra,
    ];

    pub const fn bit(self) -> u16 {
        1u16 << (self as u8)
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::COUNT]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PixelSort => "PIXEL SORT",
            Self::BlockMosh => "BLOCK MOSH",
            Self::SyncTear => "SYNC TEAR",
            Self::StairEcho => "STAIR ECHO",
            Self::BitBend => "BIT BEND",
            Self::PinMatrix => "PIN MATRIX",
            Self::ChromaBend => "CHROMA BEND",
            Self::RgbSplit => "RGB SPLIT",
            Self::BayerSlip => "BAYER SLIP",
            Self::NtscVhs => "NTSC / VHS",
            Self::VHoldRoll => "V-HOLD ROLL",
            Self::WaveFold => "WAVE FOLD",
            Self::SludgeFold => "ACID FOLD",
            Self::RuttEtra => "RUTT ETRA",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::PixelSort => "SORT",
            Self::BlockMosh => "MOSH",
            Self::SyncTear => "TEAR",
            Self::StairEcho => "ECHO",
            Self::BitBend => "BIT",
            Self::PinMatrix => "PIN",
            Self::ChromaBend => "CHRM",
            Self::RgbSplit => "RGB",
            Self::BayerSlip => "CFA",
            Self::NtscVhs => "VHS",
            Self::VHoldRoll => "VHLD",
            Self::WaveFold => "FOLD",
            Self::SludgeFold => "ACID",
            Self::RuttEtra => "RUTT",
        }
    }

    pub const fn to_mode(self) -> GlitchMode {
        match self {
            Self::PixelSort => GlitchMode::PixelSort,
            Self::BlockMosh => GlitchMode::BlockMosh,
            Self::SyncTear => GlitchMode::SyncTear,
            Self::StairEcho => GlitchMode::StairEcho,
            Self::BitBend => GlitchMode::BitBend,
            Self::PinMatrix => GlitchMode::PinMatrix,
            Self::ChromaBend => GlitchMode::ChromaBend,
            Self::RgbSplit => GlitchMode::RgbSplit,
            Self::BayerSlip => GlitchMode::BayerSlip,
            Self::NtscVhs => GlitchMode::NtscVhs,
            Self::VHoldRoll => GlitchMode::VHoldRoll,
            Self::WaveFold => GlitchMode::WaveFold,
            Self::SludgeFold => GlitchMode::SludgeFold,
            Self::RuttEtra => GlitchMode::RuttEtra,
        }
    }
}

/// 1-tap curated multi-stage circuit-bend & video-synth patches for the Glitch Rack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GlitchPatch {
    #[default]
    Custom = 0,
    /// Shorted CMOS parallel bus + CFA clock slip + H-sync tear.
    BentCmos = 1,
    /// Analog VHS composite bleed + CRT V-Hold roll + chroma drift.
    VhsDrift = 2,
    /// Dirty video mixer wavefolder + RGB bus skew + diagonal stair echo.
    LiquidSynth = 3,
    /// Vertical luminance melt + 16×16 macroblock mosh + RGB split.
    CyberMelt = 4,
    /// Failing CRT: V-Hold roll + H-sync tear + NTSC scanlines + bit crush.
    BrokenCrt = 5,
    /// Brutal stepped-on diode wavefolder + analog sludge + H-sync tear + VHS bleed.
    AcidSludge = 6,
    /// 1973 Rutt/Etra V4 3D CRT scanline extrusion + RGB convergence drift + wavefold.
    RuttSynth = 7,
}

impl GlitchPatch {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::BentCmos,
            2 => Self::VhsDrift,
            3 => Self::LiquidSynth,
            4 => Self::CyberMelt,
            5 => Self::BrokenCrt,
            6 => Self::AcidSludge,
            7 => Self::RuttSynth,
            _ => Self::Custom,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        // Cycle through the 7 curated patches (1..=7); from Custom, +1 -> BentCmos, -1 -> RuttSynth
        let next = if (self as u8) == 0 {
            if delta >= 0 {
                1
            } else {
                7
            }
        } else {
            let cur = (self as i8) - 1;
            (cur + delta).rem_euclid(7) as u8 + 1
        };
        Self::from_u8(next)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Custom => "CUSTOM",
            Self::BentCmos => "BENT CMOS",
            Self::VhsDrift => "VHS DRIFT",
            Self::LiquidSynth => "LIQUID SYNTH",
            Self::CyberMelt => "CYBER MELT",
            Self::BrokenCrt => "BROKEN CRT",
            Self::AcidSludge => "ACID SLUDGE",
            Self::RuttSynth => "RUTT ETRA",
        }
    }
}

/// 14-stage modular circuit-bend / video-synth rack (`#![no_std]`, zero heap allocation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlitchRack {
    /// 14-bit bitmask of enabled layers (`GlitchLayer::bit`). `0` = bypass.
    pub enabled_mask: u16,
    /// Per-layer intensity (`0..=100` in 5% steps), indexed by `GlitchLayer::index()`.
    pub amounts: [u8; 14],
    /// Deterministic glitch pattern seed (rerollable in the Glitch Rack UI).
    pub seed: u16,
    /// Live-View auto-drift mode: mutates `seed` continuously like a live video synth.
    pub live_drift: bool,
}

impl Default for GlitchRack {
    fn default() -> Self {
        Self {
            enabled_mask: 0,
            amounts: [55; 14],
            seed: 0x1337,
            live_drift: false,
        }
    }
}

impl GlitchRack {
    pub const MASK_ALL: u16 = (1u16 << GlitchLayer::COUNT) - 1;

    #[inline]
    pub const fn is_active(&self) -> bool {
        (self.enabled_mask & Self::MASK_ALL) != 0
    }

    #[inline]
    pub const fn is_layer_on(&self, layer: GlitchLayer) -> bool {
        (self.enabled_mask & layer.bit()) != 0
    }

    #[inline]
    pub fn toggle_layer(&mut self, layer: GlitchLayer) {
        self.enabled_mask ^= layer.bit();
    }

    #[inline]
    pub fn set_layer(&mut self, layer: GlitchLayer, enabled: bool, amount: u8) {
        if enabled {
            self.enabled_mask |= layer.bit();
        } else {
            self.enabled_mask &= !layer.bit();
        }
        self.amounts[layer.index()] = amount.min(100);
    }

    #[inline]
    pub const fn active_count(&self) -> u8 {
        (self.enabled_mask & Self::MASK_ALL).count_ones() as u8
    }

    #[inline]
    pub fn clear(&mut self) {
        self.enabled_mask = 0;
        self.live_drift = false;
    }

    /// Loads a 1-tap curated multi-stage circuit-bend preset into the rack.
    pub fn apply_patch(&mut self, patch: GlitchPatch) {
        self.enabled_mask = 0;
        match patch {
            GlitchPatch::Custom => {}
            GlitchPatch::BentCmos => {
                self.set_layer(GlitchLayer::PinMatrix, true, 65);
                self.set_layer(GlitchLayer::BayerSlip, true, 55);
                self.set_layer(GlitchLayer::SyncTear, true, 40);
            }
            GlitchPatch::VhsDrift => {
                self.set_layer(GlitchLayer::NtscVhs, true, 70);
                self.set_layer(GlitchLayer::VHoldRoll, true, 35);
                self.set_layer(GlitchLayer::ChromaBend, true, 45);
            }
            GlitchPatch::LiquidSynth => {
                self.set_layer(GlitchLayer::WaveFold, true, 60);
                self.set_layer(GlitchLayer::RgbSplit, true, 50);
                self.set_layer(GlitchLayer::StairEcho, true, 45);
            }
            GlitchPatch::CyberMelt => {
                self.set_layer(GlitchLayer::PixelSort, true, 60);
                self.set_layer(GlitchLayer::BlockMosh, true, 50);
                self.set_layer(GlitchLayer::RgbSplit, true, 45);
            }
            GlitchPatch::BrokenCrt => {
                self.set_layer(GlitchLayer::VHoldRoll, true, 55);
                self.set_layer(GlitchLayer::SyncTear, true, 50);
                self.set_layer(GlitchLayer::NtscVhs, true, 65);
                self.set_layer(GlitchLayer::BitBend, true, 35);
            }
            GlitchPatch::AcidSludge => {
                self.set_layer(GlitchLayer::SludgeFold, true, 85);
                self.set_layer(GlitchLayer::WaveFold, true, 55);
                self.set_layer(GlitchLayer::SyncTear, true, 45);
                self.set_layer(GlitchLayer::NtscVhs, true, 55);
            }
            GlitchPatch::RuttSynth => {
                self.set_layer(GlitchLayer::RuttEtra, true, 90);
                self.set_layer(GlitchLayer::WaveFold, true, 35);
                self.set_layer(GlitchLayer::RgbSplit, true, 45);
                self.set_layer(GlitchLayer::NtscVhs, true, 40);
            }
        }
    }

    /// Detects whether the current enabled layers match a curated `GlitchPatch`.
    pub const fn matched_patch(&self) -> GlitchPatch {
        let m = self.enabled_mask & Self::MASK_ALL;
        if m == (GlitchLayer::PinMatrix.bit()
            | GlitchLayer::BayerSlip.bit()
            | GlitchLayer::SyncTear.bit())
        {
            GlitchPatch::BentCmos
        } else if m
            == (GlitchLayer::NtscVhs.bit()
                | GlitchLayer::VHoldRoll.bit()
                | GlitchLayer::ChromaBend.bit())
        {
            GlitchPatch::VhsDrift
        } else if m
            == (GlitchLayer::WaveFold.bit()
                | GlitchLayer::RgbSplit.bit()
                | GlitchLayer::StairEcho.bit())
        {
            GlitchPatch::LiquidSynth
        } else if m
            == (GlitchLayer::PixelSort.bit()
                | GlitchLayer::BlockMosh.bit()
                | GlitchLayer::RgbSplit.bit())
        {
            GlitchPatch::CyberMelt
        } else if m
            == (GlitchLayer::VHoldRoll.bit()
                | GlitchLayer::SyncTear.bit()
                | GlitchLayer::NtscVhs.bit()
                | GlitchLayer::BitBend.bit())
        {
            GlitchPatch::BrokenCrt
        } else if m
            == (GlitchLayer::SludgeFold.bit()
                | GlitchLayer::WaveFold.bit()
                | GlitchLayer::SyncTear.bit()
                | GlitchLayer::NtscVhs.bit())
        {
            GlitchPatch::AcidSludge
        } else if m
            == (GlitchLayer::RuttEtra.bit()
                | GlitchLayer::WaveFold.bit()
                | GlitchLayer::RgbSplit.bit()
                | GlitchLayer::NtscVhs.bit())
        {
            GlitchPatch::RuttSynth
        } else {
            GlitchPatch::Custom
        }
    }

    /// Advances the deterministic seed via SplitMix32 for instant pattern rerolls.
    #[inline]
    pub fn reroll_seed(&mut self) {
        let next = hash32((self.seed as u32).wrapping_add(1));
        self.seed = ((next ^ (next >> 16)) & 0xFFFF) as u16;
        if self.seed == 0 {
            self.seed = 0x1337;
        }
    }

    #[inline]
    pub fn clamp(&mut self) {
        self.enabled_mask &= Self::MASK_ALL;
        for a in &mut self.amounts {
            *a = (*a).min(100);
        }
    }
}

/// Applies all enabled layers in `rack` sequentially in signal-chain order to an `RGB888` buffer.
pub fn apply_glitch_rack_rgb8(rgb: &mut [u8], width: usize, height: usize, rack: GlitchRack) {
    if !rack.is_active() || width < 4 || height < 4 || rgb.len() < width * height * 3 {
        return;
    }
    for layer in GlitchLayer::ALL {
        if rack.is_layer_on(layer) {
            let amt = rack.amounts[layer.index()];
            if amt > 0 {
                let salted =
                    (rack.seed as u32) ^ ((layer.index() as u32).wrapping_mul(0x9E37_79B9));
                apply_glitch_rgb8(
                    rgb,
                    width,
                    height,
                    GlitchConfig {
                        mode: layer.to_mode(),
                        intensity_pct: amt,
                        seed: salted,
                    },
                );
            }
        }
    }
}

/// Applies all enabled layers in `rack` sequentially in signal-chain order to a `YUYV` buffer.
pub fn apply_glitch_rack_yuyv(yuyv: &mut [u8], width: usize, height: usize, rack: GlitchRack) {
    if !rack.is_active()
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    for layer in GlitchLayer::ALL {
        if rack.is_layer_on(layer) {
            let amt = rack.amounts[layer.index()];
            if amt > 0 {
                let salted =
                    (rack.seed as u32) ^ ((layer.index() as u32).wrapping_mul(0x9E37_79B9));
                apply_glitch_yuyv(
                    yuyv,
                    width,
                    height,
                    GlitchConfig {
                        mode: layer.to_mode(),
                        intensity_pct: amt,
                        seed: salted,
                    },
                );
            }
        }
    }
}

/// Configuration for a single circuit-bend / glitch pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlitchConfig {
    pub mode: GlitchMode,
    /// Effect intensity `0..=100` (default `55` when active).
    pub intensity_pct: u8,
    /// Deterministic frame/shot seed so live view can jitter or stay locked per shot.
    pub seed: u32,
}

impl Default for GlitchConfig {
    fn default() -> Self {
        Self {
            mode: GlitchMode::Off,
            intensity_pct: 55,
            seed: 1337,
        }
    }
}

/// Fast deterministic SplitMix32 hash (zero divisions, `#![no_std]`-safe).
#[inline(always)]
const fn hash32(mut x: u32) -> u32 {
    x = x.wrapping_add(0x9E37_79B9);
    x = (x ^ (x >> 16)).wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 13)).wrapping_mul(0xC2B2_AE35);
    x ^ (x >> 16)
}

#[inline(always)]
fn rgb_to_yuv_u8(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let r = r as i32;
    let g = g as i32;
    let b = b as i32;
    let y = ((77 * r + 150 * g + 29 * b + 128) >> 8).clamp(0, 255) as u8;
    let u = (((-43 * r - 85 * g + 128 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
    let v = (((128 * r - 107 * g - 21 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
    (y, u, v)
}

#[inline(always)]
fn yuv_to_rgb_u8(y: u8, u: u8, v: u8) -> (u8, u8, u8) {
    let y = y as i32;
    let u = u as i32 - 128;
    let v = v as i32 - 128;
    let r = (y + ((359 * v + 128) >> 8)).clamp(0, 255) as u8;
    let g = (y - ((88 * u + 183 * v + 128) >> 8)).clamp(0, 255) as u8;
    let b = (y + ((454 * u + 128) >> 8)).clamp(0, 255) as u8;
    (r, g, b)
}

#[inline(always)]
const fn luma_rgb_u8(r: u8, g: u8, b: u8) -> u8 {
    ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8
}

/// Applies the selected circuit-bend / datamosh glitch mode in-place to an `RGB888` buffer.
pub fn apply_glitch_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: GlitchConfig) {
    if cfg.mode == GlitchMode::Off
        || cfg.intensity_pct == 0
        || width < 4
        || height < 4
        || rgb.len() < width * height * 3
    {
        return;
    }
    let amt = cfg.intensity_pct.min(100) as usize;
    match cfg.mode {
        GlitchMode::Off => {}
        GlitchMode::ChromaBend => glitch_chroma_bend_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::BitBend => glitch_bit_bend_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::SyncTear => glitch_sync_tear_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::PixelSort => glitch_pixel_sort_rgb8(rgb, width, height, amt),
        GlitchMode::BlockMosh => glitch_block_mosh_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::PinMatrix => glitch_pin_matrix_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::BayerSlip => glitch_bayer_slip_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::RgbSplit => glitch_rgb_split_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::StairEcho => glitch_stair_echo_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::NtscVhs => glitch_ntsc_vhs_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::VHoldRoll => glitch_vhold_roll_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::WaveFold => glitch_wave_fold_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::SludgeFold => glitch_sludge_fold_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::RuttEtra => glitch_rutt_etra_rgb8(rgb, width, height, amt, cfg.seed),
    }
}

/// Applies the selected circuit-bend / datamosh glitch mode in-place to a `YUYV` buffer.
pub fn apply_glitch_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GlitchConfig) {
    if cfg.mode == GlitchMode::Off
        || cfg.intensity_pct == 0
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    let amt = cfg.intensity_pct.min(100) as usize;
    match cfg.mode {
        GlitchMode::Off => {}
        GlitchMode::ChromaBend => glitch_chroma_bend_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::BitBend => glitch_bit_bend_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::SyncTear => glitch_sync_tear_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::PixelSort => glitch_pixel_sort_yuyv(yuyv, width, height, amt),
        GlitchMode::BlockMosh => glitch_block_mosh_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::PinMatrix => glitch_pin_matrix_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::BayerSlip => glitch_bayer_slip_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::RgbSplit => glitch_rgb_split_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::StairEcho => glitch_stair_echo_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::NtscVhs => glitch_ntsc_vhs_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::VHoldRoll => glitch_vhold_roll_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::WaveFold => glitch_wave_fold_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::SludgeFold => glitch_sludge_fold_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::RuttEtra => glitch_rutt_etra_yuyv(yuyv, width, height, amt, cfg.seed),
    }
}

// ============================================================================
// 1. CHROMA BEND — YUYV byte-desync, U/V plane drift & phase inversion bands
// ============================================================================

fn glitch_chroma_bend_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 3;
    // Scale horizontal shift proportionally to width so 720px and 2160px match visually
    let base_shift = ((w * (4 + amt / 4)) / 720).max(2);
    let band_h = (h / 28).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x9E37_79B1) ^ seed);
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];

        // Global subtle prism chroma slip + strong fault bands
        let is_fault = (bh & 0xFF) < ((amt as u32 * 135) / 100).max(18);
        let swap_uv = is_fault && ((bh >> 8) & 7) < 3;
        let invert_v = is_fault && ((bh >> 11) & 7) < 2;
        let shift_px = if is_fault {
            base_shift + ((bh >> 16) as usize % (base_shift * 2 + 1))
        } else {
            (base_shift / 3).max(1)
        };
        let dir_right = ((bh >> 14) & 1) == 0;

        // Pass in-place by scanning in the direction that reads un-clobbered source chroma
        if dir_right {
            for x in (0..w).rev() {
                let src_x = x.saturating_sub(shift_px);
                let dp = x * 3;
                let sp = src_x * 3;
                let (cy, _, _) = rgb_to_yuv_u8(row[dp], row[dp + 1], row[dp + 2]);
                let (_, mut su, mut sv) = rgb_to_yuv_u8(row[sp], row[sp + 1], row[sp + 2]);
                if swap_uv {
                    core::mem::swap(&mut su, &mut sv);
                }
                if invert_v {
                    sv = 255u8.saturating_sub(sv);
                }
                if is_fault {
                    // Boost chroma slightly in circuit-fault bands for vivid composite bleed
                    su = ((su as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                    sv = ((sv as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                }
                let (nr, ng, nb) = yuv_to_rgb_u8(cy, su, sv);
                row[dp] = nr;
                row[dp + 1] = ng;
                row[dp + 2] = nb;
            }
        } else {
            for x in 0..w {
                let src_x = (x + shift_px).min(w - 1);
                let dp = x * 3;
                let sp = src_x * 3;
                let (cy, _, _) = rgb_to_yuv_u8(row[dp], row[dp + 1], row[dp + 2]);
                let (_, mut su, mut sv) = rgb_to_yuv_u8(row[sp], row[sp + 1], row[sp + 2]);
                if swap_uv {
                    core::mem::swap(&mut su, &mut sv);
                }
                if invert_v {
                    sv = 255u8.saturating_sub(sv);
                }
                if is_fault {
                    su = ((su as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                    sv = ((sv as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                }
                let (nr, ng, nb) = yuv_to_rgb_u8(cy, su, sv);
                row[dp] = nr;
                row[dp + 1] = ng;
                row[dp + 2] = nb;
            }
        }
    }
}

fn glitch_chroma_bend_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 2;
    let pairs = w / 2;
    let base_shift = ((pairs * (4 + amt / 4)) / 360).max(1);
    let band_h = (h / 28).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x9E37_79B1) ^ seed);
        let is_fault = (bh & 0xFF) < ((amt as u32 * 135) / 100).max(18);
        let swap_uv = is_fault && ((bh >> 8) & 7) < 3;
        let invert_v = is_fault && ((bh >> 11) & 7) < 2;
        let shift_p = if is_fault {
            base_shift + ((bh >> 16) as usize % (base_shift * 2 + 1))
        } else {
            (base_shift / 3).max(1)
        };
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        for p in (0..pairs).rev() {
            let sp = p.saturating_sub(shift_p);
            let mut u = row[sp * 4 + 1];
            let mut v = row[sp * 4 + 3];
            if swap_uv {
                core::mem::swap(&mut u, &mut v);
            }
            if invert_v {
                v = 255u8.saturating_sub(v);
            }
            row[p * 4 + 1] = u;
            row[p * 4 + 3] = v;
        }
    }
}

// ============================================================================
// 2. BIT BEND — ADC bit-crush, shorted MSB XOR solarization & pin dropouts
// ============================================================================

fn glitch_bit_bend_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 3;
    // Bit-crush mask: keep top 5 bits at low amt, top 3 bits at high amt
    let shift = if amt >= 75 {
        5u8
    } else if amt >= 40 {
        4u8
    } else {
        3u8
    };
    let mask = !((1u8 << shift) - 1);
    let xor_thresh = (235usize.saturating_sub(amt)).max(115) as u8;
    let band_h = (h / 40).max(1);

    for y in 0..h {
        let bh = hash32(((y / band_h) as u32).wrapping_mul(0x7FEB_352D) ^ seed);
        let pin_fault = (bh & 0xFF) < ((amt as u32 * 55) / 100);
        let pin_xor = if pin_fault {
            0x40u8 >> ((bh >> 8) & 1)
        } else {
            0
        };
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];
        for px in row.chunks_exact_mut(3) {
            let luma = luma_rgb_u8(px[0], px[1], px[2]);
            let mut r = px[0] & mask;
            let mut g = px[1] & mask;
            let mut b = px[2] & mask;
            // Highlight ADC bit-flip solarization (bent data bus MSB wrap)
            if luma > xor_thresh {
                r ^= 0x80;
                b ^= 0x40;
            }
            if pin_fault {
                g ^= pin_xor;
                if (bh & 0x100) != 0 {
                    r |= 0x20;
                }
            }
            px[0] = r;
            px[1] = g;
            px[2] = b;
        }
    }
}

fn glitch_bit_bend_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 2;
    let shift = if amt >= 75 {
        5u8
    } else if amt >= 40 {
        4u8
    } else {
        3u8
    };
    let mask = !((1u8 << shift) - 1);
    let xor_thresh = (235usize.saturating_sub(amt)).max(115) as u8;
    let band_h = (h / 40).max(1);

    for y in 0..h {
        let bh = hash32(((y / band_h) as u32).wrapping_mul(0x7FEB_352D) ^ seed);
        let pin_fault = (bh & 0xFF) < ((amt as u32 * 55) / 100);
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        for pair in row.chunks_exact_mut(4) {
            let y0 = pair[0] & mask;
            let y1 = pair[2] & mask;
            pair[0] = if y0 > xor_thresh { y0 ^ 0x60 } else { y0 };
            pair[2] = if y1 > xor_thresh { y1 ^ 0x60 } else { y1 };
            pair[1] &= mask;
            pair[3] &= mask;
            if y0 > xor_thresh || pin_fault {
                pair[3] ^= 0x40;
            }
        }
    }
}

// ============================================================================
// 3. SYNC TEAR — Horizontal sync-loss slab shifts & held-edge tracking smear
// ============================================================================

fn glitch_sync_tear_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 3;
    let max_shift = ((w * (8 + amt * 2)) / 1000).max(4).min(w / 2);
    let band_h = (h / 24).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x27D4_EB2D) ^ seed);
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];

        let trigger = (bh & 0xFF) < ((amt as u32 * 140) / 100).max(20);
        if !trigger {
            continue;
        }
        // Optional subtle wavy sub-band offset inside each slab
        let wave = ((y % band_h) as i32 - (band_h as i32 / 2)).unsigned_abs() as usize;
        let raw_shift = ((bh >> 8) as usize % max_shift).saturating_add(wave / 2);
        let shift_px = raw_shift.min(w - 1);
        let shift_bytes = shift_px * 3;

        if ((bh >> 20) & 1) == 0 {
            row.rotate_right(shift_bytes);
        } else {
            row.rotate_left(shift_bytes);
        }

        // Occasional thin held-edge smear line (classic VHS/CCD sync dropout)
        if ((bh >> 22) & 7) == 0 && (y % band_h) < (band_h / 4).max(1) {
            let hold_x = ((bh >> 16) as usize % (w / 2)).max(1);
            let hr = row[hold_x * 3];
            let hg = row[hold_x * 3 + 1];
            let hb = row[hold_x * 3 + 2];
            for x in hold_x..w {
                row[x * 3] = hr;
                row[x * 3 + 1] = hg;
                row[x * 3 + 2] = hb;
            }
        }
    }
}

fn glitch_sync_tear_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 2;
    let pairs = w / 2;
    let max_shift_p = ((pairs * (8 + amt * 2)) / 1000).max(2).min(pairs / 2);
    let band_h = (h / 24).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x27D4_EB2D) ^ seed);
        if (bh & 0xFF) >= ((amt as u32 * 140) / 100).max(20) {
            continue;
        }
        let shift_p = ((bh >> 8) as usize % max_shift_p).min(pairs - 1);
        let shift_bytes = shift_p * 4;
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        if ((bh >> 20) & 1) == 0 {
            row.rotate_right(shift_bytes);
        } else {
            row.rotate_left(shift_bytes);
        }
    }
}

// ============================================================================
// 4. PIXEL SORT — Thresholded vertical luminance melt (in-place Shell sort)
// ============================================================================

/// In-place vertical column Shell sort on `rgb[y0..y1]` at column `x` by ascending luminance
/// (highlights melt smoothly toward the bottom of each thresholded span). Zero heap allocation.
fn sort_column_span_rgb8(rgb: &mut [u8], w: usize, x: usize, y0: usize, y1: usize) {
    let len = y1.saturating_sub(y0);
    if len < 2 {
        return;
    }
    let mut gap = len / 2;
    while gap > 0 {
        for i in gap..len {
            let dst_idx = ((y0 + i) * w + x) * 3;
            let tr = rgb[dst_idx];
            let tg = rgb[dst_idx + 1];
            let tb = rgb[dst_idx + 2];
            let tk = luma_rgb_u8(tr, tg, tb);
            let mut j = i;
            while j >= gap {
                let prev_idx = ((y0 + j - gap) * w + x) * 3;
                let pk = luma_rgb_u8(rgb[prev_idx], rgb[prev_idx + 1], rgb[prev_idx + 2]);
                if pk <= tk {
                    break;
                }
                let cur_idx = ((y0 + j) * w + x) * 3;
                rgb[cur_idx] = rgb[prev_idx];
                rgb[cur_idx + 1] = rgb[prev_idx + 1];
                rgb[cur_idx + 2] = rgb[prev_idx + 2];
                j -= gap;
            }
            let put_idx = ((y0 + j) * w + x) * 3;
            rgb[put_idx] = tr;
            rgb[put_idx + 1] = tg;
            rgb[put_idx + 2] = tb;
        }
        gap /= 2;
    }
}

fn glitch_pixel_sort_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize) {
    // Wider luminance span and longer max melt length at higher intensity
    let lo_thresh = (165usize.saturating_sub(amt)).max(45) as u8;
    let hi_thresh = (210usize + (amt * 45) / 100).min(255) as u8;
    let max_span = ((h * (12 + amt / 2)) / 100).clamp(8, h);

    for x in 0..w {
        let mut y = 0usize;
        while y < h {
            let p = (y * w + x) * 3;
            let lum = luma_rgb_u8(rgb[p], rgb[p + 1], rgb[p + 2]);
            if lum >= lo_thresh && lum <= hi_thresh {
                let start = y;
                y += 1;
                while y < h && (y - start) < max_span {
                    let q = (y * w + x) * 3;
                    let ql = luma_rgb_u8(rgb[q], rgb[q + 1], rgb[q + 2]);
                    if ql < lo_thresh || ql > hi_thresh {
                        break;
                    }
                    y += 1;
                }
                if y - start >= 3 {
                    sort_column_span_rgb8(rgb, w, x, start, y);
                }
            } else {
                y += 1;
            }
        }
    }
}

fn glitch_pixel_sort_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize) {
    // Sort YUYV macropairs (`[Y0, U, Y1, V]`) vertically by average luma (zero heap allocation)
    let pairs = w / 2;
    let lo_thresh = (165usize.saturating_sub(amt)).max(45) as u8;
    let hi_thresh = (210usize + (amt * 45) / 100).min(255) as u8;
    let max_span = ((h * (12 + amt / 2)) / 100).clamp(8, h);

    for px in 0..pairs {
        let mut y = 0usize;
        while y < h {
            let idx = (y * pairs + px) * 4;
            let lum = ((yuyv[idx] as u16 + yuyv[idx + 2] as u16) >> 1) as u8;
            if lum >= lo_thresh && lum <= hi_thresh {
                let start = y;
                y += 1;
                while y < h && (y - start) < max_span {
                    let q = (y * pairs + px) * 4;
                    let ql = ((yuyv[q] as u16 + yuyv[q + 2] as u16) >> 1) as u8;
                    if ql < lo_thresh || ql > hi_thresh {
                        break;
                    }
                    y += 1;
                }
                let len = y - start;
                if len >= 3 {
                    let mut gap = len / 2;
                    while gap > 0 {
                        for i in gap..len {
                            let di = ((start + i) * pairs + px) * 4;
                            let tmp = [yuyv[di], yuyv[di + 1], yuyv[di + 2], yuyv[di + 3]];
                            let tk = (tmp[0] as u16 + tmp[2] as u16) >> 1;
                            let mut j = i;
                            while j >= gap {
                                let pi = ((start + j - gap) * pairs + px) * 4;
                                let pk = (yuyv[pi] as u16 + yuyv[pi + 2] as u16) >> 1;
                                if pk <= tk {
                                    break;
                                }
                                let ci = ((start + j) * pairs + px) * 4;
                                yuyv[ci] = yuyv[pi];
                                yuyv[ci + 1] = yuyv[pi + 1];
                                yuyv[ci + 2] = yuyv[pi + 2];
                                yuyv[ci + 3] = yuyv[pi + 3];
                                j -= gap;
                            }
                            let put = ((start + j) * pairs + px) * 4;
                            yuyv[put..put + 4].copy_from_slice(&tmp);
                        }
                        gap /= 2;
                    }
                }
            } else {
                y += 1;
            }
        }
    }
}

// ============================================================================
// 5. BLOCK MOSH — 16×16 macroblock displacement & luma/chroma block desync
// ============================================================================

fn glitch_block_mosh_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    // Scale macroblock size proportionally to width (`16px` at `720px`, `48px` at `2160px`)
    let blk = ((w * 16) / 720).clamp(8, 64);
    let cols = w / blk;
    let rows = h / blk;
    if cols < 2 || rows < 2 {
        return;
    }

    let prob = ((amt as u32 * 95) / 100).max(12);
    for by in 0..rows {
        for bx in 0..cols {
            let bh = hash32(
                ((by as u32) << 16)
                    .wrapping_add(bx as u32)
                    .wrapping_mul(0x045D_9F3B)
                    ^ seed,
            );
            if (bh & 0xFF) >= prob {
                continue;
            }
            let dx = (((bh >> 8) & 7) as isize) - 3;
            let dy = (((bh >> 11) & 7) as isize) - 3;
            let sx_b = (bx as isize + dx).clamp(0, cols as isize - 1) as usize;
            let sy_b = (by as isize + dy).clamp(0, rows as isize - 1) as usize;
            if sx_b == bx && sy_b == by {
                continue;
            }
            let chroma_only = ((bh >> 16) & 3) == 0;
            let smear_row = ((bh >> 18) & 7) == 0;
            let dst_x0 = bx * blk;
            let dst_y0 = by * blk;
            let src_x0 = sx_b * blk;
            let src_y0 = sy_b * blk;

            for ly in 0..blk {
                let sy = src_y0 + if smear_row { 0 } else { ly };
                let dy_px = dst_y0 + ly;
                for lx in 0..blk {
                    let sp = (sy * w + src_x0 + lx) * 3;
                    let dp = (dy_px * w + dst_x0 + lx) * 3;
                    if chroma_only {
                        let (cy, _, _) = rgb_to_yuv_u8(rgb[dp], rgb[dp + 1], rgb[dp + 2]);
                        let (_, su, sv) = rgb_to_yuv_u8(rgb[sp], rgb[sp + 1], rgb[sp + 2]);
                        let (nr, ng, nb) = yuv_to_rgb_u8(cy, su, sv);
                        rgb[dp] = nr;
                        rgb[dp + 1] = ng;
                        rgb[dp + 2] = nb;
                    } else {
                        let r = rgb[sp];
                        let g = rgb[sp + 1];
                        let b = rgb[sp + 2];
                        rgb[dp] = r;
                        rgb[dp + 1] = g;
                        rgb[dp + 2] = b;
                    }
                }
            }
        }
    }
}

fn glitch_block_mosh_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let blk = (((w * 16) / 720).clamp(8, 64)) & !1;
    let blk_p = (blk / 2).max(2);
    let pairs = w / 2;
    let cols = pairs / blk_p;
    let rows = h / blk;
    if cols < 2 || rows < 2 {
        return;
    }

    let prob = ((amt as u32 * 95) / 100).max(12);
    for by in 0..rows {
        for bx in 0..cols {
            let bh = hash32(
                ((by as u32) << 16)
                    .wrapping_add(bx as u32)
                    .wrapping_mul(0x045D_9F3B)
                    ^ seed,
            );
            if (bh & 0xFF) >= prob {
                continue;
            }
            let dx = (((bh >> 8) & 7) as isize) - 3;
            let dy = (((bh >> 11) & 7) as isize) - 3;
            let sx_b = (bx as isize + dx).clamp(0, cols as isize - 1) as usize;
            let sy_b = (by as isize + dy).clamp(0, rows as isize - 1) as usize;
            if sx_b == bx && sy_b == by {
                continue;
            }
            let chroma_only = ((bh >> 16) & 3) == 0;
            let dst_p0 = bx * blk_p;
            let dst_y0 = by * blk;
            let src_p0 = sx_b * blk_p;
            let src_y0 = sy_b * blk;

            for ly in 0..blk {
                for lp in 0..blk_p {
                    let sp = ((src_y0 + ly) * pairs + src_p0 + lp) * 4;
                    let dp = ((dst_y0 + ly) * pairs + dst_p0 + lp) * 4;
                    if chroma_only {
                        let u = yuyv[sp + 1];
                        let v = yuyv[sp + 3];
                        yuyv[dp + 1] = u;
                        yuyv[dp + 3] = v;
                    } else {
                        let tmp = [yuyv[sp], yuyv[sp + 1], yuyv[sp + 2], yuyv[sp + 3]];
                        yuyv[dp..dp + 4].copy_from_slice(&tmp);
                    }
                }
            }
        }
    }
}

// ============================================================================
// 6. PIN MATRIX — CMOS parallel data-bus pin shorting (D0..D7 cross-wired lines)
// ============================================================================

#[inline(always)]
const fn short_bus_byte(v: u8, topo: u32) -> u8 {
    crate::verified_kernels::glitch_short_bus_byte(v, topo)
}

#[inline(always)]
const fn lerp_u8(a: u8, b: u8, w_256: u32) -> u8 {
    crate::verified_kernels::glitch_lerp_u8(a, b, w_256)
}

fn glitch_pin_matrix_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let mix = ((amt as u32 * 256) / 100).min(256);
    let band_h = (h / 18).max(2);
    let topo = seed & 3;
    for y in 0..h {
        let band_hsh = hash32((y / band_h) as u32 ^ seed.wrapping_mul(0x045D_9F3B));
        let band_active = (band_hsh & 255) < (70 + amt as u32 * 2);
        let row_topo = if band_active {
            (topo + (band_hsh >> 8)) & 3
        } else {
            topo
        };
        let row_mix = if band_active { mix } else { mix >> 2 };
        let base = y * w * 3;
        for x in 0..w {
            let i = base + x * 3;
            let r = rgb[i];
            let g = rgb[i + 1];
            let b = rgb[i + 2];
            let sr = short_bus_byte(r, row_topo);
            let sg = short_bus_byte(g, row_topo.wrapping_add(1));
            let sb = short_bus_byte(b, row_topo.wrapping_add(2));
            rgb[i] = lerp_u8(r, sr, row_mix);
            rgb[i + 1] = lerp_u8(g, sg, row_mix);
            rgb[i + 2] = lerp_u8(b, sb, row_mix);
        }
    }
}

fn glitch_pin_matrix_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let mix = ((amt as u32 * 256) / 100).min(256);
    let band_h = (h / 18).max(2);
    let topo = seed & 3;
    for y in 0..h {
        let band_hsh = hash32((y / band_h) as u32 ^ seed.wrapping_mul(0x045D_9F3B));
        let band_active = (band_hsh & 255) < (70 + amt as u32 * 2);
        let row_topo = if band_active {
            (topo + (band_hsh >> 8)) & 3
        } else {
            topo
        };
        let row_mix = if band_active { mix } else { mix >> 2 };
        let base = y * w * 2;
        for x in (0..w).step_by(2) {
            let i = base + x * 2;
            yuyv[i] = lerp_u8(yuyv[i], short_bus_byte(yuyv[i], row_topo), row_mix);
            yuyv[i + 1] = lerp_u8(
                yuyv[i + 1],
                short_bus_byte(yuyv[i + 1], row_topo.wrapping_add(1)),
                row_mix,
            );
            yuyv[i + 2] = lerp_u8(yuyv[i + 2], short_bus_byte(yuyv[i + 2], row_topo), row_mix);
            yuyv[i + 3] = lerp_u8(
                yuyv[i + 3],
                short_bus_byte(yuyv[i + 3], row_topo.wrapping_add(2)),
                row_mix,
            );
        }
    }
}

// ============================================================================
// 7. BAYER SLIP — Sensor CFA phase slip (RGGB -> BGGR/GRBG) + hot column streaks
// ============================================================================

fn glitch_bayer_slip_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let band_h = (h / 20).max(2);
    let prob = (45 + amt * 2).min(220) as u32;
    let mix = ((amt as u32 * 220) / 100).min(256);
    for y in 0..h {
        let bh = hash32((y / band_h) as u32 ^ seed.wrapping_mul(0x27D4_EB2D));
        let slip_band = (bh & 255) < prob;
        let phase = (bh >> 8) & 1;
        let base = y * w * 3;
        for x in 0..w {
            let i = base + x * 3;
            let mut r = rgb[i];
            let mut g = rgb[i + 1];
            let mut b = rgb[i + 2];
            if slip_band {
                // CFA phase misalignment: magenta/emerald false-color zipper
                let cell = ((x + y) & 1) as u32 ^ phase;
                let (nr, ng, nb) = if cell == 0 {
                    (b.saturating_add(36), g / 2, r.saturating_add(36))
                } else {
                    (r / 2, g.saturating_add(48), b / 2)
                };
                r = lerp_u8(r, nr, mix);
                g = lerp_u8(g, ng, mix);
                b = lerp_u8(b, nb, mix);
            }
            // Occasional vertical CMOS column-amp bleed streaks
            let col_h = hash32((x / 2) as u32 ^ seed.wrapping_mul(0x1656_67B1));
            if (col_h & 511) < (amt as u32 / 12).max(1) {
                let streak = ((col_h >> 10) & 63) as u8;
                r = r.saturating_add(streak);
                g = g.saturating_add(streak >> 1);
                b = b.saturating_add(streak);
            }
            rgb[i] = r;
            rgb[i + 1] = g;
            rgb[i + 2] = b;
        }
    }
}

fn glitch_bayer_slip_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let band_h = (h / 20).max(2);
    let prob = (45 + amt * 2).min(220) as u32;
    for y in 0..h {
        let bh = hash32((y / band_h) as u32 ^ seed.wrapping_mul(0x27D4_EB2D));
        let slip_band = (bh & 255) < prob;
        let base = y * w * 2;
        for x in (0..w).step_by(2) {
            let i = base + x * 2;
            if slip_band {
                let u = yuyv[i + 1];
                let v = yuyv[i + 3];
                if ((x >> 1) ^ y) & 1 == 0 {
                    yuyv[i + 1] = 255u8.saturating_sub(v);
                    yuyv[i + 3] = 255u8.saturating_sub(u);
                } else {
                    yuyv[i + 1] = v;
                    yuyv[i + 3] = u;
                }
            }
            let col_h = hash32((x >> 1) as u32 ^ seed.wrapping_mul(0x1656_67B1));
            if (col_h & 511) < (amt as u32 / 12).max(1) {
                let streak = ((col_h >> 10) & 63) as u8;
                yuyv[i] = yuyv[i].saturating_add(streak);
                yuyv[i + 2] = yuyv[i + 2].saturating_add(streak);
            }
        }
    }
}

// ============================================================================
// 8. RGB SPLIT — Independent R/B horizontal bus skew (0 B scratch, in-place)
// ============================================================================

fn glitch_rgb_split_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let max_dx = ((w * (2 + amt / 5)) / 720).max(2).min(w / 4);
    for y in 0..h {
        let wave = hash32(((y / 6) as u32).wrapping_add(seed)) & 7;
        let dx_r = (max_dx + (wave as usize * max_dx) / 16).min(w - 1);
        let dx_b = (max_dx / 2 + ((7 - wave) as usize * max_dx) / 12).min(w - 1);
        let base = y * w * 3;
        // Shift R rightward in-place (scan right-to-left)
        for x in (dx_r..w).rev() {
            rgb[base + x * 3] = rgb[base + (x - dx_r) * 3];
        }
        // Shift B leftward in-place (scan left-to-right)
        for x in 0..(w - dx_b) {
            rgb[base + x * 3 + 2] = rgb[base + (x + dx_b) * 3 + 2];
        }
    }
}

fn glitch_rgb_split_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let pairs = w / 2;
    let max_dp = ((pairs * (2 + amt / 5)) / 360).max(1).min(pairs / 4);
    for y in 0..h {
        let wave = hash32(((y / 6) as u32).wrapping_add(seed)) & 3;
        let dp = (max_dp + wave as usize).min(pairs - 1);
        let base = y * w * 2;
        // Shift V rightward and U leftward in-place
        for p in (dp..pairs).rev() {
            yuyv[base + p * 4 + 3] = yuyv[base + (p - dp) * 4 + 3];
        }
        for p in 0..(pairs - dp) {
            yuyv[base + p * 4 + 1] = yuyv[base + (p + dp) * 4 + 1];
        }
    }
}

// ============================================================================
// 9. STAIR ECHO — DMA line-stride buffer-overflow diagonal cascading echoes
// ============================================================================

fn glitch_stair_echo_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let num_slices = 2 + (amt / 22);
    let step_x = ((w * (6 + amt / 8)) / 720).max(3).min(w / 5);
    let step_y = ((h * (4 + amt / 12)) / 480).max(2).min(h / 6);
    let mix = ((amt as u32 * 210) / 100).min(230);
    for s in 0..num_slices {
        let hs = hash32(seed.wrapping_add(s as u32 * 0x517C_C1B7));
        let y0 = ((hs as usize) % (h - step_y.max(2))).max(step_y);
        let slice_h = ((h / 10) + ((hs >> 8) as usize % (h / 8).max(4))).min(h - y0);
        // Iterate forward so each echoed stair feeds the next (true recursive DMA feedback!)
        for y in y0..(y0 + slice_h) {
            let src_y = y - step_y;
            let dst_row = y * w * 3;
            let src_row = src_y * w * 3;
            for x in step_x..w {
                let d = dst_row + x * 3;
                let sr = src_row + (x - step_x) * 3;
                rgb[d] = lerp_u8(rgb[d], rgb[sr], mix);
                rgb[d + 1] = lerp_u8(rgb[d + 1], rgb[sr + 1], mix);
                rgb[d + 2] = lerp_u8(rgb[d + 2], rgb[sr + 2], mix);
            }
        }
    }
}

fn glitch_stair_echo_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let num_slices = 2 + (amt / 22);
    let step_x = (((w * (6 + amt / 8)) / 720).max(4) & !1).min((w / 5) & !1);
    let step_y = ((h * (4 + amt / 12)) / 480).max(2).min(h / 6);
    let mix = ((amt as u32 * 210) / 100).min(230);
    if step_x == 0 {
        return;
    }
    for s in 0..num_slices {
        let hs = hash32(seed.wrapping_add(s as u32 * 0x517C_C1B7));
        let y0 = ((hs as usize) % (h - step_y.max(2))).max(step_y);
        let slice_h = ((h / 10) + ((hs >> 8) as usize % (h / 8).max(4))).min(h - y0);
        for y in y0..(y0 + slice_h) {
            let dst_row = y * w * 2;
            let src_row = (y - step_y) * w * 2;
            for x in (step_x..w).step_by(2) {
                let d = dst_row + x * 2;
                let sr = src_row + (x - step_x) * 2;
                for k in 0..4 {
                    yuyv[d + k] = lerp_u8(yuyv[d + k], yuyv[sr + k], mix);
                }
            }
        }
    }
}

// ============================================================================
// 10. NTSC / VHS — Composite rightward chroma bleed + dot crawl + CRT scanlines
// ============================================================================

fn glitch_ntsc_vhs_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    // Low-pass chroma bleed factor (higher = longer VHS smear tail)
    let alpha = ((20 + amt * 2) as i32).min(235);
    let inv_a = 256 - alpha;
    let scan_dim = (256 - (amt as u32 * 72) / 100) as i32; // up to ~28% alternating scanline dim
    let dot_amp = (amt as i32 / 8).max(2);
    for y in 0..h {
        let base = y * w * 3;
        let odd_scan = (y & 1) == 1;
        let row_jitter = ((hash32(y as u32 ^ seed) & 7) as i32) - 3;
        let mut u_acc = 128i32 << 8;
        let mut v_acc = 128i32 << 8;
        for x in 0..w {
            let i = base + x * 3;
            let (mut yy, u, v) = rgb_to_yuv_u8(rgb[i], rgb[i + 1], rgb[i + 2]);
            // Rightward composite chroma smear
            u_acc = (u_acc * alpha + ((u as i32) << 8) * inv_a) >> 8;
            v_acc = (v_acc * alpha + ((v as i32) << 8) * inv_a) >> 8;
            // Subcarrier dot crawl
            let crawl = if ((x + y) & 1) == 0 {
                dot_amp
            } else {
                -dot_amp
            };
            let mut yi = yy as i32 + ((crawl + row_jitter) >> 1);
            if odd_scan {
                yi = (yi * scan_dim) >> 8;
            }
            yy = yi.clamp(0, 255) as u8;
            let (nr, ng, nb) = yuv_to_rgb_u8(
                yy,
                (u_acc >> 8).clamp(0, 255) as u8,
                (v_acc >> 8).clamp(0, 255) as u8,
            );
            rgb[i] = nr;
            rgb[i + 1] = ng;
            rgb[i + 2] = nb;
        }
    }
}

fn glitch_ntsc_vhs_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let alpha = ((20 + amt * 2) as i32).min(235);
    let inv_a = 256 - alpha;
    let scan_dim = (256 - (amt as u32 * 72) / 100) as i32;
    let dot_amp = (amt as i32 / 10).max(1);
    for y in 0..h {
        let base = y * w * 2;
        let odd_scan = (y & 1) == 1;
        let mut u_acc = 128i32 << 8;
        let mut v_acc = 128i32 << 8;
        let jitter = ((hash32(y as u32 ^ seed) & 3) as i32) - 1;
        for x in (0..w).step_by(2) {
            let i = base + x * 2;
            u_acc = (u_acc * alpha + ((yuyv[i + 1] as i32) << 8) * inv_a) >> 8;
            v_acc = (v_acc * alpha + ((yuyv[i + 3] as i32) << 8) * inv_a) >> 8;
            let mut y0 = yuyv[i] as i32 + dot_amp + jitter;
            let mut y1 = yuyv[i + 2] as i32 - dot_amp + jitter;
            if odd_scan {
                y0 = (y0 * scan_dim) >> 8;
                y1 = (y1 * scan_dim) >> 8;
            }
            yuyv[i] = y0.clamp(0, 255) as u8;
            yuyv[i + 1] = (u_acc >> 8).clamp(0, 255) as u8;
            yuyv[i + 2] = y1.clamp(0, 255) as u8;
            yuyv[i + 3] = (v_acc >> 8).clamp(0, 255) as u8;
        }
    }
}

// ============================================================================
// 11. V-HOLD ROLL — In-place vertical sync roll + blanking bar + top skew
// ============================================================================

const fn gcd_usize(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn glitch_vhold_roll_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let roll = ((h * (8 + amt / 2)) / 100 + (hash32(seed) as usize % (h / 5).max(1))) % h;
    if roll == 0 {
        return;
    }
    // Exact O(1)-stack in-place vertical cyclic rotation by `roll` rows
    let cycles = gcd_usize(h, roll);
    let row_bytes = w * 3;
    for start in 0..cycles {
        // Rotate each byte offset along the vertical cycle (zero heap / zero row buffer!)
        for byte_x in 0..row_bytes {
            let saved = rgb[start * row_bytes + byte_x];
            let mut cur = start;
            loop {
                let next = (cur + h - roll) % h;
                if next == start {
                    rgb[cur * row_bytes + byte_x] = saved;
                    break;
                }
                rgb[cur * row_bytes + byte_x] = rgb[next * row_bytes + byte_x];
                cur = next;
            }
        }
    }
    // Dark analog vertical-blanking bar at seam `roll`
    let bar_h = (h / 28).max(2);
    for dy in 0..bar_h {
        let y = (roll + dy) % h;
        let row = &mut rgb[y * row_bytes..(y + 1) * row_bytes];
        for px in row.iter_mut() {
            *px >>= 3;
        }
    }
    // Top-of-frame H-sync flagging/skew just below blanking bar
    let flag_h = (h / 18).max(4);
    for dy in 0..flag_h {
        let y = (roll + bar_h + dy) % h;
        let decay = flag_h - dy;
        let shift = ((w * decay * (amt + 20)) / (flag_h * 900)).min(w / 4);
        if shift > 0 {
            let base = y * row_bytes;
            for x in (shift..w).rev() {
                rgb[base + x * 3] = rgb[base + (x - shift) * 3];
                rgb[base + x * 3 + 1] = rgb[base + (x - shift) * 3 + 1];
                rgb[base + x * 3 + 2] = rgb[base + (x - shift) * 3 + 2];
            }
        }
    }
}

fn glitch_vhold_roll_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let roll = ((h * (8 + amt / 2)) / 100 + (hash32(seed) as usize % (h / 5).max(1))) % h;
    if roll == 0 {
        return;
    }
    let cycles = gcd_usize(h, roll);
    let row_bytes = w * 2;
    for start in 0..cycles {
        for byte_x in 0..row_bytes {
            let saved = yuyv[start * row_bytes + byte_x];
            let mut cur = start;
            loop {
                let next = (cur + h - roll) % h;
                if next == start {
                    yuyv[cur * row_bytes + byte_x] = saved;
                    break;
                }
                yuyv[cur * row_bytes + byte_x] = yuyv[next * row_bytes + byte_x];
                cur = next;
            }
        }
    }
    let bar_h = (h / 28).max(2);
    for dy in 0..bar_h {
        let y = (roll + dy) % h;
        let base = y * row_bytes;
        for x in (0..w).step_by(2) {
            yuyv[base + x * 2] >>= 3;
            yuyv[base + x * 2 + 1] = 128;
            yuyv[base + x * 2 + 2] >>= 3;
            yuyv[base + x * 2 + 3] = 128;
        }
    }
}

// ============================================================================
// 12. WAVE FOLD — Overloaded analog dirty video mixer triangle wavefolder
// ============================================================================

#[inline(always)]
const fn triangle_fold_u8(v: u32) -> u8 {
    crate::verified_kernels::glitch_triangle_fold_u8(v)
}

fn glitch_wave_fold_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    // Gain in Q8: 1.3x .. 3.8x
    let gain_q8 = 330 + (amt as u32 * 640) / 100;
    let mix = ((amt as u32 * 240) / 100).min(256);
    let phase = (seed & 63) * 3;
    for y in 0..h {
        let base = y * w * 3;
        for x in 0..w {
            let i = base + x * 3;
            let r = rgb[i];
            let g = rgb[i + 1];
            let b = rgb[i + 2];
            let fr = triangle_fold_u8(((r as u32 * gain_q8) >> 8) + phase);
            let fg = triangle_fold_u8(((g as u32 * gain_q8) >> 8) + (phase >> 1));
            let fb = triangle_fold_u8(((b as u32 * gain_q8) >> 8) + ((r as u32) >> 1));
            rgb[i] = lerp_u8(r, fr, mix);
            rgb[i + 1] = lerp_u8(g, fg, mix);
            rgb[i + 2] = lerp_u8(b, fb, mix);
        }
    }
}

fn glitch_wave_fold_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let gain_q8 = 330 + (amt as u32 * 640) / 100;
    let mix = ((amt as u32 * 240) / 100).min(256);
    let phase = (seed & 63) * 3;
    for y in 0..h {
        let base = y * w * 2;
        for x in (0..w).step_by(2) {
            let i = base + x * 2;
            let y0 = yuyv[i];
            let u = yuyv[i + 1];
            let y1 = yuyv[i + 2];
            let v = yuyv[i + 3];
            let fy0 = triangle_fold_u8(((y0 as u32 * gain_q8) >> 8) + phase);
            let fy1 = triangle_fold_u8(((y1 as u32 * gain_q8) >> 8) + phase);
            let fu = triangle_fold_u8(((u as u32 * gain_q8) >> 8) + (y0 as u32 >> 1));
            let fv = triangle_fold_u8(((v as u32 * gain_q8) >> 8) + (y1 as u32 >> 1));
            yuyv[i] = lerp_u8(y0, fy0, mix);
            yuyv[i + 1] = lerp_u8(u, fu, mix);
            yuyv[i + 2] = lerp_u8(y1, fy1, mix);
            yuyv[i + 3] = lerp_u8(v, fv, mix);
        }
    }
}

// ============================================================================
// 13. ACID FOLD (SLUDGE FOLD) — Brutal stepped-on diode wavefolder & comparator
// ============================================================================

/// Asymmetric hard-clipped diode comparator + 2-stage stepped wavefold transfer.
#[inline(always)]
fn acid_diode_fold(v: u8, gain_q8: u32, phase: u32, mod_v: u8, grit: i32) -> u8 {
    // Stage 1: hard overdriven fold with cross-channel FM phase
    let s1 = triangle_fold_u8(((v as u32 * gain_q8) >> 8) + phase + ((mod_v as u32) >> 1));
    // Stage 2: asymmetric diode clip + second brutal fold (steps on midtones hard)
    let s2_in = (s1 as u32 * 390) >> 8;
    let mut s2 = triangle_fold_u8(s2_in + (phase >> 1)) as i32;
    // Harsh analog comparator bite: crush deep lows, blow out hot peaks
    if s2 > 188 {
        s2 = 248 + ((s2 - 188) >> 3);
    } else if s2 < 48 {
        s2 >>= 2;
    } else {
        // Stepped 5-level analog stair-quantization in the midband
        s2 = (s2 & !0x1F) + ((s2 & 0x1F) >> 2);
    }
    (s2 + grit).clamp(0, 255) as u8
}

fn glitch_sludge_fold_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    // Brutal 2.4x .. 6.2x drive + horizontal sample-and-hold stepping
    let gain_q8 = 610 + (amt as u32 * 980) / 100;
    let mix = ((amt as u32 * 250) / 100).min(256);
    let step = (1 + (amt / 22)).max(1);
    let base_phase = (seed & 127) * 2;
    let grit_shift = if amt > 60 { 2 } else { 3 };

    for y in 0..h {
        let base = y * w * 3;
        // 60Hz analog hum + per-line phase jitter
        let line_h = hash32(seed ^ (y as u32).wrapping_mul(0x045D_9F3B));
        let hum = ((y as u32 * 7 + (line_h & 15)) & 63) * 2;
        let line_jitter = if (line_h & 7) == 0 {
            ((line_h >> 8) & 3) as usize
        } else {
            0
        };
        let mut hold_r = 0u8;
        let mut hold_g = 0u8;
        let mut hold_b = 0u8;
        for x in 0..w {
            let i = base + x * 3;
            let r = rgb[i];
            let g = rgb[i + 1];
            let b = rgb[i + 2];
            if (x + line_jitter) % step == 0 || x == 0 {
                let n = hash32(seed ^ ((x as u32) << 12) ^ (y as u32));
                let grit = (((n & 0xFF) as i32) - 128) >> grit_shift;
                let ph = base_phase + hum;
                // Cross-channel FM: G drives R, B drives G, R drives B
                hold_r = acid_diode_fold(r, gain_q8, ph, g, grit);
                hold_g = acid_diode_fold(g, gain_q8 + 90, ph + 73, b, grit >> 1);
                hold_b = acid_diode_fold(b, gain_q8 + 180, ph + 151, r, -grit);
            }
            rgb[i] = lerp_u8(r, hold_r, mix);
            rgb[i + 1] = lerp_u8(g, hold_g, mix);
            rgb[i + 2] = lerp_u8(b, hold_b, mix);
        }
    }
}

fn glitch_sludge_fold_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let gain_q8 = 610 + (amt as u32 * 980) / 100;
    let mix = ((amt as u32 * 250) / 100).min(256);
    let step = (2 + (amt / 18)) & !1;
    let step = step.max(2);
    let base_phase = (seed & 127) * 2;
    let grit_shift = if amt > 60 { 2 } else { 3 };

    for y in 0..h {
        let base = y * w * 2;
        let line_h = hash32(seed ^ (y as u32).wrapping_mul(0x045D_9F3B));
        let hum = ((y as u32 * 7 + (line_h & 15)) & 63) * 2;
        let mut hy = 0u8;
        let mut hu = 128u8;
        let mut hv = 128u8;
        for x in (0..w).step_by(2) {
            let i = base + x * 2;
            let y0 = yuyv[i];
            let u = yuyv[i + 1];
            let y1 = yuyv[i + 2];
            let v = yuyv[i + 3];
            if x % step == 0 || x == 0 {
                let n = hash32(seed ^ ((x as u32) << 12) ^ (y as u32));
                let grit = (((n & 0xFF) as i32) - 128) >> grit_shift;
                let ph = base_phase + hum;
                hy = acid_diode_fold(y0, gain_q8, ph, v, grit);
                hu = acid_diode_fold(u, gain_q8 + 110, ph + 89, y0, grit >> 1);
                hv = acid_diode_fold(v, gain_q8 + 160, ph + 167, y1, -grit);
            }
            yuyv[i] = lerp_u8(y0, hy, mix);
            yuyv[i + 1] = lerp_u8(u, hu, mix);
            yuyv[i + 2] = lerp_u8(y1, hy, mix);
            yuyv[i + 3] = lerp_u8(v, hv, mix);
        }
    }
}

// ============================================================================
// 14. RUTT ETRA — 1973 Analog CRT Scanline Luminance Z-Extrusion Synthesizer
// ============================================================================

const RUTT_MAX_H: usize = 4096;

#[cfg(all(target_arch = "arm", target_os = "none"))]
static mut RUTT_COL_ARM: [[u8; 3]; RUTT_MAX_H] = [[0; 3]; RUTT_MAX_H];

#[inline(always)]
fn rutt_phosphor_color(r: u8, g: u8, b: u8, luma: u8) -> [u8; 3] {
    // High-voltage P22 CRT phosphor boost + luminous cyan-violet wireframe floor in darks
    let boost_r = ((r as u32 * 440) >> 8).min(255) as u8;
    let boost_g = ((g as u32 * 460) >> 8).min(255) as u8;
    let boost_b = ((b as u32 * 490) >> 8).min(255) as u8;
    let floor_c = 72u8.saturating_add(luma >> 1);
    let floor_r = 44u8.saturating_add(luma >> 2);
    [
        boost_r.max(floor_r),
        boost_g.max(floor_c),
        boost_b.max(floor_c.saturating_add(24)),
    ]
}

fn rutt_etra_column_pass(
    rgb: &mut [u8],
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
    col: &mut [[u8; 3]; RUTT_MAX_H],
) {
    let h_clamped = h.min(RUTT_MAX_H);
    let stride = (h_clamped / 54).clamp(6, 26);
    let beam_r = (stride / 3).clamp(2, 6);
    let halo_r = beam_r + (beam_r >> 1).max(1);
    let max_lift = (h_clamped * (12 + (amt * 16) / 100)) / 100;
    // Above 85% intensity -> pure glowing CRT oscilloscope void; below -> smooth blend
    let mix = ((amt as u32 * 300) / 100).min(256);
    let void_c: [u8; 3] = [6, 5, 16];
    let drift_amp = ((seed & 7) as usize) + 1;

    for x in 0..w {
        // Fill CRT phosphor void
        for px in col.iter_mut().take(h_clamped) {
            *px = void_c;
        }
        // Subtle horizontal CRT deflection ripple
        let x_ripple = (((x / 16) + (seed as usize)) & 3) % drift_amp;

        // Top-to-bottom painter's algorithm: nearer scanlines occlude background mountains
        let mut sy = 0usize;
        while sy < h_clamped {
            let i = (sy * w + x) * 3;
            let r = rgb[i];
            let g = rgb[i + 1];
            let b = rgb[i + 2];
            // 3-tap horizontal luma average for smooth oscilloscope beam deflection
            let l_c = luma_rgb_u8(r, g, b) as usize;
            let l_l = if x > 0 {
                let il = i - 3;
                luma_rgb_u8(rgb[il], rgb[il + 1], rgb[il + 2]) as usize
            } else {
                l_c
            };
            let l_r = if x + 1 < w {
                let ir = i + 3;
                luma_rgb_u8(rgb[ir], rgb[ir + 1], rgb[ir + 2]) as usize
            } else {
                l_c
            };
            let luma = ((l_l + (l_c << 1) + l_r) >> 2) as u8;
            let lift = ((luma as usize * max_lift) >> 8) + x_ripple;
            let dy = sy.saturating_sub(lift);

            // Occlusion skirt: foreground bright ridges physically hide background scanlines
            let occ_start = (dy + beam_r).min(h_clamped);
            let occ_end = (sy + stride).min(h_clamped);
            for px in col.iter_mut().take(occ_end).skip(occ_start) {
                *px = void_c;
            }

            // Stamp glowing phosphor beam core + soft phosphor halo above/below
            let core = rutt_phosphor_color(r, g, b, luma);
            let glow = [
                ((core[0] as u32 * 165) >> 8) as u8,
                ((core[1] as u32 * 165) >> 8) as u8,
                ((core[2] as u32 * 185) >> 8) as u8,
            ];
            let y_top = dy.saturating_sub(halo_r);
            let y_bot = (dy + halo_r).min(h_clamped - 1);
            for (yy, px) in col.iter_mut().enumerate().take(y_bot + 1).skip(y_top) {
                let dist = yy.abs_diff(dy);
                if dist < beam_r {
                    *px = core;
                } else {
                    px[0] = px[0].max(glow[0]);
                    px[1] = px[1].max(glow[1]);
                    px[2] = px[2].max(glow[2]);
                }
            }
            sy += stride;
        }

        // Write displaced CRT column back into RGB888
        for (y, px) in col.iter().enumerate().take(h_clamped) {
            let i = (y * w + x) * 3;
            rgb[i] = lerp_u8(rgb[i], px[0], mix);
            rgb[i + 1] = lerp_u8(rgb[i + 1], px[1], mix);
            rgb[i + 2] = lerp_u8(rgb[i + 2], px[2], mix);
        }
    }
}

fn glitch_rutt_etra_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        // SAFETY: Bare-metal single-threaded ARMv7-A capture path; static .bss avoids stack use.
        let col = unsafe { &mut *core::ptr::addr_of_mut!(RUTT_COL_ARM) };
        rutt_etra_column_pass(rgb, w, h, amt, seed, col);
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let mut col = [[0u8; 3]; RUTT_MAX_H];
        rutt_etra_column_pass(rgb, w, h, amt, seed, &mut col);
    }
}

fn rutt_etra_yuyv_pass(
    yuyv: &mut [u8],
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
    col: &mut [[u8; 3]; RUTT_MAX_H],
) {
    let h_clamped = h.min(RUTT_MAX_H);
    let stride = (h_clamped / 54).clamp(6, 26);
    let beam_r = (stride / 3).clamp(2, 6);
    let halo_r = beam_r + (beam_r >> 1).max(1);
    let max_lift = (h_clamped * (12 + (amt * 16) / 100)) / 100;
    let mix = ((amt as u32 * 300) / 100).min(256);
    let void_yuv: [u8; 3] = [8, 134, 126]; // Deep CRT phosphor void in YUV
    let drift_amp = ((seed & 7) as usize) + 1;

    for x in (0..w).step_by(2) {
        for px in col.iter_mut().take(h_clamped) {
            *px = void_yuv;
        }
        let x_ripple = (((x / 16) + (seed as usize)) & 3) % drift_amp;
        let mut sy = 0usize;
        while sy < h_clamped {
            let i = (sy * w + x) * 2;
            let y0 = yuyv[i];
            let u = yuyv[i + 1];
            let y1 = yuyv[i + 2];
            let v = yuyv[i + 3];
            let luma = ((y0 as usize + y1 as usize) >> 1) as u8;
            let lift = ((luma as usize * max_lift) >> 8) + x_ripple;
            let dy = sy.saturating_sub(lift);

            let occ_start = (dy + beam_r).min(h_clamped);
            let occ_end = (sy + stride).min(h_clamped);
            for px in col.iter_mut().take(occ_end).skip(occ_start) {
                *px = void_yuv;
            }

            let beam_y = ((luma as u32 * 450) >> 8).clamp(88, 255) as u8;
            let core = [beam_y, u, v];
            let glow = [((beam_y as u32 * 165) >> 8) as u8, u, v];
            let y_top = dy.saturating_sub(halo_r);
            let y_bot = (dy + halo_r).min(h_clamped - 1);
            for (yy, px) in col.iter_mut().enumerate().take(y_bot + 1).skip(y_top) {
                let dist = yy.abs_diff(dy);
                if dist < beam_r {
                    *px = core;
                } else if glow[0] > px[0] {
                    *px = glow;
                }
            }
            sy += stride;
        }

        for (y, px) in col.iter().enumerate().take(h_clamped) {
            let i = (y * w + x) * 2;
            yuyv[i] = lerp_u8(yuyv[i], px[0], mix);
            yuyv[i + 1] = lerp_u8(yuyv[i + 1], px[1], mix);
            yuyv[i + 2] = lerp_u8(yuyv[i + 2], px[0], mix);
            yuyv[i + 3] = lerp_u8(yuyv[i + 3], px[2], mix);
        }
    }
}

fn glitch_rutt_etra_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        // SAFETY: Bare-metal single-threaded ARMv7-A capture path; static .bss avoids stack use.
        let col = unsafe { &mut *core::ptr::addr_of_mut!(RUTT_COL_ARM) };
        rutt_etra_yuyv_pass(yuyv, w, h, amt, seed, col);
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let mut col = [[0u8; 3]; RUTT_MAX_H];
        rutt_etra_yuyv_pass(yuyv, w, h, amt, seed, &mut col);
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    fn sample_gradient_rgb(w: usize, h: usize) -> vec::Vec<u8> {
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                rgb[i] = (((x * 13) ^ (y * 29)) & 0xFF) as u8;
                rgb[i + 1] = (((h - 1 - y) * 255) / h) as u8;
                rgb[i + 2] = (((x + y) * 127) / (w + h)) as u8;
            }
        }
        rgb
    }

    fn sample_gradient_yuyv(w: usize, h: usize) -> vec::Vec<u8> {
        let mut yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in (0..w).step_by(2) {
                let i = (y * w + x) * 2;
                yuyv[i] = (((h - 1 - y) * 255) / h) as u8;
                yuyv[i + 1] = (64 + (y * 128) / h) as u8;
                yuyv[i + 2] = (((h - 1 - y) * 255) / h) as u8;
                yuyv[i + 3] = (192 - (x * 128) / w) as u8;
            }
        }
        yuyv
    }

    #[test]
    fn test_all_glitch_modes_modify_rgb_and_yuyv_and_preserve_off() {
        let (w, h) = (64usize, 48usize);
        let base_rgb = sample_gradient_rgb(w, h);
        let base_yuyv = sample_gradient_yuyv(w, h);

        // Off mode is a bit-exact no-op
        let mut off_rgb = base_rgb.clone();
        apply_glitch_rgb8(&mut off_rgb, w, h, GlitchConfig::default());
        assert_eq!(off_rgb, base_rgb);

        let mut off_yuyv = base_yuyv.clone();
        apply_glitch_yuyv(&mut off_yuyv, w, h, GlitchConfig::default());
        assert_eq!(off_yuyv, base_yuyv);

        let modes = [
            GlitchMode::ChromaBend,
            GlitchMode::BitBend,
            GlitchMode::SyncTear,
            GlitchMode::PixelSort,
            GlitchMode::BlockMosh,
            GlitchMode::PinMatrix,
            GlitchMode::BayerSlip,
            GlitchMode::RgbSplit,
            GlitchMode::StairEcho,
            GlitchMode::NtscVhs,
            GlitchMode::VHoldRoll,
            GlitchMode::WaveFold,
            GlitchMode::SludgeFold,
            GlitchMode::RuttEtra,
        ];
        for mode in modes {
            let cfg = GlitchConfig {
                mode,
                intensity_pct: 65,
                seed: 42,
            };
            let mut rgb = base_rgb.clone();
            apply_glitch_rgb8(&mut rgb, w, h, cfg);
            assert_ne!(rgb, base_rgb, "RGB mode {mode:?} did not modify pixels");

            let mut yuyv = base_yuyv.clone();
            apply_glitch_yuyv(&mut yuyv, w, h, cfg);
            assert_ne!(yuyv, base_yuyv, "YUYV mode {mode:?} did not modify pixels");

            assert_eq!(GlitchMode::from_u8(mode as u8), mode);
            assert!(!mode.label().is_empty());
        }
        assert_eq!(GlitchMode::Off.cycle(1), GlitchMode::ChromaBend);
        assert_eq!(GlitchMode::Off.cycle(-1), GlitchMode::RuttEtra);

        // Curated 1-tap GlitchPatch presets match & apply cleanly
        for patch in [
            GlitchPatch::BentCmos,
            GlitchPatch::VhsDrift,
            GlitchPatch::LiquidSynth,
            GlitchPatch::CyberMelt,
            GlitchPatch::BrokenCrt,
            GlitchPatch::AcidSludge,
            GlitchPatch::RuttSynth,
        ] {
            let mut pr = GlitchRack::default();
            pr.apply_patch(patch);
            assert_eq!(pr.matched_patch(), patch);
            assert!(pr.active_count() >= 3);
        }

        // Multi-layer GlitchRack chains enabled layers and rerolls seed deterministically
        let mut rack = GlitchRack::default();
        assert!(!rack.is_active());
        rack.set_layer(GlitchLayer::PixelSort, true, 50);
        rack.set_layer(GlitchLayer::SyncTear, true, 45);
        rack.set_layer(GlitchLayer::ChromaBend, true, 60);
        assert_eq!(rack.active_count(), 3);
        let mut stacked_rgb = base_rgb.clone();
        apply_glitch_rack_rgb8(&mut stacked_rgb, w, h, rack);
        assert_ne!(stacked_rgb, base_rgb);
        let mut stacked_yuyv = base_yuyv.clone();
        apply_glitch_rack_yuyv(&mut stacked_yuyv, w, h, rack);
        assert_ne!(stacked_yuyv, base_yuyv);
        let s0 = rack.seed;
        rack.reroll_seed();
        assert_ne!(rack.seed, s0);
        rack.clear();
        assert!(!rack.is_active());
    }
}
