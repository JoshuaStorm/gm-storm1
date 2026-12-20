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
    /// True integer 8×8 2D DCT quantization, mosquito ringing & chroma rot (JPEG deep-fry).
    DctCrush = 15,
    /// Sony PVM / Trinitron RGB aperture-grille phosphor triads & electron-beam scanline bloom.
    Trinitron = 16,
    /// Camcorder-at-TV recursive zoomed, rotated, hue-shifted CRT video feedback tunnel.
    Feedback = 17,
    /// 1970s Sandin / Fairlight CVI neon iso-luminance topographic contour video synth.
    IsoContour = 18,
    /// Radial barrel/pincushion lens squeeze with anamorphic vertical shaping.
    LensWarp = 19,
    /// Liquid horizontal/vertical ripple displacement.
    Ripple = 20,
    /// Block-wise vortex rotation around the frame center.
    Twirl = 21,
    /// Horizontal/vertical kaleidoscope mirror fold.
    Mirror = 22,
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
            15 => Self::DctCrush,
            16 => Self::Trinitron,
            17 => Self::Feedback,
            18 => Self::IsoContour,
            19 => Self::LensWarp,
            20 => Self::Ripple,
            21 => Self::Twirl,
            22 => Self::Mirror,
            _ => Self::Off,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        let idx = (self as i8 + delta).rem_euclid(23) as u8;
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
            Self::DctCrush => "DCT CRUSH",
            Self::Trinitron => "TRINITRON",
            Self::Feedback => "CRT ECHO",
            Self::IsoContour => "CONTOUR",
            Self::LensWarp => "LENS WARP",
            Self::Ripple => "RIPPLE",
            Self::Twirl => "TWIRL",
            Self::Mirror => "MIRROR",
        }
    }
}

/// Individual layer in the 18-stage modular Glitch Rack (ordered in execution sequence).
/// Organized into two tabs in the UI: `[DIGITAL]` (8 stages) and `[ANALOG]` (10 stages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GlitchLayer {
    // --- Tab 0: DIGITAL, BUS & CRT MASK ---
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
    DctCrush = 14,
    Trinitron = 15,
    Feedback = 16,
    IsoContour = 17,
    // --- Tab 2: WARP & DISTORTION ---
    LensWarp = 18,
    Ripple = 19,
    Twirl = 20,
    Mirror = 21,
}

impl GlitchLayer {
    pub const COUNT: usize = 22;

    pub const ALL: [Self; 22] = [
        Self::PixelSort,
        Self::BlockMosh,
        Self::SyncTear,
        Self::StairEcho,
        Self::BitBend,
        Self::PinMatrix,
        Self::DctCrush,
        Self::ChromaBend,
        Self::RgbSplit,
        Self::BayerSlip,
        Self::NtscVhs,
        Self::VHoldRoll,
        Self::WaveFold,
        Self::SludgeFold,
        Self::Feedback,
        Self::IsoContour,
        Self::RuttEtra,
        Self::Trinitron,
        Self::LensWarp,
        Self::Ripple,
        Self::Twirl,
        Self::Mirror,
    ];

    pub const DIGITAL_TAB: [Self; 8] = [
        Self::PixelSort,
        Self::BlockMosh,
        Self::SyncTear,
        Self::StairEcho,
        Self::BitBend,
        Self::PinMatrix,
        Self::DctCrush,
        Self::Trinitron,
    ];

    pub const ANALOG_TAB: [Self; 10] = [
        Self::ChromaBend,
        Self::RgbSplit,
        Self::BayerSlip,
        Self::NtscVhs,
        Self::VHoldRoll,
        Self::WaveFold,
        Self::SludgeFold,
        Self::RuttEtra,
        Self::Feedback,
        Self::IsoContour,
    ];

    pub const WARP_TAB: [Self; 4] = [Self::LensWarp, Self::Ripple, Self::Twirl, Self::Mirror];

    pub const fn bit(self) -> u32 {
        1u32 << (self as u8)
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
            Self::DctCrush => "DCT CRUSH",
            Self::Trinitron => "TRINITRON",
            Self::Feedback => "CRT ECHO",
            Self::IsoContour => "CONTOUR",
            Self::LensWarp => "LENS WARP",
            Self::Ripple => "RIPPLE",
            Self::Twirl => "TWIRL",
            Self::Mirror => "MIRROR",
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
            Self::DctCrush => "DCT",
            Self::Trinitron => "PVM",
            Self::Feedback => "FDBK",
            Self::IsoContour => "ISO",
            Self::LensWarp => "WARP",
            Self::Ripple => "RIPL",
            Self::Twirl => "TWIRL",
            Self::Mirror => "MIRR",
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
            Self::DctCrush => GlitchMode::DctCrush,
            Self::Trinitron => GlitchMode::Trinitron,
            Self::Feedback => GlitchMode::Feedback,
            Self::IsoContour => GlitchMode::IsoContour,
            Self::LensWarp => GlitchMode::LensWarp,
            Self::Ripple => GlitchMode::Ripple,
            Self::Twirl => GlitchMode::Twirl,
            Self::Mirror => GlitchMode::Mirror,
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
    /// Camcorder CRT feedback tunnel + Sandin iso-contours + Sony PVM phosphor mask.
    SynthTunnel = 8,
    /// True 8×8 JPEG DCT rot + chroma desync + H-sync tear + VHS bleed.
    DeepFry = 9,
    /// Lens warp + ripple liquid glass + RGB split.
    LensBend = 10,
    /// Twirl vortex + mirror fold + chromatic RGB split.
    Kaleido = 11,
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
            8 => Self::SynthTunnel,
            9 => Self::DeepFry,
            10 => Self::LensBend,
            11 => Self::Kaleido,
            _ => Self::Custom,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        // Cycle through the 11 curated patches (1..=11); from Custom, +1 -> BentCmos, -1 -> Kaleido
        let next = if (self as u8) == 0 {
            if delta >= 0 {
                1
            } else {
                11
            }
        } else {
            let cur = (self as i8) - 1;
            (cur + delta).rem_euclid(11) as u8 + 1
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
            Self::SynthTunnel => "CRT TUNNEL",
            Self::DeepFry => "JPEG ROT",
            Self::LensBend => "LENS BEND",
            Self::Kaleido => "KALEIDO",
        }
    }
}

/// 18-stage modular circuit-bend / video-synth rack (`#![no_std]`, zero heap allocation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlitchRack {
    /// 22-bit bitmask of enabled layers (`GlitchLayer::bit`). `0` = bypass.
    pub enabled_mask: u32,
    /// Per-layer intensity (`0..=100` in 5% steps), indexed by `GlitchLayer::index()`.
    pub amounts: [u8; 22],
    /// Deterministic glitch pattern seed (rerollable in the Glitch Rack UI).
    pub seed: u16,
    /// Live-View auto-drift mode: mutates `seed` continuously like a live video synth.
    pub live_drift: bool,
}

impl Default for GlitchRack {
    fn default() -> Self {
        Self {
            enabled_mask: 0,
            amounts: [55; 22],
            seed: 0x1337,
            live_drift: false,
        }
    }
}

impl GlitchRack {
    pub const MASK_ALL: u32 = (1u32 << GlitchLayer::COUNT) - 1;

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
            GlitchPatch::SynthTunnel => {
                self.set_layer(GlitchLayer::Feedback, true, 85);
                self.set_layer(GlitchLayer::IsoContour, true, 65);
                self.set_layer(GlitchLayer::Trinitron, true, 70);
                self.set_layer(GlitchLayer::RgbSplit, true, 40);
            }
            GlitchPatch::DeepFry => {
                self.set_layer(GlitchLayer::DctCrush, true, 90);
                self.set_layer(GlitchLayer::ChromaBend, true, 50);
                self.set_layer(GlitchLayer::SyncTear, true, 35);
                self.set_layer(GlitchLayer::NtscVhs, true, 55);
            }
            GlitchPatch::LensBend => {
                self.set_layer(GlitchLayer::LensWarp, true, 65);
                self.set_layer(GlitchLayer::Ripple, true, 50);
                self.set_layer(GlitchLayer::RgbSplit, true, 35);
            }
            GlitchPatch::Kaleido => {
                self.set_layer(GlitchLayer::Twirl, true, 70);
                self.set_layer(GlitchLayer::Mirror, true, 60);
                self.set_layer(GlitchLayer::RgbSplit, true, 40);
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
        } else if m
            == (GlitchLayer::Feedback.bit()
                | GlitchLayer::IsoContour.bit()
                | GlitchLayer::Trinitron.bit()
                | GlitchLayer::RgbSplit.bit())
        {
            GlitchPatch::SynthTunnel
        } else if m
            == (GlitchLayer::DctCrush.bit()
                | GlitchLayer::ChromaBend.bit()
                | GlitchLayer::SyncTear.bit()
                | GlitchLayer::NtscVhs.bit())
        {
            GlitchPatch::DeepFry
        } else if m
            == (GlitchLayer::LensWarp.bit()
                | GlitchLayer::Ripple.bit()
                | GlitchLayer::RgbSplit.bit())
        {
            GlitchPatch::LensBend
        } else if m
            == (GlitchLayer::Twirl.bit() | GlitchLayer::Mirror.bit() | GlitchLayer::RgbSplit.bit())
        {
            GlitchPatch::Kaleido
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
    if !rack.is_active()
        || width < 4
        || height < 4
        || width.checked_mul(height).is_none_or(|n| n > rgb.len() / 3)
    {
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
        || width.checked_mul(height).is_none_or(|n| n > yuyv.len() / 2)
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
pub(crate) fn rgb_to_yuv_u8(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let r = r as i32;
    let g = g as i32;
    let b = b as i32;
    let y = ((77 * r + 150 * g + 29 * b + 128) >> 8).clamp(0, 255) as u8;
    let u = (((-43 * r - 85 * g + 128 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
    let v = (((128 * r - 107 * g - 21 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
    (y, u, v)
}

#[inline(always)]
pub fn yuv_to_rgb_u8(y: u8, u: u8, v: u8) -> (u8, u8, u8) {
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
        || width.checked_mul(height).is_none_or(|n| n > rgb.len() / 3)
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
        GlitchMode::DctCrush => glitch_dct_crush_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::Trinitron => glitch_trinitron_rgb8(rgb, width, height, amt),
        GlitchMode::Feedback => glitch_feedback_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::IsoContour => glitch_iso_contour_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::LensWarp => glitch_lens_warp_rgb8(rgb, width, height, amt),
        GlitchMode::Ripple => glitch_ripple_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::Twirl => glitch_twirl_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::Mirror => glitch_mirror_rgb8(rgb, width, height, amt, cfg.seed),
    }
}

/// Applies the selected circuit-bend / datamosh glitch mode in-place to a `YUYV` buffer.
pub fn apply_glitch_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GlitchConfig) {
    if cfg.mode == GlitchMode::Off
        || cfg.intensity_pct == 0
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || width.checked_mul(height).is_none_or(|n| n > yuyv.len() / 2)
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
        GlitchMode::DctCrush => glitch_dct_crush_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::Trinitron => glitch_trinitron_yuyv(yuyv, width, height, amt),
        GlitchMode::Feedback => glitch_feedback_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::IsoContour => glitch_iso_contour_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::LensWarp => glitch_lens_warp_yuyv(yuyv, width, height, amt),
        GlitchMode::Ripple => glitch_ripple_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::Twirl => glitch_twirl_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::Mirror => glitch_mirror_yuyv(yuyv, width, height, amt, cfg.seed),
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
        for px in row.as_chunks_mut::<3>().0 {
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
        for pair in row.as_chunks_mut::<4>().0 {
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
    let max_span = ((h * (12 + amt / 2)) / 100).clamp(8.min(h), h);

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
    let max_span = ((h * (12 + amt / 2)) / 100).clamp(8.min(h), h);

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

#[inline(never)]
fn fill_pin_matrix_lut(dst: &mut [u8; 256], topo: u32, mix: u32) {
    for (v, slot) in dst.iter_mut().enumerate() {
        *slot = lerp_u8(v as u8, short_bus_byte(v as u8, topo), mix);
    }
}

fn glitch_pin_matrix_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let amt32 = amt as u32;
    let mix = ((amt32 * 256) / 100).min(256);
    let soft = mix >> 2;
    let band_h = (h / 18).max(2);
    let topo = seed & 3;
    let thresh = 70 + amt32 * 2;
    let salt = seed.wrapping_mul(0x045D_9F3B);
    let stride = w * 2;

    let mut luts = [[0u8; 256]; 8];
    let mut built_mask = 0u8;

    let mut y = 0usize;
    let mut row = 0usize;
    let mut bi = 0u32;
    while y < h {
        let rem = h - y;
        let bh = if band_h < rem { band_h } else { rem };
        let stop = y + bh;
        let band_hsh = hash32(bi ^ salt);
        let on = (band_hsh & 255) < thresh;
        let base = if on {
            (topo + (band_hsh >> 8)) & 3
        } else {
            topo
        };
        let m = if on { mix } else { soft };
        let bank = if on { 4usize } else { 0usize };
        let t0 = base as usize;
        let t1 = ((base + 1) & 3) as usize;
        let t2 = ((base + 2) & 3) as usize;
        let i0 = bank + t0;
        let i1 = bank + t1;
        let i2 = bank + t2;
        if (built_mask & (1u8 << i0)) == 0 {
            fill_pin_matrix_lut(&mut luts[i0], t0 as u32, m);
            built_mask |= 1u8 << i0;
        }
        if (built_mask & (1u8 << i1)) == 0 {
            fill_pin_matrix_lut(&mut luts[i1], t1 as u32, m);
            built_mask |= 1u8 << i1;
        }
        if (built_mask & (1u8 << i2)) == 0 {
            fill_pin_matrix_lut(&mut luts[i2], t2 as u32, m);
            built_mask |= 1u8 << i2;
        }
        let l0 = &luts[i0];
        let l1 = &luts[i1];
        let l2 = &luts[i2];
        let span = bh * stride;
        let band = &mut yuyv[row..row + span];
        let (blocks, tail) = band.as_chunks_mut::<16>();
        for blk in blocks {
            blk[0] = l0[blk[0] as usize];
            blk[1] = l1[blk[1] as usize];
            blk[2] = l0[blk[2] as usize];
            blk[3] = l2[blk[3] as usize];
            blk[4] = l0[blk[4] as usize];
            blk[5] = l1[blk[5] as usize];
            blk[6] = l0[blk[6] as usize];
            blk[7] = l2[blk[7] as usize];
            blk[8] = l0[blk[8] as usize];
            blk[9] = l1[blk[9] as usize];
            blk[10] = l0[blk[10] as usize];
            blk[11] = l2[blk[11] as usize];
            blk[12] = l0[blk[12] as usize];
            blk[13] = l1[blk[13] as usize];
            blk[14] = l0[blk[14] as usize];
            blk[15] = l2[blk[15] as usize];
        }
        for p in tail.as_chunks_mut::<4>().0 {
            p[0] = l0[p[0] as usize];
            p[1] = l1[p[1] as usize];
            p[2] = l0[p[2] as usize];
            p[3] = l2[p[3] as usize];
        }
        row += span;
        bi += 1;
        y = stop;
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
    let pairs = w / 2;
    let row_bytes = w * 2;
    let band_salt = seed.wrapping_mul(0x27D4_EB2D);
    let col_salt = seed.wrapping_mul(0x1656_67B1);
    let streak_thresh = (amt as u32 / 12).max(1);

    // 1. Apply band-wide CFA chroma zipper only on active bands (zero per-row hashing).
    let mut y = 0usize;
    let mut bi = 0u32;
    while y < h {
        let stop = (y + band_h).min(h);
        let bh = hash32(bi ^ band_salt);
        if (bh & 255) < prob {
            for ry in y..stop {
                let base = ry * row_bytes;
                let cells = yuyv[base..base + row_bytes].as_chunks_mut::<4>().0;
                let (pair_blocks, rem) = cells.as_chunks_mut::<2>();
                if (ry & 1) == 0 {
                    for blk in pair_blocks {
                        let u0 = blk[0][1];
                        let v0 = blk[0][3];
                        blk[0][1] = 255u8.wrapping_sub(v0);
                        blk[0][3] = 255u8.wrapping_sub(u0);
                        let u1 = blk[1][1];
                        let v1 = blk[1][3];
                        blk[1][1] = v1;
                        blk[1][3] = u1;
                    }
                    if let Some(last) = rem.first_mut() {
                        let u0 = last[1];
                        let v0 = last[3];
                        last[1] = 255u8.wrapping_sub(v0);
                        last[3] = 255u8.wrapping_sub(u0);
                    }
                } else {
                    for blk in pair_blocks {
                        let u0 = blk[0][1];
                        let v0 = blk[0][3];
                        blk[0][1] = v0;
                        blk[0][3] = u0;
                        let u1 = blk[1][1];
                        let v1 = blk[1][3];
                        blk[1][1] = 255u8.wrapping_sub(v1);
                        blk[1][3] = 255u8.wrapping_sub(u1);
                    }
                    if let Some(last) = rem.first_mut() {
                        let u0 = last[1];
                        let v0 = last[3];
                        last[1] = v0;
                        last[3] = u0;
                    }
                }
            }
        }
        bi += 1;
        y = stop;
    }

    // 2. Column-amp bleed streaks only depend on column index `x >> 1`, never `y`.
    // Hash each column once (~360 hashes instead of 172,800) and touch only the ~1% active columns.
    for col in 0..pairs {
        let col_h = hash32(col as u32 ^ col_salt);
        if (col_h & 511) < streak_thresh {
            let streak = ((col_h >> 10) & 63) as u8;
            if streak != 0 {
                let mut off = col * 4;
                for _ in 0..h {
                    yuyv[off] = yuyv[off].saturating_add(streak);
                    yuyv[off + 2] = yuyv[off + 2].saturating_add(streak);
                    off += row_bytes;
                }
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
    let row_bytes = w * 2;
    let mut y = 0usize;
    while y < h {
        let band_end = (y + 6).min(h);
        let wave = hash32(((y / 6) as u32).wrapping_add(seed)) & 3;
        let dp = (max_dp + wave as usize).min(pairs - 1);
        for ry in y..band_end {
            let base = ry * row_bytes;
            let cells = yuyv[base..base + row_bytes].as_chunks_mut::<4>().0;
            // Shift V rightward in-place via disjoint dp-sized slices (noalias, zero bounds checks).
            let mut end = pairs;
            while end > dp {
                let chunk = dp.min(end - dp);
                let dst_start = end - chunk;
                let (left, right) = cells[..end].split_at_mut(dst_start);
                let src = &left[dst_start - dp..dst_start - dp + chunk];
                for (d, s) in right.iter_mut().zip(src.iter()) {
                    d[3] = s[3];
                }
                end = dst_start;
            }
            // Shift U leftward in-place via disjoint dp-sized slices (noalias, zero bounds checks).
            let mut pos = 0usize;
            let limit = pairs - dp;
            while pos < limit {
                let chunk = dp.min(limit - pos);
                let (left, right) = cells[pos..].split_at_mut(dp);
                for (d, s) in left[..chunk].iter_mut().zip(right[..chunk].iter()) {
                    d[1] = s[1];
                }
                pos += chunk;
            }
        }
        y = band_end;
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
        let hs = hash32(seed.wrapping_add((s as u32).wrapping_mul(0x517C_C1B7)));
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
        let hs = hash32(seed.wrapping_add((s as u32).wrapping_mul(0x517C_C1B7)));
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
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        // SAFETY: tightly packed integer arrays, initialized by this stage.
        let col = unsafe { lease.view::<[[u8; 3]; RUTT_MAX_H]>() };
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
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        // SAFETY: tightly packed integer arrays, initialized by this stage.
        let col = unsafe { lease.view::<[[u8; 3]; RUTT_MAX_H]>() };
        rutt_etra_yuyv_pass(yuyv, w, h, amt, seed, col);
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let mut col = [[0u8; 3]; RUTT_MAX_H];
        rutt_etra_yuyv_pass(yuyv, w, h, amt, seed, &mut col);
    }
}

// ============================================================================
// 15. DCT CRUSH — True integer 8×8 2D DCT JPEG quantization & chroma rot
// ============================================================================

/// Orthonormal 8-point DCT-II basis matrix `C[u][x] = alpha(u) * cos((2x+1)*u*pi/16)` in Q8.
const DCT8_Q8: [[i32; 8]; 8] = [
    [91, 91, 91, 91, 91, 91, 91, 91],
    [126, 106, 71, 25, -25, -71, -106, -126],
    [118, 49, -49, -118, -118, -49, 49, 118],
    [106, -25, -126, -71, 71, 126, 25, -106],
    [91, -91, -91, 91, 91, -91, -91, 91],
    [71, -126, 25, 106, -106, -25, 126, -71],
    [49, -118, 118, -49, -49, 118, -118, 49],
    [25, -71, 106, -126, 126, -106, 71, -25],
];

/// Classic JPEG luminance quantization table (aggressive high-frequency roll-off).
const JPEG_Q_LUMA: [[i32; 8]; 8] = [
    [16, 11, 10, 16, 24, 40, 51, 61],
    [12, 12, 14, 19, 26, 58, 60, 55],
    [14, 13, 16, 24, 40, 57, 69, 56],
    [14, 17, 22, 29, 51, 87, 80, 62],
    [18, 22, 37, 56, 68, 109, 103, 77],
    [24, 35, 55, 64, 81, 104, 113, 92],
    [49, 64, 78, 87, 103, 121, 120, 101],
    [72, 92, 95, 98, 112, 100, 103, 99],
];

/// Runs an in-place integer 8×8 forward DCT -> JPEG quantization -> inverse DCT on `block` (`-128..127`).
#[inline(never)]
fn dct8x8_quantize_roundtrip(block: &mut [[i32; 8]; 8], q_scale_q4: i32, rot_seed: u32) {
    let mut tmp = [[0i32; 8]; 8];
    let mut freq = [[0i32; 8]; 8];

    // Forward 1D DCT on rows
    for (r, tmp_row) in tmp.iter_mut().enumerate() {
        for (u, slot) in tmp_row.iter_mut().enumerate() {
            let mut sum = 0i32;
            for (x, &val) in block[r].iter().enumerate() {
                sum += val * DCT8_Q8[u][x];
            }
            *slot = sum >> 8;
        }
    }
    // Forward 1D DCT on columns + aggressive quantization
    for (v, freq_row) in freq.iter_mut().enumerate() {
        for (u, slot) in freq_row.iter_mut().enumerate() {
            let mut sum = 0i32;
            for (y, row) in tmp.iter().enumerate() {
                sum += row[u] * DCT8_Q8[v][y];
            }
            let coeff = sum >> 8;
            let q = ((JPEG_Q_LUMA[v][u] * q_scale_q4) >> 4).max(4);
            let mut qv = (coeff / q) * q;
            // Subtle corrupted AC coefficient ringing at high JPEG rot intensity
            if q_scale_q4 > 40 && (u + v) == 3 && (rot_seed & 15) == 0 {
                qv = qv.wrapping_add(if (rot_seed & 16) != 0 { q } else { -q });
            }
            *slot = qv;
        }
    }
    // Inverse 1D DCT on rows
    for (v, tmp_row) in tmp.iter_mut().enumerate() {
        for (x, slot) in tmp_row.iter_mut().enumerate() {
            let mut sum = 0i32;
            for (u, &fv) in freq[v].iter().enumerate() {
                sum += fv * DCT8_Q8[u][x];
            }
            *slot = sum >> 8;
        }
    }
    // Inverse 1D DCT on columns
    for (y, dst_row) in block.iter_mut().enumerate() {
        for (x, slot) in dst_row.iter_mut().enumerate() {
            let mut sum = 0i32;
            for (v, row) in tmp.iter().enumerate() {
                sum += row[x] * DCT8_Q8[v][y];
            }
            *slot = (sum >> 8).clamp(-128, 127);
        }
    }
}

fn glitch_dct_crush_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    // Scale JPEG quantization aggressively (1.0x .. 6.0x in Q4) + 8x8 chroma subsampling smear
    let q_scale_q4 = 16 + ((amt as i32 * 82) / 100);
    let mix = ((amt as u32 * 256) / 100).min(256);
    let mut by = 0usize;
    while by + 8 <= h {
        let mut bx = 0usize;
        while bx + 8 <= w {
            let mut y_blk = [[0i32; 8]; 8];
            let mut u_sum = 0i32;
            let mut v_sum = 0i32;
            for (dy, y_row) in y_blk.iter_mut().enumerate() {
                let row_off = (by + dy) * w * 3;
                for (dx, slot) in y_row.iter_mut().enumerate() {
                    let i = row_off + (bx + dx) * 3;
                    let (yv, uv, vv) = rgb_to_yuv_u8(rgb[i], rgb[i + 1], rgb[i + 2]);
                    *slot = yv as i32 - 128;
                    u_sum += uv as i32;
                    v_sum += vv as i32;
                }
            }
            let b_seed = hash32(seed ^ ((bx as u32) << 12) ^ (by as u32));
            dct8x8_quantize_roundtrip(&mut y_blk, q_scale_q4, b_seed);
            // Quantized 8x8 flat block chroma (classic extreme JPEG chroma rot)
            let cq = (6 + (amt as i32 / 8)).max(4);
            let avg_u = ((((u_sum >> 6) - 128) / cq) * cq + 128).clamp(0, 255) as u8;
            let avg_v = ((((v_sum >> 6) - 128) / cq) * cq + 128).clamp(0, 255) as u8;

            for (dy, y_row) in y_blk.iter().enumerate() {
                let row_off = (by + dy) * w * 3;
                for (dx, &yv) in y_row.iter().enumerate() {
                    let i = row_off + (bx + dx) * 3;
                    let (nr, ng, nb) = yuv_to_rgb_u8((yv + 128).clamp(0, 255) as u8, avg_u, avg_v);
                    rgb[i] = lerp_u8(rgb[i], nr, mix);
                    rgb[i + 1] = lerp_u8(rgb[i + 1], ng, mix);
                    rgb[i + 2] = lerp_u8(rgb[i + 2], nb, mix);
                }
            }
            bx += 8;
        }
        by += 8;
    }
}

fn glitch_dct_crush_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let q_scale_q4 = 16 + ((amt as i32 * 82) / 100);
    let mix = ((amt as u32 * 256) / 100).min(256);
    let mut by = 0usize;
    while by + 8 <= h {
        let mut bx = 0usize;
        while bx + 8 <= w {
            let mut y_blk = [[0i32; 8]; 8];
            let mut u_sum = 0i32;
            let mut v_sum = 0i32;
            for (dy, y_row) in y_blk.iter_mut().enumerate() {
                let row_off = (by + dy) * w * 2;
                for dx in (0..8).step_by(2) {
                    let i = row_off + (bx + dx) * 2;
                    y_row[dx] = yuyv[i] as i32 - 128;
                    u_sum += yuyv[i + 1] as i32;
                    y_row[dx + 1] = yuyv[i + 2] as i32 - 128;
                    v_sum += yuyv[i + 3] as i32;
                }
            }
            let b_seed = hash32(seed ^ ((bx as u32) << 12) ^ (by as u32));
            dct8x8_quantize_roundtrip(&mut y_blk, q_scale_q4, b_seed);
            let cq = (6 + (amt as i32 / 8)).max(4);
            let avg_u = ((((u_sum >> 5) - 128) / cq) * cq + 128).clamp(0, 255) as u8;
            let avg_v = ((((v_sum >> 5) - 128) / cq) * cq + 128).clamp(0, 255) as u8;

            for (dy, y_row) in y_blk.iter().enumerate() {
                let row_off = (by + dy) * w * 2;
                for dx in (0..8).step_by(2) {
                    let i = row_off + (bx + dx) * 2;
                    let ny0 = (y_row[dx] + 128).clamp(0, 255) as u8;
                    let ny1 = (y_row[dx + 1] + 128).clamp(0, 255) as u8;
                    yuyv[i] = lerp_u8(yuyv[i], ny0, mix);
                    yuyv[i + 1] = lerp_u8(yuyv[i + 1], avg_u, mix);
                    yuyv[i + 2] = lerp_u8(yuyv[i + 2], ny1, mix);
                    yuyv[i + 3] = lerp_u8(yuyv[i + 3], avg_v, mix);
                }
            }
            bx += 8;
        }
        by += 8;
    }
}

// ============================================================================
// 16. TRINITRON — Sony PVM RGB Aperture-Grille Phosphor Mask & Scanlines
// ============================================================================

fn glitch_trinitron_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize) {
    let mix = ((amt as u32 * 245) / 100).min(256);
    let triad_w = (w / 320).max(1);
    let scan_h = (h / 220).max(2);
    let damper_y1 = h / 3;
    let damper_y2 = (h * 2) / 3;

    for y in 0..h {
        let base = y * w * 3;
        let scan_pos = y % scan_h;
        let is_gap = scan_pos == scan_h - 1;
        // Iconic Trinitron horizontal tension damper wires at 1/3 and 2/3 height
        let is_damper = y == damper_y1 || y == damper_y2;
        for x in 0..w {
            let i = base + x * 3;
            let r = rgb[i] as u32;
            let g = rgb[i + 1] as u32;
            let b = rgb[i + 2] as u32;
            let luma = (77 * r + 150 * g + 29 * b) >> 8;

            // Vertical RGB aperture grille phosphor triads (boost primary, dim neighbors)
            let slot = (x / triad_w) % 3;
            let (mut pr, mut pg, mut pb) = match slot {
                0 => ((r * 340) >> 8, (g * 124) >> 8, (b * 124) >> 8),
                1 => ((r * 124) >> 8, (g * 340) >> 8, (b * 124) >> 8),
                _ => ((r * 124) >> 8, (g * 124) >> 8, (b * 340) >> 8),
            };
            // Electron-beam scanline modulation: bright phosphors bloom across inter-scanline gaps
            if is_gap {
                let beam_bloom = 115 + ((luma * 110) >> 8);
                pr = (pr * beam_bloom) >> 8;
                pg = (pg * beam_bloom) >> 8;
                pb = (pb * beam_bloom) >> 8;
            }
            if is_damper {
                pr = (pr * 185) >> 8;
                pg = (pg * 185) >> 8;
                pb = (pb * 185) >> 8;
            }
            rgb[i] = lerp_u8(r as u8, pr.min(255) as u8, mix);
            rgb[i + 1] = lerp_u8(g as u8, pg.min(255) as u8, mix);
            rgb[i + 2] = lerp_u8(b as u8, pb.min(255) as u8, mix);
        }
    }
}

fn glitch_trinitron_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize) {
    let mix = ((amt as u32 * 245) / 100).min(256);
    let scan_h = (h / 220).max(2);
    for y in 0..h {
        let base = y * w * 2;
        let is_gap = (y % scan_h) == scan_h - 1;
        for x in (0..w).step_by(2) {
            let i = base + x * 2;
            let y0 = yuyv[i];
            let u = yuyv[i + 1];
            let y1 = yuyv[i + 2];
            let v = yuyv[i + 3];
            let (r0, g0, b0) = yuv_to_rgb_u8(y0, u, v);
            let (r1, g1, b1) = yuv_to_rgb_u8(y1, u, v);
            let slot = (x >> 1) % 3;
            let apply_mask = |r: u8, g: u8, b: u8| -> (u8, u8, u8) {
                let (mut pr, mut pg, mut pb) = match slot {
                    0 => (
                        (r as u32 * 330) >> 8,
                        (g as u32 * 135) >> 8,
                        (b as u32 * 135) >> 8,
                    ),
                    1 => (
                        (r as u32 * 135) >> 8,
                        (g as u32 * 330) >> 8,
                        (b as u32 * 135) >> 8,
                    ),
                    _ => (
                        (r as u32 * 135) >> 8,
                        (g as u32 * 135) >> 8,
                        (b as u32 * 330) >> 8,
                    ),
                };
                if is_gap {
                    pr = (pr * 145) >> 8;
                    pg = (pg * 145) >> 8;
                    pb = (pb * 145) >> 8;
                }
                (
                    lerp_u8(r, pr.min(255) as u8, mix),
                    lerp_u8(g, pg.min(255) as u8, mix),
                    lerp_u8(b, pb.min(255) as u8, mix),
                )
            };
            let (nr0, ng0, nb0) = apply_mask(r0, g0, b0);
            let (nr1, ng1, nb1) = apply_mask(r1, g1, b1);
            let (ny0, nu0, nv0) = rgb_to_yuv_u8(nr0, ng0, nb0);
            let (ny1, nu1, nv1) = rgb_to_yuv_u8(nr1, ng1, nb1);
            yuyv[i] = ny0;
            yuyv[i + 1] = ((nu0 as u16 + nu1 as u16) >> 1) as u8;
            yuyv[i + 2] = ny1;
            yuyv[i + 3] = ((nv0 as u16 + nv1 as u16) >> 1) as u8;
        }
    }
}

// ============================================================================
// 17. CRT ECHO (FEEDBACK) — Camcorder-at-TV Recursive Zoomed Feedback Tunnel
// ============================================================================

const FDBK_W: usize = 180;
const FDBK_H: usize = 120;
const FDBK_LEN: usize = FDBK_W * FDBK_H * 3;

fn feedback_rgb8_with_buf(
    rgb: &mut [u8],
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
    small: &mut [u8; FDBK_LEN],
) {
    // 1. Downsample frame into 180x120 reference buffer
    for fy in 0..FDBK_H {
        let sy = (fy * h) / FDBK_H;
        let src_row = sy * w * 3;
        let dst_row = fy * FDBK_W * 3;
        for fx in 0..FDBK_W {
            let sx = (fx * w) / FDBK_W;
            let si = src_row + sx * 3;
            let di = dst_row + fx * 3;
            small[di] = rgb[si];
            small[di + 1] = rgb[si + 1];
            small[di + 2] = rgb[si + 2];
        }
    }

    // 2. Composite 5 recursive zoomed, slightly rotated, hue-shifted CRT feedback echoes
    let bounces = 3 + (amt / 34).min(2); // 3..=5 echoes
    let rot_sign: i32 = if (seed & 1) == 0 { 1 } else { -1 };
    let base_gain = 100 + ((amt as u32 * 140) / 100); // 100..240 Q8
    let cx = (w as i32) >> 1;
    let cy = (h as i32) >> 1;
    let inv_w_q12 = ((FDBK_W as i32) << 12) / (w.max(1) as i32);
    let inv_h_q12 = ((FDBK_H as i32) << 12) / (h.max(1) as i32);

    // Precompute affine (cos*scale, sin*scale) in Q8 for each feedback bounce
    let mut cos_q8 = [256i32; 5];
    let mut sin_q8 = [0i32; 5];
    let mut decay_q8 = [0u32; 5];
    for k in 0..bounces {
        // Zoom outward slightly each bounce (1.09^(k+1)) + ~3.5 deg rotation per bounce
        let zoom_q8 = 256 + ((k as i32 + 1) * 26);
        let sin_step = rot_sign * ((k as i32 + 1) * 16);
        cos_q8[k] = zoom_q8;
        sin_q8[k] = sin_step;
        decay_q8[k] = (base_gain * (210u32.saturating_sub((k as u32) * 34))) >> 8;
    }

    let hue_shift = (seed as usize) % 3;
    for y in 0..h {
        let dy = y as i32 - cy;
        let row_off = y * w * 3;
        for x in 0..w {
            let dx = x as i32 - cx;
            let i = row_off + x * 3;
            let mut acc_r = rgb[i] as u32;
            let mut acc_g = rgb[i + 1] as u32;
            let mut acc_b = rgb[i + 2] as u32;

            for k in 0..bounces {
                let sx = cx + ((dx * cos_q8[k] - dy * sin_q8[k]) >> 8);
                let sy = cy + ((dx * sin_q8[k] + dy * cos_q8[k]) >> 8);
                if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                    continue;
                }
                let fx = ((sx * inv_w_q12) >> 12).clamp(0, (FDBK_W - 1) as i32) as usize;
                let fy = ((sy * inv_h_q12) >> 12).clamp(0, (FDBK_H - 1) as i32) as usize;
                let si = (fy * FDBK_W + fx) * 3;
                let sr = small[si] as u32;
                let sg = small[si + 1] as u32;
                let sb = small[si + 2] as u32;
                // Cyclic RGB phosphor hue-rotation per bounce (classic analog video feedback)
                let (hr, hg, hb) = match (k + hue_shift) % 3 {
                    0 => (sr, sb, sg),
                    1 => (sg, sr, sb),
                    _ => (sb, sg, sr),
                };
                let g = decay_q8[k];
                let er = (hr * g) >> 8;
                let eg = (hg * g) >> 8;
                let eb = (hb * g) >> 8;
                // Screen-like luminous feedback peak (highlights echo infinitely into the tunnel)
                acc_r = acc_r.max(er).min(255);
                acc_g = acc_g.max(eg).min(255);
                acc_b = acc_b.max(eb).min(255);
            }
            rgb[i] = acc_r as u8;
            rgb[i + 1] = acc_g as u8;
            rgb[i + 2] = acc_b as u8;
        }
    }
}

fn glitch_feedback_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        // SAFETY: tightly packed integer arrays, initialized by this stage.
        let buf = unsafe { lease.view::<[u8; FDBK_LEN]>() };
        feedback_rgb8_with_buf(rgb, w, h, amt, seed, buf);
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let mut buf = [0u8; FDBK_LEN];
        feedback_rgb8_with_buf(rgb, w, h, amt, seed, &mut buf);
    }
}

fn feedback_yuyv_with_buf(
    yuyv: &mut [u8],
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
    small: &mut [u8; FDBK_LEN],
) {
    for fy in 0..FDBK_H {
        let sy = (fy * h) / FDBK_H;
        let src_row = sy * w * 2;
        let dst_row = fy * FDBK_W * 3;
        for fx in 0..FDBK_W {
            let sx = ((fx * w) / FDBK_W) & !1;
            let si = src_row + sx * 2;
            let di = dst_row + fx * 3;
            small[di] = yuyv[si];
            small[di + 1] = yuyv[si + 1];
            small[di + 2] = yuyv[si + 3];
        }
    }

    let bounces = 3 + (amt / 34).min(2);
    let rot_sign: i32 = if (seed & 1) == 0 { 1 } else { -1 };
    let base_gain = 100 + ((amt as u32 * 140) / 100);
    let cx = (w as i32) >> 1;
    let cy = (h as i32) >> 1;
    let inv_w_q12 = ((FDBK_W as i32) << 12) / (w.max(1) as i32);
    let inv_h_q12 = ((FDBK_H as i32) << 12) / (h.max(1) as i32);

    for y in 0..h {
        let dy = y as i32 - cy;
        let row_off = y * w * 2;
        for x in (0..w).step_by(2) {
            let dx = x as i32 - cx;
            let i = row_off + x * 2;
            let mut acc_y = yuyv[i] as u32;
            let mut acc_u = yuyv[i + 1];
            let mut acc_v = yuyv[i + 3];

            for k in 0..bounces {
                let zoom_q8 = 256 + ((k as i32 + 1) * 26);
                let sin_step = rot_sign * ((k as i32 + 1) * 16);
                let sx = cx + ((dx * zoom_q8 - dy * sin_step) >> 8);
                let sy = cy + ((dx * sin_step + dy * zoom_q8) >> 8);
                if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                    continue;
                }
                let fx = ((sx * inv_w_q12) >> 12).clamp(0, (FDBK_W - 1) as i32) as usize;
                let fy = ((sy * inv_h_q12) >> 12).clamp(0, (FDBK_H - 1) as i32) as usize;
                let si = (fy * FDBK_W + fx) * 3;
                let g = (base_gain * (210u32.saturating_sub((k as u32) * 34))) >> 8;
                let ey = ((small[si] as u32) * g) >> 8;
                if ey > acc_y {
                    acc_y = ey.min(255);
                    // Rotate UV chroma phase per bounce
                    if (k & 1) == 0 {
                        acc_u = 255u8.saturating_sub(small[si + 2]);
                        acc_v = small[si + 1];
                    } else {
                        acc_u = small[si + 2];
                        acc_v = 255u8.saturating_sub(small[si + 1]);
                    }
                }
            }
            yuyv[i] = acc_y as u8;
            yuyv[i + 1] = acc_u;
            yuyv[i + 2] = acc_y.max(yuyv[i + 2] as u32) as u8;
            yuyv[i + 3] = acc_v;
        }
    }
}

fn glitch_feedback_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        // SAFETY: tightly packed integer arrays, initialized by this stage.
        let buf = unsafe { lease.view::<[u8; FDBK_LEN]>() };
        feedback_yuyv_with_buf(yuyv, w, h, amt, seed, buf);
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let mut buf = [0u8; FDBK_LEN];
        feedback_yuyv_with_buf(yuyv, w, h, amt, seed, &mut buf);
    }
}

// ============================================================================
// 18. ISO CONTOUR — Sandin / Fairlight CVI Neon Topographic Elevation Synth
// ============================================================================

/// Neon analog video-synth contour palette (electric cyan, acid magenta, solar gold, toxic lime).
const CONTOUR_PALETTE: [[u8; 3]; 8] = [
    [32, 230, 255],  // electric cyan
    [255, 48, 210],  // acid magenta
    [255, 198, 28],  // solar gold
    [72, 255, 128],  // phosphor lime
    [255, 76, 48],   // vermilion
    [138, 92, 255],  // ultraviolet
    [40, 255, 224],  // aqua
    [255, 240, 140], // warm cream peak
];

fn glitch_iso_contour_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let levels = (5 + (amt / 14)) as u32; // 5..=12 elevation bands
    let mix = ((amt as u32 * 250) / 100).min(256);
    let step = (w / 480).max(1);
    let pal_off = (seed as usize) & 7;

    // Scan bottom-right to top-left so reading (x - step, y) and (x, y - step) always sees unmodified pixels
    for y in (step..h).rev() {
        let row = y * w * 3;
        let up_row = (y - step) * w * 3;
        for x in (step..w).rev() {
            let i = row + x * 3;
            let il = row + (x - step) * 3;
            let iu = up_row + x * 3;
            let yc = luma_rgb_u8(rgb[i], rgb[i + 1], rgb[i + 2]) as u32;
            let yl = luma_rgb_u8(rgb[il], rgb[il + 1], rgb[il + 2]) as u32;
            let yu = luma_rgb_u8(rgb[iu], rgb[iu + 1], rgb[iu + 2]) as u32;

            let bc = (yc * levels) >> 8;
            let bl = (yl * levels) >> 8;
            let bu = (yu * levels) >> 8;

            if bc != bl || bc != bu {
                let c = CONTOUR_PALETTE[(bc as usize + pal_off) & 7];
                rgb[i] = lerp_u8(rgb[i], c[0], mix);
                rgb[i + 1] = lerp_u8(rgb[i + 1], c[1], mix);
                rgb[i + 2] = lerp_u8(rgb[i + 2], c[2], mix);
            } else {
                // Darkened, posterized Sandin video-synth terrain base
                let dr = (rgb[i] as u32 * 105) >> 8;
                let dg = (rgb[i + 1] as u32 * 95) >> 8;
                let db = (rgb[i + 2] as u32 * 135) >> 8;
                rgb[i] = lerp_u8(rgb[i], dr as u8, mix);
                rgb[i + 1] = lerp_u8(rgb[i + 1], dg as u8, mix);
                rgb[i + 2] = lerp_u8(rgb[i + 2], db as u8, mix);
            }
        }
    }
}

fn glitch_iso_contour_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let levels = (5 + (amt / 14)) as u32;
    let mix = ((amt as u32 * 250) / 100).min(256);
    let step = ((w / 480).max(1) * 2).min(w.saturating_sub(2));
    let pal_off = (seed as usize) & 7;

    for y in (1..h).rev() {
        let row = y * w * 2;
        let up_row = (y - 1) * w * 2;
        let mut x = w - 2;
        while x >= step {
            let i = row + x * 2;
            let il = row + (x - step) * 2;
            let iu = up_row + x * 2;
            let bc = (yuyv[i] as u32 * levels) >> 8;
            let bl = (yuyv[il] as u32 * levels) >> 8;
            let bu = (yuyv[iu] as u32 * levels) >> 8;

            if bc != bl || bc != bu {
                let c = CONTOUR_PALETTE[(bc as usize + pal_off) & 7];
                let (cy, cu, cv) = rgb_to_yuv_u8(c[0], c[1], c[2]);
                yuyv[i] = lerp_u8(yuyv[i], cy, mix);
                yuyv[i + 1] = lerp_u8(yuyv[i + 1], cu, mix);
                yuyv[i + 2] = lerp_u8(yuyv[i + 2], cy, mix);
                yuyv[i + 3] = lerp_u8(yuyv[i + 3], cv, mix);
            } else {
                yuyv[i] = lerp_u8(yuyv[i], ((yuyv[i] as u32 * 100) >> 8) as u8, mix);
                yuyv[i + 2] = lerp_u8(yuyv[i + 2], ((yuyv[i + 2] as u32 * 100) >> 8) as u8, mix);
            }
            if x < 2 {
                break;
            }
            x -= 2;
        }
    }
}

// ============================================================================
// 19-22. WARP & DISTORTION — lens squeeze, liquid ripple, block twirl, mirror
// ============================================================================

fn warp_wave(t: i32) -> i32 {
    let p = t.rem_euclid(512);
    if p < 256 {
        p - 128
    } else {
        384 - p
    }
}

fn glitch_lens_warp_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize) {
    let row_bytes = w * 3;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is fully overwritten before sampling each row.
    let row = unsafe { lease.view::<[u8; 24576]>() };
    let strength = (amt as i32).min(100) * 2;
    let cx = (w as i32 - 1) / 2;
    let cy = (h as i32 - 1) / 2;
    for y in 0..h.min(8192) {
        let line = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];
        row[..row_bytes].copy_from_slice(line);
        let ny = (y as i32 - cy) * 1024 / cy.max(1);
        for x in 0..w.min(8192) {
            let nx = (x as i32 - cx) * 1024 / cx.max(1);
            let r2 = (nx * nx + ny * ny) / 4096;
            let factor = (1024 - r2 * strength / 512).max(128);
            let sx = ((x as i32 - cx) * factor / 1024 + cx).clamp(0, w as i32 - 1) as usize;
            let si = sx * 3;
            line[x * 3..x * 3 + 3].copy_from_slice(&row[si..si + 3]);
        }
    }
}

fn glitch_lens_warp_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize) {
    let row_bytes = w * 2;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is fully overwritten before sampling each row.
    let row = unsafe { lease.view::<[u8; 24576]>() };
    let strength = (amt as i32).min(100) * 2;
    let cx = (w as i32 - 1) / 2;
    let cy = (h as i32 - 1) / 2;
    for y in 0..h.min(8192) {
        let line = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        row[..row_bytes].copy_from_slice(line);
        let ny = (y as i32 - cy) * 1024 / cy.max(1);
        for pair in 0..w / 2 {
            let x = pair * 2;
            let nx = (x as i32 - cx) * 1024 / cx.max(1);
            let r2 = (nx * nx + ny * ny) / 4096;
            let factor = (1024 - r2 * strength / 512).max(128);
            let sx = ((x as i32 - cx) * factor / 1024 + cx).clamp(0, w as i32 - 2) as usize & !1;
            line[pair * 4..pair * 4 + 4].copy_from_slice(&row[sx * 2..sx * 2 + 4]);
        }
    }
}

fn glitch_ripple_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 3;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is fully overwritten before sampling each row.
    let row = unsafe { lease.view::<[u8; 24576]>() };
    let amp = ((w.min(8192) as i32) * (amt.min(100) as i32) / 600).max(1);
    let freq = 6 + ((seed as usize) & 7) as i32;
    let phase = (seed as i32) & 511;
    for y in 0..h.min(8192) {
        let line = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];
        row[..row_bytes].copy_from_slice(line);
        let shift = warp_wave(y as i32 * freq + phase) * amp / 128
            + warp_wave(y as i32 * (freq / 2 + 1) + phase * 3) * amp / 256;
        for x in 0..w.min(8192) {
            let sx = (x as i32 + shift).rem_euclid(w as i32) as usize;
            let si = sx * 3;
            line[x * 3..x * 3 + 3].copy_from_slice(&row[si..si + 3]);
        }
    }
}

fn glitch_ripple_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 2;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is fully overwritten before sampling each row.
    let row = unsafe { lease.view::<[u8; 24576]>() };
    let amp = ((w.min(8192) as i32) * (amt.min(100) as i32) / 600).max(1);
    let freq = 6 + ((seed as usize) & 7) as i32;
    let phase = (seed as i32) & 511;
    for y in 0..h.min(8192) {
        let line = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        row[..row_bytes].copy_from_slice(line);
        let shift = warp_wave(y as i32 * freq + phase) * amp / 128
            + warp_wave(y as i32 * (freq / 2 + 1) + phase * 3) * amp / 256;
        for pair in 0..w / 2 {
            let x = pair * 2;
            let sx = ((x as i32 + shift).rem_euclid(w as i32) as usize) & !1;
            line[pair * 4..pair * 4 + 4].copy_from_slice(&row[sx * 2..sx * 2 + 4]);
        }
    }
}

const WARP_SIN_Q8: [i32; 32] = [
    0, 50, 98, 142, 181, 213, 237, 251, 256, 251, 237, 213, 181, 142, 98, 50, 0, -50, -98, -142,
    -181, -213, -237, -251, -256, -251, -237, -213, -181, -142, -98, -50,
];

/// Twirl angle index (`0..32` masked to 5-bit sine table) using widened 64-bit
/// intermediates so large sensors cannot overflow `i32` during `r2 * amt * 32`.
#[inline]
fn twirl_angle_index(r2: i32, max_r: i32, amt: usize) -> usize {
    let angle = (r2 as i64 * (amt as i64).min(100) * 32) / (max_r as i64 * 100);
    (angle as i32 & 31) as usize
}

fn glitch_twirl_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    const B: usize = 16;
    if w < B || h < B {
        return;
    }
    let cx = w as i32 / 2;
    let cy = h as i32 / 2;
    let max_r = (cx * cx + cy * cy).max(1);
    let mut cell = [[0u8; 3]; B * B];
    let step = 4 + ((seed as usize) & 3);
    for by in (0..h - B + 1).step_by(step) {
        for bx in (0..w - B + 1).step_by(step) {
            let bx_i = bx as i32 + 8 - cx;
            let by_i = by as i32 + 8 - cy;
            let r2 = (bx_i * bx_i + by_i * by_i).min(max_r);
            let idx = twirl_angle_index(r2, max_r, amt);
            let (sn, cs) = (WARP_SIN_Q8[idx], WARP_SIN_Q8[(idx + 8) & 31]);
            for y in 0..B {
                for x in 0..B {
                    let i = ((by + y) * w + bx + x) * 3;
                    cell[y * B + x].copy_from_slice(&rgb[i..i + 3]);
                }
            }
            for y in 0..B {
                for x in 0..B {
                    let dx = x as i32 - 8;
                    let dy = y as i32 - 8;
                    let sx = ((dx * cs + dy * sn) / 256 + 8).clamp(0, B as i32 - 1) as usize;
                    let sy = ((dy * cs - dx * sn) / 256 + 8).clamp(0, B as i32 - 1) as usize;
                    let i = ((by + y) * w + bx + x) * 3;
                    rgb[i..i + 3].copy_from_slice(&cell[sy * B + sx]);
                }
            }
        }
    }
}

fn glitch_twirl_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    const B: usize = 16;
    if w < B || h < B {
        return;
    }
    let cx = w as i32 / 2;
    let cy = h as i32 / 2;
    let max_r = (cx * cx + cy * cy).max(1);
    let mut cell = [[0u8; 4]; (B / 2) * B];
    let step = 4 + ((seed as usize) & 3);
    for by in (0..h - B + 1).step_by(step) {
        for bx in (0..w - B + 1).step_by(2 * step) {
            let bx_i = bx as i32 + 8 - cx;
            let by_i = by as i32 + 8 - cy;
            let r2 = (bx_i * bx_i + by_i * by_i).min(max_r);
            let idx = twirl_angle_index(r2, max_r, amt);
            let (sn, cs) = (WARP_SIN_Q8[idx], WARP_SIN_Q8[(idx + 8) & 31]);
            for y in 0..B {
                for pair in 0..B / 2 {
                    let i = ((by + y) * w + bx + pair * 2) * 2;
                    cell[y * (B / 2) + pair].copy_from_slice(&yuyv[i..i + 4]);
                }
            }
            for y in 0..B {
                for pair in 0..B / 2 {
                    let dx = pair as i32 * 2 - 8;
                    let dy = y as i32 - 8;
                    let sx = (((dx * cs + dy * sn) / 256) + 8).clamp(0, B as i32 - 2) as usize & !1;
                    let sy = (((dy * cs - dx * sn) / 256) + 8).clamp(0, B as i32 - 1) as usize;
                    let i = ((by + y) * w + bx + pair * 2) * 2;
                    yuyv[i..i + 4].copy_from_slice(&cell[sy * (B / 2) + sx / 2]);
                }
            }
        }
    }
}

fn glitch_mirror_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let mix = ((amt.min(100) as u32) * 256 / 100).min(256);
    let row_bytes = w * 3;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is fully overwritten before sampling each row.
    let row = unsafe { lease.view::<[u8; 24576]>() };
    if seed & 1 == 0 {
        let half = w / 2;
        for y in 0..h.min(8192) {
            let line = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];
            row[..row_bytes].copy_from_slice(line);
            for x in 0..w.min(8192) {
                let sx = if x < half { x } else { w - 1 - x };
                let si = sx * 3;
                for c in 0..3 {
                    line[x * 3 + c] = lerp_u8(line[x * 3 + c], row[si + c], mix);
                }
            }
        }
    } else {
        let half_h = h / 2;
        for y in 0..h.min(8192) {
            let sy = if y < half_h { y } else { h - 1 - y };
            let src_row = sy * row_bytes;
            for x in 0..w.min(8192) * 3 {
                rgb[y * row_bytes + x] = lerp_u8(rgb[y * row_bytes + x], rgb[src_row + x], mix);
            }
        }
    }
}

fn glitch_mirror_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let mix = ((amt.min(100) as u32) * 256 / 100).min(256);
    let row_bytes = w * 2;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is fully overwritten before sampling each row.
    let row = unsafe { lease.view::<[u8; 24576]>() };
    if seed & 1 == 0 {
        let half = w / 2;
        for y in 0..h.min(8192) {
            let line = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
            row[..row_bytes].copy_from_slice(line);
            for x in 0..w.min(8192) {
                let sx = if x < half { x } else { w - 1 - x };
                line[x * 2] = lerp_u8(line[x * 2], row[sx * 2], mix);
                line[x * 2 + 1] = lerp_u8(line[x * 2 + 1], row[sx * 2 + 1], mix);
            }
        }
    } else {
        let half_h = h / 2;
        for y in 0..h.min(8192) {
            let sy = if y < half_h { y } else { h - 1 - y };
            let src_row = sy * row_bytes;
            for x in 0..w.min(8192) * 2 {
                yuyv[y * row_bytes + x] = lerp_u8(yuyv[y * row_bytes + x], yuyv[src_row + x], mix);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn warp_layers_modify_rgb_and_yuyv_and_are_deterministic() {
        let w = 32usize;
        let h = 24usize;
        let mut seed = 0x51ed270bu32;
        let mut src_rgb = vec![0u8; w * h * 3];
        let mut src_yuyv = vec![0u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                src_rgb[i] = (x * 7 + y * 3) as u8;
                src_rgb[i + 1] = (x * 2 + y * 9 + 40) as u8;
                src_rgb[i + 2] = (255 - x * 5 - y * 2) as u8;
                let j = (y * w + x) * 2;
                src_yuyv[j] = src_rgb[i];
                src_yuyv[j + 1] = 128;
            }
        }
        for layer in GlitchLayer::WARP_TAB {
            let mut rgb = src_rgb.clone();
            let mut yuyv = src_yuyv.clone();
            let mut rack = GlitchRack::default();
            rack.set_layer(layer, true, 80);
            rack.seed = seed as u16;
            apply_glitch_rack_rgb8(&mut rgb, w, h, rack);
            apply_glitch_rack_yuyv(&mut yuyv, w, h, rack);
            assert_ne!(rgb, src_rgb, "{layer:?}");
            assert_ne!(yuyv, src_yuyv, "{layer:?}");
            let mut rgb2 = src_rgb.clone();
            apply_glitch_rack_rgb8(&mut rgb2, w, h, rack);
            assert_eq!(rgb, rgb2);
            seed = seed.wrapping_add(1);
        }
        for patch in [GlitchPatch::LensBend, GlitchPatch::Kaleido] {
            let mut rack = GlitchRack::default();
            rack.apply_patch(patch);
            assert_eq!(rack.matched_patch(), patch);
            let mut rgb = src_rgb.clone();
            apply_glitch_rack_rgb8(&mut rgb, w, h, rack);
            assert_ne!(rgb, src_rgb, "{patch:?}");
        }
    }

    #[test]
    fn rack_seeded_shapes_and_guard_bytes() {
        let mut seed = 0x31415926u32;
        for n in 0..100 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let w = 4 + ((seed as usize) % 40);
            let h = 4 + n % 33;
            let mut rack = GlitchRack {
                seed: seed as u16,
                enabled_mask: seed & GlitchRack::MASK_ALL,
                ..GlitchRack::default()
            };
            for (i, v) in rack.amounts.iter_mut().enumerate() {
                *v = (seed.rotate_left(i as u32) % 101) as u8;
            }
            for channels in [2, 3] {
                let len = w * h * channels;
                let mut buf = vec![0xacu8; len + 2];
                for (i, v) in buf[1..=len].iter_mut().enumerate() {
                    *v = (i as u8).wrapping_add(seed as u8);
                }
                let before = buf.clone();
                let apply = |data: &mut [u8]| {
                    if channels == 2 {
                        apply_glitch_rack_yuyv(data, w, h, rack)
                    } else {
                        apply_glitch_rack_rgb8(data, w, h, rack)
                    }
                };
                apply_glitch_rack_rgb8(&mut buf, usize::MAX, 6, rack);
                apply_glitch_rack_yuyv(&mut buf, usize::MAX - 1, 6, rack);
                assert_eq!(buf, before);
                apply(&mut buf[1..=len]);
                assert_eq!((buf[0], buf[len + 1]), (0xac, 0xac));
                if channels == 2 && !w.is_multiple_of(2) {
                    assert_eq!(buf, before);
                }
                let mut second = before.clone();
                apply(&mut second[1..len]);
                assert_eq!(second, before);
                apply(&mut second[1..=len]);
                assert_eq!(buf, second);
            }
        }
    }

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
            GlitchMode::DctCrush,
            GlitchMode::Trinitron,
            GlitchMode::Feedback,
            GlitchMode::IsoContour,
            GlitchMode::LensWarp,
            GlitchMode::Ripple,
            GlitchMode::Twirl,
            GlitchMode::Mirror,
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
        assert_eq!(GlitchMode::Off.cycle(-1), GlitchMode::Mirror);

        // Curated 1-tap GlitchPatch presets match & apply cleanly
        for patch in [
            GlitchPatch::BentCmos,
            GlitchPatch::VhsDrift,
            GlitchPatch::LiquidSynth,
            GlitchPatch::CyberMelt,
            GlitchPatch::BrokenCrt,
            GlitchPatch::AcidSludge,
            GlitchPatch::RuttSynth,
            GlitchPatch::SynthTunnel,
            GlitchPatch::DeepFry,
            GlitchPatch::LensBend,
            GlitchPatch::Kaleido,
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

    #[test]
    fn twirl_angle_uses_widened_intermediates_and_stays_bounded() {
        // Sensor-scale r2/max_r values overflow the old i32 r2*amt*32 expression.
        let max_r = 1_600_000i32;
        let idx = twirl_angle_index(max_r, max_r, 75);
        assert_eq!(idx, 24); // 75 * 32 / 100 = 24
        assert_eq!(twirl_angle_index(max_r, max_r, 100), 0); // 32 wraps to 0 in 5-bit table
        assert_eq!(twirl_angle_index(0, max_r, 100), 0);
        for r in (0..=max_r).step_by(97_123) {
            for amt in [0usize, 1, 37, 75, 100, 255] {
                assert!(twirl_angle_index(r, max_r, amt) < 32);
            }
        }
    }

    fn fnv1a64(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    #[test]
    fn golden_hashes_all_22_glitch_layers_and_rack_presets_rgb_and_yuyv() {
        let (w, h) = (96usize, 64usize);
        let mut base_rgb = vec![0u8; w * h * 3];
        let mut base_yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                let r = ((x * 255) / (w - 1)) as u8;
                let g = ((y * 255) / (h - 1)) as u8;
                let b = (((x ^ y) * 3) & 0xFF) as u8;
                let p = (y * w + x) * 3;
                base_rgb[p] = r;
                base_rgb[p + 1] = g;
                base_rgb[p + 2] = b;
                let yp = (y * w + x) * 2;
                base_yuyv[yp] = ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8;
                base_yuyv[yp + 1] = if x % 2 == 0 {
                    (128 + ((b as i32 - g as i32) >> 2)).clamp(0, 255) as u8
                } else {
                    (128 + ((r as i32 - g as i32) >> 2)).clamp(0, 255) as u8
                };
            }
        }

        let mut h_layers_rgb = 0xcbf2_9ce4_8422_2325u64;
        let mut h_layers_yuyv = 0xcbf2_9ce4_8422_2325u64;
        for &layer in GlitchLayer::ALL.iter() {
            let mut rack = GlitchRack {
                seed: 0x1337,
                ..Default::default()
            };
            rack.set_layer(layer, true, 72);

            let mut r = base_rgb.clone();
            apply_glitch_rack_rgb8(&mut r, w, h, rack);
            h_layers_rgb ^= fnv1a64(&r);
            h_layers_rgb = h_layers_rgb.wrapping_mul(0x0000_0100_0000_01b3);

            // Guard sentinels around YUYV buffer to catch any OOB write during ARM/SIMD optimization
            let guard = 64usize;
            let mut padded = vec![0xA5u8; base_yuyv.len() + guard * 2];
            padded[guard..guard + base_yuyv.len()].copy_from_slice(&base_yuyv);
            apply_glitch_rack_yuyv(&mut padded[guard..guard + base_yuyv.len()], w, h, rack);
            assert!(
                padded[..guard].iter().all(|&b| b == 0xA5)
                    && padded[guard + base_yuyv.len()..].iter().all(|&b| b == 0xA5),
                "guard byte corrupted by layer {:?}",
                layer
            );
            h_layers_yuyv ^= fnv1a64(&padded[guard..guard + base_yuyv.len()]);
            h_layers_yuyv = h_layers_yuyv.wrapping_mul(0x0000_0100_0000_01b3);
        }

        // Also hash multi-stage BentCmos + Scanline + RgbSplit (the benchmarked rack workload)
        let combo = GlitchRack {
            enabled_mask: (1 << 5) | (1 << 8) | (1 << 2),
            seed: 0x1337,
            ..GlitchRack::default()
        };
        let mut r_combo = base_rgb;
        apply_glitch_rack_rgb8(&mut r_combo, w, h, combo);
        let mut y_combo = base_yuyv;
        apply_glitch_rack_yuyv(&mut y_combo, w, h, combo);
        let h_combo_rgb = fnv1a64(&r_combo);
        let h_combo_yuyv = fnv1a64(&y_combo);

        // Bit-exact golden FNV-1a hashes locking all 22 core GlitchLayer stages + 3-stage rack.
        // Any performance optimization MUST preserve these exact hashes and guard sentinels.
        assert_eq!(
            h_layers_rgb, 0xad91_9030_1b05_daf8,
            "glitch 22-layer RGB golden hash mismatch"
        );
        assert_eq!(
            h_layers_yuyv, 0xc256_6069_e023_16bc,
            "glitch 22-layer YUYV golden hash mismatch"
        );
        assert_eq!(
            h_combo_rgb, 0x789f_5831_55ce_ef79,
            "glitch 3-stage combo RGB golden hash mismatch"
        );
        assert_eq!(
            h_combo_yuyv, 0xd13f_823a_14ed_6f21,
            "glitch 3-stage combo YUYV golden hash mismatch"
        );
    }

    #[test]
    fn yuyv_fast_paths_match_scalar_reference_across_sizes() {
        for &(w, h) in &[(10usize, 9usize), (64, 32), (66, 35), (720, 480)] {
            let src: std::vec::Vec<u8> = (0..w * h * 2)
                .map(|i| ((i.wrapping_mul(37) ^ (i >> 3)) & 0xFF) as u8)
                .collect();
            let (amt, seed) = (72usize, 0x1337u32);

            // 1. PinMatrix LUT vs scalar reference
            let mut got = src.clone();
            glitch_pin_matrix_yuyv(&mut got, w, h, amt, seed);
            let mut want = src.clone();
            let mix = ((amt as u32 * 256) / 100).min(256);
            let band_h = (h / 18).max(2);
            let topo = seed & 3;
            for y in 0..h {
                let bh = hash32((y / band_h) as u32 ^ seed.wrapping_mul(0x045D_9F3B));
                let on = (bh & 255) < (70 + amt as u32 * 2);
                let rt = if on { (topo + (bh >> 8)) & 3 } else { topo };
                let rm = if on { mix } else { mix >> 2 };
                let base = y * w * 2;
                for x in (0..w).step_by(2) {
                    let i = base + x * 2;
                    want[i] = lerp_u8(want[i], short_bus_byte(want[i], rt), rm);
                    want[i + 1] = lerp_u8(
                        want[i + 1],
                        short_bus_byte(want[i + 1], rt.wrapping_add(1)),
                        rm,
                    );
                    want[i + 2] = lerp_u8(want[i + 2], short_bus_byte(want[i + 2], rt), rm);
                    want[i + 3] = lerp_u8(
                        want[i + 3],
                        short_bus_byte(want[i + 3], rt.wrapping_add(2)),
                        rm,
                    );
                }
            }
            assert_eq!(got, want, "PinMatrix mismatch at {w}x{h}");

            // 2. BayerSlip vs scalar reference
            let mut got = src.clone();
            glitch_bayer_slip_yuyv(&mut got, w, h, amt, seed);
            let mut want = src.clone();
            let band_h = (h / 20).max(2);
            let prob = (45 + amt * 2).min(220) as u32;
            for y in 0..h {
                let bh = hash32((y / band_h) as u32 ^ seed.wrapping_mul(0x27D4_EB2D));
                let slip = (bh & 255) < prob;
                let base = y * w * 2;
                for x in (0..w).step_by(2) {
                    let i = base + x * 2;
                    if slip {
                        let (u, v) = (want[i + 1], want[i + 3]);
                        if ((x >> 1) ^ y) & 1 == 0 {
                            want[i + 1] = 255u8.saturating_sub(v);
                            want[i + 3] = 255u8.saturating_sub(u);
                        } else {
                            want[i + 1] = v;
                            want[i + 3] = u;
                        }
                    }
                    let ch = hash32((x >> 1) as u32 ^ seed.wrapping_mul(0x1656_67B1));
                    if (ch & 511) < (amt as u32 / 12).max(1) {
                        let s = ((ch >> 10) & 63) as u8;
                        want[i] = want[i].saturating_add(s);
                        want[i + 2] = want[i + 2].saturating_add(s);
                    }
                }
            }
            assert_eq!(got, want, "BayerSlip mismatch at {w}x{h}");

            // 3. RgbSplit vs scalar reference
            let mut got = src.clone();
            glitch_rgb_split_yuyv(&mut got, w, h, amt, seed);
            let mut want = src;
            let pairs = w / 2;
            let max_dp = ((pairs * (2 + amt / 5)) / 360).max(1).min(pairs / 4);
            for y in 0..h {
                let wave = hash32(((y / 6) as u32).wrapping_add(seed)) & 3;
                let dp = (max_dp + wave as usize).min(pairs - 1);
                let base = y * w * 2;
                for p in (dp..pairs).rev() {
                    want[base + p * 4 + 3] = want[base + (p - dp) * 4 + 3];
                }
                for p in 0..(pairs - dp) {
                    want[base + p * 4 + 1] = want[base + (p + dp) * 4 + 1];
                }
            }
            assert_eq!(got, want, "RgbSplit mismatch at {w}x{h}");
        }
    }
}
