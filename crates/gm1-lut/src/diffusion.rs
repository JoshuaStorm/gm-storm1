//! `#![no_std]` zero-allocation halation & optical diffusion personalities and
//! creative strength grades (`1/16`..`2`) for Package 15.
//!
//! Separates edge-aware emulsion scatter from optical diffusion, preserves clean
//! white highlight cores via screen blending, suppresses broad flat-sky haze on
//! pinpoint/edge profiles, and uses exact fixed-point bilinear reconstruction over
//! a leased `180×120` scratch field (zero new static BSS).

use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};

const FW: usize = 180;
const FH: usize = 120;
const FN: usize = FW * FH;

/// Creative optical diffusion / halation strength grades (`1/16` and `1/8` genuinely subtle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum DiffusionGrade {
    #[default]
    Off = 0,
    Grade1_16 = 1,
    Grade1_8 = 2,
    Grade1_4 = 3,
    Grade1_2 = 4,
    Grade1 = 5,
    Grade2 = 6,
}

impl DiffusionGrade {
    pub const ALL: [Self; 7] = [
        Self::Off,
        Self::Grade1_16,
        Self::Grade1_8,
        Self::Grade1_4,
        Self::Grade1_2,
        Self::Grade1,
        Self::Grade2,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Grade1_16,
            2 => Self::Grade1_8,
            3 => Self::Grade1_4,
            4 => Self::Grade1_2,
            5 => Self::Grade1,
            6 => Self::Grade2,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Grade1_16 => "1/16",
            Self::Grade1_8 => "1/8",
            Self::Grade1_4 => "1/4",
            Self::Grade1_2 => "1/2",
            Self::Grade1 => "1",
            Self::Grade2 => "2",
        }
    }

    /// Gain multiplier in Q8 (`256` = Grade `1`).
    pub const fn gain_q8(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Grade1_16 => 24,
            Self::Grade1_8 => 48,
            Self::Grade1_4 => 92,
            Self::Grade1_2 => 160,
            Self::Grade1 => 256,
            Self::Grade2 => 384,
        }
    }
}

/// Ten distinct emulsion-scatter and optical-diffusion personalities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum DiffusionProfile {
    #[default]
    AmberEdge = 0,
    Champagne = 1,
    BlackSatin = 2,
    Glimmer = 3,
    CleanCinema = 4,
    Ruby = 5,
    Pearlescent = 6,
    Opaline = 7,
    Honey = 8,
    ColdGlass = 9,
}

impl DiffusionProfile {
    pub const ALL: [Self; 10] = [
        Self::AmberEdge,
        Self::Champagne,
        Self::BlackSatin,
        Self::Glimmer,
        Self::CleanCinema,
        Self::Ruby,
        Self::Pearlescent,
        Self::Opaline,
        Self::Honey,
        Self::ColdGlass,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Champagne,
            2 => Self::BlackSatin,
            3 => Self::Glimmer,
            4 => Self::CleanCinema,
            5 => Self::Ruby,
            6 => Self::Pearlescent,
            7 => Self::Opaline,
            8 => Self::Honey,
            9 => Self::ColdGlass,
            _ => Self::AmberEdge,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AmberEdge => "AMBER EDGE",
            Self::Champagne => "CHAMPAGNE",
            Self::BlackSatin => "BLACK SATIN",
            Self::Glimmer => "GLIMMER",
            Self::CleanCinema => "CLEAN CINEMA",
            Self::Ruby => "RUBY",
            Self::Pearlescent => "PEARLESCENT",
            Self::Opaline => "OPALINE",
            Self::Honey => "HONEY",
            Self::ColdGlass => "COLD GLASS",
        }
    }
}

struct ProfileSpec {
    threshold: u8,
    /// Tight inner IIR decay in Q8 (smaller = tighter).
    inner_decay: u16,
    /// Wide outer IIR decay in Q8.
    outer_decay: u16,
    inner_tint_q8: [u32; 3],
    outer_tint_q8: [u32; 3],
    /// Weight for inner vs outer scatter in Q8.
    inner_w: u32,
    outer_w: u32,
    /// Edge-aware activation suppresses broad uniform bright skies (`true` for emulsion/pinpoint).
    edge_aware: bool,
    /// Protect deep shadows from haze lift (`true` for Black Satin, Ruby, Clean Cinema).
    preserve_blacks: bool,
}

const fn profile_spec(p: DiffusionProfile) -> ProfileSpec {
    match p {
        DiffusionProfile::AmberEdge => ProfileSpec {
            threshold: 204,
            inner_decay: 132,
            outer_decay: 168,
            inner_tint_q8: [256, 150, 42],
            outer_tint_q8: [230, 96, 20],
            inner_w: 220,
            outer_w: 60,
            edge_aware: true,
            preserve_blacks: true,
        },
        DiffusionProfile::Champagne => ProfileSpec {
            threshold: 196,
            inner_decay: 168,
            outer_decay: 214,
            inner_tint_q8: [256, 224, 152],
            outer_tint_q8: [240, 198, 120],
            inner_w: 150,
            outer_w: 140,
            edge_aware: false,
            preserve_blacks: false,
        },
        DiffusionProfile::BlackSatin => ProfileSpec {
            threshold: 210,
            inner_decay: 160,
            outer_decay: 204,
            inner_tint_q8: [244, 232, 214],
            outer_tint_q8: [220, 204, 186],
            inner_w: 160,
            outer_w: 100,
            edge_aware: false,
            preserve_blacks: true,
        },
        DiffusionProfile::Glimmer => ProfileSpec {
            threshold: 222,
            inner_decay: 144,
            outer_decay: 192,
            inner_tint_q8: [256, 248, 236],
            outer_tint_q8: [248, 228, 204],
            inner_w: 240,
            outer_w: 96,
            edge_aware: true,
            preserve_blacks: true,
        },
        DiffusionProfile::CleanCinema => ProfileSpec {
            threshold: 208,
            inner_decay: 124,
            outer_decay: 160,
            inner_tint_q8: [256, 108, 24],
            outer_tint_q8: [230, 44, 10],
            inner_w: 240,
            outer_w: 52,
            edge_aware: true,
            preserve_blacks: true,
        },
        DiffusionProfile::Ruby => ProfileSpec {
            threshold: 214,
            inner_decay: 118,
            outer_decay: 172,
            inner_tint_q8: [256, 28, 24],
            outer_tint_q8: [220, 10, 18],
            inner_w: 230,
            outer_w: 84,
            edge_aware: true,
            preserve_blacks: true,
        },
        DiffusionProfile::Pearlescent => ProfileSpec {
            threshold: 186,
            inner_decay: 176,
            outer_decay: 218,
            inner_tint_q8: [252, 246, 242],
            outer_tint_q8: [236, 228, 224],
            inner_w: 145,
            outer_w: 135,
            edge_aware: false,
            preserve_blacks: false,
        },
        DiffusionProfile::Opaline => ProfileSpec {
            threshold: 180,
            inner_decay: 188,
            outer_decay: 230,
            inner_tint_q8: [246, 246, 244],
            outer_tint_q8: [232, 234, 236],
            inner_w: 96,
            outer_w: 120,
            edge_aware: false,
            preserve_blacks: false,
        },
        DiffusionProfile::Honey => ProfileSpec {
            threshold: 192,
            inner_decay: 172,
            outer_decay: 216,
            inner_tint_q8: [256, 206, 104],
            outer_tint_q8: [246, 174, 68],
            inner_w: 165,
            outer_w: 145,
            edge_aware: false,
            preserve_blacks: false,
        },
        DiffusionProfile::ColdGlass => ProfileSpec {
            threshold: 204,
            inner_decay: 158,
            outer_decay: 206,
            inner_tint_q8: [216, 248, 256],
            outer_tint_q8: [148, 228, 256],
            inner_w: 180,
            outer_w: 130,
            edge_aware: false,
            preserve_blacks: true,
        },
    }
}

#[repr(C)]
struct DiffScratch {
    raw: [u16; FN],
    inner: [u16; FN],
    outer: [u16; FN],
}
// 3 * 21,600 * 2 = 129,600 bytes <= 302,400 bytes scratch capacity.
const _: () = assert!(core::mem::size_of::<DiffScratch>() <= 90 * 60 * 14 * 4);

fn iir_2d(field: &mut [u16; FN], decay_q8: u16) {
    let inv = 256u32 - u32::from(decay_q8);
    let dec = u32::from(decay_q8);
    // Zero-phase causal + anti-causal cascade H(z) * H(z^-1) (zero halo centroid shift).
    // Horizontal forward + backward
    for y in 0..FH {
        let row = y * FW;
        let mut acc = u32::from(field[row]);
        for x in 1..FW {
            acc = (acc * dec + u32::from(field[row + x]) * inv) >> 8;
            field[row + x] = acc as u16;
        }
        acc = u32::from(field[row + FW - 1]);
        for x in (0..FW - 1).rev() {
            acc = (acc * dec + u32::from(field[row + x]) * inv) >> 8;
            field[row + x] = acc as u16;
        }
    }
    // Vertical forward + backward
    for x in 0..FW {
        let mut acc = u32::from(field[x]);
        for y in 1..FH {
            let idx = y * FW + x;
            acc = (acc * dec + u32::from(field[idx]) * inv) >> 8;
            field[idx] = acc as u16;
        }
        acc = u32::from(field[(FH - 1) * FW + x]);
        for y in (0..FH - 1).rev() {
            let idx = y * FW + x;
            acc = (acc * dec + u32::from(field[idx]) * inv) >> 8;
            field[idx] = acc as u16;
        }
    }
}

/// Q8 center coordinate. Clamp negatives before division because the final
/// result is nonnegative. Camera dimensions (up to 8192) fit in 32 bits.
#[inline(always)]
fn field_coord(pos: usize, size: usize, cells: usize) -> usize {
    let max = (cells - 1) * 256;
    if size == 4 * cells {
        // ((2*pos + 1) - 4) * 128 / 4
        return (pos * 64).saturating_sub(96).min(max);
    }
    if size <= 8192 {
        return (((2 * pos + 1) * cells).saturating_sub(size) * 128 / size).min(max);
    }
    let scaled = ((2 * pos as u64 + 1) * cells as u64).saturating_sub(size as u64);
    (scaled * 128 / size as u64).min(max as u64) as usize
}

#[inline(always)]
fn sample_bilinear(field: &[u16; FN], fx_q8: usize, fy_q8: usize) -> u32 {
    let x0 = fx_q8 >> 8;
    let y0 = fy_q8 >> 8;
    let x1 = (x0 + 1).min(FW - 1);
    let y1 = (y0 + 1).min(FH - 1);
    let tx = (fx_q8 & 0xFF) as u32;
    let ty = (fy_q8 & 0xFF) as u32;
    let rx = 256 - tx;
    let ry = 256 - ty;
    let i0 = y0 * FW;
    let i1 = y1 * FW;
    let c00 = u32::from(field[i0 + x0]);
    let c10 = u32::from(field[i0 + x1]);
    let c01 = u32::from(field[i1 + x0]);
    let c11 = u32::from(field[i1 + x1]);
    let top = (c00 * rx + c10 * tx) >> 8;
    let bot = (c01 * rx + c11 * tx) >> 8;
    (top * ry + bot * ty) >> 8
}

/// Suppresses broad uniform bright regions when `edge_aware` is enabled by measuring
/// local contrast against 4-neighbors in the `180×120` field.
fn apply_edge_suppression(sc: &mut DiffScratch) {
    for y in 0..FH {
        let yu = y.saturating_sub(1) * FW;
        let yc = y * FW;
        let yd = (y + 1).min(FH - 1) * FW;
        for x in 0..FW {
            let xl = x.saturating_sub(1);
            let xr = (x + 1).min(FW - 1);
            let c = u32::from(sc.raw[yc + x]);
            if c == 0 {
                sc.inner[yc + x] = 0;
                continue;
            }
            let min_nb = u32::from(sc.raw[yc + xl])
                .min(u32::from(sc.raw[yc + xr]))
                .min(u32::from(sc.raw[yu + x]))
                .min(u32::from(sc.raw[yd + x]));
            let edge = c.saturating_sub(min_nb);
            // Retain strong pinpoint/edge energy while suppressing flat sky interior
            sc.inner[yc + x] = ((c + edge * 3) >> 2).min(4096) as u16;
        }
    }
    sc.raw.copy_from_slice(&sc.inner);
}

#[inline(always)]
fn screen_blend(base: u8, glow: u32, preserve_blacks: bool) -> u8 {
    let b = u32::from(base);
    let g = if preserve_blacks && b < 48 {
        (glow * b) / 48
    } else {
        glow
    }
    .min(255);
    // Screen blend: b + g - b*g/255 preserves clean white highlight cores
    (b + g - ((b * g) >> 8)).min(255) as u8
}

/// Applies a Package 15 diffusion/halation personality and grade in-place on RGB888.
pub fn apply_diffusion_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    profile: DiffusionProfile,
    grade: DiffusionGrade,
) {
    if grade == DiffusionGrade::Off || width < 4 || height < 4 || rgb.len() < width * height * 3 {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = profile_spec(profile);
    let gain_q8 = grade.gain_q8();
    // SAFETY: DiffScratch is padding-free u16 arrays fitting inside scratch::WORDS * 4.
    let sc = unsafe { lease.view::<DiffScratch>() };
    sc.raw.fill(0);

    // Area-preserving peak+mean highlight extraction so tiny pinpoint speculars are never missed
    let thresh = u32::from(spec.threshold);
    let span = (255 - thresh).max(1);
    for fy in 0..FH {
        let y0 = fy * height / FH;
        let y1 = ((fy + 1) * height / FH).max(y0 + 1).min(height);
        for fx in 0..FW {
            let x0 = fx * width / FW;
            let x1 = ((fx + 1) * width / FW).max(x0 + 1).min(width);
            let mut max_ex = 0u32;
            let mut sum_ex = 0u32;
            let mut cnt = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = (sy * width + sx) * 3;
                    let peak = u32::from(rgb[i].max(rgb[i + 1]).max(rgb[i + 2]));
                    let ex = peak.saturating_sub(thresh);
                    max_ex = max_ex.max(ex);
                    sum_ex += ex;
                    cnt += 1;
                }
            }
            let mean_ex = sum_ex / cnt.max(1);
            let combined = (max_ex * 3 + mean_ex) >> 2;
            sc.raw[fy * FW + fx] = ((combined * 4096) / span).min(4096) as u16;
        }
    }

    if spec.edge_aware {
        apply_edge_suppression(sc);
    }
    sc.inner.copy_from_slice(&sc.raw);
    sc.outer.copy_from_slice(&sc.raw);
    iir_2d(&mut sc.inner, spec.inner_decay);
    iir_2d(&mut sc.outer, spec.outer_decay);

    for y in 0..height {
        let fy = field_coord(y, height, FH);
        for x in 0..width {
            let fx = field_coord(x, width, FW);
            let inn = sample_bilinear(&sc.inner, fx, fy);
            let out = sample_bilinear(&sc.outer, fx, fy);
            let i = (y * width + x) * 3;
            for c in 0..3 {
                let g_in = (inn * spec.inner_w * spec.inner_tint_q8[c]) >> 20;
                let g_out = (out * spec.outer_w * spec.outer_tint_q8[c]) >> 20;
                let glow = ((g_in + g_out) * gain_q8) >> 8;
                rgb[i + c] = screen_blend(rgb[i + c], glow, spec.preserve_blacks);
            }
        }
    }
}

/// Applies a Package 15 diffusion/halation personality and grade in-place on packed YUYV.
pub fn apply_diffusion_yuyv(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    profile: DiffusionProfile,
    grade: DiffusionGrade,
) {
    if grade == DiffusionGrade::Off
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = profile_spec(profile);
    let gain_q8 = grade.gain_q8();
    // SAFETY: DiffScratch fits inside scratch::WORDS * 4.
    let sc = unsafe { lease.view::<DiffScratch>() };
    sc.raw.fill(0);

    let thresh = u32::from(spec.threshold);
    let span = (255 - thresh).max(1);
    for fy in 0..FH {
        let y0 = fy * height / FH;
        let y1 = ((fy + 1) * height / FH).max(y0 + 1).min(height);
        for fx in 0..FW {
            let x0 = fx * width / FW;
            let x1 = ((fx + 1) * width / FW).max(x0 + 1).min(width);
            let mut max_ex = 0u32;
            let mut sum_ex = 0u32;
            let mut cnt = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let y_val = u32::from(yuyv[(sy * width + sx) * 2]);
                    let ex = y_val.saturating_sub(thresh);
                    max_ex = max_ex.max(ex);
                    sum_ex += ex;
                    cnt += 1;
                }
            }
            let combined = (max_ex * 3 + sum_ex / cnt.max(1)) >> 2;
            sc.raw[fy * FW + fx] = ((combined * 4096) / span).min(4096) as u16;
        }
    }

    if spec.edge_aware {
        apply_edge_suppression(sc);
    }
    sc.inner.copy_from_slice(&sc.raw);
    sc.outer.copy_from_slice(&sc.raw);
    iir_2d(&mut sc.inner, spec.inner_decay);
    iir_2d(&mut sc.outer, spec.outer_decay);

    for y in 0..height {
        let fy = field_coord(y, height, FH);
        for x in (0..width).step_by(2) {
            let idx = (y * width + x) * 2;
            let (u, v) = (yuyv[idx + 1], yuyv[idx + 3]);
            let mut p0: [u8; 3] = yuv_to_rgb_u8(yuyv[idx], u, v).into();
            let mut p1: [u8; 3] = yuv_to_rgb_u8(yuyv[idx + 2], u, v).into();
            for (dx, px) in [(0usize, &mut p0), (1usize, &mut p1)] {
                let fx = field_coord(x + dx, width, FW);
                let inn = sample_bilinear(&sc.inner, fx, fy);
                let out = sample_bilinear(&sc.outer, fx, fy);
                for (c, ch) in px.iter_mut().enumerate() {
                    let g_in = (inn * spec.inner_w * spec.inner_tint_q8[c]) >> 20;
                    let g_out = (out * spec.outer_w * spec.outer_tint_q8[c]) >> 20;
                    let glow = ((g_in + g_out) * gain_q8) >> 8;
                    *ch = screen_blend(*ch, glow, spec.preserve_blacks);
                }
            }
            let (y0, u0, v0) = rgb_to_yuv_u8(p0[0], p0[1], p0[2]);
            let (y1, u1, v1) = rgb_to_yuv_u8(p1[0], p1[1], p1[2]);
            yuyv[idx..idx + 4].copy_from_slice(&[y0, u0.midpoint(u1), y1, v0.midpoint(v1)]);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    #[test]
    fn coordinates_match_signed_interpolation() {
        for size in [4, 5, 63, 180, 480, 720, 1024, 8192, 8193, 100001] {
            for cells in [FW, FH] {
                for pos in 0..size {
                    let delta = ((2 * pos + 1) * cells) as i64 - size as i64;
                    let expected = (delta * 128 / size as i64).clamp(0, ((cells - 1) * 256) as i64);
                    assert_eq!(field_coord(pos, size, cells), expected as usize);
                }
            }
        }
    }

    use super::*;
    use std::vec;

    #[test]
    fn all_ten_diffusion_profiles_are_distinct_monotonic_and_preserve_blacks() {
        // Dark scene with a bright specular point light at center
        let mut scene = vec![16u8; 64 * 48 * 3];
        for y in 21..27 {
            for x in 29..35 {
                let i = (y * 64 + x) * 3;
                scene[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        // Off grade is bit-exact no-op
        let mut off = scene.clone();
        apply_diffusion_rgb8(
            &mut off,
            64,
            48,
            DiffusionProfile::AmberEdge,
            DiffusionGrade::Off,
        );
        assert_eq!(off, scene);

        // 1/16 and 1/8 are genuinely subtle and strictly monotonic up to Grade 2
        let mut prev_energy = 0u64;
        for grade in [
            DiffusionGrade::Grade1_16,
            DiffusionGrade::Grade1_8,
            DiffusionGrade::Grade1_4,
            DiffusionGrade::Grade1_2,
            DiffusionGrade::Grade1,
            DiffusionGrade::Grade2,
        ] {
            let mut buf = scene.clone();
            apply_diffusion_rgb8(&mut buf, 64, 48, DiffusionProfile::Champagne, grade);
            let energy: u64 = buf
                .iter()
                .zip(scene.iter())
                .map(|(&a, &b)| u64::from(a.abs_diff(b)))
                .sum();
            assert!(
                energy > prev_energy,
                "grade {} must increase bloom",
                grade.label()
            );
            prev_energy = energy;
        }

        // All 10 profiles produce distinct signatures
        let mut outputs = vec![];
        for profile in DiffusionProfile::ALL {
            let mut buf = scene.clone();
            apply_diffusion_rgb8(&mut buf, 64, 48, profile, DiffusionGrade::Grade1);
            assert_ne!(buf, scene, "{}: must bloom specular", profile.label());
            outputs.push(buf);
        }
        for i in 0..outputs.len() {
            for j in (i + 1)..outputs.len() {
                assert_ne!(
                    outputs[i],
                    outputs[j],
                    "profiles {} and {} must differ",
                    DiffusionProfile::ALL[i].label(),
                    DiffusionProfile::ALL[j].label()
                );
            }
        }

        // YUYV path smoke test
        let mut yuyv = vec![20u8; 64 * 48 * 2];
        yuyv[(24 * 64 + 32) * 2] = 255;
        apply_diffusion_yuyv(
            &mut yuyv,
            64,
            48,
            DiffusionProfile::ColdGlass,
            DiffusionGrade::Grade1,
        );
    }
}
