//! `#![no_std]` Fuji-style film grain simulation (`FastHashLuma`, `OrganicHalide`, `BlueNoiseDither`).
//!
//! Uses true Central-Limit-Theorem Gaussian noise + isotropic separable `[1, 2, 1]` band-pass
//! filtering over a seamless `64×64` periodic tile (zero `2×2` pixel blocks, zero `8×8`
//! checkerboard weave) with an authentic film-density response curve that peaks in midtones
//! and tapers cleanly to zero in specular highlights. Accelerated by an 8-pixel ARMv7-A NEON
//! YUYV kernel (`~4.5–5.0 insns/px`).

/// Selectable film grain simulation algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainAlgorithm {
    #[default]
    Off = 0,
    /// Crisp Gaussian micro-grain (Small) or light isotropic grain (Large); Fuji Acros style.
    FastHashLuma = 1,
    /// Multi-scale band-pass silver-halide clumping; Fuji Classic Chrome / Tri-X style.
    OrganicHalide = 2,
    /// True 64×64 high-pass blue-noise grain (zero checkerboard); silky low-ISO micro-texture.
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
            Self::FastHashLuma => "HASH",
            Self::OrganicHalide => "HALIDE",
            Self::BlueNoiseDither => "BLUE",
        }
    }
}

/// Fuji-style grain strength (`Off`, `Weak`, `Strong`).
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
            Self::Weak => 11,
            Self::Strong => 22,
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

/// Fuji-style grain particle size (`Small`, `Large`).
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

/// Fast 2D integer hash returning a uniform signed value in `-128..=+127`.
#[inline(always)]
fn hash_2d_i8(x: u32, y_seed: u32) -> i32 {
    let mut h = x.wrapping_mul(0x9E37_79B1).wrapping_add(y_seed);
    h ^= h >> 15;
    h = h.wrapping_mul(0x27D4_EB2D);
    ((h >> 24) as i32) - 128
}

/// Approximate Gaussian random variate (`σ ≈ 74`, centered at 0) by summing 4 independent
/// uniform integer hashes (Central Limit Theorem) — eliminates harsh salt-and-pepper outliers.
#[inline(always)]
fn gauss_2d_i16(x: u32, y: u32, seed: u32) -> i16 {
    let s0 = y.wrapping_mul(0x85EB_CA77).wrapping_add(seed);
    let s1 = y.wrapping_mul(0xC2B2_AE3D).wrapping_add(seed ^ 0x1B87_3593);
    let s2 = (y ^ 0x5A)
        .wrapping_mul(0x27D4_EB2D)
        .wrapping_add(seed ^ 0x9E37_79B1);
    let s3 = (y.wrapping_add(19))
        .wrapping_mul(0x1656_67B1)
        .wrapping_add(seed ^ 0x517C_C1B7);
    let sum = hash_2d_i8(x, s0)
        + hash_2d_i8(x.wrapping_add(37), s1)
        + hash_2d_i8(x.wrapping_add(73), s2)
        + hash_2d_i8(x.wrapping_add(113), s3);
    (sum >> 1) as i16
}

/// Single separable periodic `[1, 2, 1] / 4` isotropic 3×3 Gaussian blur pass over a `64×64` tile.
fn blur_64x64_pass(src: &[i16; 4096], dst: &mut [i16; 4096]) {
    let mut tmp = [0i16; 4096];
    // Horizontal pass
    for y in 0..64 {
        let r = y * 64;
        for x in 0..64 {
            let l = src[r + ((x + 63) & 63)] as i32;
            let c = src[r + x] as i32;
            let ri = src[r + ((x + 1) & 63)] as i32;
            tmp[r + x] = ((l + (c << 1) + ri + 2) >> 2) as i16;
        }
    }
    // Vertical pass
    for y in 0..64 {
        let ru = ((y + 63) & 63) * 64;
        let rc = y * 64;
        let rd = ((y + 1) & 63) * 64;
        for x in 0..64 {
            let u = tmp[ru + x] as i32;
            let c = tmp[rc + x] as i32;
            let d = tmp[rd + x] as i32;
            dst[rc + x] = ((u + (c << 1) + d + 2) >> 2) as i16;
        }
    }
}

/// Builds a seamless `64×64` Fuji-grade periodic `i8` grain tile once per frame.
/// All 3 algorithms use true Gaussian noise and isotropic `[1, 2, 1]` spatial filtering
/// (never `>> 1` pixel doubling and never repeating `8×8` checkerboards).
fn build_grain_tile_64x64(algo: GrainAlgorithm, size: GrainSize, seed: u32) -> [i8; 4096] {
    let mut g0 = [0i16; 4096];
    let s = seed.wrapping_mul(0xC2B2_AE3D);
    for y in 0..64u32 {
        let r = (y as usize) * 64;
        for x in 0..64u32 {
            g0[r + x as usize] = gauss_2d_i16(x, y, s);
        }
    }

    let mut tile = [0i8; 4096];
    match (algo, size) {
        (GrainAlgorithm::Off, _) => {}
        (GrainAlgorithm::FastHashLuma, GrainSize::Small) => {
            // Crisp pure Gaussian micro-grain (Fuji Acros 100 style)
            for i in 0..4096 {
                tile[i] = ((g0[i] as i32 * 3) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Large) => {
            // 1-pass isotropic Gaussian blur (variance-compensated) -> round ~1.5 px grain
            let mut b1 = [0i16; 4096];
            blur_64x64_pass(&g0, &mut b1);
            for i in 0..4096 {
                tile[i] = ((b1[i] as i32 * 3) >> 1).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::OrganicHalide, GrainSize::Small) => {
            // 1-pass isotropic halide clumps blended with Gaussian micro-bite
            let mut b1 = [0i16; 4096];
            blur_64x64_pass(&g0, &mut b1);
            for i in 0..4096 {
                let v = (b1[i] as i32 * 5 + g0[i] as i32) >> 2;
                tile[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::OrganicHalide, GrainSize::Large) => {
            // 2-pass isotropic silver-halide clumps + 1-pass structure (round ~2.4 px clumps, zero blocks)
            let mut b1 = [0i16; 4096];
            let mut b2 = [0i16; 4096];
            blur_64x64_pass(&g0, &mut b1);
            blur_64x64_pass(&b1, &mut b2);
            for i in 0..4096 {
                let v = (b2[i] as i32 * 7 + b1[i] as i32 * 2) >> 2;
                tile[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Small) => {
            // True 64×64 high-pass blue noise: `gauss - blur1(gauss)` (silky, zero checkerboard!)
            let mut b1 = [0i16; 4096];
            blur_64x64_pass(&g0, &mut b1);
            for i in 0..4096 {
                let hp = (g0[i] as i32 - b1[i] as i32) * 5;
                tile[i] = (hp >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Large) => {
            // Band-pass Difference-of-Gaussians (`blur1 - blur2`) -> smooth organic mid-freq blue noise
            let mut b1 = [0i16; 4096];
            let mut b2 = [0i16; 4096];
            blur_64x64_pass(&g0, &mut b1);
            blur_64x64_pass(&b1, &mut b2);
            for i in 0..4096 {
                let dog = (b1[i] as i32 - b2[i] as i32) * 7;
                tile[i] = (dog >> 1).clamp(-127, 127) as i8;
            }
        }
    }
    tile
}

/// Builds a 256-entry authentic film-density response LUT:
/// `bell(y) = (y * (255 - y)) >> 6` peaks at midtones (`254` at `Y=128`) and tapers cleanly
/// to `0` in pure shadows (`Y=0`) and specular highlights (`Y=255`) so skies/sunstars stay clean.
#[inline]
fn build_luma_scale_lut(amp: i32) -> [u16; 256] {
    let mut lut = [0u16; 256];
    for (y, slot) in lut.iter_mut().enumerate() {
        let yi = y as i32;
        let bell = (yi * (255 - yi)) >> 6;
        *slot = ((amp * bell) >> 4) as u16;
    }
    lut
}

#[inline(always)]
fn add_delta_u8(val: u8, g: i32, scale_lut: &[u16; 256]) -> u8 {
    // SAFETY: `val` is `u8` (0..=255), always in bounds of `scale_lut: [u16; 256]`.
    let scale = unsafe { *scale_lut.get_unchecked(val as usize) } as i32;
    (val as i32 + ((g * scale) >> 11)).clamp(0, 255) as u8
}

/// ARMv7-A NEON 8-pixel (16-byte YUYV) luminance-weighted film grain kernel.
///
/// Computes exact highlight-clean parabolic film density `bell(Y) = (Y * (255 - Y)) >> 6`,
/// scales 8 signed `i8` grain samples by `amp`, saturates `Y + delta` to `[0, 255]`, and
/// preserves chroma `UV` untouched. Uses only caller-saved `d0..d7` (soft-float C-ABI safe).
///
/// # Safety
/// - `yuyv_ptr` must point to at least 16 writable bytes.
/// - `noise_ptr` must point to at least 8 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_8px_neon(yuyv_ptr: *mut u8, noise_ptr: *const i8, amp: i32) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1}}, [{yuyv}]",
        "vld1.8 {{d2}}, [{noise}]",
        "vdup.8 d6, {amp}",
        "vmvn d3, d0",
        "vmull.u8 q2, d0, d3",
        "vshr.u16 q2, q2, #6",
        "vshl.i16 q2, q2, #7",
        "vmull.s8 q1, d2, d6",
        "vqdmulh.s16 q1, q1, q2",
        "vshr.s16 q1, q1, #7",
        "vmovl.u8 q2, d0",
        "vadd.i16 q2, q2, q1",
        "vqmovun.s16 d0, q2",
        "vst2.8 {{d0, d1}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        noise = in(reg) noise_ptr,
        amp = in(reg) amp,
        options(nostack),
    );
}

/// Applies a 64-byte periodic signed `i8` noise row across a YUYV scanline using 8-pixel NEON.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline]
fn apply_periodic_64_row_yuyv_neon(
    row: &mut [u8],
    tile_row_64: &[i8; 64],
    x_phase: usize,
    amp: i32,
) {
    let mut doubled = [0i8; 128];
    doubled[..64].copy_from_slice(tile_row_64);
    doubled[64..].copy_from_slice(tile_row_64);

    let mut off = 0usize;
    let mut tx = x_phase & 63;
    let n16 = row.len() & !15;
    while off < n16 {
        // SAFETY: `off + 16 <= row.len()` and `tx + 8 <= 71 < 128`.
        unsafe {
            apply_grain_yuyv_8px_neon(row.as_mut_ptr().add(off), doubled.as_ptr().add(tx), amp);
        }
        off += 16;
        tx = (tx + 8) & 63;
    }
    if off < row.len() {
        let scale_lut = build_luma_scale_lut(amp);
        for (p, pair) in row[off..].chunks_exact_mut(4).enumerate() {
            let i0 = (tx + p * 2) & 63;
            pair[0] = add_delta_u8(pair[0], doubled[i0] as i32, &scale_lut);
            pair[2] = add_delta_u8(pair[2], doubled[(i0 + 1) & 63] as i32, &scale_lut);
        }
    }
}

/// Applies Fuji-style luminance-weighted film grain in-place to a packed YUYV (`YUV422`) buffer.
/// Operates directly on the Y channel (zero YUV↔RGB overhead), accelerated by 8-pixel ARMv7-A NEON.
pub fn apply_grain_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width < 2 || height == 0 {
        return;
    }
    let row_bytes = width * 2;
    let tile = build_grain_tile_64x64(cfg.algo, cfg.size, cfg.seed);

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
            let base = (y & 63) * 64;
            let tile_row: &[i8; 64] = (&tile[base..base + 64]).try_into().unwrap();
            let x_phase = ((y >> 6) * 23) & 63;
            apply_periodic_64_row_yuyv_neon(row, tile_row, x_phase, amp);
        }
        return;
    }

    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let scale_lut = build_luma_scale_lut(amp);
        for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
            let tile_row = &tile[(y & 63) * 64..(y & 63) * 64 + 64];
            let x_phase = ((y >> 6) * 23) & 63;
            for (p, pair) in row.chunks_exact_mut(4).enumerate() {
                let tx0 = (p * 2 + x_phase) & 63;
                let tx1 = (tx0 + 1) & 63;
                // SAFETY: `tx0, tx1` masked to `0..64`, `tile_row.len() == 64`.
                let (g0, g1) = unsafe {
                    (
                        *tile_row.get_unchecked(tx0) as i32,
                        *tile_row.get_unchecked(tx1) as i32,
                    )
                };
                pair[0] = add_delta_u8(pair[0], g0, &scale_lut);
                pair[2] = add_delta_u8(pair[2], g1, &scale_lut);
            }
        }
    }
}

/// Applies Fuji-style luminance-weighted film grain in-place to an interleaved RGB888 buffer.
pub fn apply_grain_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width == 0 || height == 0 {
        return;
    }
    let scale_lut = build_luma_scale_lut(amp);
    let row_bytes = width * 3;
    let tile = build_grain_tile_64x64(cfg.algo, cfg.size, cfg.seed);

    for (y, row) in rgb.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let tile_row = &tile[(y & 63) * 64..(y & 63) * 64 + 64];
        let x_phase = ((y >> 6) * 23) & 63;
        for (x, px) in row.chunks_exact_mut(3).enumerate() {
            let luma = ((px[0] as u16 * 54 + px[1] as u16 * 183 + px[2] as u16 * 19) >> 8) as u8;
            // SAFETY: `(x + x_phase) & 63 < 64` and `luma <= 255`.
            let (g, scale) = unsafe {
                (
                    *tile_row.get_unchecked((x + x_phase) & 63) as i32,
                    *scale_lut.get_unchecked(luma as usize) as i32,
                )
            };
            let delta = (g * scale) >> 11;
            px[0] = (px[0] as i32 + delta).clamp(0, 255) as u8;
            px[1] = (px[1] as i32 + delta).clamp(0, 255) as u8;
            px[2] = (px[2] as i32 + delta).clamp(0, 255) as u8;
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

        // Specular highlights (Y = 255) stay completely clean (zero highlight speckling)
        let mut white_yuyv = vec![255u8; 64 * 16 * 2];
        apply_grain_yuyv(
            &mut white_yuyv,
            64,
            16,
            GrainConfig {
                algo: GrainAlgorithm::OrganicHalide,
                strength: GrainStrength::Strong,
                size: GrainSize::Large,
                seed: 7,
            },
        );
        assert!(white_yuyv.iter().step_by(2).all(|&y| y == 255));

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
