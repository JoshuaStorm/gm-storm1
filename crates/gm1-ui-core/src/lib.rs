#![no_std]

//! `#![no_std]` headless UI state machine, input remapper, and LUT editor model.

pub mod ext;
pub mod input;
pub mod shooting;
pub mod studio;
pub mod verified_ui_kernels;

pub use input::{CameraAction, HardwareEvent, InputMapper, KeymapTable, PhysicalButton};

use gm1_hal::CameraExposureState;
use gm1_lut::{
    estimate_shot_latency_ms, ColorChromeEffect, DateStampMode, GlitchLayer, GlitchPatch,
    GlitchRack, GrainAlgorithm, GrainSize, GrainStrength, HalationMode, LightLeakMode,
    LutEngineMode, LutParams, NeuralLookMode,
};

/// Maximum number of `.cube` entries tracked in the zero-allocation SD catalog.
pub const MAX_CATALOG_LUTS: usize = 24;
/// Fixed ASCII name length for LUT entries and custom slots.
pub const LUT_NAME_LEN: usize = 24;
/// Number of Lumix-style Custom Mode slots (`C1`–`C5`).
pub const CUSTOM_SLOT_COUNT: usize = 5;
/// Binary config file size (`STORM1_CFG.BIN` — exactly 1 FAT32 disk sector).
pub const STORM_CFG_BYTES: usize = 512;
/// Startup pixel-art splash animation length (`45` frames @ 30 fps = `1.50 s`).
pub const SPLASH_TOTAL_FRAMES: u8 = 45;

const ISO_STEPS: [u16; 10] = [100, 200, 400, 800, 1600, 3200, 6400, 12800, 25600, 25600];
const APERTURE_STEPS: [u16; 11] = [14, 17, 20, 28, 35, 40, 56, 80, 110, 160, 220];

/// Top-level UI shell mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShellMode {
    #[default]
    CustomShellActive,
    StockFallbackMode,
}

/// Active screen within `CustomShellActive`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveScreen {
    StartupSplash,
    #[default]
    LiveViewHud,
    LutQuickMenu,
    LutEditorScreen,
    GlitchRackScreen,
    AnalogLab,
    Studio,
}

/// Dual Quick Menu layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuickMenuMode {
    /// Live image preview on the left, parameter/LUT grid on the right.
    #[default]
    Mode1SplitPreviewGrid,
    /// Compact top bar leaving live view unobstructed.
    Mode2CompactTopBar,
}

/// Active 1-button direct Exposure Triangle target in `LiveViewHud`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DirectControlFocus {
    #[default]
    None,
    ExposureComp,
    Aperture,
    Iso,
}

/// Selectable UI & startup-splash color palette, persisted in `STORM1_CFG.BIN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum UiPalette {
    /// Twilight-violet, dusty plum, sage-forest, burnt amber & storm cyan (default).
    #[default]
    StormTwilight = 0,
    /// Original high-contrast dark studio charcoal, gold amber & cyan HUD palette.
    ClassicHighContrast = 1,
}

impl UiPalette {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ClassicHighContrast,
            _ => Self::StormTwilight,
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::StormTwilight => Self::ClassicHighContrast,
            Self::ClassicHighContrast => Self::StormTwilight,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::StormTwilight => "TWILIGHT",
            Self::ClassicHighContrast => "CLASSIC",
        }
    }
}

/// Two-tab LUT Editor drawer pages (`[GRADE]` and `[FX]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorTab {
    #[default]
    Grade,
    Fx,
}

/// Active tab inside the two-tab 12-stage Modular Glitch Rack sub-screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GlitchRackTab {
    #[default]
    Digital = 0,
    Analog = 1,
    Warp = 2,
}

impl GlitchRackTab {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Digital => Self::Analog,
            Self::Analog => Self::Warp,
            Self::Warp => Self::Digital,
        }
    }

    pub const fn layers(self) -> &'static [GlitchLayer] {
        match self {
            Self::Digital => &GlitchLayer::DIGITAL_TAB,
            Self::Analog => &GlitchLayer::ANALOG_TAB,
            Self::Warp => &GlitchLayer::WARP_TAB,
        }
    }

    pub const fn row_step(self) -> u16 {
        match self {
            Self::Digital => 36,
            Self::Analog => 28,
            Self::Warp => 48,
        }
    }
}

/// Edge-detect manual focus peaking overlay color (Live View aid, not baked into stills).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum FocusPeakingMode {
    #[default]
    Off = 0,
    Cyan = 1,
    Amber = 2,
    Red = 3,
}

impl FocusPeakingMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Cyan,
            2 => Self::Amber,
            3 => Self::Red,
            _ => Self::Off,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        let idx = (self as i8 + delta).rem_euclid(4) as u8;
        Self::from_u8(idx)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Cyan => "CYAN",
            Self::Amber => "AMBER",
            Self::Red => "RED",
        }
    }
}

/// Hyperfocal / Zone-Focus HUD state for Micro Four Thirds (`CoC = 0.015 mm`).
/// Defaults to the Panasonic Lumix G 20mm f/1.7 pancake lens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneFocusState {
    pub enabled: bool,
    /// Lens focal length in mm (`12`, `14`, `20`, `25`, `42`).
    pub focal_len_mm: u8,
    /// Zone focus distance in decimeters (`10` = 1.0m, `20` = 2.0m, `30` = 3.0m, `50` = 5.0m, `0` = ∞).
    pub focus_dist_dm: u16,
}

impl Default for ZoneFocusState {
    fn default() -> Self {
        Self {
            enabled: true,
            focal_len_mm: 20,
            focus_dist_dm: 20,
        }
    }
}

impl ZoneFocusState {
    const FOCAL_STEPS: [u8; 5] = [12, 14, 20, 25, 42];
    const DIST_STEPS_DM: [u16; 6] = [10, 15, 20, 30, 50, 0];

    pub fn cycle_focal(&mut self, delta: i8) {
        let cur = Self::FOCAL_STEPS
            .iter()
            .position(|&f| f == self.focal_len_mm)
            .unwrap_or(2) as i32;
        let next = (cur + delta as i32).rem_euclid(Self::FOCAL_STEPS.len() as i32) as usize;
        self.focal_len_mm = Self::FOCAL_STEPS[next];
    }

    pub fn cycle_distance(&mut self, delta: i8) {
        let cur = Self::DIST_STEPS_DM
            .iter()
            .position(|&d| d == self.focus_dist_dm)
            .unwrap_or(2) as i32;
        let next = (cur + delta as i32).rem_euclid(Self::DIST_STEPS_DM.len() as i32) as usize;
        self.focus_dist_dm = Self::DIST_STEPS_DM[next];
    }

    /// Computes MFT `(hyperfocal_dm, near_dm, far_dm)` for the given `aperture_tenths`
    /// (`CoC = 0.015 mm`). `far_dm == 0` represents infinity (`∞`).
    pub const fn dof_bracket_dm(self, aperture_tenths: u16) -> (u16, u16, u16) {
        let f = self.focal_len_mm as u64;
        let n10 = if aperture_tenths < 10 {
            10u64
        } else {
            aperture_tenths as u64
        };
        let raw_h = (f * f * 100) / (n10 * 15);
        let h_dm = if raw_h < 5 { 5 } else { raw_h };
        if self.focus_dist_dm == 0 {
            return (h_dm as u16, h_dm as u16, 0);
        }
        let s = self.focus_dist_dm as u64;
        let raw_near = (h_dm * s) / (h_dm + s);
        let near = if raw_near < 1 { 1 } else { raw_near };
        let far = if s >= h_dm {
            0
        } else {
            (h_dm * s) / (h_dm - s)
        };
        (h_dm as u16, near as u16, far as u16)
    }
}

/// Editable fields in `LutEditorScreen` across the two tabs (`[GRADE]` and `[FX]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LutEditorField {
    #[default]
    BaseLut,
    Opacity,
    Contrast,
    Highlights,
    Shadows,
    Saturation,
    HueShift,
    WbTemp,
    WbTint,
    ColorChrome,
    DualBlend,
    EngineMode,
    SaveCustomSlot,
    GrainAlgo,
    GrainStrength,
    GrainSize,
    Halation,
    LightLeak,
    DateStamp,
    GlitchRack,
    NeuralLook,
    FocusPeaking,
    ZoneFocus,
    LensFocalMm,
    LevelGauge,
    UiPalette,
}

impl LutEditorField {
    pub const GRADE_TAB: [LutEditorField; 13] = [
        Self::BaseLut,
        Self::Opacity,
        Self::Contrast,
        Self::Highlights,
        Self::Shadows,
        Self::Saturation,
        Self::HueShift,
        Self::WbTemp,
        Self::WbTint,
        Self::ColorChrome,
        Self::DualBlend,
        Self::EngineMode,
        Self::SaveCustomSlot,
    ];

    pub const FX_TAB: [LutEditorField; 13] = [
        Self::GrainAlgo,
        Self::GrainStrength,
        Self::GrainSize,
        Self::Halation,
        Self::LightLeak,
        Self::DateStamp,
        Self::GlitchRack,
        Self::NeuralLook,
        Self::FocusPeaking,
        Self::ZoneFocus,
        Self::LensFocalMm,
        Self::LevelGauge,
        Self::UiPalette,
    ];

    pub const ALL: [LutEditorField; 26] = [
        Self::BaseLut,
        Self::Opacity,
        Self::Contrast,
        Self::Highlights,
        Self::Shadows,
        Self::Saturation,
        Self::HueShift,
        Self::WbTemp,
        Self::WbTint,
        Self::ColorChrome,
        Self::DualBlend,
        Self::EngineMode,
        Self::SaveCustomSlot,
        Self::GrainAlgo,
        Self::GrainStrength,
        Self::GrainSize,
        Self::Halation,
        Self::LightLeak,
        Self::DateStamp,
        Self::GlitchRack,
        Self::NeuralLook,
        Self::FocusPeaking,
        Self::ZoneFocus,
        Self::LensFocalMm,
        Self::LevelGauge,
        Self::UiPalette,
    ];

    pub fn tab(self) -> EditorTab {
        if Self::FX_TAB.contains(&self) {
            EditorTab::Fx
        } else {
            EditorTab::Grade
        }
    }

    pub fn fields_for_tab(tab: EditorTab) -> &'static [LutEditorField] {
        match tab {
            EditorTab::Grade => &Self::GRADE_TAB,
            EditorTab::Fx => &Self::FX_TAB,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&f| f == self).unwrap_or(0)
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::ALL.len()]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BaseLut => "BASE LUT",
            Self::Opacity => "OPACITY",
            Self::Contrast => "CONTRAST",
            Self::Highlights => "HIGHLIGHTS",
            Self::Shadows => "SHADOWS",
            Self::Saturation => "SATURATION",
            Self::HueShift => "HUE SHIFT",
            Self::WbTemp => "WB TEMP",
            Self::WbTint => "WB TINT",
            Self::ColorChrome => "COLOR CHROME",
            Self::DualBlend => "DUAL BLEND",
            Self::EngineMode => "ENGINE",
            Self::SaveCustomSlot => "SAVE TO SD",
            Self::GrainAlgo => "GRAIN ALGO",
            Self::GrainStrength => "GRAIN STR",
            Self::GrainSize => "GRAIN SIZE",
            Self::Halation => "HALATION",
            Self::LightLeak => "LIGHT LEAK",
            Self::DateStamp => "DATE STAMP",
            Self::GlitchRack => "GLITCH RACK",
            Self::NeuralLook => "NEURAL LOOK",
            Self::FocusPeaking => "FOCUS PEAK",
            Self::ZoneFocus => "HYPERFOCAL",
            Self::LensFocalMm => "LENS FOCAL",
            Self::LevelGauge => "HORIZON LVL",
            Self::UiPalette => "UI THEME",
        }
    }
}

/// Fixed-capacity ASCII label for `#![no_std]` LUT names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedName {
    pub bytes: [u8; LUT_NAME_LEN],
    pub len: u8,
}

impl Default for FixedName {
    fn default() -> Self {
        Self::new("NONE")
    }
}

impl FixedName {
    pub fn new(s: &str) -> Self {
        let mut bytes = [0u8; LUT_NAME_LEN];
        let raw = s.as_bytes();
        let len = raw.len().min(LUT_NAME_LEN);
        bytes[..len].copy_from_slice(&raw[..len]);
        Self {
            bytes,
            len: len as u8,
        }
    }

    pub fn as_str(&self) -> &str {
        let n = (self.len as usize).min(LUT_NAME_LEN);
        core::str::from_utf8(&self.bytes[..n]).unwrap_or("")
    }
}

/// Persisted Custom Mode (`C1`–`C5`) recipe assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomSlot {
    pub roll_shot: u16,
    pub lab: gm1_lut::lab::Lab,
    pub lut_index: u8,
    pub lut_b_index: u8,
    pub lut_name: FixedName,
    pub params: LutParams,
    pub engine_mode: LutEngineMode,
}

impl Default for CustomSlot {
    fn default() -> Self {
        Self {
            roll_shot: 0,
            lab: Default::default(),
            lut_index: 0,
            lut_b_index: 0,
            lut_name: FixedName::new("STANDARD"),
            params: LutParams::default(),
            engine_mode: LutEngineMode::AutoHybrid,
        }
    }
}

/// Binary configuration persisted to `STORM1_CFG.BIN` on the SD card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StormConfig {
    pub active_slot: u8,
    pub quick_menu_mode: QuickMenuMode,
    pub ui_palette: UiPalette,
    pub slots: [CustomSlot; CUSTOM_SLOT_COUNT],
}

impl Default for StormConfig {
    fn default() -> Self {
        Self {
            active_slot: 0,
            quick_menu_mode: QuickMenuMode::Mode1SplitPreviewGrid,
            ui_palette: UiPalette::StormTwilight,
            slots: [CustomSlot::default(); CUSTOM_SLOT_COUNT],
        }
    }
}

impl StormConfig {
    const MAGIC: [u8; 4] = *b"STM1";
    const VERSION: u8 = 1;

    /// Serializes `StormConfig` into a fixed 512-byte (1-sector) binary buffer with CRC32 integrity check.
    pub fn encode(&self) -> [u8; STORM_CFG_BYTES] {
        let mut buf = [0u8; STORM_CFG_BYTES];
        buf[0..4].copy_from_slice(&Self::MAGIC);
        buf[4] = Self::VERSION;
        buf[5] = verified_ui_kernels::clamp_active_slot(self.active_slot);
        buf[6] = match self.quick_menu_mode {
            QuickMenuMode::Mode1SplitPreviewGrid => 0,
            QuickMenuMode::Mode2CompactTopBar => 1,
        };
        buf[7] = self.ui_palette as u8;

        let mut pos = 16usize;
        for (i, slot) in self.slots.iter().enumerate() {
            let counter = if i == 4 { 506 } else { 8 + 2 * i };
            buf[counter..counter + 2].copy_from_slice(&slot.roll_shot.to_le_bytes());
            let tail = 416 + 18 * i;
            buf[pos + 68..pos + 80].copy_from_slice(&slot.lab.0[..12]);
            buf[tail..tail + 18].copy_from_slice(&slot.lab.0[12..]);
            buf[pos] = slot.lut_index;
            buf[pos + 1] = slot.lut_name.len;
            buf[pos + 2..pos + 2 + LUT_NAME_LEN].copy_from_slice(&slot.lut_name.bytes);
            let p = pos + 2 + LUT_NAME_LEN;
            buf[p] = slot.params.opacity_pct;
            buf[p + 1] = slot.params.contrast as u8;
            buf[p + 2] = slot.params.highlights as u8;
            buf[p + 3] = slot.params.shadows as u8;
            buf[p + 4] = slot.params.saturation as u8;
            let hue = slot.params.hue_shift_deg.to_le_bytes();
            buf[p + 5] = hue[0];
            buf[p + 6] = hue[1];
            buf[p + 7] = slot.params.wb_temp as u8;
            buf[p + 8] = slot.params.wb_tint as u8;
            buf[p + 9] = slot.params.dual_blend_pct;
            buf[p + 10] = slot.engine_mode.to_u8();
            buf[p + 11] = slot.lut_b_index;
            buf[p + 12] = slot.params.grain_algo as u8;
            buf[p + 13] = (slot.params.grain_strength as u8 & 0x0F)
                | ((slot.params.grain_size as u8 & 0x0F) << 4);
            buf[p + 14] = (slot.params.halation as u8 & 0x03)
                | ((slot.params.color_chrome as u8 & 0x03) << 2)
                | ((slot.params.light_leak as u8 & 0x07) << 4);
            let mask_u32 = slot.params.glitch_rack.enabled_mask & GlitchRack::MASK_ALL;
            let mask_le = (mask_u32 as u16).to_le_bytes();
            buf[p + 15] = mask_le[0];
            buf[p + 16] = mask_le[1];
            // 22 layer amounts fit in 14 bytes at 5 bits per 5%-step code. Older
            // sectors keep their byte-per-layer encoding; bit 6 marks this packed form.
            let mut packed = [0u8; 14];
            let mut bit = 0usize;
            for amount in &slot.params.glitch_rack.amounts {
                let code = u32::from(*amount).min(100) / 5;
                for b in 0..5 {
                    if (code >> b) & 1 != 0 {
                        packed[(bit + b) / 8] |= 1 << ((bit + b) % 8);
                    }
                }
                bit += 5;
            }
            buf[p + 17..p + 29].copy_from_slice(&packed[..12]);
            let seed_le = slot.params.glitch_rack.seed.to_le_bytes();
            buf[p + 29] = seed_le[0];
            buf[p + 30] = seed_le[1];
            buf[p + 31] = if slot.params.glitch_rack.live_drift {
                1
            } else {
                0
            };
            buf[p + 32] = slot.params.neural_look as u8;
            buf[p + 33] = slot.params.date_stamp as u8;
            buf[p + 34] = packed[12];
            buf[p + 35] = packed[13];
            buf[p + 36] = slot.params.halation as u8;
            // Bit 7 distinguishes explicit zero amounts from legacy absent groups;
            // bit 6 selects the packed 5-bit amount layout.
            buf[p + 37] = ((mask_u32 >> 16) & 0x3f) as u8 | 0xC0;
            buf[p + 38..p + 42].fill(0);
            pos += 80;
        }

        let crc = crc32_ieee(&buf[..STORM_CFG_BYTES - 4]);
        buf[STORM_CFG_BYTES - 4..].copy_from_slice(&crc.to_le_bytes());
        buf
    }

    /// Decodes `STORM1_CFG.BIN`, returning `None` if magic, version, or CRC32 fails.
    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < STORM_CFG_BYTES {
            return None;
        }
        if buf[0..4] != Self::MAGIC || buf[4] != Self::VERSION {
            return None;
        }
        let stored_crc = u32::from_le_bytes([
            buf[STORM_CFG_BYTES - 4],
            buf[STORM_CFG_BYTES - 3],
            buf[STORM_CFG_BYTES - 2],
            buf[STORM_CFG_BYTES - 1],
        ]);
        if crc32_ieee(&buf[..STORM_CFG_BYTES - 4]) != stored_crc {
            return None;
        }

        let active_slot = verified_ui_kernels::clamp_active_slot(buf[5]);
        let quick_menu_mode = match buf[6] {
            1 => QuickMenuMode::Mode2CompactTopBar,
            _ => QuickMenuMode::Mode1SplitPreviewGrid,
        };
        let ui_palette = UiPalette::from_u8(buf[7]);

        let mut slots = [CustomSlot::default(); CUSTOM_SLOT_COUNT];
        let mut pos = 16usize;
        for (i, slot) in slots.iter_mut().enumerate() {
            let counter = if i == 4 { 506 } else { 8 + 2 * i };
            slot.roll_shot = u16::from_le_bytes([buf[counter], buf[counter + 1]]);
            let tail = 416 + 18 * i;
            slot.lab.0[..12].copy_from_slice(&buf[pos + 68..pos + 80]);
            slot.lab.0[12..].copy_from_slice(&buf[tail..tail + 18]);
            slot.lab.normalize();
            slot.lut_index = buf[pos];
            let len = buf[pos + 1].min(LUT_NAME_LEN as u8);
            let mut bytes = [0u8; LUT_NAME_LEN];
            bytes.copy_from_slice(&buf[pos + 2..pos + 2 + LUT_NAME_LEN]);
            slot.lut_name = FixedName { bytes, len };
            let p = pos + 2 + LUT_NAME_LEN;
            let explicit = buf[p + 37] & 0x80 != 0;
            let packed_amounts = explicit && (buf[p + 37] & 0x40) != 0;
            let mut amounts = [55u8; 22];
            if packed_amounts {
                let mut bytes = [0u8; 14];
                bytes[..12].copy_from_slice(&buf[p + 17..p + 29]);
                bytes[12..].copy_from_slice(&buf[p + 34..p + 36]);
                let mut bit = 0usize;
                for dst in &mut amounts {
                    let mut code = 0u32;
                    for b in 0..5 {
                        if (bytes[(bit + b) / 8] >> ((bit + b) % 8)) & 1 != 0 {
                            code |= 1 << b;
                        }
                    }
                    *dst = (code.min(20) * 5) as u8;
                    bit += 5;
                }
            } else {
                let raw_amounts = &buf[p + 17..p + 29];
                if explicit || raw_amounts.iter().any(|&v| v != 0) {
                    for (dst, &src) in amounts[..12].iter_mut().zip(raw_amounts.iter()) {
                        *dst = src.min(100);
                    }
                }
                if explicit || buf[p + 34] != 0 || buf[p + 35] != 0 {
                    amounts[12] = buf[p + 34].min(100);
                    amounts[13] = buf[p + 35].min(100);
                }
                if explicit || buf[p + 38..p + 42].iter().any(|&v| v != 0) {
                    for (dst, &src) in amounts[14..18].iter_mut().zip(buf[p + 38..p + 42].iter()) {
                        *dst = src.min(100);
                    }
                }
            }
            let stored_seed = u16::from_le_bytes([buf[p + 29], buf[p + 30]]);
            let glitch_seed = if !explicit && stored_seed == 0 {
                0x1337
            } else {
                stored_seed
            };
            let halation_code = if buf[p + 36] != 0 {
                buf[p + 36]
            } else {
                buf[p + 14] & 0x03
            };
            let mask_lo = u16::from_le_bytes([buf[p + 15], buf[p + 16]]) as u32;
            let mask_hi = ((buf[p + 37] & 0x3f) as u32) << 16;
            let mut params = LutParams {
                opacity_pct: buf[p],
                contrast: buf[p + 1] as i8,
                highlights: buf[p + 2] as i8,
                shadows: buf[p + 3] as i8,
                saturation: buf[p + 4] as i8,
                hue_shift_deg: i16::from_le_bytes([buf[p + 5], buf[p + 6]]),
                wb_temp: buf[p + 7] as i8,
                wb_tint: buf[p + 8] as i8,
                dual_blend_pct: buf[p + 9],
                grain_algo: GrainAlgorithm::from_u8(buf[p + 12]),
                grain_strength: GrainStrength::from_u8(buf[p + 13] & 0x0F),
                grain_size: GrainSize::from_u8((buf[p + 13] >> 4) & 0x0F),
                halation: HalationMode::from_u8(halation_code),
                color_chrome: ColorChromeEffect::from_u8((buf[p + 14] >> 2) & 0x03),
                light_leak: LightLeakMode::from_u8((buf[p + 14] >> 4) & 0x07),
                glitch_rack: GlitchRack {
                    enabled_mask: (mask_lo | mask_hi) & GlitchRack::MASK_ALL,
                    amounts,
                    seed: glitch_seed,
                    live_drift: buf[p + 31] != 0,
                },
                neural_look: NeuralLookMode::from_u8(buf[p + 32]),
                date_stamp: DateStampMode::from_u8(buf[p + 33]),
            };
            params.clamp();
            slot.params = params;
            slot.engine_mode = LutEngineMode::from_u8(buf[p + 10]);
            slot.lut_b_index = buf[p + 11];
            pos += 80;
        }

        Some(Self {
            active_slot,
            quick_menu_mode,
            ui_palette,
            slots,
        })
    }
}

/// Incremental IEEE CRC32 state for zero-allocation multi-part digests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    pub const fn new() -> Self {
        Self(0xFFFF_FFFF)
    }

    pub fn update(&mut self, data: &[u8]) {
        for &b in data {
            self.update_byte(b);
        }
    }

    pub fn update_byte(&mut self, b: u8) {
        let mut crc = self.0 ^ u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
        self.0 = crc;
    }

    pub const fn finish(self) -> u32 {
        !self.0
    }
}

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.update(data);
    crc.finish()
}

/// Side effect emitted by `UiController` for firmware/simulator host execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSideEffect {
    None,
    SetStockOsdSuppressed(bool),
    LutSelectionChanged { index: usize },
    LutParamsChanged,
    SaveCustomLutAndConfig { slot: u8 },
    CloneLookRequested,
}

/// Live View HUD density level cycled via the `Display` button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HudDensity {
    #[default]
    Full,
    Minimal,
    Clean,
}

/// Touch-to-place autofocus point indicator in `720×480` Live View coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusPoint {
    pub x: u16,
    pub y: u16,
    pub locked: bool,
    pub visible: bool,
}

impl Default for FocusPoint {
    fn default() -> Self {
        Self {
            x: 360,
            y: 240,
            locked: false,
            visible: true,
        }
    }
}

/// Prioritized shutter & capture status rendered where the photographer looks before shooting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureUiState {
    Ready,
    Writing,
    Saved,
    AdvanceRequired { used: u8, limit: u8 },
    RollComplete { used: u8, limit: u8 },
}

/// Pure, immutable frame snapshot passed to `gm1-ui-theme::ThemeRenderer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiViewModel {
    pub studio: studio::Studio,
    pub ext: ext::SlotExt,
    pub studio_cursor: usize,
    pub roll_shot: u16,
    pub lab: gm1_lut::lab::Lab,
    pub shell_mode: ShellMode,
    pub active_screen: ActiveScreen,
    pub splash_frame: u8,
    pub ui_palette: UiPalette,
    pub quick_menu_mode: QuickMenuMode,
    pub hud_density: HudDensity,
    pub split_compare: bool,
    pub zebra_enabled: bool,
    pub focus_peaking: FocusPeakingMode,
    pub zone_focus: ZoneFocusState,
    pub focus_point: FocusPoint,
    pub exposure: CameraExposureState,
    pub direct_focus: DirectControlFocus,
    pub active_slot: u8,
    /// True when the active slot has explicit-save edits (LUT/grade/rack/lab) not yet written to `STORM1_CFG.BIN`.
    pub slot_dirty: bool,
    pub active_lut_index: usize,
    pub secondary_lut_index: usize,
    pub active_lut_name: FixedName,
    pub secondary_lut_name: FixedName,
    pub lut_params: LutParams,
    pub engine_mode: LutEngineMode,
    /// Concrete capture engine after `AutoHybrid` resolution (`ModeA_HybridIsp`, `ModeB17_L1Cache`, etc.).
    pub resolved_engine_mode: LutEngineMode,
    /// Estimated 16 MP post-shot processing latency in milliseconds on DMC-GM1 hardware.
    pub estimated_shot_ms: u32,
    /// Remaining frames of post-shot `"SAVING STILL..."` progress overlay (`0` = idle).
    pub capture_busy_frames: u16,
    /// Total frames of the active post-shot save progress overlay.
    pub capture_total_frames: u16,
    pub editor_tab: EditorTab,
    pub editor_field: LutEditorField,
    pub preview_quality: gm1_lut::lab::Quality,
    pub lab_cursor: usize,
    pub glitch_rack_tab: GlitchRackTab,
    pub glitch_rack_layer: GlitchLayer,
    pub catalog_count: usize,
    pub catalog_names: [FixedName; MAX_CATALOG_LUTS],
    pub histogram_bins: [u8; 16],
    pub highlight_clipping: bool,
    pub shadow_clipping: bool,
    pub battery_pct: u8,
    pub remaining_shots: u16,
    pub level_enabled: bool,
    pub roll_tenths_deg: i16,
    pub status_toast: FixedName,
}

impl UiViewModel {
    /// Returns the prioritized shutter/capture state (`RollComplete` / `AdvanceRequired` > `Writing` > `Saved` > `Ready`).
    pub fn capture_ui_state(&self) -> CaptureUiState {
        let limit = self.studio.limit();
        let used = self.studio.used();
        if limit > 0 {
            if used >= limit {
                return CaptureUiState::RollComplete { used, limit };
            }
            if self.studio.locked() {
                return CaptureUiState::AdvanceRequired { used, limit };
            }
        }
        if self.capture_busy_frames > 0 && self.capture_total_frames > 0 {
            return CaptureUiState::Writing;
        }
        let toast = self.status_toast.as_str();
        if toast.starts_with("STILL SAVED") || toast.starts_with("SAVED ") {
            return CaptureUiState::Saved;
        }
        CaptureUiState::Ready
    }
}

/// Saved screen and cursor state pushed onto the heap-free navigation return stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavReturnEntry {
    pub screen: ActiveScreen,
    pub direct_focus: DirectControlFocus,
    pub editor_tab: EditorTab,
    pub editor_field: LutEditorField,
    pub glitch_rack_tab: GlitchRackTab,
    pub glitch_rack_layer: GlitchLayer,
    pub lab_cursor: u8,
    pub studio_cursor: u8,
}

impl Default for NavReturnEntry {
    fn default() -> Self {
        Self {
            screen: ActiveScreen::LiveViewHud,
            direct_focus: DirectControlFocus::None,
            editor_tab: EditorTab::Grade,
            editor_field: LutEditorField::BaseLut,
            glitch_rack_tab: GlitchRackTab::Digital,
            glitch_rack_layer: GlitchLayer::PixelSort,
            lab_cursor: 0,
            studio_cursor: 0,
        }
    }
}

/// Maximum nested tool return depth (`Live -> QMenu -> Editor -> Rack -> Lab -> Studio`).
pub const NAV_STACK_CAP: usize = 6;

/// Headless `#![no_std]` UI state machine.
pub struct UiController {
    pub audio_level: u8,
    pub tools: studio::Toolkit,
    pub ext: ext::ExtToolkit,
    pub extreme_undo: [u8; gm1_lut::glitch_fx::RACK_SERIALIZED_BYTES],
    pub extreme_has_undo: bool,
    pub studio_cursor: u8,
    pub mapper: InputMapper,
    pub shell_mode: ShellMode,
    pub active_screen: ActiveScreen,
    nav_stack: [NavReturnEntry; NAV_STACK_CAP],
    nav_depth: u8,
    pub splash_frame: u8,
    pub hud_density: HudDensity,
    pub split_compare: bool,
    pub zebra_enabled: bool,
    pub focus_peaking: FocusPeakingMode,
    pub zone_focus: ZoneFocusState,
    pub focus_point: FocusPoint,
    pub exposure: CameraExposureState,
    pub direct_focus: DirectControlFocus,
    pub config: StormConfig,
    slot_dirty: [bool; CUSTOM_SLOT_COUNT],
    /// Whether the active LUT's off-lattice probe recommends `ModeB17_L1Cache` over `ModeA`.
    pub auto_recommend_l1_17: bool,
    pub editor_tab: EditorTab,
    pub editor_field: LutEditorField,
    pub preview_quality: gm1_lut::lab::Quality,
    pub lab_cursor: u8,
    pub glitch_rack_tab: GlitchRackTab,
    pub glitch_rack_layer: GlitchLayer,
    pub catalog_count: u8,
    pub catalog_names: [FixedName; MAX_CATALOG_LUTS],
    pub histogram_bins: [u8; 16],
    pub highlight_clipping: bool,
    pub shadow_clipping: bool,
    pub battery_pct: u8,
    pub remaining_shots: u16,
    pub capture_busy_frames: u16,
    pub capture_total_frames: u16,
    pub level_enabled: bool,
    pub roll_tenths_deg: i16,
    pub status_toast: FixedName,
}

impl Default for UiController {
    fn default() -> Self {
        Self::new(InputMapper::default())
    }
}

impl UiController {
    pub fn signal_input(&self, seed: u32) -> gm1_lut::signal::Input {
        gm1_lut::signal::Input {
            frame: self.film_frame(seed),
            audio: self.audio_level,
        }
    }
    pub fn film_frame(&self, seed: u32) -> gm1_lut::lab::Frame {
        gm1_lut::lab::Frame {
            seed,
            slot: self.config.active_slot,
            shot: self.active_slot().roll_shot,
        }
    }
    pub fn advance_roll(&mut self) -> bool {
        let slot = self.active_slot_mut();
        if slot.lab.roll_length() == 0 {
            return false;
        }
        slot.roll_shot = slot.roll_shot.wrapping_add(1);
        true
    }
    pub fn lab_inputs(&self, frame: u32, shutter: bool) -> gm1_lut::lab::Inputs {
        gm1_lut::lab::Inputs {
            frame,
            shutter,
            roll_tenths: self.roll_tenths_deg,
            focus_dm: self.zone_focus.focus_dist_dm,
            ev_thirds: self.exposure.ev_thirds,
        }
    }

    pub fn new(mapper: InputMapper) -> Self {
        let mut catalog_names = [FixedName::default(); MAX_CATALOG_LUTS];
        catalog_names[0] = FixedName::new("STANDARD");
        Self {
            mapper,
            shell_mode: ShellMode::CustomShellActive,
            active_screen: ActiveScreen::LiveViewHud,
            nav_stack: [NavReturnEntry::default(); NAV_STACK_CAP],
            nav_depth: 0,
            splash_frame: 0,
            hud_density: HudDensity::Full,
            split_compare: false,
            zebra_enabled: false,
            focus_peaking: FocusPeakingMode::Off,
            zone_focus: ZoneFocusState::default(),
            focus_point: FocusPoint::default(),
            exposure: CameraExposureState::default(),
            direct_focus: DirectControlFocus::None,
            config: StormConfig::default(),
            slot_dirty: [false; CUSTOM_SLOT_COUNT],
            auto_recommend_l1_17: false,
            capture_busy_frames: 0,
            capture_total_frames: 0,
            editor_tab: EditorTab::Grade,
            editor_field: LutEditorField::BaseLut,
            preview_quality: Default::default(),
            audio_level: 0,
            tools: Default::default(),
            ext: Default::default(),
            extreme_undo: gm1_lut::glitch_fx::ExtremeRack::default().encode(),
            extreme_has_undo: false,
            studio_cursor: 0,
            lab_cursor: 0,
            glitch_rack_tab: GlitchRackTab::Digital,
            glitch_rack_layer: GlitchLayer::PixelSort,
            catalog_count: 1,
            catalog_names,
            histogram_bins: [4, 8, 14, 22, 32, 46, 58, 64, 56, 42, 30, 22, 16, 12, 8, 4],
            highlight_clipping: false,
            shadow_clipping: false,
            battery_pct: 86,
            remaining_shots: 420,
            level_enabled: true,
            roll_tenths_deg: 0,
            status_toast: FixedName::new("GM-STORM1 READY"),
        }
    }

    /// Populates the available `.cube` catalog discovered under `/PRIVATE/LUMIX/LUTS/`.
    pub fn set_catalog(&mut self, names: &[&str]) {
        let count = names.len().clamp(1, MAX_CATALOG_LUTS);
        self.catalog_count = count as u8;
        for (i, &name) in names.iter().take(MAX_CATALOG_LUTS).enumerate() {
            self.catalog_names[i] = FixedName::new(name);
        }
        let idx = if (self.active_slot().lut_index as usize) >= count {
            0
        } else {
            self.active_slot().lut_index as usize
        };
        let name = self.catalog_names[idx];
        let slot = self.active_slot_mut();
        slot.lut_index = idx as u8;
        slot.lut_name = name;
    }

    /// Restores persisted `STORM1_CFG.BIN` state (e.g. after boot/reboot).
    pub fn load_config(&mut self, cfg: StormConfig) {
        self.config = cfg;
        self.slot_dirty = [false; CUSTOM_SLOT_COUNT];
        let idx = (self.active_slot().lut_index as usize)
            .min(usize::from(self.catalog_count.saturating_sub(1)));
        self.active_slot_mut().lut_index = idx as u8;
        self.status_toast = FixedName::new("CFG RESTORED");
    }

    /// Records the outcome of an explicit slot save (`STORM1_CFG.BIN` + baked `.cube`).
    pub fn mark_save_result(&mut self, slot: u8, ok: bool) {
        let idx = (slot as usize).min(CUSTOM_SLOT_COUNT - 1);
        if ok {
            self.slot_dirty[idx] = false;
            let labels = [
                "SAVED C1 SLOT+CUBE",
                "SAVED C2 SLOT+CUBE",
                "SAVED C3 SLOT+CUBE",
                "SAVED C4 SLOT+CUBE",
                "SAVED C5 SLOT+CUBE",
            ];
            self.status_toast = FixedName::new(labels[idx]);
        } else {
            self.slot_dirty[idx] = true;
            self.status_toast = FixedName::new("SAVE ERR: KEPT PREV");
        }
    }

    /// Returns true if the given custom slot has unsaved explicit-save edits.
    pub fn is_slot_dirty(&self, slot: u8) -> bool {
        self.slot_dirty[(slot as usize).min(CUSTOM_SLOT_COUNT - 1)]
    }

    pub(crate) fn mark_active_slot_dirty(&mut self) {
        let idx = (self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1);
        self.slot_dirty[idx] = true;
    }

    /// Updates live histogram telemetry from the current frame buffer.
    pub fn update_histogram(&mut self, bins: [u8; 16], shadow_clip: bool, highlight_clip: bool) {
        self.histogram_bins = bins;
        self.shadow_clipping = shadow_clip;
        self.highlight_clipping = highlight_clip;
    }

    /// Updates live battery percentage, remaining shots on SD, and electronic level roll angle.
    pub fn update_hud_sensors(
        &mut self,
        battery_pct: u8,
        remaining_shots: u16,
        roll_tenths_deg: i16,
    ) {
        self.battery_pct = battery_pct.min(100);
        self.remaining_shots = remaining_shots;
        self.roll_tenths_deg = roll_tenths_deg.clamp(-450, 450);
    }

    pub fn active_slot(&self) -> &CustomSlot {
        let idx = (self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1);
        &self.config.slots[idx]
    }

    pub fn active_slot_mut(&mut self) -> &mut CustomSlot {
        let idx = (self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1);
        &mut self.config.slots[idx]
    }

    pub fn ext(&self) -> &ext::SlotExt {
        let idx = (self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1);
        &self.ext.0[idx]
    }

    pub fn ext_mut(&mut self) -> &mut ext::SlotExt {
        let idx = (self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1);
        &mut self.ext.0[idx]
    }

    fn snapshot_extreme_undo(&mut self) {
        self.extreme_undo = self.ext().extreme_rack_bytes;
        self.extreme_has_undo = true;
    }

    /// Loads one of the 12 curated `ExtremeRack` patches into the active slot (with 1-step undo).
    pub fn extreme_load_patch(&mut self, patch: gm1_lut::glitch_fx::CuratedPatch) {
        self.snapshot_extreme_undo();
        let mut rack = self.ext().extreme_rack();
        rack.load_patch(patch);
        self.ext_mut().set_extreme_rack(&rack);
        self.status_toast = FixedName::new(patch.label());
    }

    /// Sets global `ExtremeRack` intensity (`0..=100`, where `0` is a bit-exact bypass).
    pub fn extreme_set_global_intensity(&mut self, intensity: u8) {
        self.snapshot_extreme_undo();
        let mut rack = self.ext().extreme_rack();
        rack.global_intensity = intensity.min(100);
        self.ext_mut().set_extreme_rack(&rack);
    }

    /// Reorders two stages (`0..6`) in the active slot's `ExtremeRack` (with 1-step undo).
    pub fn extreme_reorder_stages(&mut self, a: usize, b: usize) {
        if a < gm1_lut::glitch_fx::RACK_STAGE_COUNT
            && b < gm1_lut::glitch_fx::RACK_STAGE_COUNT
            && a != b
        {
            self.snapshot_extreme_undo();
            let mut rack = self.ext().extreme_rack();
            rack.stages.swap(a, b);
            self.ext_mut().set_extreme_rack(&rack);
        }
    }

    /// Toggles `seed_locked` on the active slot's `ExtremeRack`.
    pub fn extreme_toggle_seed_lock(&mut self) {
        self.snapshot_extreme_undo();
        let mut rack = self.ext().extreme_rack();
        rack.seed_locked = !rack.seed_locked;
        self.ext_mut().set_extreme_rack(&rack);
    }

    /// Runs seeded `Destroy` randomization on the active slot's `ExtremeRack` (with 1-step undo).
    pub fn extreme_destroy(&mut self, seed: u16) {
        self.snapshot_extreme_undo();
        let mut rack = self.ext().extreme_rack();
        rack.destroy(seed);
        self.ext_mut().set_extreme_rack(&rack);
    }

    /// Restores the prior `ExtremeRack` snapshot in the active slot.
    pub fn extreme_undo(&mut self) -> bool {
        if !self.extreme_has_undo {
            return false;
        }
        let prev = self.extreme_undo;
        self.ext_mut().extreme_rack_bytes = prev;
        self.extreme_has_undo = false;
        true
    }

    /// Processes a raw hardware event through `InputMapper` and updates state.
    pub fn handle_event(&mut self, event: HardwareEvent) -> UiSideEffect {
        let in_menu = self.active_screen != ActiveScreen::LiveViewHud;
        let action = self.mapper.map(event, in_menu);
        let action = match event {
            HardwareEvent::ButtonPress(b) if !in_menu => self.remap(b, action),
            _ => action,
        };
        let effect = self.handle_action(action);
        if effect == UiSideEffect::LutParamsChanged {
            self.mark_active_slot_dirty();
        }
        self.sync_shooting();
        effect
    }

    /// Pushes the current screen and cursor/focus snapshot onto the return stack before entering `target`.
    pub(crate) fn push_screen(&mut self, target: ActiveScreen) {
        if target == self.active_screen {
            return;
        }
        let depth = self.nav_depth as usize;
        if depth > 0 && self.nav_stack[depth - 1].screen == target {
            self.pop_screen();
            return;
        }
        let entry = NavReturnEntry {
            screen: self.active_screen,
            direct_focus: self.direct_focus,
            editor_tab: self.editor_tab,
            editor_field: self.editor_field,
            glitch_rack_tab: self.glitch_rack_tab,
            glitch_rack_layer: self.glitch_rack_layer,
            lab_cursor: self.lab_cursor,
            studio_cursor: self.studio_cursor,
        };
        if depth < NAV_STACK_CAP {
            self.nav_stack[depth] = entry;
            self.nav_depth = (depth + 1) as u8;
        } else {
            self.nav_stack.copy_within(1..NAV_STACK_CAP, 0);
            self.nav_stack[NAV_STACK_CAP - 1] = entry;
        }
        self.active_screen = target;
    }

    /// Retraces one step on the navigation return stack, restoring tab, row, and dial target.
    pub(crate) fn pop_screen(&mut self) {
        if self.nav_depth == 0 {
            self.active_screen = ActiveScreen::LiveViewHud;
            return;
        }
        self.nav_depth -= 1;
        let entry = self.nav_stack[self.nav_depth as usize];
        self.active_screen = entry.screen;
        if entry.screen == ActiveScreen::LiveViewHud {
            self.direct_focus = entry.direct_focus;
        }
        self.editor_tab = entry.editor_tab;
        self.editor_field = entry.editor_field;
        self.glitch_rack_tab = entry.glitch_rack_tab;
        self.glitch_rack_layer = entry.glitch_rack_layer;
        self.lab_cursor = entry.lab_cursor;
        self.studio_cursor = entry.studio_cursor;
    }

    /// Returns the current navigation stack depth (for testing and back-hint rendering).
    pub fn nav_depth(&self) -> usize {
        self.nav_depth as usize
    }

    fn handle_shutter_half_press(&mut self) -> UiSideEffect {
        match self.active_screen {
            ActiveScreen::StartupSplash => {
                self.nav_depth = 0;
                self.dismiss_splash();
            }
            ActiveScreen::LiveViewHud => {}
            _ => {
                // Half-press immediately returns to shooting without firing, resetting, or saving.
                if self.nav_depth > 0 && self.nav_stack[0].screen == ActiveScreen::LiveViewHud {
                    self.direct_focus = self.nav_stack[0].direct_focus;
                }
                self.nav_depth = 0;
                self.active_screen = ActiveScreen::LiveViewHud;
            }
        }
        UiSideEffect::None
    }

    /// Processes a semantic `CameraAction` and returns any host/firmware side effect.
    pub fn handle_action(&mut self, action: CameraAction) -> UiSideEffect {
        if action == CameraAction::ToggleStockFallback {
            self.shell_mode = match self.shell_mode {
                ShellMode::CustomShellActive => ShellMode::StockFallbackMode,
                ShellMode::StockFallbackMode => ShellMode::CustomShellActive,
            };
            let suppressed = self.shell_mode == ShellMode::CustomShellActive;
            self.status_toast = FixedName::new(if suppressed {
                "STORM1 SHELL"
            } else {
                "STOCK FALLBACK"
            });
            return UiSideEffect::SetStockOsdSuppressed(suppressed);
        }

        if self.shell_mode == ShellMode::StockFallbackMode {
            return UiSideEffect::None;
        }

        if action == CameraAction::ShutterHalfPress {
            return self.handle_shutter_half_press();
        }

        if action == CameraAction::OpenLab {
            let target = if self.active_screen == ActiveScreen::AnalogLab {
                ActiveScreen::Studio
            } else {
                ActiveScreen::AnalogLab
            };
            self.push_screen(target);
            return UiSideEffect::None;
        }
        match self.active_screen {
            ActiveScreen::StartupSplash => {
                // Confirm/Back also dismisses the splash so it never blocks a shot.
                if matches!(action, CameraAction::Confirm | CameraAction::Back) {
                    self.dismiss_splash();
                }
                UiSideEffect::None
            }
            ActiveScreen::LiveViewHud => self.handle_live_view_action(action),
            ActiveScreen::LutQuickMenu => self.handle_quick_menu_action(action),
            ActiveScreen::LutEditorScreen => self.handle_editor_action(action),
            ActiveScreen::GlitchRackScreen => self.handle_glitch_rack_action(action),
            ActiveScreen::AnalogLab => self.handle_lab(action),
            ActiveScreen::Studio => self.handle_studio(action),
        }
    }

    /// Starts the 0.5 s (`SPLASH_TOTAL_FRAMES` @ 30 fps) pixel-art startup splash animation.
    pub fn start_splash(&mut self) {
        self.active_screen = ActiveScreen::StartupSplash;
        self.splash_frame = 0;
    }

    /// Advances the startup splash by one 30 fps frame; returns `true` while still playing
    /// and automatically hands off to `ActiveScreen::LiveViewHud` once complete.
    pub fn tick_splash(&mut self) -> bool {
        if self.active_screen != ActiveScreen::StartupSplash {
            return false;
        }
        self.splash_frame = self.splash_frame.saturating_add(1);
        if self.splash_frame >= SPLASH_TOTAL_FRAMES {
            self.active_screen = ActiveScreen::LiveViewHud;
            return false;
        }
        true
    }

    /// Immediately dismisses the startup splash into `ActiveScreen::LiveViewHud`.
    pub fn dismiss_splash(&mut self) {
        if self.active_screen == ActiveScreen::StartupSplash {
            self.splash_frame = SPLASH_TOTAL_FRAMES;
            self.active_screen = ActiveScreen::LiveViewHud;
        }
    }

    /// Resolves `AutoHybrid` to the concrete capture engine (`ModeA` or `ModeB17_L1Cache`).
    pub fn resolved_engine_mode(&self) -> LutEngineMode {
        match self.active_slot().engine_mode {
            LutEngineMode::AutoHybrid => {
                if self.auto_recommend_l1_17 {
                    LutEngineMode::ModeB17_L1Cache
                } else {
                    LutEngineMode::ModeA_HybridIsp
                }
            }
            other => other,
        }
    }

    /// Updates the off-lattice auto-detection flag whenever a LUT is loaded or re-baked.
    pub fn set_auto_recommend_l1_17(&mut self, recommend: bool) {
        self.auto_recommend_l1_17 = recommend;
    }

    /// Returns the expected 16 MP post-shot processing latency (ms) for the active slot.
    pub fn estimated_shot_ms(&self) -> u32 {
        let slot = self.active_slot();
        let studio = &self.studio().0;
        let mut params = slot.params;
        if studio[studio::Studio::HALATION_GAIN] == 0 {
            params.halation = HalationMode::Off;
        }
        u32::from(estimate_shot_latency_ms(
            self.resolved_engine_mode(),
            &params,
        )) + slot.lab.projected_still_ms()
            + gm1_lut::local::estimated_still_ms(studio)
            + gm1_lut::signal::estimated_still_ms(studio)
    }

    /// Starts the realistic post-shot `"SAVING STILL..."` progress overlay at 30 fps.
    pub fn start_capture_progress(&mut self) {
        let ms = self.estimated_shot_ms();
        let frames = ((u64::from(ms) * 30).div_ceil(1000)).clamp(4, u64::from(u16::MAX)) as u16;
        self.capture_total_frames = frames;
        self.capture_busy_frames = frames;
        self.status_toast = FixedName::new("SAVING STILL...");
    }

    /// Advances the post-shot capture overlay by one 30 fps frame; returns `true` while busy.
    pub fn tick_capture_progress(&mut self) -> bool {
        if self.capture_busy_frames > 0 {
            self.capture_busy_frames -= 1;
            if self.capture_busy_frames == 0 {
                self.capture_total_frames = 0;
                self.status_toast = FixedName::new("STILL SAVED");
                return false;
            }
            return true;
        }
        false
    }

    /// Dismisses the progress overlay immediately when capture processing completes.
    pub fn finish_capture_progress(&mut self) {
        if self.capture_busy_frames > 0 || self.capture_total_frames > 0 {
            self.capture_busy_frames = 0;
            self.capture_total_frames = 0;
            self.status_toast = FixedName::new("STILL SAVED");
        }
    }

    fn handle_live_view_action(&mut self, action: CameraAction) -> UiSideEffect {
        match action {
            CameraAction::AdjustIso => {
                self.direct_focus = DirectControlFocus::Iso;
                self.status_toast = FixedName::new("DIRECT ISO");
            }
            CameraAction::AdjustAperture => {
                self.direct_focus = DirectControlFocus::Aperture;
                self.status_toast = FixedName::new("DIRECT APERTURE");
            }
            CameraAction::AdjustExposureComp => {
                self.direct_focus = DirectControlFocus::ExposureComp;
                self.status_toast = FixedName::new("DIRECT EV COMP");
            }
            CameraAction::CycleExposureTarget(direction) => {
                self.cycle_direct_focus(direction);
            }
            CameraAction::AdjustSelectedExposure(delta) => self.apply_exposure_dial(delta),
            CameraAction::DialDelta(delta) => self.apply_exposure_dial(delta),
            CameraAction::OpenLutQuickMenu => {
                self.push_screen(ActiveScreen::LutQuickMenu);
                self.direct_focus = DirectControlFocus::None;
            }
            CameraAction::OpenLutEditor => {
                self.push_screen(ActiveScreen::LutEditorScreen);
                self.direct_focus = DirectControlFocus::None;
            }
            CameraAction::ToggleQuickMenuMode => {
                self.cycle_hud_density();
            }
            CameraAction::ToggleSplitCompare => {
                self.toggle_split_compare();
            }
            CameraAction::CycleCustomSlot => {
                return self.cycle_custom_slot(1);
            }
            CameraAction::TouchAt { x, y } => {
                return self.handle_live_touch(x, y);
            }
            CameraAction::Confirm | CameraAction::Back => {
                self.direct_focus = DirectControlFocus::None;
            }
            _ => {}
        }
        UiSideEffect::None
    }

    fn cycle_hud_density(&mut self) {
        self.hud_density = match self.hud_density {
            HudDensity::Full => HudDensity::Minimal,
            HudDensity::Minimal => HudDensity::Clean,
            HudDensity::Clean => HudDensity::Full,
        };
        self.status_toast = FixedName::new(match self.hud_density {
            HudDensity::Full => "HUD FULL",
            HudDensity::Minimal => "HUD MINIMAL",
            HudDensity::Clean => "HUD CLEAN",
        });
    }

    /// Toggles in-camera Before/After split-screen comparison.
    pub fn toggle_split_compare(&mut self) {
        self.split_compare = !self.split_compare;
        self.status_toast = FixedName::new(if self.split_compare {
            "SPLIT A|B ON"
        } else {
            "SPLIT A|B OFF"
        });
    }

    /// Toggles live 95% IRE highlight zebra warnings.
    pub fn toggle_zebra(&mut self) {
        self.zebra_enabled = !self.zebra_enabled;
        self.status_toast = FixedName::new(if self.zebra_enabled {
            "ZEBRA 95% ON"
        } else {
            "ZEBRA OFF"
        });
    }

    /// Cycles live edge-detect focus peaking (`OFF -> CYAN -> AMBER -> RED`).
    pub fn cycle_focus_peaking(&mut self) {
        self.focus_peaking = self.focus_peaking.cycle(1);
        self.status_toast = FixedName::new(match self.focus_peaking {
            FocusPeakingMode::Off => "PEAKING OFF",
            FocusPeakingMode::Cyan => "PEAK CYAN",
            FocusPeakingMode::Amber => "PEAK AMBER",
            FocusPeakingMode::Red => "PEAK RED",
        });
    }

    /// Toggles the Hyperfocal / Zone-Focus distance bar in Live View.
    pub fn toggle_zone_focus(&mut self) {
        self.zone_focus.enabled = !self.zone_focus.enabled;
        self.status_toast = FixedName::new(if self.zone_focus.enabled {
            "HYPERFOCAL ON"
        } else {
            "HYPERFOCAL OFF"
        });
    }

    /// Switches the active two-tab LUT Editor page (`[GRADE]` or `[FX]`).
    pub fn set_editor_tab(&mut self, tab: EditorTab) {
        self.editor_tab = tab;
        if self.editor_field.tab() != tab {
            self.editor_field = LutEditorField::fields_for_tab(tab)[0];
        }
    }

    /// Moves and updates the Live View AF focus point indicator.
    pub fn set_focus_point(&mut self, x: u16, y: u16, locked: bool) {
        self.focus_point = FocusPoint {
            x: verified_ui_kernels::clamp_focus_x(x),
            y: verified_ui_kernels::clamp_focus_y(y),
            locked,
            visible: true,
        };
        self.status_toast = FixedName::new(if locked { "AF LOCKED" } else { "AF READY" });
    }

    /// Resets all active slot adjustment sliders & grain back to neutral while keeping the base LUT.
    pub fn reset_active_sliders(&mut self) -> UiSideEffect {
        self.active_slot_mut().params = LutParams::default();
        self.mark_active_slot_dirty();
        self.status_toast = FixedName::new("SLIDERS RESET");
        self.mark_active_slot_dirty();
        UiSideEffect::LutParamsChanged
    }

    /// Assigns a custom display name (up to 16 ASCII chars) to the active custom slot.
    pub fn set_custom_slot_name(&mut self, name: &str) {
        self.active_slot_mut().lut_name = FixedName::new(name);
        self.mark_active_slot_dirty();
        self.status_toast = FixedName::new("RENAMED SLOT");
    }

    fn cycle_custom_slot(&mut self, delta: i8) -> UiSideEffect {
        let count = CUSTOM_SLOT_COUNT as i16;
        let next = ((self.config.active_slot as i16 + delta as i16).rem_euclid(count)) as u8;
        self.config.active_slot = next;
        let labels = ["SLOT C1", "SLOT C2", "SLOT C3", "SLOT C4", "SLOT C5"];
        self.status_toast = FixedName::new(labels[(next as usize).min(labels.len() - 1)]);
        UiSideEffect::LutSelectionChanged {
            index: self.active_slot().lut_index as usize,
        }
    }

    fn handle_live_touch(&mut self, x: u16, y: u16) -> UiSideEffect {
        match self.hud_density {
            HudDensity::Clean => {
                self.set_focus_point(x, y, true);
                return UiSideEffect::None;
            }
            HudDensity::Minimal => {
                // Top-left recipe badge (10..370, 8..36): left side cycles slot; right edge stays inert.
                if (8..=36).contains(&y) && (10..=370).contains(&x) {
                    if x < 240 {
                        return self.cycle_custom_slot(1);
                    }
                    return UiSideEffect::None;
                }
                // Top-right [A|B] pill is only drawn while split_compare is active.
                if self.split_compare && (6..=34).contains(&y) && (646..=708).contains(&x) {
                    self.toggle_split_compare();
                    return UiSideEffect::None;
                }
                // Bottom-left exposure strip (10..300, 442..470): never place focus behind it.
                if (442..=470).contains(&y) && (10..=300).contains(&x) {
                    return UiSideEffect::None;
                }
                self.set_focus_point(x, y, true);
                return UiSideEffect::None;
            }
            HudDensity::Full => {}
        }

        // Top status bar (y < 42): pills and non-interactive label edges never move AF point.
        if y < 42 {
            if x >= 638 {
                self.toggle_split_compare();
                return UiSideEffect::None;
            }
            if (580..638).contains(&x) {
                self.toggle_zebra();
                return UiSideEffect::None;
            }
            if (518..580).contains(&x) {
                self.cycle_focus_peaking();
                return UiSideEffect::None;
            }
            if x < 240 {
                return self.cycle_custom_slot(1);
            }
            return UiSideEffect::None;
        }
        // Drawn live histogram (560..706, 54..108) and battery strip (560..706, 112..134).
        if (560..=706).contains(&x) && ((54..=108).contains(&y) || (112..=134).contains(&y)) {
            return UiSideEffect::None;
        }
        // Drawn capture-busy or shutter-blocked banner (180..540, 52..90).
        if ((self.capture_busy_frames > 0 && self.capture_total_frames > 0)
            || self.studio().locked())
            && (180..=540).contains(&x)
            && (52..=90).contains(&y)
        {
            return UiSideEffect::None;
        }
        // Drawn hyperfocal bar (10..710, 402..424) when enabled.
        if self.zone_focus.enabled && (10..=710).contains(&x) && (402..=424).contains(&y) {
            return UiSideEffect::None;
        }
        // Bottom exposure bar (y >= 422): hitboxes match drawn pills; bar gaps never move AF point.
        if y >= 422 {
            if x < 118 {
                self.direct_focus = DirectControlFocus::None;
                self.status_toast = FixedName::new("DIRECT SHUTTER");
            } else if (120..=244).contains(&x) {
                self.direct_focus = DirectControlFocus::Aperture;
                self.status_toast = FixedName::new("DIRECT APERTURE");
            } else if (260..=408).contains(&x) {
                self.direct_focus = DirectControlFocus::Iso;
                self.status_toast = FixedName::new("DIRECT ISO");
            } else if (424..=572).contains(&x) {
                self.direct_focus = DirectControlFocus::ExposureComp;
                self.status_toast = FixedName::new("DIRECT EV COMP");
            } else if (590..=708).contains(&x) {
                self.push_screen(ActiveScreen::LutQuickMenu);
                self.direct_focus = DirectControlFocus::None;
            }
            return UiSideEffect::None;
        }
        // Unobstructed viewfinder tap: touch-to-place AF focus point.
        self.set_focus_point(x, y, true);
        UiSideEffect::None
    }

    fn apply_exposure_dial(&mut self, delta: i8) {
        if delta == 0 {
            return;
        }
        match self.direct_focus {
            DirectControlFocus::Iso => {
                let cur_idx = ISO_STEPS
                    .iter()
                    .position(|&v| v == self.exposure.iso)
                    .unwrap_or(1) as i32;
                let next = (cur_idx + delta as i32).clamp(0, (ISO_STEPS.len() - 2) as i32) as usize;
                self.exposure.iso = ISO_STEPS[next];
            }
            DirectControlFocus::Aperture => {
                let cur_idx = APERTURE_STEPS
                    .iter()
                    .position(|&v| v == self.exposure.aperture_tenths)
                    .unwrap_or(3) as i32;
                let next =
                    (cur_idx + delta as i32).clamp(0, (APERTURE_STEPS.len() - 1) as i32) as usize;
                self.exposure.aperture_tenths = APERTURE_STEPS[next];
            }
            DirectControlFocus::ExposureComp => {
                let next = (self.exposure.ev_thirds as i32 + delta as i32).clamp(-9, 9) as i8;
                self.exposure.ev_thirds = next;
            }
            DirectControlFocus::None => {
                // Default rear dial adjusts shutter speed when no direct focus is pinned.
                let next = if delta > 0 {
                    self.exposure.shutter_denom.saturating_mul(2).min(4000)
                } else {
                    (self.exposure.shutter_denom / 2).max(15)
                };
                self.exposure.shutter_denom = next;
            }
        }
    }

    fn cycle_direct_focus(&mut self, direction: i8) {
        let fields = [
            DirectControlFocus::None,
            DirectControlFocus::Aperture,
            DirectControlFocus::Iso,
            DirectControlFocus::ExposureComp,
        ];
        let current = fields
            .iter()
            .position(|field| *field == self.direct_focus)
            .unwrap_or(0);
        let next = if direction < 0 {
            (current + fields.len() - 1) % fields.len()
        } else {
            (current + 1) % fields.len()
        };
        self.direct_focus = fields[next];
        self.status_toast = FixedName::new(match self.direct_focus {
            DirectControlFocus::None => "DIRECT SHUTTER",
            DirectControlFocus::Aperture => "DIRECT APERTURE",
            DirectControlFocus::Iso => "DIRECT ISO",
            DirectControlFocus::ExposureComp => "DIRECT EV COMP",
        });
    }

    fn handle_quick_menu_action(&mut self, action: CameraAction) -> UiSideEffect {
        match action {
            CameraAction::Back | CameraAction::OpenLutQuickMenu => {
                self.pop_screen();
            }
            CameraAction::ToggleQuickMenuMode => {
                self.toggle_quick_menu_mode();
            }
            CameraAction::NavigateUp | CameraAction::DialDelta(-128..=-1) => {
                return self.step_lut_selection(-1);
            }
            CameraAction::NavigateDown | CameraAction::DialDelta(1..=127) => {
                return self.step_lut_selection(1);
            }
            CameraAction::NavigateLeft => {
                return self.cycle_custom_slot(-1);
            }
            CameraAction::NavigateRight => {
                return self.cycle_custom_slot(1);
            }
            CameraAction::Confirm | CameraAction::OpenLutEditor => {
                self.push_screen(ActiveScreen::LutEditorScreen);
            }
            CameraAction::TouchAt { x, y }
                if self.config.quick_menu_mode == QuickMenuMode::Mode1SplitPreviewGrid
                    && (396..=704).contains(&x)
                    && (76..412).contains(&y) =>
            {
                // Mode 1 right panel: rows drawn at y = 76 + i * 42 (height 36)
                let offset = y - 76;
                if offset % 42 < 36 {
                    let row = (offset / 42) as usize;
                    if row < usize::from(self.catalog_count).min(8) {
                        let name = self.catalog_names[row];
                        let slot = self.active_slot_mut();
                        slot.lut_index = row as u8;
                        slot.lut_name = name;
                        self.mark_active_slot_dirty();
                        return UiSideEffect::LutSelectionChanged { index: row };
                    }
                }
            }
            _ => {}
        }
        UiSideEffect::None
    }

    fn handle_editor_action(&mut self, action: CameraAction) -> UiSideEffect {
        match action {
            CameraAction::Back => {
                self.pop_screen();
            }
            CameraAction::OpenLutQuickMenu => {
                self.push_screen(ActiveScreen::LutQuickMenu);
            }
            CameraAction::ToggleQuickMenuMode => {
                // Quick-jump from any edited row directly to the named Save destination (<= 2 actions to confirm).
                self.editor_tab = EditorTab::Grade;
                self.editor_field = LutEditorField::SaveCustomSlot;
            }
            CameraAction::NavigateUp => {
                let idx = self.editor_field.index();
                let next = (idx + LutEditorField::ALL.len() - 1) % LutEditorField::ALL.len();
                self.editor_field = LutEditorField::from_index(next);
                self.editor_tab = self.editor_field.tab();
            }
            CameraAction::NavigateDown => {
                let idx = self.editor_field.index();
                self.editor_field = LutEditorField::from_index(idx + 1);
                self.editor_tab = self.editor_field.tab();
            }
            CameraAction::NavigateLeft => {
                return self.adjust_editor_field(-1);
            }
            CameraAction::NavigateRight => {
                return self.adjust_editor_field(1);
            }
            CameraAction::DialDelta(delta) => {
                return self.adjust_editor_field(delta);
            }
            CameraAction::Confirm if self.editor_field == LutEditorField::SaveCustomSlot => {
                let slot = self.config.active_slot;
                self.mark_save_result(slot, true);
                return UiSideEffect::SaveCustomLutAndConfig { slot };
            }
            CameraAction::Confirm if self.editor_field == LutEditorField::GlitchRack => {
                self.push_screen(ActiveScreen::GlitchRackScreen);
            }
            CameraAction::Confirm
                if matches!(
                    self.editor_field,
                    LutEditorField::GrainAlgo
                        | LutEditorField::GrainStrength
                        | LutEditorField::GrainSize
                ) =>
            {
                // Linked 1-action jump from Grain controls to Studio HALATION + GRAIN -> Grain seed.
                self.studio_cursor = 175;
                self.push_screen(ActiveScreen::Studio);
            }
            CameraAction::Confirm if self.editor_field == LutEditorField::Halation => {
                // Linked 1-action jump from Halation preset to Studio HALATION + GRAIN -> Gain.
                self.studio_cursor = 170;
                self.push_screen(ActiveScreen::Studio);
            }
            CameraAction::ToggleSplitCompare => {
                self.toggle_split_compare();
            }
            CameraAction::TouchAt { x, y } => {
                return self.handle_editor_touch(x, y);
            }
            _ => {}
        }
        UiSideEffect::None
    }

    fn handle_editor_touch(&mut self, x: u16, y: u16) -> UiSideEffect {
        // Top-left [LUT C*] header badge (x in 366..432, y < 38): quick-jump to SaveCustomSlot
        if y < 38 && (366..432).contains(&x) {
            self.editor_tab = EditorTab::Grade;
            self.editor_field = LutEditorField::SaveCustomSlot;
            return UiSideEffect::None;
        }
        // Top-right [A|B] split-compare pill in Editor drawer header
        if y < 38 && x >= 638 {
            self.toggle_split_compare();
            return UiSideEffect::None;
        }
        // Top-right [CLN] Color Clone pill (x in 522..578) & [RST] Reset Sliders pill (x in 580..638)
        if y < 38 && (522..578).contains(&x) {
            self.status_toast = FixedName::new("CLONING LOOK...");
            return UiSideEffect::CloneLookRequested;
        }
        if y < 38 && (580..638).contains(&x) {
            return self.reset_active_sliders();
        }
        // Two-tab bar (y in 36..66): [GRADE] x in 360..540, [FX] x in 540..720
        if (36..66).contains(&y) && x >= 360 {
            if x < 540 {
                self.set_editor_tab(EditorTab::Grade);
            } else {
                self.set_editor_tab(EditorTab::Fx);
            }
            return UiSideEffect::None;
        }
        let row = verified_ui_kernels::editor_touch_row(x, y) as usize;
        let fields = LutEditorField::fields_for_tab(self.editor_tab);
        if row >= fields.len() {
            return UiSideEffect::None;
        }
        let field = fields[row];
        self.editor_field = field;
        if field == LutEditorField::UiPalette {
            self.cycle_ui_palette();
            return UiSideEffect::None;
        }
        if field == LutEditorField::ColorChrome {
            let p = &mut self.active_slot_mut().params;
            p.color_chrome = p.color_chrome.cycle(1);
            return UiSideEffect::LutParamsChanged;
        }
        if field == LutEditorField::Halation {
            let p = &mut self.active_slot_mut().params;
            p.halation = HalationMode::from_u8((p.halation as u8 + 1) % 7);
            return UiSideEffect::LutParamsChanged;
        }
        if field == LutEditorField::LightLeak {
            let p = &mut self.active_slot_mut().params;
            p.light_leak = p.light_leak.cycle(1);
            return UiSideEffect::LutParamsChanged;
        }
        if field == LutEditorField::DateStamp {
            let p = &mut self.active_slot_mut().params;
            p.date_stamp = p.date_stamp.cycle(1);
            return UiSideEffect::LutParamsChanged;
        }
        if field == LutEditorField::FocusPeaking {
            self.cycle_focus_peaking();
            return UiSideEffect::None;
        }
        if field == LutEditorField::ZoneFocus {
            self.toggle_zone_focus();
            return UiSideEffect::None;
        }
        if field == LutEditorField::LensFocalMm {
            self.zone_focus.cycle_focal(1);
            return UiSideEffect::None;
        }
        if field == LutEditorField::LevelGauge {
            self.level_enabled = !self.level_enabled;
            return UiSideEffect::None;
        }
        if field == LutEditorField::GlitchRack {
            self.push_screen(ActiveScreen::GlitchRackScreen);
            return UiSideEffect::None;
        }
        if field == LutEditorField::NeuralLook {
            let p = &mut self.active_slot_mut().params;
            p.neural_look = p.neural_look.cycle(1);
            return UiSideEffect::LutParamsChanged;
        }
        if field == LutEditorField::SaveCustomSlot {
            let slot = self.config.active_slot;
            self.mark_save_result(slot, true);
            return UiSideEffect::SaveCustomLutAndConfig { slot };
        }
        // Direct touch-tap on slider track (x in 510..=632 maps to 514..=628)
        if (510..=632).contains(&x) {
            let pos = (x as i32).clamp(514, 628) - 514; // 0..=114
            let snap5 = |v: i32| ((v + if v >= 0 { 2 } else { -2 }) / 5) * 5;
            let p = &mut self.active_slot_mut().params;
            match field {
                LutEditorField::Opacity => {
                    p.opacity_pct = snap5((pos * 100) / 114).clamp(0, 100) as u8;
                    p.clamp();
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::DualBlend => {
                    p.dual_blend_pct = snap5((pos * 100) / 114).clamp(0, 100) as u8;
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::Contrast => {
                    p.contrast = snap5((pos * 200) / 114 - 100).clamp(-100, 100) as i8;
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::Highlights => {
                    p.highlights = snap5((pos * 200) / 114 - 100).clamp(-100, 100) as i8;
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::Shadows => {
                    p.shadows = snap5((pos * 200) / 114 - 100).clamp(-100, 100) as i8;
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::Saturation => {
                    p.saturation = snap5((pos * 200) / 114 - 100).clamp(-100, 100) as i8;
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::HueShift => {
                    p.hue_shift_deg = snap5((pos * 360) / 114 - 180).clamp(-180, 180) as i16;
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::WbTemp => {
                    p.wb_temp = snap5((pos * 200) / 114 - 100).clamp(-100, 100) as i8;
                    return UiSideEffect::LutParamsChanged;
                }
                LutEditorField::WbTint => {
                    p.wb_tint = snap5((pos * 200) / 114 - 100).clamp(-100, 100) as i8;
                    return UiSideEffect::LutParamsChanged;
                }
                _ => {}
            }
        }
        UiSideEffect::None
    }

    fn adjust_editor_field(&mut self, delta: i8) -> UiSideEffect {
        if delta == 0 {
            return UiSideEffect::None;
        }
        let d = delta as i32;
        match self.editor_field {
            LutEditorField::BaseLut => return self.step_lut_selection(d),
            LutEditorField::Opacity => {
                let p = &mut self.active_slot_mut().params;
                let next = (p.opacity_pct as i32 + d * 5).clamp(0, 100) as u8;
                p.opacity_pct = next;
                p.clamp();
            }
            LutEditorField::Contrast => {
                let p = &mut self.active_slot_mut().params;
                p.contrast = (p.contrast as i32 + d * 5).clamp(-100, 100) as i8;
            }
            LutEditorField::Highlights => {
                let p = &mut self.active_slot_mut().params;
                p.highlights = (p.highlights as i32 + d * 5).clamp(-100, 100) as i8;
            }
            LutEditorField::Shadows => {
                let p = &mut self.active_slot_mut().params;
                p.shadows = (p.shadows as i32 + d * 5).clamp(-100, 100) as i8;
            }
            LutEditorField::Saturation => {
                let p = &mut self.active_slot_mut().params;
                p.saturation = (p.saturation as i32 + d * 5).clamp(-100, 100) as i8;
            }
            LutEditorField::HueShift => {
                let p = &mut self.active_slot_mut().params;
                p.hue_shift_deg = (p.hue_shift_deg as i32 + d * 5).clamp(-180, 180) as i16;
            }
            LutEditorField::WbTemp => {
                let p = &mut self.active_slot_mut().params;
                p.wb_temp = (p.wb_temp as i32 + d * 5).clamp(-100, 100) as i8;
            }
            LutEditorField::WbTint => {
                let p = &mut self.active_slot_mut().params;
                p.wb_tint = (p.wb_tint as i32 + d * 5).clamp(-100, 100) as i8;
            }
            LutEditorField::DualBlend => {
                let p = &mut self.active_slot_mut().params;
                p.dual_blend_pct = (p.dual_blend_pct as i32 + d * 5).clamp(0, 100) as u8;
            }
            LutEditorField::GrainAlgo => {
                let p = &mut self.active_slot_mut().params;
                let next =
                    (p.grain_algo as i32 + d).rem_euclid(GrainAlgorithm::ALL.len() as i32) as u8;
                p.grain_algo = GrainAlgorithm::from_u8(next);
                if p.grain_algo != GrainAlgorithm::Off && p.grain_strength == GrainStrength::Off {
                    p.grain_strength = GrainStrength::Weak;
                }
            }
            LutEditorField::GrainStrength => {
                let p = &mut self.active_slot_mut().params;
                let cur = GrainStrength::ORDERED
                    .iter()
                    .position(|&s| s == p.grain_strength)
                    .unwrap_or(0) as i32;
                let next = (cur + d).rem_euclid(GrainStrength::ORDERED.len() as i32) as usize;
                p.grain_strength = GrainStrength::ORDERED[next];
            }
            LutEditorField::GrainSize => {
                let p = &mut self.active_slot_mut().params;
                let next = (p.grain_size as i32 + d).rem_euclid(GrainSize::ALL.len() as i32) as u8;
                p.grain_size = GrainSize::from_u8(next);
            }
            LutEditorField::EngineMode => {
                const ORDER: [LutEngineMode; 5] = [
                    LutEngineMode::AutoHybrid,
                    LutEngineMode::ModeA_HybridIsp,
                    LutEngineMode::ModeB17_L1Cache,
                    LutEngineMode::ModeC_DualPipeline,
                    LutEngineMode::ModeB_SoftwareNeon,
                ];
                let slot = self.active_slot_mut();
                let cur = ORDER
                    .iter()
                    .position(|&m| m == slot.engine_mode)
                    .unwrap_or(0) as i32;
                let next = (cur + d).rem_euclid(ORDER.len() as i32) as usize;
                slot.engine_mode = ORDER[next];
            }
            LutEditorField::SaveCustomSlot => {
                self.config.active_slot = ((self.config.active_slot as i32 + d)
                    .rem_euclid(CUSTOM_SLOT_COUNT as i32))
                    as u8;
                return UiSideEffect::None;
            }
            LutEditorField::UiPalette => {
                self.cycle_ui_palette();
                return UiSideEffect::None;
            }
            LutEditorField::ColorChrome => {
                let p = &mut self.active_slot_mut().params;
                p.color_chrome = p.color_chrome.cycle(delta);
            }
            LutEditorField::Halation => {
                let p = &mut self.active_slot_mut().params;
                let next =
                    ((p.halation as i32 + d).rem_euclid(HalationMode::ALL.len() as i32)) as u8;
                p.halation = HalationMode::from_u8(next);
            }
            LutEditorField::LightLeak => {
                let p = &mut self.active_slot_mut().params;
                p.light_leak = p.light_leak.cycle(delta);
            }
            LutEditorField::DateStamp => {
                let p = &mut self.active_slot_mut().params;
                p.date_stamp = p.date_stamp.cycle(delta);
            }
            LutEditorField::FocusPeaking => {
                self.focus_peaking = self.focus_peaking.cycle(delta);
                return UiSideEffect::None;
            }
            LutEditorField::ZoneFocus => {
                self.zone_focus.cycle_distance(delta);
                self.zone_focus.enabled = true;
                return UiSideEffect::None;
            }
            LutEditorField::LensFocalMm => {
                self.zone_focus.cycle_focal(delta);
                return UiSideEffect::None;
            }
            LutEditorField::LevelGauge => {
                self.level_enabled = !self.level_enabled;
                return UiSideEffect::None;
            }
            LutEditorField::GlitchRack => {
                self.push_screen(ActiveScreen::GlitchRackScreen);
                return UiSideEffect::None;
            }
            LutEditorField::NeuralLook => {
                let p = &mut self.active_slot_mut().params;
                p.neural_look = p.neural_look.cycle(delta);
            }
        }
        self.mark_active_slot_dirty();
        UiSideEffect::LutParamsChanged
    }

    fn handle_lab(&mut self, action: CameraAction) -> UiSideEffect {
        use gm1_lut::lab::PAGES;
        let n = PAGES.len() * 10;
        let delta = match action {
            CameraAction::TouchAt {
                x: 530..=629,
                y: 440..=479,
            } => {
                self.push_screen(ActiveScreen::Studio);
                return UiSideEffect::None;
            }
            CameraAction::ToggleSplitCompare
            | CameraAction::TouchAt {
                x: 360..=529,
                y: 440..=479,
            } => {
                self.preview_quality = self.preview_quality.next();
                return UiSideEffect::None;
            }
            CameraAction::Back
            | CameraAction::OpenLutQuickMenu
            | CameraAction::TouchAt {
                x: 360..=450,
                y: 0..=39,
            } => {
                self.pop_screen();
                return UiSideEffect::None;
            }
            CameraAction::ToggleQuickMenuMode
            | CameraAction::TouchAt {
                x: 451..,
                y: 0..=39,
            } => {
                self.lab_cursor = ((usize::from(self.lab_cursor) + 10) % n) as u8;
                return UiSideEffect::None;
            }
            CameraAction::NavigateDown => {
                self.lab_cursor = ((usize::from(self.lab_cursor) + 1) % n) as u8;
                return UiSideEffect::None;
            }
            CameraAction::NavigateUp => {
                self.lab_cursor = ((usize::from(self.lab_cursor) + n - 1) % n) as u8;
                return UiSideEffect::None;
            }
            CameraAction::NavigateLeft => -1,
            CameraAction::NavigateRight => 1,
            CameraAction::DialDelta(d) => d,
            CameraAction::Confirm => {
                let i = usize::from(self.lab_cursor);
                self.active_slot_mut().lab.set(i, 0);
                return Self::lab_edit_effect(i);
            }
            CameraAction::TouchAt {
                x: 630..=719,
                y: 440..=479,
            } => {
                self.active_slot_mut().lab = Default::default();
                return UiSideEffect::LutParamsChanged;
            }
            CameraAction::TouchAt { x, y } if x >= 360 && (40..440).contains(&y) => {
                self.lab_cursor = (self.lab_cursor / 10) * 10 + ((y - 40) / 40) as u8;
                if x < 540 {
                    -1
                } else {
                    1
                }
            }
            _ => return UiSideEffect::None,
        };
        let i = usize::from(self.lab_cursor);
        let lab = &mut self.active_slot_mut().lab;
        lab.set(i, lab.get(i).saturating_add_signed(delta));
        Self::lab_edit_effect(i)
    }

    // Spatial effects read the slot directly. Only film edits need a new ISP fit.
    fn lab_edit_effect(i: usize) -> UiSideEffect {
        if i < 10 {
            UiSideEffect::LutParamsChanged
        } else {
            UiSideEffect::None
        }
    }

    fn handle_glitch_rack_action(&mut self, action: CameraAction) -> UiSideEffect {
        let layers = self.glitch_rack_tab.layers();
        let cur_pos = layers
            .iter()
            .position(|&l| l == self.glitch_rack_layer)
            .unwrap_or(0);
        match action {
            CameraAction::Back | CameraAction::OpenLutQuickMenu => {
                self.pop_screen();
                UiSideEffect::None
            }
            CameraAction::ToggleQuickMenuMode => {
                self.glitch_rack_tab = self.glitch_rack_tab.toggle();
                self.glitch_rack_layer = self.glitch_rack_tab.layers()[0];
                UiSideEffect::None
            }
            CameraAction::NavigateUp => {
                let n = layers.len();
                self.glitch_rack_layer = layers[(cur_pos + n - 1) % n];
                UiSideEffect::None
            }
            CameraAction::NavigateDown => {
                let n = layers.len();
                self.glitch_rack_layer = layers[(cur_pos + 1) % n];
                UiSideEffect::None
            }
            CameraAction::Confirm => {
                let layer = self.glitch_rack_layer;
                self.active_slot_mut()
                    .params
                    .glitch_rack
                    .toggle_layer(layer);
                UiSideEffect::LutParamsChanged
            }
            CameraAction::NavigateLeft => self.adjust_glitch_rack_amount(-1),
            CameraAction::NavigateRight => self.adjust_glitch_rack_amount(1),
            CameraAction::DialDelta(delta) => self.adjust_glitch_rack_amount(delta),
            CameraAction::ToggleSplitCompare => {
                self.toggle_split_compare();
                UiSideEffect::None
            }
            CameraAction::TouchAt { x, y } => self.handle_glitch_rack_touch(x, y),
            _ => UiSideEffect::None,
        }
    }

    fn adjust_glitch_rack_amount(&mut self, delta: i8) -> UiSideEffect {
        let layer = self.glitch_rack_layer;
        let rack = &mut self.active_slot_mut().params.glitch_rack;
        let idx = layer.index();
        let next = (rack.amounts[idx] as i32 + (delta as i32) * 5).clamp(0, 100) as u8;
        rack.amounts[idx] = next;
        if next > 0 {
            rack.enabled_mask |= layer.bit();
        }
        self.mark_active_slot_dirty();
        UiSideEffect::LutParamsChanged
    }

    /// Advances live-view glitch auto-drift when enabled on the active slot.
    pub fn tick_live_drift(&mut self) -> bool {
        let rack = &mut self.active_slot_mut().params.glitch_rack;
        if rack.is_active() && rack.live_drift {
            rack.reroll_seed();
            return true;
        }
        false
    }

    fn handle_glitch_rack_touch(&mut self, x: u16, y: u16) -> UiSideEffect {
        if x < 360 {
            return UiSideEffect::None;
        }
        if y < 36 && (506..584).contains(&x) {
            self.push_screen(ActiveScreen::AnalogLab);
            return UiSideEffect::None;
        }
        // Header pills (y < 36): [CLR] 584..644, [A|B] 644..720
        if y < 36 {
            if x >= 644 {
                self.toggle_split_compare();
                return UiSideEffect::None;
            }
            if x >= 584 {
                self.active_slot_mut().params.glitch_rack.clear();
                self.status_toast = FixedName::new("GLITCH CLEARED");
                return UiSideEffect::LutParamsChanged;
            }
            return UiSideEffect::None;
        }
        // Instrument bar (y in 36..64): PATCH cycler (left) + [DRIFT] toggle (right >= 604)
        if y < 64 {
            if x >= 604 {
                let rack = &mut self.active_slot_mut().params.glitch_rack;
                rack.live_drift = !rack.live_drift;
                let on = rack.live_drift;
                self.status_toast = FixedName::new(if on {
                    "LIVE DRIFT ON"
                } else {
                    "LIVE DRIFT OFF"
                });
                return UiSideEffect::LutParamsChanged;
            }
            let cur = self.active_slot().params.glitch_rack.matched_patch();
            let next: GlitchPatch = cur.cycle(1);
            self.active_slot_mut().params.glitch_rack.apply_patch(next);
            self.status_toast = FixedName::new(next.label());
            return UiSideEffect::LutParamsChanged;
        }
        // Three-tab bar (y in 64..94): DIGITAL < 478 | ANALOG < 642 | WARP >= 642
        if y < 94 {
            let next_tab = if x < 478 {
                GlitchRackTab::Digital
            } else if x < 642 {
                GlitchRackTab::Analog
            } else {
                GlitchRackTab::Warp
            };
            if self.glitch_rack_tab != next_tab {
                self.glitch_rack_tab = next_tab;
                self.glitch_rack_layer = next_tab.layers()[0];
            }
            return UiSideEffect::None;
        }
        // Footer bar (y >= 426): [BACK] left (< 548), [REROLL] right (>= 548)
        if y >= 426 {
            if x >= 548 {
                self.active_slot_mut().params.glitch_rack.reroll_seed();
                self.status_toast = FixedName::new("SEED REROLLED");
                return UiSideEffect::LutParamsChanged;
            }
            self.pop_screen();
            return UiSideEffect::None;
        }
        // Rack rows (Digital: 6 × 48px, Analog: 8 × 36px; both end cleanly at y = 386)
        if y >= 98 {
            let layers = self.glitch_rack_tab.layers();
            let row = ((y - 98) / self.glitch_rack_tab.row_step()) as usize;
            if row < layers.len() {
                let layer = layers[row];
                self.glitch_rack_layer = layer;
                // Tap slider track (x in 524..=664) -> set intensity & enable
                if (524..=664).contains(&x) {
                    let pos = (x as i32).clamp(528, 660) - 528; // 0..=132
                    let pct = (((pos * 100) / 132 + 2) / 5) * 5;
                    let pct = pct.clamp(0, 100) as u8;
                    let rack = &mut self.active_slot_mut().params.glitch_rack;
                    rack.set_layer(layer, pct > 0, pct);
                    return UiSideEffect::LutParamsChanged;
                }
                // Otherwise tap toggles the layer ON/OFF
                self.active_slot_mut()
                    .params
                    .glitch_rack
                    .toggle_layer(layer);
                return UiSideEffect::LutParamsChanged;
            }
        }
        UiSideEffect::None
    }

    /// Toggles the active UI & startup-splash color palette (`StormTwilight` <-> `ClassicHighContrast`).
    pub fn cycle_ui_palette(&mut self) {
        self.config.ui_palette = self.config.ui_palette.toggle();
        self.status_toast = FixedName::new(match self.config.ui_palette {
            UiPalette::StormTwilight => "THEME: TWILIGHT",
            UiPalette::ClassicHighContrast => "THEME: CLASSIC",
        });
    }

    fn step_lut_selection(&mut self, delta: i32) -> UiSideEffect {
        let n = i32::from(self.catalog_count.max(1));
        let cur = self.active_slot().lut_index as i32;
        let next = (cur + delta).rem_euclid(n) as usize;
        let name = self.catalog_names[next];
        let slot = self.active_slot_mut();
        slot.lut_index = next as u8;
        slot.lut_name = name;
        self.mark_active_slot_dirty();
        UiSideEffect::LutSelectionChanged { index: next }
    }

    fn toggle_quick_menu_mode(&mut self) {
        self.config.quick_menu_mode = match self.config.quick_menu_mode {
            QuickMenuMode::Mode1SplitPreviewGrid => QuickMenuMode::Mode2CompactTopBar,
            QuickMenuMode::Mode2CompactTopBar => QuickMenuMode::Mode1SplitPreviewGrid,
        };
    }

    /// Selects the secondary LUT B index for Dual-LUT A/B blending.
    pub fn set_secondary_lut(&mut self, index: usize) -> UiSideEffect {
        let clamped = index.min(usize::from(self.catalog_count.saturating_sub(1)));
        self.active_slot_mut().lut_b_index = clamped as u8;
        UiSideEffect::LutSelectionChanged { index: clamped }
    }

    /// Emits a pure, immutable `UiViewModel` snapshot for the current frame.
    pub fn view_model(&self) -> UiViewModel {
        let slot = *self.active_slot();
        let sec_idx =
            (slot.lut_b_index as usize).min(usize::from(self.catalog_count.saturating_sub(1)));
        UiViewModel {
            ext: *self.ext(),
            shell_mode: self.shell_mode,
            active_screen: self.active_screen,
            splash_frame: self.splash_frame,
            ui_palette: self.config.ui_palette,
            quick_menu_mode: self.config.quick_menu_mode,
            hud_density: self.hud_density,
            split_compare: self.split_compare,
            zebra_enabled: self.zebra_enabled,
            focus_peaking: self.focus_peaking,
            zone_focus: self.zone_focus,
            focus_point: self.focus_point,
            exposure: self.exposure,
            direct_focus: self.direct_focus,
            active_slot: self.config.active_slot,
            slot_dirty: self.is_slot_dirty(self.config.active_slot),
            active_lut_index: slot.lut_index as usize,
            secondary_lut_index: sec_idx,
            active_lut_name: slot.lut_name,
            secondary_lut_name: self.catalog_names[sec_idx],
            lut_params: slot.params,
            engine_mode: slot.engine_mode,
            resolved_engine_mode: self.resolved_engine_mode(),
            estimated_shot_ms: self.estimated_shot_ms(),
            capture_busy_frames: self.capture_busy_frames,
            capture_total_frames: self.capture_total_frames,
            editor_tab: self.editor_tab,
            editor_field: self.editor_field,
            roll_shot: slot.roll_shot,
            lab: slot.lab,
            preview_quality: self.preview_quality,
            studio: *self.studio(),
            studio_cursor: usize::from(self.studio_cursor),
            lab_cursor: usize::from(self.lab_cursor),
            glitch_rack_tab: self.glitch_rack_tab,
            glitch_rack_layer: self.glitch_rack_layer,
            catalog_count: usize::from(self.catalog_count),
            catalog_names: self.catalog_names,
            histogram_bins: self.histogram_bins,
            highlight_clipping: self.highlight_clipping,
            shadow_clipping: self.shadow_clipping,
            battery_pct: self.battery_pct,
            remaining_shots: self.remaining_shots,
            level_enabled: self.level_enabled,
            roll_tenths_deg: self.roll_tenths_deg,
            status_toast: self.status_toast,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(miri))]
    fn mutated_sector_decode_is_bounded() {
        let original = StormConfig::default().encode();
        for i in 0..STORM_CFG_BYTES {
            assert!(StormConfig::decode(&original[..i]).is_none());
            let mut bytes = original;
            bytes[i] ^= 0xff;
            assert!(StormConfig::decode(&bytes).is_none());
            let crc = crc32_ieee(&bytes[..508]);
            bytes[508..].copy_from_slice(&crc.to_le_bytes());
            if let Some(cfg) = StormConfig::decode(&bytes) {
                assert!((cfg.active_slot as usize) < CUSTOM_SLOT_COUNT);
                for slot in cfg.slots {
                    assert!(slot.lut_name.as_str().len() <= LUT_NAME_LEN);
                    assert!(slot.params.glitch_rack.amounts.iter().all(|&v| v <= 100));
                    assert_eq!(
                        slot.params.glitch_rack.enabled_mask & !GlitchRack::MASK_ALL,
                        0
                    );
                }
            }
        }
    }

    #[test]
    fn dpad_selects_exposure_field_and_adjusts_value() {
        let mut ui = UiController::default();
        assert_eq!(ui.exposure.iso, 200);
        assert_eq!(ui.exposure.aperture_tenths, 28);
        assert_eq!(ui.exposure.ev_thirds, 0);

        // Right cycles Shutter (None) -> Aperture -> ISO -> EV Comp; up changes the selected value.
        for _ in 0..2 {
            ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadRight));
        }
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadUp));
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadUp));
        assert_eq!(ui.exposure.iso, 800);

        // Left selects aperture; down decreases it by one step.
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadLeft));
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadDown));
        assert_eq!(ui.exposure.aperture_tenths, 20);

        // Left selects shutter, left wraps to EV; up increases EV by one third stop.
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadLeft));
        assert_eq!(ui.direct_focus, DirectControlFocus::None);
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadLeft));
        assert_eq!(ui.direct_focus, DirectControlFocus::ExposureComp);
        for _ in 0..3 {
            ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadUp));
        }
        assert_eq!(ui.exposure.ev_thirds, 3);
    }

    #[test]
    fn test_keymap_remapping_without_touching_ui_logic() {
        let keymap = KeymapTable {
            // Remap Fn2QMenu -> AdjustIso directly
            live_fn2_qmenu: CameraAction::AdjustIso,
            ..Default::default()
        };
        let mut ui = UiController::new(InputMapper::new(keymap));
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
        assert_eq!(ui.direct_focus, DirectControlFocus::Iso);
    }

    #[test]
    fn test_quick_menu_editor_and_config_persistence_roundtrip() {
        let mut ui = UiController::default();
        ui.set_catalog(&["STANDARD", "KODAK_2383", "TEAL_ORANGE"]);

        // Open Quick Menu
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
        assert_eq!(ui.active_screen, ActiveScreen::LutQuickMenu);
        assert_eq!(
            ui.config.quick_menu_mode,
            QuickMenuMode::Mode1SplitPreviewGrid
        );

        // Toggle Mode 2 top bar
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Display));
        assert_eq!(ui.config.quick_menu_mode, QuickMenuMode::Mode2CompactTopBar);

        // Select KODAK_2383
        let eff = ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadDown));
        assert_eq!(eff, UiSideEffect::LutSelectionChanged { index: 1 });
        assert_eq!(ui.view_model().active_lut_name.as_str(), "KODAK_2383");

        // Enter LUT Editor, adjust opacity to 75% and contrast to +20
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
        assert_eq!(ui.active_screen, ActiveScreen::LutEditorScreen);
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadDown)); // Opacity
        ui.handle_event(HardwareEvent::RearDial(-5)); // 100 -> 75%
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadDown)); // Contrast
        ui.handle_event(HardwareEvent::RearDial(4)); // 0 -> +20

        let encoded = ui.config.encode();
        let decoded = StormConfig::decode(&encoded).expect("valid config CRC32");
        assert_eq!(decoded, ui.config);
        assert_eq!(decoded.slots[0].params.opacity_pct, 75);
        assert_eq!(decoded.slots[0].params.contrast, 20);
    }

    #[test]
    fn test_stock_fallback_toggle_via_fn1_hold() {
        let mut ui = UiController::default();
        assert_eq!(ui.shell_mode, ShellMode::CustomShellActive);

        let eff = ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Fn1));
        assert_eq!(eff, UiSideEffect::SetStockOsdSuppressed(false));
        assert_eq!(ui.shell_mode, ShellMode::StockFallbackMode);

        // Inputs ignored while in stock fallback
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadUp));
        assert_eq!(ui.direct_focus, DirectControlFocus::None);

        // Hold Fn1 again to return to GM-STORM1 shell
        let eff2 = ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Fn1));
        assert_eq!(eff2, UiSideEffect::SetStockOsdSuppressed(true));
        assert_eq!(ui.shell_mode, ShellMode::CustomShellActive);
    }

    #[test]
    fn zero_gain_removes_scatter_cost() {
        let mut ui = UiController::default();
        let baseline = ui.estimated_shot_ms();
        ui.active_slot_mut().params.halation = HalationMode::Cine800T;
        assert_eq!(ui.estimated_shot_ms(), baseline + 6550);
        ui.studio_mut().0[studio::Studio::HALATION_GAIN] = 0;
        assert_eq!(ui.estimated_shot_ms(), baseline);
    }

    #[test]
    fn capture_progress_uses_measured_studio_costs_and_completion() {
        let mut ui = UiController::default();
        ui.active_slot_mut().engine_mode = LutEngineMode::ModeB17_L1Cache;
        let base_ms = ui.estimated_shot_ms();
        assert_eq!(base_ms, 11160);
        ui.start_capture_progress();
        assert!(
            ui.capture_total_frames > 240,
            "17^3 estimate must exceed old 240 cap"
        );
        assert_eq!(ui.capture_busy_frames, ui.capture_total_frames);
        assert!(ui.tick_capture_progress());
        assert_eq!(ui.capture_busy_frames, ui.capture_total_frames - 1);
        ui.finish_capture_progress();
        assert_eq!((ui.capture_busy_frames, ui.capture_total_frames), (0, 0));
        assert_eq!(ui.status_toast.as_str(), "STILL SAVED");

        ui.studio_mut().0[80] = 12;
        let local_ms = ui.estimated_shot_ms();
        assert_eq!(local_ms, base_ms + gm1_lut::measured_ipp_to_still_ms(356));
        ui.studio_mut().0[136] = 1;
        let feedback_ms = ui.estimated_shot_ms();
        assert_eq!(
            feedback_ms,
            local_ms + gm1_lut::measured_ipp_to_still_ms(423)
        );
        ui.start_capture_progress();
        let expected =
            ((u64::from(feedback_ms) * 30).div_ceil(1000)).min(u64::from(u16::MAX)) as u16;
        assert_eq!(ui.capture_total_frames, expected);
        assert!(ui.capture_total_frames > 1000);
        ui.finish_capture_progress();
        assert!(!ui.tick_capture_progress());
    }

    #[test]
    fn test_startup_splash_auto_complete_and_shutter_half_press_dismiss() {
        let mut ui = UiController::default();
        ui.start_splash();
        assert_eq!(ui.active_screen, ActiveScreen::StartupSplash);
        assert_eq!(ui.view_model().splash_frame, 0);

        // Shutter half-press immediately dismisses the splash into LiveViewHud
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::ShutterHalfPress));
        assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);

        // Auto-play ticks cleanly through all 15 frames (0.5 s @ 30 fps) and hands off
        ui.start_splash();
        for _ in 0..(SPLASH_TOTAL_FRAMES - 1) {
            assert!(ui.tick_splash());
            assert_eq!(ui.active_screen, ActiveScreen::StartupSplash);
        }
        assert!(!ui.tick_splash());
        assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
    }

    #[test]
    fn test_config_error_paths_all_editor_fields_and_verified_ui_kernels() {
        // Exercise verified_ui_kernels boundary values
        assert_eq!(verified_ui_kernels::clamp_focus_x(0), 30);
        assert_eq!(verified_ui_kernels::clamp_focus_x(999), 690);
        assert_eq!(verified_ui_kernels::clamp_focus_x(360), 360);
        assert_eq!(verified_ui_kernels::clamp_focus_y(0), 70);
        assert_eq!(verified_ui_kernels::clamp_focus_y(999), 398);
        assert_eq!(verified_ui_kernels::clamp_focus_y(240), 240);
        assert_eq!(verified_ui_kernels::editor_touch_row(100, 100), 255);
        assert_eq!(verified_ui_kernels::editor_touch_row(400, 10), 255);
        assert_eq!(verified_ui_kernels::editor_touch_row(400, 470), 255);
        assert_eq!(verified_ui_kernels::editor_touch_row(400, 68), 0);
        assert_eq!(verified_ui_kernels::editor_touch_row(400, 68 + 12 * 30), 12);
        assert_eq!(verified_ui_kernels::clamp_active_slot(99), 4);
        assert_eq!(verified_ui_kernels::slider_pos_to_pct_snap5(0), 0);
        assert_eq!(verified_ui_kernels::slider_pos_to_pct_snap5(57), 50);
        assert_eq!(verified_ui_kernels::slider_pos_to_pct_snap5(200), 100);
        assert_eq!(verified_ui_kernels::clamp_opacity_pct(150), 100);
        assert_eq!(verified_ui_kernels::clamp_opacity_pct(75), 75);

        // StormConfig::decode rejects short buffer, bad magic, bad version, bad CRC
        assert!(StormConfig::decode(&[0u8; 10]).is_none());
        let mut raw = StormConfig::default().encode();
        raw[0] = b'X';
        assert!(StormConfig::decode(&raw).is_none());
        let mut raw = StormConfig::default().encode();
        raw[4] = 99;
        assert!(StormConfig::decode(&raw).is_none());
        let mut raw = StormConfig::default().encode();
        raw[20] ^= 0xFF;
        assert!(StormConfig::decode(&raw).is_none());

        // UiPalette round-trip through STORM1_CFG.BIN
        let cfg = StormConfig {
            ui_palette: UiPalette::ClassicHighContrast,
            ..StormConfig::default()
        };
        let dec = StormConfig::decode(&cfg.encode()).unwrap();
        assert_eq!(dec.ui_palette, UiPalette::ClassicHighContrast);

        // Exercise all 16 LutEditorField dial + touch paths
        let mut ui = UiController::default();
        ui.set_catalog(&["STANDARD", "KODAK_2383", "CLASSIC_CHROME"]);
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
        assert_eq!(ui.active_screen, ActiveScreen::LutEditorScreen);
        // Exercise both GRADE and FX tabs via touch + dial
        for tab in [EditorTab::Grade, EditorTab::Fx] {
            let tab_x = if tab == EditorTab::Grade { 440 } else { 620 };
            ui.handle_event(HardwareEvent::TouchPoint { x: tab_x, y: 50 });
            assert_eq!(ui.editor_tab, tab);
            for row in 0..LutEditorField::fields_for_tab(tab).len() {
                let y = 68 + (row as u16) * 30 + 12;
                ui.handle_event(HardwareEvent::TouchPoint { x: 570, y });
                if ui.active_screen == ActiveScreen::GlitchRackScreen {
                    ui.handle_event(HardwareEvent::TouchPoint { x: 400, y: 80 });
                    ui.handle_event(HardwareEvent::TouchPoint { x: 560, y: 150 });
                    ui.handle_event(HardwareEvent::RearDial(1));
                    ui.handle_event(HardwareEvent::TouchPoint { x: 540, y: 15 }); // [LAB]
                    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
                    ui.handle_event(HardwareEvent::RearDial(1));
                    assert_eq!(ui.active_slot().lab.get(0), 1);
                    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
                    ui.handle_event(HardwareEvent::TouchPoint { x: 600, y: 15 }); // [CLR]
                    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
                } else {
                    ui.handle_event(HardwareEvent::RearDial(1));
                    ui.handle_event(HardwareEvent::RearDial(-1));
                }
            }
        }
        // Reset + A|B header pills in editor + live view touch pills
        ui.handle_event(HardwareEvent::TouchPoint { x: 600, y: 15 });
        ui.handle_event(HardwareEvent::TouchPoint { x: 660, y: 15 });
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
        assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
        ui.handle_event(HardwareEvent::TouchPoint { x: 660, y: 20 }); // A|B
        ui.handle_event(HardwareEvent::TouchPoint { x: 600, y: 20 }); // ZEB
        ui.handle_event(HardwareEvent::TouchPoint { x: 360, y: 240 }); // AF point
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Display)); // HUD Minimal
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Display)); // HUD Clean
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Display)); // HUD Full
    }
}

#[test]
fn warp_layers_roundtrip_and_old_sectors_default_new_amounts() {
    let mut cfg = StormConfig::default();
    cfg.slots[0]
        .params
        .glitch_rack
        .set_layer(GlitchLayer::LensWarp, true, 85);
    cfg.slots[0]
        .params
        .glitch_rack
        .set_layer(GlitchLayer::Twirl, true, 40);
    let sector = cfg.encode();
    let decoded = StormConfig::decode(&sector).unwrap();
    assert_eq!(
        decoded.slots[0].params.glitch_rack,
        cfg.slots[0].params.glitch_rack
    );
    assert_eq!(decoded.slots[0].params.glitch_rack.amounts.len(), 22);
    // Legacy layout (explicit bit cleared) still yields default amounts when bytes are zero.
    let mut old = sector;
    old[42 + 37] = 0;
    old[42 + 17..42 + 29].fill(0);
    old[42 + 34..42 + 36].fill(0);
    old[42 + 38..42 + 42].fill(0);
    let crc = crc32_ieee(&old[..508]);
    old[508..].copy_from_slice(&crc.to_le_bytes());
    let legacy = StormConfig::decode(&old).unwrap();
    assert_eq!(legacy.slots[0].params.glitch_rack.amounts, [55; 22]);
}

#[test]
fn lab_slot_sector_roundtrip() {
    let mut cfg = StormConfig::default();
    for (i, slot) in cfg.slots.iter_mut().enumerate() {
        for k in 0..60 {
            slot.lab.set(k, ((i * 5 + k) % 16) as u8);
        }
    }
    assert_eq!(StormConfig::decode(&cfg.encode()), Some(cfg));
    assert!(StormConfig::decode(&StormConfig::default().encode())
        .unwrap()
        .slots
        .iter()
        .all(|s| s.lab == Default::default()));
}

#[test]
fn explicit_zero_rack_values_survive_reboot() {
    let mut cfg = StormConfig::default();
    cfg.slots[0].params.glitch_rack.amounts.fill(0);
    cfg.slots[0].params.glitch_rack.seed = 0;
    let mut sector = cfg.encode();
    assert_eq!(StormConfig::decode(&sector), Some(cfg));
    sector[42 + 37] &= 0x7f;
    let crc = crc32_ieee(&sector[..508]);
    sector[508..].copy_from_slice(&crc.to_le_bytes());
    let legacy = StormConfig::decode(&sector).unwrap();
    assert_eq!(legacy.slots[0].params.glitch_rack.amounts, [55; 22]);
}

#[test]
fn p0_back_retraces_full_chain_and_direct_routes_preserving_cursors_and_focus() {
    let mut ui = UiController::default();
    ui.set_catalog(&["STANDARD", "CLASSIC_NEG", "PORTRA_400"]);

    // Select ISO direct control before entering tools (None -> Aperture -> ISO).
    for _ in 0..2 {
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadRight));
    }
    assert_eq!(ui.direct_focus, DirectControlFocus::Iso);

    // Full chain: LiveView -> QuickMenu -> Editor (FX, GlitchRack) -> Rack (Analog, NtscVhs) -> Lab (13) -> Studio (175)
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
    assert_eq!(ui.active_screen, ActiveScreen::LutQuickMenu);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
    assert_eq!(ui.active_screen, ActiveScreen::LutEditorScreen);
    ui.set_editor_tab(EditorTab::Fx);
    ui.editor_field = LutEditorField::GlitchRack;
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
    assert_eq!(ui.active_screen, ActiveScreen::GlitchRackScreen);
    ui.glitch_rack_tab = GlitchRackTab::Analog;
    ui.glitch_rack_layer = GlitchLayer::NtscVhs;
    ui.handle_event(HardwareEvent::TouchPoint { x: 540, y: 15 }); // [LAB]
    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
    ui.lab_cursor = 13;
    ui.handle_event(HardwareEvent::TouchPoint { x: 575, y: 459 }); // [STUDIO]
    assert_eq!(ui.active_screen, ActiveScreen::Studio);
    ui.studio_cursor = 175;

    // Retrace step by step via Back (`Playback`), verifying restored tab/row/cursor/focus.
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
    assert_eq!(ui.lab_cursor, 13);

    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::GlitchRackScreen);
    assert_eq!(ui.glitch_rack_tab, GlitchRackTab::Analog);
    assert_eq!(ui.glitch_rack_layer, GlitchLayer::NtscVhs);

    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LutEditorScreen);
    assert_eq!(ui.editor_tab, EditorTab::Fx);
    assert_eq!(ui.editor_field, LutEditorField::GlitchRack);

    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LutQuickMenu);

    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
    assert_eq!(ui.direct_focus, DirectControlFocus::Iso);
    assert_eq!(ui.nav_depth(), 0);

    // Direct route from LiveView: hold DISP -> AnalogLab -> Back returns directly to LiveView (NOT GlitchRack!).
    ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Display));
    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
    assert_eq!(ui.direct_focus, DirectControlFocus::Iso);

    // Direct route: LiveView -> hold DISP (Lab) -> hold DISP (Studio) -> Back (Lab) -> Back (LiveView).
    ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Display));
    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
    ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Display));
    assert_eq!(ui.active_screen, ActiveScreen::Studio);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
}

#[test]
fn p0_shutter_half_press_dismisses_every_tool_preserves_edits_and_is_idempotent() {
    let mut ui = UiController::default();
    ui.set_catalog(&["STANDARD", "CLASSIC_NEG"]);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadLeft)); // EV Comp (wraps from Shutter)

    // Open QuickMenu -> Editor, modify Opacity without saving, then half-press shutter.
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadDown)); // Opacity
    ui.handle_event(HardwareEvent::RearDial(-5)); // 100 -> 75%
    assert_eq!(ui.active_slot().params.opacity_pct, 75);

    let eff = ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::ShutterHalfPress));
    assert_eq!(eff, UiSideEffect::None);
    assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
    assert_eq!(ui.nav_depth(), 0);
    assert_eq!(ui.active_slot().params.opacity_pct, 75);
    assert_eq!(ui.direct_focus, DirectControlFocus::ExposureComp);

    // Second half-press in LiveView is a clean no-op.
    let eff2 = ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::ShutterHalfPress));
    assert_eq!(eff2, UiSideEffect::None);
    assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
    assert_eq!(ui.active_slot().params.opacity_pct, 75);
    assert_eq!(ui.direct_focus, DirectControlFocus::ExposureComp);

    // Half-press dismisses GlitchRack, AnalogLab, and Studio in one action.
    for open in [
        HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu),
        HardwareEvent::ButtonHold(PhysicalButton::Display),
    ] {
        ui.handle_event(open);
        assert_ne!(ui.active_screen, ActiveScreen::LiveViewHud);
        let eff = ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::ShutterHalfPress));
        assert_eq!(eff, UiSideEffect::None);
        assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
    }
    ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Display)); // Lab
    ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Display)); // Studio
    assert_eq!(ui.active_screen, ActiveScreen::Studio);
    assert_eq!(
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::ShutterHalfPress)),
        UiSideEffect::None
    );
    assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);
}

#[test]
fn p0_remapped_playback_and_fn1_fallback_mid_edit() {
    let mut ui = UiController::default();
    // Remap Playback in Live View to OpenLab via Studio shortcut.
    ui.studio_mut().0[studio::Studio::SHORTCUT_PLAYBACK] = 1;
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
    // Inside menu, Playback MUST still act as Back so user is never trapped!
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LiveViewHud);

    // Enter Editor, edit Contrast, hold Fn1 for Stock Fallback, verify inputs ignored, hold Fn1 to return cleanly.
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadDown)); // Opacity
    ui.handle_event(HardwareEvent::RearDial(-2)); // 90%
    assert_eq!(ui.active_slot().params.opacity_pct, 90);

    let eff_off = ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Fn1));
    assert_eq!(eff_off, UiSideEffect::SetStockOsdSuppressed(false));
    assert_eq!(ui.shell_mode, ShellMode::StockFallbackMode);
    assert_eq!(
        ui.handle_event(HardwareEvent::RearDial(5)),
        UiSideEffect::None
    );
    assert_eq!(ui.active_slot().params.opacity_pct, 90);

    let eff_on = ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Fn1));
    assert_eq!(eff_on, UiSideEffect::SetStockOsdSuppressed(true));
    assert_eq!(ui.shell_mode, ShellMode::CustomShellActive);
    assert_eq!(ui.active_screen, ActiveScreen::LutEditorScreen);
    assert_eq!(ui.active_slot().params.opacity_pct, 90);
}

#[test]
fn p0_touch_on_hud_labels_and_panel_edges_never_moves_focus_point() {
    let mut ui = UiController::default();
    ui.set_focus_point(300, 220, false);
    ui.capture_total_frames = 10;
    ui.capture_busy_frames = 5;
    let initial = ui.focus_point;

    // Full HUD: top bar label edge, histogram, battery strip, capture banner, hyperfocal bar, bottom bar gaps & pills
    for (x, y) in [
        (380, 20),  // top bar status label
        (600, 80),  // live histogram box
        (600, 120), // battery strip
        (320, 70),  // saving still banner
        (300, 412), // hyperfocal bar
        (119, 450), // bottom bar gap
        (180, 450), // Aperture pill
        (320, 450), // ISO pill
        (480, 450), // EV pill
        (50, 450),  // Shutter pill
    ] {
        ui.handle_event(HardwareEvent::TouchPoint { x, y });
        assert_eq!(
            ui.focus_point, initial,
            "Full HUD tap at ({x},{y}) unexpectedly moved focus point"
        );
    }

    // Bottom pills select exact matching exposure target
    ui.handle_event(HardwareEvent::TouchPoint { x: 180, y: 450 });
    assert_eq!(ui.direct_focus, DirectControlFocus::Aperture);
    ui.handle_event(HardwareEvent::TouchPoint { x: 320, y: 450 });
    assert_eq!(ui.direct_focus, DirectControlFocus::Iso);
    ui.handle_event(HardwareEvent::TouchPoint { x: 480, y: 450 });
    assert_eq!(ui.direct_focus, DirectControlFocus::ExposureComp);
    ui.handle_event(HardwareEvent::TouchPoint { x: 50, y: 450 });
    assert_eq!(ui.direct_focus, DirectControlFocus::None);

    // Open viewfinder tap DOES move focus point.
    ui.handle_event(HardwareEvent::TouchPoint { x: 240, y: 200 });
    assert_eq!((ui.focus_point.x, ui.focus_point.y), (240, 200));

    // Minimal HUD: recipe badge edge and bottom exposure strip do NOT move focus point.
    ui.hud_density = HudDensity::Minimal;
    let min_fp = ui.focus_point;
    for (x, y) in [(300, 20), (150, 455)] {
        ui.handle_event(HardwareEvent::TouchPoint { x, y });
        assert_eq!(
            ui.focus_point, min_fp,
            "Minimal HUD tap at ({x},{y}) moved focus point"
        );
    }
    // Clean HUD: unobstructed viewfinder accepts focus taps freely.
    ui.hud_density = HudDensity::Clean;
    ui.handle_event(HardwareEvent::TouchPoint { x: 180, y: 160 });
    assert_eq!((ui.focus_point.x, ui.focus_point.y), (180, 160));
}

#[test]
fn p1_linked_grain_halation_rack_and_two_action_save() {
    let mut ui = UiController::default();
    ui.set_catalog(&["STANDARD", "CLASSIC_NEG", "PORTRA_400"]);

    // 1. Editor GrainAlgo -> 1 action (SET) -> Studio Grain seed (175)
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet)); // Editor
    ui.set_editor_tab(EditorTab::Fx);
    ui.editor_field = LutEditorField::GrainAlgo;
    assert_eq!(ui.active_slot().params.grain_algo, GrainAlgorithm::Off);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
    assert_eq!(ui.active_screen, ActiveScreen::Studio);
    assert_eq!(ui.studio_cursor, 175);

    // Enable Grain prerequisite directly from Studio page 17 without leaving Studio
    let eff = ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
    assert_eq!(eff, UiSideEffect::LutParamsChanged);
    assert_eq!(
        ui.active_slot().params.grain_algo,
        GrainAlgorithm::OrganicHalide
    );
    assert_eq!(ui.active_slot().params.grain_strength, GrainStrength::Weak);
    // Select Plate (Grain seed = 1)
    ui.handle_event(HardwareEvent::RearDial(1));
    assert_eq!(ui.studio().0[studio::Studio::GRAIN_PLATE], 1);

    // Back returns to exact Editor GrainAlgo row reading the same single slot state
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LutEditorScreen);
    assert_eq!(ui.editor_tab, EditorTab::Fx);
    assert_eq!(ui.editor_field, LutEditorField::GrainAlgo);
    assert_eq!(
        ui.active_slot().params.grain_algo,
        GrainAlgorithm::OrganicHalide
    );

    // 2. Editor Halation -> 1 action (SET) -> Studio Gain (170), toggle prerequisite ON & OFF
    ui.editor_field = LutEditorField::Halation;
    assert_eq!(ui.active_slot().params.halation, HalationMode::Off);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
    assert_eq!(ui.active_screen, ActiveScreen::Studio);
    assert_eq!(ui.studio_cursor, 170);
    // Tap prerequisite pill (x=460, y=460) to enable Halation
    ui.handle_event(HardwareEvent::TouchPoint { x: 460, y: 460 });
    assert_eq!(ui.active_slot().params.halation, HalationMode::Subtle);
    ui.handle_event(HardwareEvent::RearDial(2)); // Gain 8 -> 10
    assert_eq!(ui.studio().0[studio::Studio::HALATION_GAIN], 10);
    // Toggle prerequisite OFF again
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
    assert_eq!(ui.active_slot().params.halation, HalationMode::Off);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Playback));
    assert_eq!(ui.active_screen, ActiveScreen::LutEditorScreen);
    assert_eq!(ui.editor_field, LutEditorField::Halation);

    // 3. From ANY edited row (here FX tab!), 2 actions reach Save destination and confirm!
    assert!(ui.view_model().slot_dirty);
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Display)); // Action 1: jump to SaveCustomSlot
    assert_eq!(ui.editor_tab, EditorTab::Grade);
    assert_eq!(ui.editor_field, LutEditorField::SaveCustomSlot);
    let save_eff = ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet)); // Action 2: confirm save
    assert_eq!(save_eff, UiSideEffect::SaveCustomLutAndConfig { slot: 0 });
    assert!(!ui.view_model().slot_dirty);
}
