//! `#![no_std]` Fuji-inspired film grain simulation (zero heap allocation, pure integer math).
//!
//! Optimized for ARMv7-A:
//! - Precomputes a 256-entry luminance-weighted amplitude LUT once per frame.
//! - Hoists algorithm & size dispatch outside the pixel loops for tight LLVM codegen.
//! - Operates natively on YUYV Y-bytes (zero YUV↔RGB conversion).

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
const BLUE_NOISE_8X8: [[i8; 8]; 8] = [
    [-30, 12, -14, 24, -26, 8, -18, 28],
    [18, -6, 30, -20, 14, -10, 26, -24],
    [-12, 26, -28, 4, -8, 22, -32, 10],
    [22, -18, 10, -16, 31, -22, 6, -14],
    [-24, 6, -20, 28, -28, 12, -16, 24],
    [16, -8, 24, -22, 18, -4, 30, -26],
    [-10, 28, -31, 2, -12, 20, -29, 8],
    [20, -16, 14, -14, 26, -20, 4, -18],
];

/// Fast 2D integer hash returning a signed byte in `-128..=+127`.
#[inline(always)]
fn hash_2d_i8(x: u32, y_seed: u32) -> i32 {
    let mut h = x.wrapping_mul(0x9E37_79B1).wrapping_add(y_seed);
    h ^= h >> 15;
    h = h.wrapping_mul(0x27D4_EB2D);
    ((h >> 24) as i32) - 128
}

/// Builds a 256-entry pre-scaled luminance amplitude table: `entry[y] = (amp * bell(y)) >> 4`.
/// Allows per-pixel grain delta to be computed as `(g * scale_lut[y]) >> 11` (1 lookup + 1 mul).
#[inline]
fn build_luma_scale_lut(amp: i32) -> [u16; 256] {
    let mut lut = [0u16; 256];
    for (y, slot) in lut.iter_mut().enumerate() {
        let yi = y as i32;
        let bell = ((yi * (255 - yi)) >> 6).clamp(48, 256);
        *slot = ((amp * bell) >> 4) as u16;
    }
    lut
}

#[inline(always)]
fn add_delta_u8(val: u8, g: i32, scale: u16) -> u8 {
    let d = (g * scale as i32) >> 11;
    (val as i32 + d).clamp(0, 255) as u8
}

/// Applies luminance-weighted film grain in-place to a packed YUYV (`YUV422`) buffer.
/// Operates directly on the Y channel (zero YUV↔RGB overhead).
pub fn apply_grain_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width < 2 || height == 0 {
        return;
    }
    let scale_lut = build_luma_scale_lut(amp);
    let row_bytes = width * 2;
    let pairs = width / 2;
    let seed_mix = cfg.seed.wrapping_mul(0xC2B2_AE3D);

    match (cfg.algo, cfg.size) {
        (GrainAlgorithm::Off, _) => {}
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Small) => {
            let sx = (cfg.seed as usize) & 7;
            let sy = ((cfg.seed >> 3) as usize) & 7;
            for y in 0..height {
                let row_start = y * row_bytes;
                if row_start + row_bytes > yuyv.len() {
                    break;
                }
                let bn_row = &BLUE_NOISE_8X8[(y + sy) & 7];
                let row = &mut yuyv[row_start..row_start + row_bytes];
                for p in 0..pairs {
                    let i = p * 4;
                    let x0 = (p * 2 + sx) & 7;
                    let x1 = (x0 + 1) & 7;
                    let y0 = row[i];
                    row[i] = add_delta_u8(y0, (bn_row[x0] as i32) << 2, scale_lut[y0 as usize]);
                    let y1 = row[i + 2];
                    row[i + 2] = add_delta_u8(y1, (bn_row[x1] as i32) << 2, scale_lut[y1 as usize]);
                }
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Large) => {
            let sx = (cfg.seed as usize) & 7;
            let sy = ((cfg.seed >> 3) as usize) & 7;
            for y in 0..height {
                let row_start = y * row_bytes;
                if row_start + row_bytes > yuyv.len() {
                    break;
                }
                let bn_row = &BLUE_NOISE_8X8[((y >> 1) + sy) & 7];
                let row = &mut yuyv[row_start..row_start + row_bytes];
                for p in 0..pairs {
                    let i = p * 4;
                    // In Large (2×2) mode, both pixels in a YUYV pair share one grain clump!
                    let g = (bn_row[(p + sx) & 7] as i32) << 2;
                    let y0 = row[i];
                    row[i] = add_delta_u8(y0, g, scale_lut[y0 as usize]);
                    let y1 = row[i + 2];
                    row[i + 2] = add_delta_u8(y1, g, scale_lut[y1 as usize]);
                }
            }
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Small) => {
            for y in 0..height {
                let row_start = y * row_bytes;
                if row_start + row_bytes > yuyv.len() {
                    break;
                }
                let y_seed = (y as u32).wrapping_mul(0x85EB_CA77).wrapping_add(seed_mix);
                let row = &mut yuyv[row_start..row_start + row_bytes];
                for p in 0..pairs {
                    let i = p * 4;
                    let x0 = (p * 2) as u32;
                    let y0 = row[i];
                    row[i] = add_delta_u8(y0, hash_2d_i8(x0, y_seed), scale_lut[y0 as usize]);
                    let y1 = row[i + 2];
                    row[i + 2] =
                        add_delta_u8(y1, hash_2d_i8(x0 + 1, y_seed), scale_lut[y1 as usize]);
                }
            }
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Large) => {
            for y in 0..height {
                let row_start = y * row_bytes;
                if row_start + row_bytes > yuyv.len() {
                    break;
                }
                let y_seed = ((y >> 1) as u32)
                    .wrapping_mul(0x85EB_CA77)
                    .wrapping_add(seed_mix);
                let row = &mut yuyv[row_start..row_start + row_bytes];
                for p in 0..pairs {
                    let i = p * 4;
                    let g = hash_2d_i8(p as u32, y_seed);
                    let y0 = row[i];
                    row[i] = add_delta_u8(y0, g, scale_lut[y0 as usize]);
                    let y1 = row[i + 2];
                    row[i + 2] = add_delta_u8(y1, g, scale_lut[y1 as usize]);
                }
            }
        }
        (GrainAlgorithm::OrganicHalide, size) => {
            let shift = if size == GrainSize::Large { 1usize } else { 0 };
            let cell_shift = shift + 1;
            let mask = (1usize << cell_shift) - 1;
            let fine_seed = (cfg.seed ^ 0x5A5A_5A5A).wrapping_mul(0xC2B2_AE3D);

            for y in 0..height {
                let row_start = y * row_bytes;
                if row_start + row_bytes > yuyv.len() {
                    break;
                }
                let cy = (y >> cell_shift) as u32;
                let fy = (y & mask) as i32;
                let inv_y = (1i32 << cell_shift) - fy;
                let ys0 = cy.wrapping_mul(0x85EB_CA77).wrapping_add(seed_mix);
                let ys1 = (cy + 1).wrapping_mul(0x85EB_CA77).wrapping_add(seed_mix);
                let y_fine = ((y >> shift) as u32)
                    .wrapping_mul(0x85EB_CA77)
                    .wrapping_add(fine_seed);
                let row = &mut yuyv[row_start..row_start + row_bytes];

                for p in 0..pairs {
                    let i = p * 4;
                    let x0 = p * 2;
                    let cx = (x0 >> cell_shift) as u32;
                    let n00 = hash_2d_i8(cx, ys0);
                    let n10 = hash_2d_i8(cx + 1, ys0);
                    let n01 = hash_2d_i8(cx, ys1);
                    let n11 = hash_2d_i8(cx + 1, ys1);
                    // Interpolate vertically once for both x0 and x1 inside the same cell!
                    let v0 = n00 * inv_y + n01 * fy;
                    let v1 = n10 * inv_y + n11 * fy;

                    let fx0 = (x0 & mask) as i32;
                    let smooth0 =
                        (v0 * ((1i32 << cell_shift) - fx0) + v1 * fx0) >> (cell_shift * 2);
                    let fine0 = hash_2d_i8((x0 >> shift) as u32, y_fine);
                    let g0 = (smooth0 * 3 + fine0) >> 2;
                    let y0 = row[i];
                    row[i] = add_delta_u8(y0, g0, scale_lut[y0 as usize]);

                    let x1 = x0 + 1;
                    let fx1 = (x1 & mask) as i32;
                    let smooth1 =
                        (v0 * ((1i32 << cell_shift) - fx1) + v1 * fx1) >> (cell_shift * 2);
                    let fine1 = if shift == 1 {
                        fine0
                    } else {
                        hash_2d_i8(x1 as u32, y_fine)
                    };
                    let g1 = (smooth1 * 3 + fine1) >> 2;
                    let y1 = row[i + 2];
                    row[i + 2] = add_delta_u8(y1, g1, scale_lut[y1 as usize]);
                }
            }
        }
    }
}

/// Applies luminance-weighted film grain in-place to an interleaved RGB888 buffer.
pub fn apply_grain_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width == 0 || height == 0 {
        return;
    }
    let scale_lut = build_luma_scale_lut(amp);
    let row_bytes = width * 3;
    let shift = if cfg.size == GrainSize::Large {
        1usize
    } else {
        0
    };
    let seed_mix = cfg.seed.wrapping_mul(0xC2B2_AE3D);

    for y in 0..height {
        let row_start = y * row_bytes;
        if row_start + row_bytes > rgb.len() {
            break;
        }
        let row = &mut rgb[row_start..row_start + row_bytes];
        let gy = (y >> shift) as u32;
        let y_seed = gy.wrapping_mul(0x85EB_CA77).wrapping_add(seed_mix);
        for x in 0..width {
            let i = x * 3;
            let luma = ((row[i] as u16 * 54 + row[i + 1] as u16 * 183 + row[i + 2] as u16 * 19)
                >> 8) as u8;
            let gx = (x >> shift) as u32;
            let g = match cfg.algo {
                GrainAlgorithm::Off => 0,
                GrainAlgorithm::FastHashLuma => hash_2d_i8(gx, y_seed),
                GrainAlgorithm::BlueNoiseDither => {
                    let bx = (gx.wrapping_add(cfg.seed) & 7) as usize;
                    let by = (gy.wrapping_add(cfg.seed >> 3) & 7) as usize;
                    (BLUE_NOISE_8X8[by][bx] as i32) << 2
                }
                GrainAlgorithm::OrganicHalide => {
                    let cell_shift = shift + 1;
                    let mask = (1usize << cell_shift) - 1;
                    let cx = (x >> cell_shift) as u32;
                    let cy = (y >> cell_shift) as u32;
                    let fx = (x & mask) as i32;
                    let fy = (y & mask) as i32;
                    let inv_x = (1i32 << cell_shift) - fx;
                    let inv_y = (1i32 << cell_shift) - fy;
                    let ys0 = cy.wrapping_mul(0x85EB_CA77).wrapping_add(seed_mix);
                    let ys1 = (cy + 1).wrapping_mul(0x85EB_CA77).wrapping_add(seed_mix);
                    let top = hash_2d_i8(cx, ys0) * inv_x + hash_2d_i8(cx + 1, ys0) * fx;
                    let bot = hash_2d_i8(cx, ys1) * inv_x + hash_2d_i8(cx + 1, ys1) * fx;
                    let smooth = (top * inv_y + bot * fy) >> (cell_shift * 2);
                    let fine_seed = (cfg.seed ^ 0x5A5A_5A5A).wrapping_mul(0xC2B2_AE3D);
                    let fine = hash_2d_i8(gx, gy.wrapping_mul(0x85EB_CA77).wrapping_add(fine_seed));
                    (smooth * 3 + fine) >> 2
                }
            };
            let delta = (g * scale_lut[luma as usize] as i32) >> 11;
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
