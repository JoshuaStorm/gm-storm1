#![no_std]

//! `#![no_std]` 3D `.cube` parser, 1D+10³ Hybrid ISP solver, and NEON Q12 tetrahedral interpolator.

pub mod chemistry;
pub mod color_clone;
pub mod cube;
pub mod darkroom;
pub mod date_stamp;
pub mod diffusion;
pub mod film_stock;
pub mod glitch;
pub mod glitch_fx;
mod glitch_neon;
pub mod grain;
pub mod grain_textures;
pub mod halation;
mod halation_neon;
pub mod lab;
pub mod lens;
pub mod light_leak;
pub mod local;
pub mod metering;
#[cfg(feature = "neural-look")]
pub mod neural;
pub mod nv16;
pub mod pipeline;
pub mod recipes;
pub mod retro;
mod scratch;
pub mod shooting;
pub mod signal;
pub mod verified_kernels;
pub mod verified_ptr_kernels;

pub use color_clone::{
    extract_oklab_stats_rgb8, extract_oklab_stats_yuyv, synthesize_color_clone_lut33_into,
    OklabStats,
};
pub use cube::{
    parse_3dl_into_33, parse_any_lut_into_33, parse_cube_header, parse_cube_into_33,
    parse_vlt_into_33, serialize_cube_33, CubeHeader,
};
pub use date_stamp::{apply_date_stamp_rgb8, apply_date_stamp_yuyv, DateStampMode, StampDate};
pub use glitch::{
    apply_glitch_rack_rgb8, apply_glitch_rack_yuyv, apply_glitch_rgb8, apply_glitch_yuyv,
    GlitchConfig, GlitchLayer, GlitchMode, GlitchPatch, GlitchRack,
};
pub use grain::{
    apply_grain_rgb8, apply_grain_yuyv, motion_seed, GrainAlgorithm, GrainConfig, GrainSize,
    GrainStrength,
};
pub use halation::{
    apply_halation_linear_rgb, apply_halation_linear_rgb_tuned, apply_halation_rgb8,
    apply_halation_rgb8_tuned, apply_halation_yuyv, apply_halation_yuyv_tuned, HalationMode,
    HalationTuning,
};
pub use light_leak::{apply_light_leak_rgb8, apply_light_leak_yuyv, LightLeakMode};
#[cfg(feature = "neural-look")]
pub use neural::{
    adapt_cloned_neural_head, apply_neural_look_rgb8, apply_neural_look_yuyv,
    load_custom_neural_model, Int8AffineNet, NeuralLookMode, NEURAL_MODEL_BYTES,
};
pub use pipeline::{
    apply_mode_b17_yuyv, bake_grade_33, bake_working_lut, downsample_33_to_17,
    estimate_shot_latency_ms, fit_hybrid_isp_into, generate_filmic_demo_lut_33,
    measured_ipp_to_still_ms, ColorChromeEffect, HybridIspLut, LutFitMetrics, LutParams,
    LutPipeline, Q12_MAX, Q12_ONE, SHAPER_LEN,
};
pub use recipes::{generate_recipe_lut_33, FilmRecipe};
pub use retro::{apply_retro_dither_rgb8, apply_retro_dither_yuyv, RetroDitherMode};

/// Default static LUT arena budget (1 MiB), zero dynamic heap allocation.
pub const MAX_LUT_ARENA_BYTES: usize = 1_048_576;

/// Working 3D LUT grid dimension (33×33×33 = 35,937 RGB triplets = 215,622 bytes in Q12).
pub const WORKING_LUT_SIZE: usize = 33;
pub const WORKING_LUT_ENTRIES: usize = WORKING_LUT_SIZE * WORKING_LUT_SIZE * WORKING_LUT_SIZE;

/// L1-cache-resident 3D LUT grid dimension (17×17×17 = 4,913 RGB triplets = 29,478 bytes in Q12,
/// fitting completely inside the Cortex-A9's 32 KiB L1 D-cache).
pub const L1_LUT_SIZE: usize = 17;
pub const L1_LUT_ENTRIES: usize = L1_LUT_SIZE * L1_LUT_SIZE * L1_LUT_SIZE;

/// Selectable LUT processing mode.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LutEngineMode {
    /// Hardware ISP 1D Shaper + 10³ Residual LUT (`0 ms` CPU post-shot).
    ModeA_HybridIsp,
    /// Full-precision software `33³` tetrahedral LUT for capture/stills. Live preview always
    /// uses `ModeA_HybridIsp` and never runs this software path.
    ModeB_SoftwareNeon,
    /// Mode A hardware ISP for 60 fps live view + exact `33³` software still capture.
    ModeC_DualPipeline,
    /// Mode A hardware ISP for 60 fps live view + `17³` L1-cache (`29.5 KiB`) software still capture.
    ModeB17_L1Cache,
    /// Automatic: uses `ModeA` (`0 ms` ISP) when off-lattice fit error is low, and auto-promotes
    /// selective-hue / high-curvature LUTs (e.g. Aerochrome) to `ModeB17_L1Cache`.
    #[default]
    AutoHybrid,
}

impl LutEngineMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::ModeA_HybridIsp,
            1 => Self::ModeB_SoftwareNeon,
            2 => Self::ModeC_DualPipeline,
            3 => Self::ModeB17_L1Cache,
            _ => Self::AutoHybrid,
        }
    }

    pub const fn to_u8(self) -> u8 {
        match self {
            Self::ModeA_HybridIsp => 0,
            Self::ModeB_SoftwareNeon => 1,
            Self::ModeC_DualPipeline => 2,
            Self::ModeB17_L1Cache => 3,
            Self::AutoHybrid => 4,
        }
    }
}

/// Errors returned by zero-allocation LUT parsing, arena allocation, and serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LutError {
    ArenaExhausted,
    UnsupportedSize(usize),
    MissingSize,
    InvalidDomain,
    MalformedLine(usize),
    EntryCountMismatch { expected: usize, found: usize },
    BufferTooSmall,
}

/// Static zero-allocation bump arena backed by a caller-supplied byte slice.
pub struct LutArena<'a> {
    buf: &'a mut [u8],
    offset: usize,
}

impl<'a> LutArena<'a> {
    /// Creates a new bump arena over `buf`.
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, offset: 0 }
    }

    /// Bytes currently allocated from the arena.
    pub fn used_bytes(&self) -> usize {
        self.offset
    }

    /// Remaining free bytes in the arena.
    pub fn remaining_bytes(&self) -> usize {
        self.buf.len().saturating_sub(self.offset)
    }

    /// Resets the bump cursor to zero.
    pub fn reset(&mut self) {
        self.offset = 0;
    }

    /// Allocates an aligned slice of `[u16; 3]` LUT entries from the static arena.
    pub fn alloc_rgb_q12(&mut self, count: usize) -> Result<&mut [[u16; 3]], LutError> {
        let align = core::mem::align_of::<[u16; 3]>();
        let pad = self.buf[self.offset..].as_mut_ptr().align_offset(align);
        let start = self
            .offset
            .checked_add(pad)
            .ok_or(LutError::ArenaExhausted)?;
        let bytes = count
            .checked_mul(core::mem::size_of::<[u16; 3]>())
            .ok_or(LutError::ArenaExhausted)?;
        let end = start.checked_add(bytes).ok_or(LutError::ArenaExhausted)?;
        if end > self.buf.len() {
            return Err(LutError::ArenaExhausted);
        }
        self.offset = end;
        let ptr = self.buf[start..end].as_mut_ptr() as *mut [u16; 3];
        // SAFETY: `start` includes `align_offset(align)` so `ptr` is guaranteed aligned to
        // `align_of::<[u16; 3]>()`, `[start..end]` is uniquely borrowed from `self.buf`,
        // and `[u16; 3]` has no invalid bit patterns.
        let slice = unsafe { core::slice::from_raw_parts_mut(ptr, count) };
        Ok(slice)
    }
}

/// Fixed-point Q12 3D LUT stored in a caller/arena-owned slice.
/// Layout follows Adobe `.cube` convention: R varies fastest, then G, then B:
/// `index(r, g, b) = (b * size + g) * size + r`.
#[derive(Debug)]
pub struct Lut3DQ12<'a> {
    pub size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    pub data: &'a mut [[u16; 3]],
}

impl<'a> Lut3DQ12<'a> {
    /// Initializes an identity 3D LUT of `size` (`2..=65`) in `data` with zero inner-loop divisions.
    pub fn init_identity(size: usize, data: &'a mut [[u16; 3]]) -> Result<Self, LutError> {
        if !(2..=65).contains(&size) {
            return Err(LutError::UnsupportedSize(size));
        }
        let expected = size * size * size;
        if data.len() < expected {
            return Err(LutError::BufferTooSmall);
        }
        let mut ramp = [0u16; 65];
        if size == 33 {
            for (i, slot) in ramp.iter_mut().enumerate().take(33) {
                *slot = (i as u16) << 7;
            }
        } else {
            let max_idx = (size - 1) as u32;
            for (i, slot) in ramp.iter_mut().enumerate().take(size.min(65)) {
                *slot = ((i as u32 * Q12_ONE as u32 + max_idx / 2) / max_idx) as u16;
            }
        }
        let mut idx = 0usize;
        for &bv in &ramp[..size] {
            for &gv in &ramp[..size] {
                for &rv in &ramp[..size] {
                    // SAFETY: `idx < size^3 == expected <= data.len()`.
                    unsafe {
                        *data.get_unchecked_mut(idx) = [rv, gv, bv];
                    }
                    idx += 1;
                }
            }
        }
        Ok(Self {
            size,
            domain_min: [0.0, 0.0, 0.0],
            domain_max: [1.0, 1.0, 1.0],
            data: &mut data[..expected],
        })
    }

    #[inline]
    pub fn get(&self, r: usize, g: usize, b: usize) -> [u16; 3] {
        self.data[(b * self.size + g) * self.size + r]
    }
}
