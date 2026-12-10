//! `#![no_std]` Fuji-inspired film grain simulation (zero heap allocation, pure integer math).
//!
//! Supports three distinct algorithms (`FastHashLuma`, `OrganicHalide`, `BlueNoiseDither`),
//! Fuji-style `Weak` / `Strong` strength, and `Small` (1×1) / `Large` (2×2) grain size,
//! operating natively on both YUYV (pre-JPEG hardware buffer) and RGB888 (simulator).

/// Film grain synthesis algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainAlgorithm {
    #[default]
    Off = 0,
    /// Ultra-fast spatial integer hash with bell-curve midtone luminance weighting.
    FastHashLuma = 1,
    /// 2D smoothed value-noise silver-halide clump simulation (Fuji Acros / Classic Chrome feel).
    OrganicHalide = 2,
    /// High-frequency 8×8 tileable blue-noise micro-grain with zero clumping.
    BlueNoiseDither = 3,
}

impl GrainAlgorithm {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::FastHashLuma,
            2 => Self::OrganicHalide,
            3 => Self::BlueNoiseDither,
            _ => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::FastHashLuma => "FAST HASH",
            Self::OrganicHalide => "HALIDE",
            Self::BlueNoiseDither => "BLUE NOISE",
        }
    }
}

/// Fuji-style grain intensity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainStrength {
    #[default]
    Off = 0,
    Weak = 1,
    Strong = 2,
}

impl GrainStrength {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Weak,
            2 => Self::Strong,
            _ => Self::Off,
        }
    }

    pub fn amplitude(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Weak => 14,
            Self::Strong => 30,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Weak => "WEAK",
            Self::Strong => "STRONG",
        }
    }
}

/// Fuji-style grain particle size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainSize {
    #[default]
    Small = 0,
    Large = 1,
}

impl GrainSize {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Large,
            _ => Self::Small,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "SMALL",
            Self::Large => "LARGE",
        }
    }
}

/// Grain configuration passed to YUYV/RGB888 processors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GrainConfig {
    pub algo: GrainAlgorithm,
    pub strength: GrainStrength,
    pub size: GrainSize,
    pub seed: u32,
}

/// 8×8 tileable blue-noise-like threshold matrix (centered signed values in `-32..=+31`).
const BLUE_NOISE_8X8: [i8; 64] = [
    -30, 12, -14, 24, -26, 8, -18, 28, 18, -6, 30, -20, 14, -10, 26, -24, -12, 26, -28, 4, -8, 22,
    -32, 10, 22, -18, 10, -16, 31, -22, 6, -14, -24, 6, -20, 28, -28, 12, -16, 24, 16, -8, 24, -22,
    18, -4, 30, -26, -10, 28, -31, 2, -12, 20, -29, 8, 20, -16, 14, -14, 26, -20, 4, -18,
];

/// Fast 2D integer hash returning a signed byte in `-128..=+127`.
#[inline]
fn hash_2d_i8(x: u32, y: u32, seed: u32) -> i32 {
    let mut h = x
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(y.wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x27D4_EB2D);
    h ^= h >> 13;
    ((h & 0xFF) as i32) - 128
}

/// Smooth midtone luminance weight (`0..=256`): peaks at luma ~128, tapers in shadows/highlights.
#[inline]
fn luma_weight_q8(luma: u8) -> i32 {
    let y = luma as i32;
    // 4 * y * (255 - y) / 255 ≈ (y * (255 - y)) >> 6, clamped to 48..=256 for subtle dark-grain retention
    let bell = (y * (255 - y)) >> 6;
    bell.clamp(48, 256)
}

/// Evaluates raw signed grain sample in `-128..=+127` for pixel `(x, y)`.
#[inline]
fn sample_grain_raw(x: usize, y: usize, cfg: GrainConfig) -> i32 {
    let shift = match cfg.size {
        GrainSize::Small => 0usize,
        GrainSize::Large => 1usize,
    };
    let gx = (x >> shift) as u32;
    let gy = (y >> shift) as u32;

    match cfg.algo {
        GrainAlgorithm::Off => 0,
        GrainAlgorithm::FastHashLuma => hash_2d_i8(gx, gy, cfg.seed),
        GrainAlgorithm::OrganicHalide => {
            // 2D bilinear value noise over a 2×2 coarse lattice for organic silver-halide clumping
            let cell_shift = shift + 1;
            let cx = (x >> cell_shift) as u32;
            let cy = (y >> cell_shift) as u32;
            let mask = (1usize << cell_shift) - 1;
            let fx = (x & mask) as i32;
            let fy = (y & mask) as i32;
            let inv_x = (1i32 << cell_shift) - fx;
            let inv_y = (1i32 << cell_shift) - fy;

            let n00 = hash_2d_i8(cx, cy, cfg.seed);
            let n10 = hash_2d_i8(cx + 1, cy, cfg.seed);
            let n01 = hash_2d_i8(cx, cy + 1, cfg.seed);
            let n11 = hash_2d_i8(cx + 1, cy + 1, cfg.seed);

            let top = n00 * inv_x + n10 * fx;
            let bot = n01 * inv_x + n11 * fx;
            let smooth = (top * inv_y + bot * fy) >> (cell_shift * 2);
            // Add 25% fine micro-sparkle so large clumps stay crisp like Fuji Acros
            let fine = hash_2d_i8(gx, gy, cfg.seed ^ 0x5A5A_5A5A);
            (smooth * 3 + fine) >> 2
        }
        GrainAlgorithm::BlueNoiseDither => {
            let bx = ((gx.wrapping_add(cfg.seed)) & 7) as usize;
            let by = ((gy.wrapping_add(cfg.seed >> 3)) & 7) as usize;
            (BLUE_NOISE_8X8[by * 8 + bx] as i32) * 4
        }
    }
}

/// Applies luminance-weighted film grain in-place to a packed YUYV (`YUV422`) buffer.
/// Operates directly on the Y channel (zero YUV↔RGB overhead).
pub fn apply_grain_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width < 2 || height == 0 {
        return;
    }
    let row_bytes = width * 2;
    for y in 0..height {
        let row_start = y * row_bytes;
        if row_start + row_bytes > yuyv.len() {
            break;
        }
        let row = &mut yuyv[row_start..row_start + row_bytes];
        for x_pair in 0..(width / 2) {
            let x0 = x_pair * 2;
            let x1 = x0 + 1;
            let i = x_pair * 4;

            let y0 = row[i];
            let g0 = sample_grain_raw(x0, y, cfg);
            let d0 = (g0 * amp * luma_weight_q8(y0)) >> 15;
            row[i] = (y0 as i32 + d0).clamp(0, 255) as u8;

            let y1 = row[i + 2];
            let g1 = sample_grain_raw(x1, y, cfg);
            let d1 = (g1 * amp * luma_weight_q8(y1)) >> 15;
            row[i + 2] = (y1 as i32 + d1).clamp(0, 255) as u8;
        }
    }
}

/// Applies luminance-weighted film grain in-place to an interleaved RGB888 buffer.
pub fn apply_grain_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width == 0 || height == 0 {
        return;
    }
    let row_bytes = width * 3;
    for y in 0..height {
        let row_start = y * row_bytes;
        if row_start + row_bytes > rgb.len() {
            break;
        }
        let row = &mut rgb[row_start..row_start + row_bytes];
        for x in 0..width {
            let i = x * 3;
            let luma = ((row[i] as u16 * 54 + row[i + 1] as u16 * 183 + row[i + 2] as u16 * 19)
                >> 8) as u8;
            let g = sample_grain_raw(x, y, cfg);
            let delta = (g * amp * luma_weight_q8(luma)) >> 15;
            row[i] = (row[i] as i32 + delta).clamp(0, 255) as u8;
            row[i + 1] = (row[i + 1] as i32 + delta).clamp(0, 255) as u8;
            row[i + 2] = (row[i + 2] as i32 + delta).clamp(0, 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn test_all_grain_algorithms_and_sizes_modify_midtones_and_preserve_off() {
        let base_yuyv = vec![128u8; 64 * 32 * 2];
        let mut off_buf = base_yuyv.clone();
        apply_grain_yuyv(&mut off_buf, 64, 32, GrainConfig::default());
        assert_eq!(off_buf, base_yuyv);

        for algo in [
            GrainAlgorithm::FastHashLuma,
            GrainAlgorithm::OrganicHalide,
            GrainAlgorithm::BlueNoiseDither,
        ] {
            for size in [GrainSize::Small, GrainSize::Large] {
                let mut weak = base_yuyv.clone();
                let mut strong = base_yuyv.clone();
                apply_grain_yuyv(
                    &mut weak,
                    64,
                    32,
                    GrainConfig {
                        algo,
                        strength: GrainStrength::Weak,
                        size,
                        seed: 42,
                    },
                );
                apply_grain_yuyv(
                    &mut strong,
                    64,
                    32,
                    GrainConfig {
                        algo,
                        strength: GrainStrength::Strong,
                        size,
                        seed: 42,
                    },
                );
                let energy = |b: &[u8]| -> i64 {
                    b.iter().step_by(2).map(|&y| (y as i64 - 128).abs()).sum()
                };
                assert!(
                    energy(&weak) > 0,
                    "Weak grain had zero effect for {algo:?}/{size:?}"
                );
                assert!(
                    energy(&strong) > energy(&weak),
                    "Strong grain should exceed Weak for {algo:?}/{size:?}"
                );
            }
        }
    }
}
