//! Dedicated 512-byte CRC32-protected extension sector (`STORM1_EXT.BIN`, magic `STEX` v1).
//!
//! Preserves both legacy 512-byte sectors (`STORM1_CFG.BIN` / `STM1` v1 and
//! `STORM1_TOOLS.BIN` / `STTL` v1) byte-for-byte. In particular, `Studio` byte 100
//! (`Studio::NEGATIVE`) remains PRINT Negative (`0=Off, 1=Warm, ...`) while calibrated
//! `FilmStock` lives cleanly in `SlotExt::film_stock`.

use gm1_lut::diffusion::{DiffusionGrade, DiffusionProfile};
use gm1_lut::film_stock::{DevProcess, FilmDevConfig, FilmStock, PrintResponse};
use gm1_lut::glitch_fx::reactive::{ReactiveConfig, ReactivePatch};
use gm1_lut::glitch_fx::{ExtremeRack, RACK_SERIALIZED_BYTES};
use gm1_lut::grain_textures::{GrainTexture, GrainTextureConfig};
use gm1_lut::lens::{AspectRatio, LensConfig, LensProfile};
use gm1_lut::{GrainSize, GrainStrength};

use super::{crc32_ieee, Crc32, CUSTOM_SLOT_COUNT};

/// Fixed sector size for `STORM1_EXT.BIN`.
pub const STORM_EXT_BYTES: usize = 512;
pub const EXT_MAGIC: [u8; 4] = *b"STEX";
pub const EXT_VERSION: u8 = 1;
pub const EXT_SLOT_BYTES: usize = 96;
/// Minimum slot record size required by v1 fields (20 header fields + 36-byte ExtremeRack).
const EXT_SLOT_USED_BYTES: usize = 20 + RACK_SERIALIZED_BYTES;

/// Highlight protection mode persisted per slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum HighlightProtectMode {
    #[default]
    Off = 0,
    /// Display per-channel clipping diagnostics and EV suggestion without altering shutter EV.
    SuggestEv = 1,
    /// Latch the recommended highlight-preserving EV offset at shutter time and save for replay.
    LatchShutter = 2,
}

impl HighlightProtectMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::SuggestEv, Self::LatchShutter];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::SuggestEv,
            2 => Self::LatchShutter,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::SuggestEv => "SUGGEST",
            Self::LatchShutter => "LATCH",
        }
    }
}

/// Strict decoding error for `STORM1_EXT.BIN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtDecodeError {
    Truncated,
    InvalidMagic,
    UnsupportedVersion(u8),
    InvalidRecordSize(u16),
    CorruptChecksum,
}

/// Per-slot extended photographic and glitch settings (`#![no_std]`, compact in RAM).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotExt {
    pub grain_texture: GrainTexture,
    pub grain_texture_strength: GrainStrength,
    pub grain_texture_size: GrainSize,
    pub diffusion_profile: DiffusionProfile,
    pub diffusion_grade: DiffusionGrade,
    pub film_stock: FilmStock,
    pub film_push_pull: i8,
    pub film_crossover: u8,
    pub film_paper_grade: i8,
    pub film_cmy_filtration: [i8; 3],
    pub film_scan_gamma: i8,
    pub film_bloom: u8,
    pub lens_profile: LensProfile,
    /// Aperture in tenths of an f-stop (`0` = use lens telemetry/default; e.g. `17` = f/1.7).
    pub lens_aperture_tenths: u8,
    /// Optional framing crop (`None` = sensor/source native; `Some(4:3 | 3:2 | 1:1)` crops finder, touch, sheet & primary).
    pub aspect_ratio: Option<AspectRatio>,
    pub highlight_protect_mode: HighlightProtectMode,
    pub highlight_headroom_target: u8,
    /// Latched adaptive EV adjustment in 1/3-stop increments recorded at shutter time.
    pub latched_ev_thirds: i8,
    /// Compact serialized `ExtremeRack` (`RACK_SERIALIZED_BYTES = 36` bytes).
    pub extreme_rack_bytes: [u8; RACK_SERIALIZED_BYTES],
    /// Chemical development process (`StandardC41`, `BleachBypass`, `CrossProcessE6`, etc.).
    pub dev_process: DevProcess,
    /// Output print / scan tone-mapping response.
    pub print_response: PrintResponse,
    /// Simulated yellow filter layer (`0..=15`).
    pub yellow_filter: u8,
    /// Scene-reactive analog synthesis configuration (3 bytes in `STEX` v1 reserved tail).
    pub reactive: ReactiveConfig,
}

impl Default for SlotExt {
    fn default() -> Self {
        Self {
            grain_texture: GrainTexture::Silk,
            grain_texture_strength: GrainStrength::Off,
            grain_texture_size: GrainSize::Small,
            diffusion_profile: DiffusionProfile::AmberEdge,
            diffusion_grade: DiffusionGrade::Off,
            film_stock: FilmStock::Off,
            film_push_pull: 0,
            film_crossover: 0,
            film_paper_grade: 0,
            film_cmy_filtration: [0; 3],
            film_scan_gamma: 0,
            film_bloom: 0,
            lens_profile: LensProfile::Off,
            lens_aperture_tenths: 0,
            aspect_ratio: None,
            highlight_protect_mode: HighlightProtectMode::Off,
            highlight_headroom_target: 0,
            latched_ev_thirds: 0,
            extreme_rack_bytes: ExtremeRack::default().encode(),
            dev_process: DevProcess::StandardC41,
            print_response: PrintResponse::ScanNeutral,
            yellow_filter: 0,
            reactive: ReactiveConfig::default(),
        }
    }
}

impl SlotExt {
    /// Returns true when every extended feature is off/neutral (legacy bit-exact bypass).
    pub fn is_neutral(&self) -> bool {
        *self == Self::default()
    }

    /// Decodes the embedded `ExtremeRack` configuration.
    pub fn extreme_rack(&self) -> ExtremeRack {
        ExtremeRack::decode(&self.extreme_rack_bytes)
    }

    /// Stores an `ExtremeRack` configuration into the compact per-slot bytes.
    pub fn set_extreme_rack(&mut self, rack: &ExtremeRack) {
        self.extreme_rack_bytes = rack.encode();
    }

    /// Builds a `GrainTextureConfig` from this slot's extended grain controls.
    pub fn grain_texture_config(&self, seed: u32) -> GrainTextureConfig {
        GrainTextureConfig {
            texture: self.grain_texture,
            strength: self.grain_texture_strength,
            size: self.grain_texture_size,
            seed,
            ..GrainTextureConfig::default()
        }
    }

    /// Builds a `LensConfig` resolving explicit aperture override vs camera telemetry (fallback f/2.0).
    pub fn lens_config(&self, telemetry_aperture_f10: u16) -> LensConfig {
        let aperture_f10 = if self.lens_aperture_tenths > 0 {
            u16::from(self.lens_aperture_tenths)
        } else if telemetry_aperture_f10 > 0 {
            telemetry_aperture_f10
        } else {
            20
        };
        LensConfig {
            profile: self.lens_profile,
            aperture_f10,
            strength_pct: 100,
        }
    }

    /// Builds a `GrainTextureConfig` modulated by active Virtual Darkroom development settings.
    pub fn grain_texture_config_with_dev(&self, seed: u32, iso_speed: u16) -> GrainTextureConfig {
        let base = self.grain_texture_config(seed);
        let dev = self.film_dev_config(0, iso_speed);
        dev.modulate_grain_config(base)
    }

    /// Builds a `FilmDevConfig` strictly from `SlotExt` (never reading `Studio::NEGATIVE`).
    pub fn film_dev_config(&self, ev_thirds: i8, iso_speed: u16) -> FilmDevConfig {
        if self.film_stock == FilmStock::Off {
            return FilmDevConfig::default();
        }
        FilmDevConfig {
            stock: self.film_stock,
            exposure_ev_thirds: ev_thirds.clamp(-9, 9),
            iso_speed,
            push_pull_stops: self.film_push_pull.clamp(-2, 3),
            crossover: self.film_crossover.min(15),
            paper_grade: self.film_paper_grade.clamp(-2, 2),
            cmy_filtration: [
                self.film_cmy_filtration[0].clamp(-8, 8),
                self.film_cmy_filtration[1].clamp(-8, 8),
                self.film_cmy_filtration[2].clamp(-8, 8),
            ],
            scan_gamma: self.film_scan_gamma.clamp(-4, 4),
            bloom: self.film_bloom.min(15),
            process: self.dev_process,
            print_response: self.print_response,
            yellow_filter: self.yellow_filter.min(15),
        }
    }

    fn encode_into(&self, dst: &mut [u8; EXT_SLOT_BYTES]) {
        dst.fill(0);
        dst[0] = self.grain_texture as u8;
        dst[1] = self.grain_texture_strength as u8;
        dst[2] = self.grain_texture_size as u8;
        dst[3] = self.diffusion_profile as u8;
        dst[4] = self.diffusion_grade as u8;
        dst[5] = self.film_stock as u8;
        dst[6] = self.film_push_pull.clamp(-2, 3) as u8;
        dst[7] = self.film_crossover.min(15);
        dst[8] = self.film_paper_grade.clamp(-2, 2) as u8;
        dst[9] = self.film_cmy_filtration[0].clamp(-8, 8) as u8;
        dst[10] = self.film_cmy_filtration[1].clamp(-8, 8) as u8;
        dst[11] = self.film_cmy_filtration[2].clamp(-8, 8) as u8;
        dst[12] = self.film_scan_gamma.clamp(-4, 4) as u8;
        dst[13] = self.film_bloom.min(15);
        dst[14] = self.lens_profile as u8;
        dst[15] = self.lens_aperture_tenths;
        dst[16] = match self.aspect_ratio {
            None => 0,
            Some(AspectRatio::Ratio4x3) => 1,
            Some(AspectRatio::Ratio3x2) => 2,
            Some(AspectRatio::Ratio1x1) => 3,
        };
        dst[17] = self.highlight_protect_mode as u8;
        dst[18] = self.highlight_headroom_target.min(30);
        dst[19] = self.latched_ev_thirds.clamp(-9, 9) as u8;
        dst[20..EXT_SLOT_USED_BYTES].copy_from_slice(&self.extreme_rack_bytes);
        dst[56] = self.dev_process as u8;
        dst[57] = self.print_response as u8;
        dst[58] = self.yellow_filter.min(15);
        dst[59] = self.reactive.patch as u8;
        dst[60] = self.reactive.intensity.min(100);
        dst[61] = self.reactive.decay.min(15);
    }

    fn decode_from(src: &[u8]) -> Self {
        let mut rack = ExtremeRack::default().encode();
        if src.len() >= EXT_SLOT_USED_BYTES && src[20] != 0 {
            rack.copy_from_slice(&src[20..EXT_SLOT_USED_BYTES]);
        }
        Self {
            grain_texture: GrainTexture::from_u8(src[0]),
            grain_texture_strength: GrainStrength::from_u8(src[1]),
            grain_texture_size: GrainSize::from_u8(src[2]),
            diffusion_profile: DiffusionProfile::from_u8(src[3]),
            diffusion_grade: DiffusionGrade::from_u8(src[4]),
            film_stock: FilmStock::from_u8(src[5]),
            film_push_pull: (src[6] as i8).clamp(-2, 3),
            film_crossover: src[7].min(15),
            film_paper_grade: (src[8] as i8).clamp(-2, 2),
            film_cmy_filtration: [
                (src[9] as i8).clamp(-8, 8),
                (src[10] as i8).clamp(-8, 8),
                (src[11] as i8).clamp(-8, 8),
            ],
            film_scan_gamma: (src[12] as i8).clamp(-4, 4),
            film_bloom: src[13].min(15),
            lens_profile: LensProfile::from_u8(src[14]),
            lens_aperture_tenths: src[15],
            aspect_ratio: match src[16] {
                1 => Some(AspectRatio::Ratio4x3),
                2 => Some(AspectRatio::Ratio3x2),
                3 => Some(AspectRatio::Ratio1x1),
                _ => None,
            },
            highlight_protect_mode: HighlightProtectMode::from_u8(src[17]),
            highlight_headroom_target: src[18].min(30),
            latched_ev_thirds: (src[19] as i8).clamp(-9, 9),
            extreme_rack_bytes: rack,
            dev_process: DevProcess::from_u8(src.get(56).copied().unwrap_or(0)),
            print_response: PrintResponse::from_u8(src.get(57).copied().unwrap_or(0)),
            yellow_filter: src.get(58).copied().unwrap_or(0).min(15),
            reactive: ReactiveConfig {
                patch: ReactivePatch::from_u8(src.get(59).copied().unwrap_or(0)),
                intensity: src.get(60).copied().unwrap_or(0).min(100),
                decay: src.get(61).copied().map(|v| v.min(15)).unwrap_or(8),
            },
        }
    }
}

/// Five-slot extended settings sector (`STORM1_EXT.BIN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExtToolkit(pub [SlotExt; CUSTOM_SLOT_COUNT]);

impl ExtToolkit {
    pub fn is_neutral(&self) -> bool {
        self.0.iter().all(SlotExt::is_neutral)
    }

    pub fn encode(&self) -> [u8; STORM_EXT_BYTES] {
        let mut buf = [0u8; STORM_EXT_BYTES];
        buf[0..4].copy_from_slice(&EXT_MAGIC);
        buf[4] = EXT_VERSION;
        buf[5] = 0; // reserved flags
        buf[6..8].copy_from_slice(&(EXT_SLOT_BYTES as u16).to_le_bytes());
        for (i, slot) in self.0.iter().enumerate() {
            let start = 8 + i * EXT_SLOT_BYTES;
            let mut rec = [0u8; EXT_SLOT_BYTES];
            slot.encode_into(&mut rec);
            buf[start..start + EXT_SLOT_BYTES].copy_from_slice(&rec);
        }
        let crc = crc32_ieee(&buf[..STORM_EXT_BYTES - 4]);
        buf[STORM_EXT_BYTES - 4..].copy_from_slice(&crc.to_le_bytes());
        buf
    }

    pub fn decode_strict(buf: &[u8]) -> Result<Self, ExtDecodeError> {
        if buf.len() != STORM_EXT_BYTES {
            return Err(ExtDecodeError::Truncated);
        }
        if buf[0..4] != EXT_MAGIC {
            return Err(ExtDecodeError::InvalidMagic);
        }
        let stored_crc = u32::from_le_bytes([buf[508], buf[509], buf[510], buf[511]]);
        if crc32_ieee(&buf[..STORM_EXT_BYTES - 4]) != stored_crc {
            return Err(ExtDecodeError::CorruptChecksum);
        }
        let version = buf[4];
        if version != EXT_VERSION {
            return Err(ExtDecodeError::UnsupportedVersion(version));
        }
        let record_size = u16::from_le_bytes([buf[6], buf[7]]) as usize;
        if record_size < EXT_SLOT_USED_BYTES
            || 8 + record_size * CUSTOM_SLOT_COUNT > STORM_EXT_BYTES - 4
        {
            return Err(ExtDecodeError::InvalidRecordSize(record_size as u16));
        }
        let mut slots = [SlotExt::default(); CUSTOM_SLOT_COUNT];
        for (i, slot) in slots.iter_mut().enumerate() {
            let start = 8 + i * record_size;
            *slot = SlotExt::decode_from(&buf[start..start + record_size]);
        }
        Ok(Self(slots))
    }

    pub fn decode(buf: &[u8]) -> Option<Self> {
        Self::decode_strict(buf).ok()
    }

    /// Decodes into `self` only when `buf` is valid; leaves `self` intact on error.
    pub fn decode_into(&mut self, buf: &[u8]) -> bool {
        if let Ok(decoded) = Self::decode_strict(buf) {
            *self = decoded;
            true
        } else {
            false
        }
    }

    pub fn update_grade_crc(&self, crc: &mut Crc32) {
        let encoded = self.encode();
        for &b in &encoded[..STORM_EXT_BYTES - 4] {
            crc.update_byte(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gm1_lut::glitch_fx::RackEffect;

    #[test]
    fn ext_sector_roundtrip_and_error_guards() {
        let mut ext = ExtToolkit::default();
        assert!(ext.is_neutral());

        ext.0[0].grain_texture = GrainTexture::Silk;
        ext.0[0].grain_texture_strength = GrainStrength::Fine;
        ext.0[0].grain_texture_size = GrainSize::Medium;
        ext.0[0].diffusion_profile = DiffusionProfile::AmberEdge;
        ext.0[0].diffusion_grade = DiffusionGrade::Grade1_16;
        ext.0[0].film_stock = FilmStock::Portra400;
        ext.0[0].film_push_pull = 1;
        ext.0[0].film_cmy_filtration = [2, -1, 3];
        ext.0[0].lens_profile = LensProfile::Helios58;
        ext.0[0].lens_aperture_tenths = 20;
        ext.0[0].aspect_ratio = Some(AspectRatio::Ratio3x2);
        ext.0[0].highlight_protect_mode = HighlightProtectMode::LatchShutter;
        ext.0[0].highlight_headroom_target = 12;
        ext.0[0].latched_ev_thirds = -2;
        let mut rack = ExtremeRack::default();
        rack.stages[0].effect = RackEffect::from_u8(1);
        rack.stages[0].amount = 75;
        rack.stages[0].enabled = true;
        rack.seed = 0xBEEF;
        rack.seed_locked = true;
        ext.0[0].set_extreme_rack(&rack);
        assert!(!ext.is_neutral());

        let bytes = ext.encode();
        assert_eq!(bytes.len(), STORM_EXT_BYTES);
        let decoded = ExtToolkit::decode_strict(&bytes).expect("valid STEX v1");
        assert_eq!(decoded, ext);
        assert_eq!(decoded.0[0].extreme_rack().seed, 0xBEEF);
        assert!(decoded.0[0].extreme_rack().seed_locked);

        // Truncated rejected
        assert_eq!(
            ExtToolkit::decode_strict(&bytes[..100]),
            Err(ExtDecodeError::Truncated)
        );
        // Bad magic rejected
        let mut bad_magic = bytes;
        bad_magic[0] = b'X';
        assert_eq!(
            ExtToolkit::decode_strict(&bad_magic),
            Err(ExtDecodeError::InvalidMagic)
        );
        // Corrupt CRC rejected
        let mut bad_crc = bytes;
        bad_crc[40] ^= 0x55;
        assert_eq!(
            ExtToolkit::decode_strict(&bad_crc),
            Err(ExtDecodeError::CorruptChecksum)
        );
        // Unsupported future major version rejected cleanly
        let mut future_v2 = bytes;
        future_v2[4] = 2;
        let crc = crc32_ieee(&future_v2[..508]);
        future_v2[508..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(
            ExtToolkit::decode_strict(&future_v2),
            Err(ExtDecodeError::UnsupportedVersion(2))
        );
        // Nonzero reserved trailing bytes inside v1 remain forward-compatible
        let mut minor_future = bytes;
        minor_future[8 + 70] = 0x77;
        minor_future[490] = 0x99;
        let crc = crc32_ieee(&minor_future[..508]);
        minor_future[508..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(
            ExtToolkit::decode_strict(&minor_future).expect("minor v1 reserved bytes tolerated"),
            ext
        );
        // decode_into leaves existing valid state untouched on corrupt input
        let mut preserved = ext;
        assert!(!preserved.decode_into(&bad_crc));
        assert_eq!(preserved, ext);
    }
}
