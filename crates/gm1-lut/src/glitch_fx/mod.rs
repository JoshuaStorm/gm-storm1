//! Packages 16–21: Extreme Glitch Expansion & Reorderable Modulation Rack (`#![no_std]`, zero heap).
//!
//! - Package 16 (`digital`): 8 Digital Corruption modes
//! - Package 17 (`geometry`): 8 Geometric Distortion modes
//! - Package 18 (`analog`): 8 Analog Video Synthesis modes
//! - Package 19 (`organic`): 8 Organic & Chemical Destruction modes
//! - Package 20 (`synthesis`): 4 Image-Driven Synthesis modes (151.2 KiB leased scratch, 0 static BSS)
//! - Package 21 (`ExtremeRack`): Reorderable multi-stage rack, 9 modulation sources, global intensity,
//!   seeded `Destroy`, seed lock, undo, deterministic serialization, and all 12 curated patches.

pub mod analog;
pub mod digital;
pub mod geometry;
pub mod organic;
pub mod synthesis;

pub use analog::{apply_analog_rgb8, AnalogMode};
pub use digital::{apply_digital_rgb8, DigitalMode};
pub use geometry::{apply_geometry_rgb8, GeometryMode};
pub use organic::{apply_organic_rgb8, OrganicMode};
pub use synthesis::{apply_synthesis_rgb8, SynthesisMode};

use crate::glitch::{apply_glitch_rgb8, GlitchConfig, GlitchMode};

/// Unified stable effect ID covering existing core glitch modes plus all 36 expansion modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RackEffect {
    None = 0,
    // Core rack references (for order comparisons such as PixelSort -> WaveFold -> Feedback -> CRT)
    PixelSort = 1,
    WaveFold = 2,
    CrtFeedback = 3,
    TrinitronCrt = 4,
    // Package 16: Digital corruption (10..=17)
    BitplaneAvalanche = 10,
    AddressScramble = 11,
    JpegGuillotine = 12,
    ChromaDeserialization = 13,
    PaletteCollapse = 14,
    MemoryBleed = 15,
    FloatingPoint = 16,
    DataWeave = 17,
    // Package 17: Geometric distortion (20..=27)
    OrbitalFold = 20,
    Mobius = 21,
    Droste = 22,
    Hyperbolic = 23,
    VoronoiShatter = 24,
    Tesseract = 25,
    GravityWell = 26,
    InfiniteTunnel = 27,
    // Package 18: Analog video synthesis (30..=37)
    VectorCollapse = 30,
    DeflectionFailure = 31,
    GenlockLoss = 32,
    ChromaOscillator = 33,
    RfOverdrive = 34,
    PhosphorBurn = 35,
    TimebaseMelt = 36,
    Oscilloscope = 37,
    // Package 19: Organic & chemical destruction (40..=47)
    EmulsionLift = 40,
    Reticulation = 41,
    ChemicalBurn = 42,
    DeveloperSurge = 43,
    BleachInfection = 44,
    DyeMigration = 45,
    FilmMelt = 46,
    FungalBloom = 47,
    // Package 20: Image-driven synthesis (50..=53)
    LumaTopography = 50,
    Advection = 51,
    RecursiveEdgeFeedback = 52,
    SpectralReassembly = 53,
}

impl RackEffect {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::PixelSort,
            2 => Self::WaveFold,
            3 => Self::CrtFeedback,
            4 => Self::TrinitronCrt,
            10 => Self::BitplaneAvalanche,
            11 => Self::AddressScramble,
            12 => Self::JpegGuillotine,
            13 => Self::ChromaDeserialization,
            14 => Self::PaletteCollapse,
            15 => Self::MemoryBleed,
            16 => Self::FloatingPoint,
            17 => Self::DataWeave,
            20 => Self::OrbitalFold,
            21 => Self::Mobius,
            22 => Self::Droste,
            23 => Self::Hyperbolic,
            24 => Self::VoronoiShatter,
            25 => Self::Tesseract,
            26 => Self::GravityWell,
            27 => Self::InfiniteTunnel,
            30 => Self::VectorCollapse,
            31 => Self::DeflectionFailure,
            32 => Self::GenlockLoss,
            33 => Self::ChromaOscillator,
            34 => Self::RfOverdrive,
            35 => Self::PhosphorBurn,
            36 => Self::TimebaseMelt,
            37 => Self::Oscilloscope,
            40 => Self::EmulsionLift,
            41 => Self::Reticulation,
            42 => Self::ChemicalBurn,
            43 => Self::DeveloperSurge,
            44 => Self::BleachInfection,
            45 => Self::DyeMigration,
            46 => Self::FilmMelt,
            47 => Self::FungalBloom,
            50 => Self::LumaTopography,
            51 => Self::Advection,
            52 => Self::RecursiveEdgeFeedback,
            53 => Self::SpectralReassembly,
            _ => Self::None,
        }
    }

    pub fn apply_rgb8(self, rgb: &mut [u8], w: usize, h: usize, amount: u8, seed: u32) {
        if amount == 0 {
            return;
        }
        let core = |buf: &mut [u8], mode: GlitchMode| {
            apply_glitch_rgb8(
                buf,
                w,
                h,
                GlitchConfig {
                    mode,
                    intensity_pct: amount,
                    seed,
                },
            );
        };
        match self {
            Self::None => {}
            Self::PixelSort => core(rgb, GlitchMode::PixelSort),
            Self::WaveFold => core(rgb, GlitchMode::WaveFold),
            Self::CrtFeedback => core(rgb, GlitchMode::Feedback),
            Self::TrinitronCrt => core(rgb, GlitchMode::Trinitron),
            Self::BitplaneAvalanche => {
                apply_digital_rgb8(rgb, w, h, DigitalMode::BitplaneAvalanche, amount, seed)
            }
            Self::AddressScramble => {
                apply_digital_rgb8(rgb, w, h, DigitalMode::AddressScramble, amount, seed)
            }
            Self::JpegGuillotine => {
                apply_digital_rgb8(rgb, w, h, DigitalMode::JpegGuillotine, amount, seed)
            }
            Self::ChromaDeserialization => {
                apply_digital_rgb8(rgb, w, h, DigitalMode::ChromaDeserialization, amount, seed)
            }
            Self::PaletteCollapse => {
                apply_digital_rgb8(rgb, w, h, DigitalMode::PaletteCollapse, amount, seed)
            }
            Self::MemoryBleed => {
                apply_digital_rgb8(rgb, w, h, DigitalMode::MemoryBleed, amount, seed)
            }
            Self::FloatingPoint => {
                apply_digital_rgb8(rgb, w, h, DigitalMode::FloatingPoint, amount, seed)
            }
            Self::DataWeave => apply_digital_rgb8(rgb, w, h, DigitalMode::DataWeave, amount, seed),
            Self::OrbitalFold => {
                apply_geometry_rgb8(rgb, w, h, GeometryMode::OrbitalFold, amount, seed)
            }
            Self::Mobius => apply_geometry_rgb8(rgb, w, h, GeometryMode::Mobius, amount, seed),
            Self::Droste => apply_geometry_rgb8(rgb, w, h, GeometryMode::Droste, amount, seed),
            Self::Hyperbolic => {
                apply_geometry_rgb8(rgb, w, h, GeometryMode::Hyperbolic, amount, seed)
            }
            Self::VoronoiShatter => {
                apply_geometry_rgb8(rgb, w, h, GeometryMode::VoronoiShatter, amount, seed)
            }
            Self::Tesseract => {
                apply_geometry_rgb8(rgb, w, h, GeometryMode::Tesseract, amount, seed)
            }
            Self::GravityWell => {
                apply_geometry_rgb8(rgb, w, h, GeometryMode::GravityWell, amount, seed)
            }
            Self::InfiniteTunnel => {
                apply_geometry_rgb8(rgb, w, h, GeometryMode::InfiniteTunnel, amount, seed)
            }
            Self::VectorCollapse => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::VectorCollapse, amount, seed)
            }
            Self::DeflectionFailure => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::DeflectionFailure, amount, seed)
            }
            Self::GenlockLoss => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::GenlockLoss, amount, seed)
            }
            Self::ChromaOscillator => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::ChromaOscillator, amount, seed)
            }
            Self::RfOverdrive => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::RfOverdrive, amount, seed)
            }
            Self::PhosphorBurn => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::PhosphorBurn, amount, seed)
            }
            Self::TimebaseMelt => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::TimebaseMelt, amount, seed)
            }
            Self::Oscilloscope => {
                apply_analog_rgb8(rgb, w, h, AnalogMode::Oscilloscope, amount, seed)
            }
            Self::EmulsionLift => {
                apply_organic_rgb8(rgb, w, h, OrganicMode::EmulsionLift, amount, seed)
            }
            Self::Reticulation => {
                apply_organic_rgb8(rgb, w, h, OrganicMode::Reticulation, amount, seed)
            }
            Self::ChemicalBurn => {
                apply_organic_rgb8(rgb, w, h, OrganicMode::ChemicalBurn, amount, seed)
            }
            Self::DeveloperSurge => {
                apply_organic_rgb8(rgb, w, h, OrganicMode::DeveloperSurge, amount, seed)
            }
            Self::BleachInfection => {
                apply_organic_rgb8(rgb, w, h, OrganicMode::BleachInfection, amount, seed)
            }
            Self::DyeMigration => {
                apply_organic_rgb8(rgb, w, h, OrganicMode::DyeMigration, amount, seed)
            }
            Self::FilmMelt => apply_organic_rgb8(rgb, w, h, OrganicMode::FilmMelt, amount, seed),
            Self::FungalBloom => {
                apply_organic_rgb8(rgb, w, h, OrganicMode::FungalBloom, amount, seed)
            }
            Self::LumaTopography => {
                apply_synthesis_rgb8(rgb, w, h, SynthesisMode::LumaTopography, amount, seed)
            }
            Self::Advection => {
                apply_synthesis_rgb8(rgb, w, h, SynthesisMode::Advection, amount, seed)
            }
            Self::RecursiveEdgeFeedback => apply_synthesis_rgb8(
                rgb,
                w,
                h,
                SynthesisMode::RecursiveEdgeFeedback,
                amount,
                seed,
            ),
            Self::SpectralReassembly => {
                apply_synthesis_rgb8(rgb, w, h, SynthesisMode::SpectralReassembly, amount, seed)
            }
        }
    }
}

/// Modulation source controlling a rack stage's effective amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ModSource {
    #[default]
    None = 0,
    Brightness = 1,
    Red = 2,
    Green = 3,
    Blue = 4,
    EdgeStrength = 5,
    Saturation = 6,
    RadialDistance = 7,
    VerticalGradient = 8,
    SeededNoise = 9,
}

impl ModSource {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Brightness,
            2 => Self::Red,
            3 => Self::Green,
            4 => Self::Blue,
            5 => Self::EdgeStrength,
            6 => Self::Saturation,
            7 => Self::RadialDistance,
            8 => Self::VerticalGradient,
            9 => Self::SeededNoise,
            _ => Self::None,
        }
    }
}

/// One reorderable stage in the 6-slot `ExtremeRack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RackStage {
    pub effect: RackEffect,
    pub amount: u8,
    pub mod_source: ModSource,
    pub mod_depth: i8,
    pub enabled: bool,
}

impl Default for RackStage {
    fn default() -> Self {
        Self {
            effect: RackEffect::None,
            amount: 0,
            mod_source: ModSource::None,
            mod_depth: 0,
            enabled: false,
        }
    }
}

/// Twelve curated extreme-glitch patches (Package 21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CuratedPatch {
    DeadChannel = 0,
    AcidRain = 1,
    Meatspace = 2,
    BlackHole = 3,
    BadSector = 4,
    GhostSignal = 5,
    Meltdown = 6,
    Cathedral = 7,
    Synapse = 8,
    Void = 9,
    Afterimage = 10,
    TotalFailure = 11,
}

impl CuratedPatch {
    pub const ALL: [Self; 12] = [
        Self::DeadChannel,
        Self::AcidRain,
        Self::Meatspace,
        Self::BlackHole,
        Self::BadSector,
        Self::GhostSignal,
        Self::Meltdown,
        Self::Cathedral,
        Self::Synapse,
        Self::Void,
        Self::Afterimage,
        Self::TotalFailure,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::DeadChannel => "DEAD CHANNEL",
            Self::AcidRain => "ACID RAIN",
            Self::Meatspace => "MEATSPACE",
            Self::BlackHole => "BLACK HOLE",
            Self::BadSector => "BAD SECTOR",
            Self::GhostSignal => "GHOST SIGNAL",
            Self::Meltdown => "MELTDOWN",
            Self::Cathedral => "CATHEDRAL",
            Self::Synapse => "SYNAPSE",
            Self::Void => "VOID",
            Self::Afterimage => "AFTERIMAGE",
            Self::TotalFailure => "TOTAL FAILURE",
        }
    }
}

pub const RACK_STAGE_COUNT: usize = 6;
pub const RACK_SERIALIZED_BYTES: usize = 36;

/// Reorderable 6-stage modular glitch rack with modulation, global intensity, seed lock,
/// seeded `Destroy`, 1-step undo, and deterministic serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtremeRack {
    pub stages: [RackStage; RACK_STAGE_COUNT],
    pub global_intensity: u8,
    pub seed: u16,
    pub seed_locked: bool,
    undo_stages: [RackStage; RACK_STAGE_COUNT],
    undo_global: u8,
    undo_seed: u16,
    has_undo: bool,
}

impl Default for ExtremeRack {
    fn default() -> Self {
        Self {
            stages: [RackStage::default(); RACK_STAGE_COUNT],
            global_intensity: 100,
            seed: 0x1337,
            seed_locked: false,
            undo_stages: [RackStage::default(); RACK_STAGE_COUNT],
            undo_global: 100,
            undo_seed: 0x1337,
            has_undo: false,
        }
    }
}

impl ExtremeRack {
    fn snapshot_undo(&mut self) {
        self.undo_stages = self.stages;
        self.undo_global = self.global_intensity;
        self.undo_seed = self.seed;
        self.has_undo = true;
    }

    /// Restores the previous rack configuration if available.
    pub fn undo(&mut self) -> bool {
        if !self.has_undo {
            return false;
        }
        self.stages = self.undo_stages;
        self.global_intensity = self.undo_global;
        self.seed = self.undo_seed;
        self.has_undo = false;
        true
    }

    /// Swaps two stages in execution order (`a`, `b` in `0..RACK_STAGE_COUNT`).
    pub fn swap_stages(&mut self, a: usize, b: usize) {
        if a < RACK_STAGE_COUNT && b < RACK_STAGE_COUNT && a != b {
            self.snapshot_undo();
            self.stages.swap(a, b);
        }
    }

    /// Reverses the active stage execution order (e.g. PixelSort->WaveFold->Feedback->CRT).
    pub fn reverse_order(&mut self) {
        self.snapshot_undo();
        self.stages.reverse();
    }

    /// Loads one of the 12 curated extreme-glitch patches.
    pub fn load_patch(&mut self, patch: CuratedPatch) {
        self.snapshot_undo();
        self.stages = [RackStage::default(); RACK_STAGE_COUNT];
        self.global_intensity = 100;
        let s = |effect: RackEffect, amount: u8, mod_source: ModSource, mod_depth: i8| RackStage {
            effect,
            amount,
            mod_source,
            mod_depth,
            enabled: true,
        };
        let list: &[(RackEffect, u8, ModSource, i8)] = match patch {
            CuratedPatch::DeadChannel => &[
                (RackEffect::GenlockLoss, 68, ModSource::EdgeStrength, 20),
                (RackEffect::DeflectionFailure, 60, ModSource::None, 0),
                (RackEffect::PhosphorBurn, 75, ModSource::Brightness, 25),
            ],
            CuratedPatch::AcidRain => &[
                (RackEffect::PixelSort, 72, ModSource::Brightness, 15),
                (
                    RackEffect::DeveloperSurge,
                    64,
                    ModSource::VerticalGradient,
                    20,
                ),
                (RackEffect::ChromaOscillator, 70, ModSource::Saturation, 30),
            ],
            CuratedPatch::Meatspace => &[
                (RackEffect::EmulsionLift, 62, ModSource::Red, 25),
                (RackEffect::Reticulation, 58, ModSource::EdgeStrength, 20),
                (RackEffect::BleachInfection, 65, ModSource::Brightness, 20),
            ],
            CuratedPatch::BlackHole => &[
                (RackEffect::GravityWell, 82, ModSource::Brightness, 30),
                (
                    RackEffect::InfiniteTunnel,
                    52,
                    ModSource::RadialDistance,
                    20,
                ),
                (RackEffect::PhosphorBurn, 48, ModSource::None, 0),
            ],
            CuratedPatch::BadSector => &[
                (RackEffect::AddressScramble, 66, ModSource::SeededNoise, 25),
                (RackEffect::BitplaneAvalanche, 72, ModSource::None, 0),
                (RackEffect::MemoryBleed, 58, ModSource::None, 0),
            ],
            CuratedPatch::GhostSignal => &[
                (RackEffect::RfOverdrive, 56, ModSource::None, 0),
                (
                    RackEffect::TimebaseMelt,
                    52,
                    ModSource::VerticalGradient,
                    15,
                ),
                (
                    RackEffect::SpectralReassembly,
                    62,
                    ModSource::Brightness,
                    15,
                ),
            ],
            CuratedPatch::Meltdown => &[
                (RackEffect::FilmMelt, 78, ModSource::Brightness, 25),
                (RackEffect::ChemicalBurn, 68, ModSource::Red, 20),
                (RackEffect::DyeMigration, 64, ModSource::Saturation, 20),
            ],
            CuratedPatch::Cathedral => &[
                (RackEffect::Droste, 68, ModSource::RadialDistance, 20),
                (RackEffect::OrbitalFold, 62, ModSource::None, 0),
                (RackEffect::Tesseract, 54, ModSource::Brightness, 15),
            ],
            CuratedPatch::Synapse => &[
                (RackEffect::FungalBloom, 72, ModSource::EdgeStrength, 30),
                (RackEffect::RecursiveEdgeFeedback, 68, ModSource::Blue, 20),
                (RackEffect::Oscilloscope, 55, ModSource::None, 0),
            ],
            CuratedPatch::Void => &[
                (RackEffect::PaletteCollapse, 76, ModSource::Brightness, -20),
                (RackEffect::FloatingPoint, 64, ModSource::SeededNoise, 25),
                (RackEffect::Hyperbolic, 58, ModSource::RadialDistance, 20),
            ],
            CuratedPatch::Afterimage => &[
                (RackEffect::SpectralReassembly, 70, ModSource::None, 0),
                (
                    RackEffect::RecursiveEdgeFeedback,
                    66,
                    ModSource::EdgeStrength,
                    25,
                ),
                (RackEffect::Advection, 54, ModSource::Brightness, 15),
            ],
            CuratedPatch::TotalFailure => &[
                (RackEffect::JpegGuillotine, 78, ModSource::SeededNoise, 30),
                (RackEffect::VoronoiShatter, 72, ModSource::EdgeStrength, 20),
                (RackEffect::VectorCollapse, 68, ModSource::Brightness, 25),
                (RackEffect::DataWeave, 62, ModSource::None, 0),
            ],
        };
        for (i, &(fx, amt, ms, md)) in list.iter().enumerate() {
            self.stages[i] = s(fx, amt, ms, md);
        }
    }

    /// Reproducible **Destroy** action: constructs an extreme multi-stage combination from `seed`.
    pub fn destroy(&mut self, seed: u16) {
        self.snapshot_undo();
        if !self.seed_locked {
            self.seed = seed;
        }
        let s = u32::from(self.seed);
        let pool: [RackEffect; 16] = [
            RackEffect::BitplaneAvalanche,
            RackEffect::AddressScramble,
            RackEffect::JpegGuillotine,
            RackEffect::PaletteCollapse,
            RackEffect::VoronoiShatter,
            RackEffect::Droste,
            RackEffect::GravityWell,
            RackEffect::GenlockLoss,
            RackEffect::ChromaOscillator,
            RackEffect::TimebaseMelt,
            RackEffect::EmulsionLift,
            RackEffect::ChemicalBurn,
            RackEffect::FilmMelt,
            RackEffect::Advection,
            RackEffect::RecursiveEdgeFeedback,
            RackEffect::SpectralReassembly,
        ];
        self.stages = [RackStage::default(); RACK_STAGE_COUNT];
        for i in 0..4 {
            let h = s.wrapping_mul(2654435761u32).wrapping_add(i as u32 * 97);
            let fx = pool[((h >> (i * 4)) as usize) % pool.len()];
            let amt = 65 + ((h & 31) as u8);
            self.stages[i] = RackStage {
                effect: fx,
                amount: amt.min(100),
                mod_source: ModSource::from_u8(((h >> 12) % 9 + 1) as u8),
                mod_depth: 20,
                enabled: true,
            };
        }
        self.global_intensity = 100;
    }

    /// Deterministic 36-byte serialization preserving exact stage order.
    pub fn encode(&self) -> [u8; RACK_SERIALIZED_BYTES] {
        let mut out = [0u8; RACK_SERIALIZED_BYTES];
        out[0] = 1; // version
        out[1] = self.global_intensity;
        out[2..4].copy_from_slice(&self.seed.to_le_bytes());
        out[4] = u8::from(self.seed_locked);
        for (i, st) in self.stages.iter().enumerate() {
            let o = 6 + i * 5;
            out[o] = st.effect as u8;
            out[o + 1] = st.amount;
            out[o + 2] = st.mod_source as u8;
            out[o + 3] = st.mod_depth as u8;
            out[o + 4] = u8::from(st.enabled);
        }
        out
    }

    /// Restores a serialized `ExtremeRack` preserving exact stage order.
    pub fn decode(bytes: &[u8; RACK_SERIALIZED_BYTES]) -> Self {
        let mut rack = Self {
            global_intensity: bytes[1].min(100),
            seed: u16::from_le_bytes([bytes[2], bytes[3]]),
            seed_locked: bytes[4] != 0,
            ..Self::default()
        };
        for (i, st) in rack.stages.iter_mut().enumerate() {
            let o = 6 + i * 5;
            *st = RackStage {
                effect: RackEffect::from_u8(bytes[o]),
                amount: bytes[o + 1].min(100),
                mod_source: ModSource::from_u8(bytes[o + 2]),
                mod_depth: bytes[o + 3] as i8,
                enabled: bytes[o + 4] != 0,
            };
        }
        rack
    }

    /// Executes all enabled stages in their exact configured order with modulation & global scaling.
    pub fn apply_rgb8(&self, rgb: &mut [u8], width: usize, height: usize) {
        if self.global_intensity == 0 || width == 0 || height == 0 || rgb.len() < width * height * 3
        {
            return;
        }
        let metrics = sample_frame_mod_metrics(rgb, width, height, u32::from(self.seed));
        for (idx, st) in self.stages.iter().enumerate() {
            if !st.enabled || st.effect == RackEffect::None || st.amount == 0 {
                continue;
            }
            let mod_val = match st.mod_source {
                ModSource::None => 0,
                ModSource::Brightness => metrics.luma,
                ModSource::Red => metrics.r,
                ModSource::Green => metrics.g,
                ModSource::Blue => metrics.b,
                ModSource::EdgeStrength => metrics.edge,
                ModSource::Saturation => metrics.sat,
                ModSource::RadialDistance => metrics.radial,
                ModSource::VerticalGradient => metrics.gradient,
                ModSource::SeededNoise => metrics.noise,
            };
            let delta = (mod_val * i32::from(st.mod_depth)) / 128;
            let raw_amt = (i32::from(st.amount) + delta).clamp(0, 100);
            let eff_amt = ((raw_amt * i32::from(self.global_intensity)) / 100) as u8;
            st.effect.apply_rgb8(
                rgb,
                width,
                height,
                eff_amt,
                u32::from(self.seed).wrapping_add(idx as u32 * 13),
            );
        }
    }
}

struct FrameModMetrics {
    luma: i32,
    r: i32,
    g: i32,
    b: i32,
    edge: i32,
    sat: i32,
    radial: i32,
    gradient: i32,
    noise: i32,
}

fn sample_frame_mod_metrics(rgb: &[u8], w: usize, h: usize, seed: u32) -> FrameModMetrics {
    let mut sum_r = 0i64;
    let mut sum_g = 0i64;
    let mut sum_b = 0i64;
    let mut sum_sat = 0i64;
    let mut sum_edge = 0i64;
    let mut top_l = 0i64;
    let mut bot_l = 0i64;
    let mut n = 0i64;
    let step = ((w * h) / 256).max(1);
    let mut prev_l = 128i32;

    for idx in (0..(w * h)).step_by(step) {
        let i = idx * 3;
        let (r, g, b) = (
            i32::from(rgb[i]),
            i32::from(rgb[i + 1]),
            i32::from(rgb[i + 2]),
        );
        let l = (77 * r + 150 * g + 29 * b) >> 8;
        sum_r += i64::from(r);
        sum_g += i64::from(g);
        sum_b += i64::from(b);
        sum_sat += i64::from(r.max(g).max(b) - r.min(g).min(b));
        sum_edge += i64::from((l - prev_l).abs());
        prev_l = l;
        if idx < (w * h) / 2 {
            top_l += i64::from(l);
        } else {
            bot_l += i64::from(l);
        }
        n += 1;
    }
    let d = n.max(1);
    let mr = (sum_r / d) as i32 - 128;
    let mg = (sum_g / d) as i32 - 128;
    let mb = (sum_b / d) as i32 - 128;
    let ml = (77 * (mr + 128) + 150 * (mg + 128) + 29 * (mb + 128)) / 256 - 128;
    let noise = (((seed.wrapping_mul(0x9E37_79B1) >> 24) as i32) - 128).clamp(-128, 127);
    FrameModMetrics {
        luma: ml.clamp(-128, 127),
        r: mr.clamp(-128, 127),
        g: mg.clamp(-128, 127),
        b: mb.clamp(-128, 127),
        edge: ((sum_edge / d) as i32 * 2 - 64).clamp(-128, 127),
        sat: ((sum_sat / d) as i32 - 64).clamp(-128, 127),
        radial: ((w as i32 - h as i32).abs()).clamp(0, 127),
        gradient: (((bot_l - top_l) / (d / 2).max(1)) as i32).clamp(-128, 127),
        noise,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    fn test_photo(w: usize, h: usize) -> std::vec::Vec<u8> {
        let mut buf = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let bright = x > w / 3 && x < w * 2 / 3 && y > h / 3 && y < h * 2 / 3;
                buf[i] = if bright {
                    230
                } else {
                    ((x * 255) / w.max(1)) as u8
                };
                buf[i + 1] = if bright {
                    190
                } else {
                    ((y * 255) / h.max(1)) as u8
                };
                buf[i + 2] = if bright {
                    80
                } else {
                    (((x ^ y) * 19) & 255) as u8
                };
            }
        }
        buf
    }

    #[test]
    fn all_36_expansion_effects_bypass_at_zero_are_deterministic_and_handle_irregular_sizes() {
        let base = test_photo(64, 48);
        for m in DigitalMode::ALL {
            let mut b0 = base.clone();
            apply_digital_rgb8(&mut b0, 64, 48, m, 0, 7);
            assert_eq!(b0, base);
            let mut b1 = base.clone();
            let mut b2 = base.clone();
            apply_digital_rgb8(&mut b1, 64, 48, m, 85, 7);
            apply_digital_rgb8(&mut b2, 64, 48, m, 85, 7);
            assert_eq!(b1, b2);
            assert_ne!(b1, base, "digital {:?} must alter image", m);
            // Tiny & irregular frames must never panic
            for (tw, th) in [(1, 1), (3, 5), (17, 13)] {
                let mut tiny = test_photo(tw, th);
                apply_digital_rgb8(&mut tiny, tw, th, m, 100, 99);
            }
        }
        for m in GeometryMode::ALL {
            let mut b0 = base.clone();
            apply_geometry_rgb8(&mut b0, 64, 48, m, 0, 7);
            assert_eq!(b0, base);
            let mut b1 = base.clone();
            let mut b2 = base.clone();
            apply_geometry_rgb8(&mut b1, 64, 48, m, 85, 7);
            apply_geometry_rgb8(&mut b2, 64, 48, m, 85, 7);
            assert_eq!(b1, b2);
            assert_ne!(b1, base, "geometry {:?} must alter image", m);
            for (tw, th) in [(1, 1), (3, 5), (17, 13)] {
                let mut tiny = test_photo(tw, th);
                apply_geometry_rgb8(&mut tiny, tw, th, m, 100, 99);
            }
        }
        for m in AnalogMode::ALL {
            let mut b0 = base.clone();
            apply_analog_rgb8(&mut b0, 64, 48, m, 0, 7);
            assert_eq!(b0, base);
            let mut b1 = base.clone();
            let mut b2 = base.clone();
            apply_analog_rgb8(&mut b1, 64, 48, m, 85, 7);
            apply_analog_rgb8(&mut b2, 64, 48, m, 85, 7);
            assert_eq!(b1, b2);
            assert_ne!(b1, base, "analog {:?} must alter image", m);
            for (tw, th) in [(1, 1), (3, 5), (17, 13)] {
                let mut tiny = test_photo(tw, th);
                apply_analog_rgb8(&mut tiny, tw, th, m, 100, 99);
            }
        }
        for m in OrganicMode::ALL {
            let mut b0 = base.clone();
            apply_organic_rgb8(&mut b0, 64, 48, m, 0, 7);
            assert_eq!(b0, base);
            let mut b1 = base.clone();
            let mut b2 = base.clone();
            apply_organic_rgb8(&mut b1, 64, 48, m, 85, 7);
            apply_organic_rgb8(&mut b2, 64, 48, m, 85, 7);
            assert_eq!(b1, b2);
            assert_ne!(b1, base, "organic {:?} must alter image", m);
            for (tw, th) in [(1, 1), (3, 5), (17, 13)] {
                let mut tiny = test_photo(tw, th);
                apply_organic_rgb8(&mut tiny, tw, th, m, 100, 99);
            }
        }
        for m in SynthesisMode::ALL {
            assert!(m.scratch_bytes() <= 90 * 60 * 14 * 4);
            let mut b0 = base.clone();
            apply_synthesis_rgb8(&mut b0, 64, 48, m, 0, 7);
            assert_eq!(b0, base);
            let mut b1 = base.clone();
            let mut b2 = base.clone();
            apply_synthesis_rgb8(&mut b1, 64, 48, m, 85, 7);
            apply_synthesis_rgb8(&mut b2, 64, 48, m, 85, 7);
            assert_eq!(b1, b2);
            assert_ne!(b1, base, "synthesis {:?} must alter image", m);
            for (tw, th) in [(1, 1), (3, 5), (17, 13)] {
                let mut tiny = test_photo(tw, th);
                apply_synthesis_rgb8(&mut tiny, tw, th, m, 100, 99);
            }
        }
    }

    #[test]
    fn rack_order_matters_undo_destroy_serialization_and_all_twelve_patches() {
        let base = test_photo(64, 48);

        // Compare PixelSort -> WaveFold -> Feedback -> CRT vs reverse order
        let mut forward = ExtremeRack::default();
        forward.stages[0] = RackStage {
            effect: RackEffect::PixelSort,
            amount: 75,
            mod_source: ModSource::None,
            mod_depth: 0,
            enabled: true,
        };
        forward.stages[1] = RackStage {
            effect: RackEffect::WaveFold,
            amount: 70,
            mod_source: ModSource::None,
            mod_depth: 0,
            enabled: true,
        };
        forward.stages[2] = RackStage {
            effect: RackEffect::CrtFeedback,
            amount: 65,
            mod_source: ModSource::None,
            mod_depth: 0,
            enabled: true,
        };
        forward.stages[3] = RackStage {
            effect: RackEffect::TrinitronCrt,
            amount: 80,
            mod_source: ModSource::None,
            mod_depth: 0,
            enabled: true,
        };
        let mut reversed = forward;
        reversed.reverse_order();

        let mut img_fwd = base.clone();
        let mut img_rev = base.clone();
        forward.apply_rgb8(&mut img_fwd, 64, 48);
        reversed.apply_rgb8(&mut img_rev, 64, 48);
        assert_ne!(img_fwd, img_rev, "reversing stage order must change output");

        // Serialization preserves exact stage order & replays identically
        let bytes = reversed.encode();
        let restored = ExtremeRack::decode(&bytes);
        let mut img_restored = base.clone();
        restored.apply_rgb8(&mut img_restored, 64, 48);
        assert_eq!(img_rev, img_restored);

        // Undo restores prior state
        let mut r = forward;
        r.destroy(0xBEEF);
        assert_ne!(r.stages, forward.stages);
        assert!(r.undo());
        assert_eq!(r.stages, forward.stages);

        // Seed lock preserves seed during Destroy
        r.seed = 0xCAFE;
        r.seed_locked = true;
        r.destroy(0x1234);
        assert_eq!(r.seed, 0xCAFE);

        // All 12 curated patches render distinct, valid images
        let mut patch_outputs = vec![];
        for patch in CuratedPatch::ALL {
            let mut pr = ExtremeRack::default();
            pr.load_patch(patch);
            let mut img = base.clone();
            pr.apply_rgb8(&mut img, 64, 48);
            assert_ne!(img, base, "patch {} must alter image", patch.label());
            patch_outputs.push(img);
        }
        for i in 0..patch_outputs.len() {
            for j in (i + 1)..patch_outputs.len() {
                assert_ne!(
                    patch_outputs[i],
                    patch_outputs[j],
                    "patches {} and {} must differ",
                    CuratedPatch::ALL[i].label(),
                    CuratedPatch::ALL[j].label()
                );
            }
        }
    }
}
