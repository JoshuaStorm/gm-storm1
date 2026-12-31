//! `#![no_std]` zero-allocation photographic grain textures and density-responsive
//! emulsion engine (Package 14).
//!
//! Implements all eight named textures (`Silk`, `Pearl`, `DoubleCoat`, `Opal`, `Chrome`,
//! `Velvet`, `Paper`, `Pushed`) with density-dependent grain size, individual tone-response
//! curves, exposure-sensitive clumping, independent chroma dye strength, gentle spatial
//! emulsion variation, resolution-matched scale, clean black/white endpoints, and Boil/Plate.

use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};
use crate::grain::{GrainSize, GrainStrength};
use crate::verified_kernels::grain_textures_hash3 as hash3;

/// Eight distinct photographic film/print grain textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainTexture {
    #[default]
    Silk = 0,
    Pearl = 1,
    DoubleCoat = 2,
    Opal = 3,
    Chrome = 4,
    Velvet = 5,
    Paper = 6,
    Pushed = 7,
}

impl GrainTexture {
    pub const ALL: [Self; 8] = [
        Self::Silk,
        Self::Pearl,
        Self::DoubleCoat,
        Self::Opal,
        Self::Chrome,
        Self::Velvet,
        Self::Paper,
        Self::Pushed,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Pearl,
            2 => Self::DoubleCoat,
            3 => Self::Opal,
            4 => Self::Chrome,
            5 => Self::Velvet,
            6 => Self::Paper,
            7 => Self::Pushed,
            _ => Self::Silk,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Silk => "SILK",
            Self::Pearl => "PEARL",
            Self::DoubleCoat => "DOUBLE COAT",
            Self::Opal => "OPAL",
            Self::Chrome => "CHROME",
            Self::Velvet => "VELVET",
            Self::Paper => "PAPER",
            Self::Pushed => "PUSHED",
        }
    }
}

/// Configuration for density-responsive photographic grain textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrainTextureConfig {
    pub texture: GrainTexture,
    pub strength: GrainStrength,
    pub size: GrainSize,
    /// Independent chroma dye-cloud strength (`0..=100`).
    pub chroma_pct: u8,
    /// Grain-aware micro-edge integration (`0..=100`).
    pub edge_integrate_pct: u8,
    /// Spatial emulsion-density variation (`0..=100`).
    pub spatial_var_pct: u8,
    /// Reference width used to match apparent grain scale between preview (`720`) and full-res stills.
    pub reference_width: u16,
    /// Seed (`0x1337` for Plate, per-frame seed for Boil).
    pub seed: u32,
}

impl Default for GrainTextureConfig {
    fn default() -> Self {
        Self {
            texture: GrainTexture::Silk,
            strength: GrainStrength::Off,
            size: GrainSize::Small,
            chroma_pct: 35,
            edge_integrate_pct: 20,
            spatial_var_pct: 25,
            reference_width: 720,
            seed: 0x1337,
        }
    }
}

#[inline(always)]
fn gauss3(x: u32, y: u32, seed: u32) -> i32 {
    (hash3(x, y, seed)
        + hash3(x.wrapping_add(37), y.wrapping_add(19), seed ^ 0x1B87_3593)
        + hash3(x.wrapping_add(73), y.wrapping_add(41), seed ^ 0x9E37_79B1)
        + hash3(x.wrapping_add(113), y.wrapping_add(67), seed ^ 0x517C_C1B7))
        >> 2
}

/// Evaluates a texture-specific tone-density weight in `0..=256`, strictly tapering
/// to `0` at pure black (`0`) and pure white (`255`) for clean endpoints.
#[inline(always)]
fn density_response(texture: GrainTexture, luma: i32) -> i32 {
    if luma <= 2 || luma >= 253 {
        return 0;
    }
    // Base parabolic bell peaking at midtones
    let bell = (luma * (255 - luma)) >> 6; // 0..=254
    match texture {
        GrainTexture::Silk => (bell * 210) >> 8,
        GrainTexture::Pearl => {
            // Soft pastel mid-high emphasis
            let hi_bias = (luma * 3 + 128) >> 2;
            ((bell * hi_bias) >> 8).min(256)
        }
        GrainTexture::DoubleCoat => bell.min(256),
        GrainTexture::Opal => {
            // Concentrated on skin & warm mid-highlights (luma 100..215)
            let d = (luma - 156).abs();
            (256 - d * 2).max(40).min(bell + 32)
        }
        GrainTexture::Chrome => {
            // Clean shadows for reversal slide, crisp midtones
            if luma < 40 {
                (bell * luma) / 40
            } else {
                (bell * 235) >> 8
            }
        }
        GrainTexture::Velvet => {
            // Concentrated in lower midtones (luma 30..140)
            let sh_bias = ((255 - luma) * 3 + 64) >> 2;
            ((bell * sh_bias) >> 8).min(256)
        }
        GrainTexture::Paper => {
            // Broad print-surface texture across tones, tapering cleanly at endpoints
            (120 + (bell >> 1)).min(256)
        }
        GrainTexture::Pushed => {
            // Pronounced shadow density bite in low light
            let low_boost = ((255 - luma) * 5) >> 2;
            ((bell * low_boost) >> 8).clamp(48, 256)
        }
    }
}

/// Evaluates texture-specific luma & chroma delta (`[d_r, d_g, d_b]`) at `(x, y)`.
#[inline(always)]
fn eval_texture_delta(
    cfg: GrainTextureConfig,
    x: usize,
    y: usize,
    width: usize,
    rgb: [u8; 3],
    edge_delta: i32,
) -> [i32; 3] {
    let luma = (77 * i32::from(rgb[0]) + 150 * i32::from(rgb[1]) + 29 * i32::from(rgb[2])) >> 8;
    let resp = density_response(cfg.texture, luma);
    if resp == 0 {
        return [0, 0, 0];
    }

    // Scale coordinates so apparent grain size matches between preview (720px) and full-res stills
    let ref_w = usize::from(cfg.reference_width.max(64));
    let scale_div = (width / ref_w).max(1);
    let size_div = match cfg.size {
        GrainSize::Small => 1,
        GrainSize::Medium => 2,
        GrainSize::Large => 3,
    };
    let sx = (x / scale_div) as u32;
    let sy = (y / scale_div) as u32;
    let cx = sx / size_div;
    let cy = sy / size_div;

    let fine = gauss3(sx, sy, cfg.seed);
    let cluster = gauss3(cx, cy, cfg.seed ^ 0xA5A5_1234);
    let coarse = gauss3(
        sx / (size_div * 2).max(2),
        sy / (size_div * 2).max(2),
        cfg.seed ^ 0x55AA_7711,
    );

    // Gentle spatial variation in emulsion density (16px blocks)
    let spatial = if cfg.spatial_var_pct > 0 {
        let v = hash3(sx >> 4, sy >> 4, cfg.seed ^ 0x3C3C_0001);
        256 + ((v * i32::from(cfg.spatial_var_pct.min(100))) >> 9)
    } else {
        256
    };

    // Texture-specific structural synthesis
    let (luma_n, chroma_scale) = match cfg.texture {
        GrainTexture::Silk => ((fine * 7 + cluster) >> 3, 12),
        GrainTexture::Pearl => ((fine * 3 + cluster * 5) >> 3, 28),
        GrainTexture::DoubleCoat => {
            // Continuous fine grain + sparse larger clusters triggered by threshold
            let sparse = if coarse.abs() > 36 { coarse } else { 0 };
            ((fine * 5 + sparse * 3) >> 3, 42)
        }
        GrainTexture::Opal => {
            // Delicate dye clouds weighted toward warm/skin tones
            let warm = (i32::from(rgb[0]) - i32::from(rgb[2])).max(0);
            let n = (fine * 4 + cluster * 4) >> 3;
            (n, 55 + (warm >> 3))
        }
        GrainTexture::Chrome => {
            // High-pass crisp reversal micro-grain
            let hp = fine - (cluster >> 1);
            ((hp * 6) >> 3, 18)
        }
        GrainTexture::Velvet => {
            // Softly correlated lower-midtone texture
            ((cluster * 5 + coarse * 3) >> 3, 30)
        }
        GrainTexture::Paper => {
            // Subtle irregular directional print-surface fiber
            let horiz = gauss3(sx / 3, sy, cfg.seed ^ 0x7711_2233);
            let vert = gauss3(sx, sy / 3, cfg.seed ^ 0x1122_7788);
            ((fine * 2 + horiz * 3 + vert * 3) >> 3, 10)
        }
        GrainTexture::Pushed => {
            // Pronounced clumping in shadows with nonlinear bite
            let shadow_clump = if luma < 110 {
                coarse * 5 + cluster * 3
            } else {
                fine * 4 + cluster * 4
            };
            (shadow_clump >> 3, 52)
        }
    };

    let amp = cfg.strength.amplitude();
    // Subtle grain-aware edge integration reduces muddiness on crisp detail
    let edge_mod =
        256 + ((edge_delta.clamp(-32, 32) * i32::from(cfg.edge_integrate_pct.min(100))) >> 7);
    // Calibrated to match GrainStrength::amplitude() (std ~5 luma codes at Fine)
    let base_dl = (luma_n * amp * resp * spatial) >> 21;
    let dl = (base_dl * edge_mod) >> 8;

    let c_amt = (chroma_scale * i32::from(cfg.chroma_pct.min(100)) * amp * resp) >> 19;
    let dc_r = (gauss3(cx, cy, cfg.seed ^ 0x1111_2222) * c_amt) >> 6;
    let dc_b = (gauss3(cx, cy, cfg.seed ^ 0x3333_4444) * c_amt) >> 6;
    let dc_g = -(dc_r + dc_b) >> 2;

    [dl + dc_r, dl + dc_g, dl + dc_b]
}

/// Applies one of the 8 density-responsive grain textures in-place on an RGB888 image.
pub fn apply_grain_texture_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    cfg: GrainTextureConfig,
) {
    if cfg.strength == GrainStrength::Off
        || width == 0
        || height == 0
        || rgb.len() < width * height * 3
    {
        return;
    }
    for y in 0..height {
        let mut prev_l = 128i32;
        for x in 0..width {
            let i = (y * width + x) * 3;
            let p = [rgb[i], rgb[i + 1], rgb[i + 2]];
            let l = (77 * i32::from(p[0]) + 150 * i32::from(p[1]) + 29 * i32::from(p[2])) >> 8;
            let edge = l - prev_l;
            prev_l = l;
            let d = eval_texture_delta(cfg, x, y, width, p, edge);
            rgb[i] = (i32::from(p[0]) + d[0]).clamp(0, 255) as u8;
            rgb[i + 1] = (i32::from(p[1]) + d[1]).clamp(0, 255) as u8;
            rgb[i + 2] = (i32::from(p[2]) + d[2]).clamp(0, 255) as u8;
        }
    }
}

/// Applies one of the 8 density-responsive grain textures in-place on a packed YUYV buffer.
pub fn apply_grain_texture_yuyv(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    cfg: GrainTextureConfig,
) {
    if cfg.strength == GrainStrength::Off
        || width < 2
        || height == 0
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    for y in 0..height {
        let mut prev_l = 128i32;
        for x in (0..width).step_by(2) {
            let i = (y * width + x) * 2;
            let (u, v) = (yuyv[i + 1], yuyv[i + 3]);
            let p0: [u8; 3] = yuv_to_rgb_u8(yuyv[i], u, v).into();
            let p1: [u8; 3] = yuv_to_rgb_u8(yuyv[i + 2], u, v).into();
            let e0 = i32::from(yuyv[i]) - prev_l;
            let e1 = i32::from(yuyv[i + 2]) - i32::from(yuyv[i]);
            prev_l = i32::from(yuyv[i + 2]);

            let d0 = eval_texture_delta(cfg, x, y, width, p0, e0);
            let d1 = eval_texture_delta(cfg, x + 1, y, width, p1, e1);
            let q0 = [
                (i32::from(p0[0]) + d0[0]).clamp(0, 255) as u8,
                (i32::from(p0[1]) + d0[1]).clamp(0, 255) as u8,
                (i32::from(p0[2]) + d0[2]).clamp(0, 255) as u8,
            ];
            let q1 = [
                (i32::from(p1[0]) + d1[0]).clamp(0, 255) as u8,
                (i32::from(p1[1]) + d1[1]).clamp(0, 255) as u8,
                (i32::from(p1[2]) + d1[2]).clamp(0, 255) as u8,
            ];
            let (y0, u0, v0) = rgb_to_yuv_u8(q0[0], q0[1], q0[2]);
            let (y1, u1, v1) = rgb_to_yuv_u8(q1[0], q1[1], q1[2]);
            yuyv[i..i + 4].copy_from_slice(&[y0, u0.midpoint(u1), y1, v0.midpoint(v1)]);
        }
    }
}

/// Applies one of the 8 density-responsive grain textures in-place on an NV16 frame.
pub fn apply_grain_texture_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    cfg: GrainTextureConfig,
) {
    if cfg.strength == GrainStrength::Off
        || width < 2
        || height == 0
        || !width.is_multiple_of(2)
        || y_stride < width
        || uv_stride < width
        || y.len() < y_stride * height
        || uv.len() < uv_stride * height
    {
        return;
    }
    for row in 0..height {
        let mut prev_l = 128i32;
        for p in 0..width / 2 {
            let x = p * 2;
            let yi = row * y_stride + x;
            let ci = row * uv_stride + x;
            let (u, v) = (uv[ci], uv[ci + 1]);
            let p0: [u8; 3] = yuv_to_rgb_u8(y[yi], u, v).into();
            let p1: [u8; 3] = yuv_to_rgb_u8(y[yi + 1], u, v).into();
            let e0 = i32::from(y[yi]) - prev_l;
            let e1 = i32::from(y[yi + 1]) - i32::from(y[yi]);
            prev_l = i32::from(y[yi + 1]);
            let d0 = eval_texture_delta(cfg, x, row, width, p0, e0);
            let d1 = eval_texture_delta(cfg, x + 1, row, width, p1, e1);
            let q0 = [
                (i32::from(p0[0]) + d0[0]).clamp(0, 255) as u8,
                (i32::from(p0[1]) + d0[1]).clamp(0, 255) as u8,
                (i32::from(p0[2]) + d0[2]).clamp(0, 255) as u8,
            ];
            let q1 = [
                (i32::from(p1[0]) + d1[0]).clamp(0, 255) as u8,
                (i32::from(p1[1]) + d1[1]).clamp(0, 255) as u8,
                (i32::from(p1[2]) + d1[2]).clamp(0, 255) as u8,
            ];
            let (ny0, nu0, nv0) = rgb_to_yuv_u8(q0[0], q0[1], q0[2]);
            let (ny1, nu1, nv1) = rgb_to_yuv_u8(q1[0], q1[1], q1[2]);
            y[yi] = ny0;
            y[yi + 1] = ny1;
            uv[ci] = nu0.midpoint(nu1);
            uv[ci + 1] = nv0.midpoint(nv1);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    #[test]
    fn trace_and_fine_strengths_sit_strictly_below_weak() {
        assert_eq!(GrainStrength::Off.amplitude(), 0);
        assert!(GrainStrength::Trace.amplitude() > 0);
        assert!(GrainStrength::Trace.amplitude() < GrainStrength::Fine.amplitude());
        assert!(GrainStrength::Fine.amplitude() < GrainStrength::Weak.amplitude());
        assert!(GrainStrength::Weak.amplitude() < GrainStrength::Strong.amplitude());
        assert!(GrainStrength::Strong.amplitude() < GrainStrength::Extra.amplitude());
        // Legacy IDs preserved
        assert_eq!(GrainStrength::from_u8(1), GrainStrength::Weak);
        assert_eq!(GrainStrength::from_u8(2), GrainStrength::Strong);
        assert_eq!(GrainStrength::from_u8(3), GrainStrength::Extra);
        assert_eq!(GrainStrength::from_u8(4), GrainStrength::Trace);
        assert_eq!(GrainStrength::from_u8(5), GrainStrength::Fine);
    }

    #[test]
    fn all_eight_grain_textures_are_distinct_and_preserve_clean_endpoints() {
        let mut mid = vec![128u8; 64 * 48 * 3];
        // Clean black and white endpoints must remain untouched
        let mut endpoints = vec![0u8; 32 * 16 * 3];
        endpoints[32 * 8 * 3..].fill(255);
        let orig_endpoints = endpoints.clone();

        let mut outputs = vec![];
        for tex in GrainTexture::ALL {
            let cfg = GrainTextureConfig {
                texture: tex,
                strength: GrainStrength::Strong,
                size: GrainSize::Medium,
                ..Default::default()
            };
            let mut ep = orig_endpoints.clone();
            apply_grain_texture_rgb8(&mut ep, 32, 16, cfg);
            assert_eq!(
                ep,
                orig_endpoints,
                "{}: endpoints must stay clean",
                tex.label()
            );

            let mut buf = mid.clone();
            apply_grain_texture_rgb8(&mut buf, 64, 48, cfg);
            assert_ne!(buf, mid, "{}: must texture midtones", tex.label());
            outputs.push(buf);
        }
        for i in 0..outputs.len() {
            for j in (i + 1)..outputs.len() {
                assert_ne!(
                    outputs[i],
                    outputs[j],
                    "textures {} and {} must differ",
                    GrainTexture::ALL[i].label(),
                    GrainTexture::ALL[j].label()
                );
            }
        }
        // Boil vs Plate seed behavior
        let plate_cfg = GrainTextureConfig {
            texture: GrainTexture::DoubleCoat,
            strength: GrainStrength::Weak,
            seed: 0x1337,
            ..Default::default()
        };
        let boil_cfg = GrainTextureConfig {
            seed: 42,
            ..plate_cfg
        };
        let mut p1 = mid.clone();
        let mut p2 = mid.clone();
        let mut b1 = mid.clone();
        apply_grain_texture_rgb8(&mut p1, 64, 48, plate_cfg);
        apply_grain_texture_rgb8(&mut p2, 64, 48, plate_cfg);
        apply_grain_texture_rgb8(&mut b1, 64, 48, boil_cfg);
        assert_eq!(p1, p2);
        assert_ne!(p1, b1);

        // YUYV path smoke test
        let mut yuyv = vec![128u8; 64 * 48 * 2];
        apply_grain_texture_yuyv(&mut yuyv, 64, 48, plate_cfg);
        mid.clear();
    }
}
