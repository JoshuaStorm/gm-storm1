//! `#![no_std]` zero-allocation lens character profiles and still aspect-ratio
//! framing (`4:3`, `3:2`, `1:1`) for Phase 23 (Package 09).

use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};
use crate::verified_kernels::lens_aperture_scale_q8 as aperture_scale_q8;

/// Independently selectable optical lens character profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LensProfile {
    #[default]
    Off = 0,
    /// Balanced modern rangefinder: mild natural corner falloff, minimal CA.
    Summicron35 = 1,
    /// Classic vintage Soviet double-Gauss: pronounced corner softness, vignette & warm veil.
    Helios58 = 2,
    /// Compact wide pancake: mild barrel distortion, moderate vignette & lateral CA.
    Pancake20 = 3,
    /// Portrait soft-focus optic: luminous veiling glare and progressive corner softness.
    SoftFocus85 = 4,
    /// Vintage anamorphic character: stronger horizontal edge softness & cyan/amber lateral CA.
    CineAnamorphic = 5,
}

impl LensProfile {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Summicron35,
        Self::Helios58,
        Self::Pancake20,
        Self::SoftFocus85,
        Self::CineAnamorphic,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Summicron35,
            2 => Self::Helios58,
            3 => Self::Pancake20,
            4 => Self::SoftFocus85,
            5 => Self::CineAnamorphic,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Summicron35 => "35MM F2",
            Self::Helios58 => "HELIOS 58",
            Self::Pancake20 => "PANCAKE 20",
            Self::SoftFocus85 => "PORTRAIT 85",
            Self::CineAnamorphic => "ANAMORPHIC",
        }
    }
}

/// Lens character configuration with aperture telemetry response (`aperture_f10`, e.g. `17` = f/1.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LensConfig {
    pub profile: LensProfile,
    /// Lens aperture × 10 (`14` = f/1.4 .. `220` = f/22). Stopping down reduces falloff/softness.
    pub aperture_f10: u16,
    /// Overall strength (`0..=100`).
    pub strength_pct: u8,
}

impl Default for LensConfig {
    fn default() -> Self {
        Self {
            profile: LensProfile::Off,
            aperture_f10: 20,
            strength_pct: 100,
        }
    }
}

struct LensSpec {
    vignette: i32,
    corner_soft: i32,
    lateral_ca: i32,
    veil: i32,
    barrel_q8: i32,
}

const fn lens_spec(p: LensProfile) -> LensSpec {
    match p {
        LensProfile::Off => LensSpec {
            vignette: 0,
            corner_soft: 0,
            lateral_ca: 0,
            veil: 0,
            barrel_q8: 0,
        },
        LensProfile::Summicron35 => LensSpec {
            vignette: 32,
            corner_soft: 24,
            lateral_ca: 1,
            veil: 6,
            barrel_q8: 4,
        },
        LensProfile::Helios58 => LensSpec {
            vignette: 72,
            corner_soft: 88,
            lateral_ca: 3,
            veil: 18,
            barrel_q8: -10,
        },
        LensProfile::Pancake20 => LensSpec {
            vignette: 58,
            corner_soft: 42,
            lateral_ca: 4,
            veil: 8,
            barrel_q8: 22,
        },
        LensProfile::SoftFocus85 => LensSpec {
            vignette: 44,
            corner_soft: 110,
            lateral_ca: 1,
            veil: 30,
            barrel_q8: 0,
        },
        LensProfile::CineAnamorphic => LensSpec {
            vignette: 64,
            corner_soft: 76,
            lateral_ca: 6,
            veil: 22,
            barrel_q8: 14,
        },
    }
}

#[repr(C)]
struct RowScratch {
    row: [[u8; 3]; 8192],
}

/// Sub-pixel Q8 horizontal linear sample on a single RGB channel (`x_q8` in `0..=last_x*256`).
#[inline(always)]
fn sample_row_ch_q8(src: &[[u8; 3]], x_q8: i32, last_x: i32, ch: usize) -> i32 {
    let clamped = x_q8.clamp(0, last_x << 8);
    let x0 = (clamped >> 8) as usize;
    let x1 = (x0 + 1).min(last_x as usize);
    let f = clamped & 0xFF;
    let a = src[x0][ch] as i32;
    let b = src[x1][ch] as i32;
    a + (((b - a) * f) >> 8)
}

fn process_row(
    src: &[[u8; 3]],
    dst: &mut [[u8; 3]],
    y: usize,
    w: usize,
    h: usize,
    spec: &LensSpec,
    scale_q8: i32,
) {
    let half_w = (w as i32 / 2).max(1);
    let half_h = (h as i32 / 2).max(1);
    let dy_q8 = ((y as i32 - half_h) * 256) / half_h;
    let dy2 = (dy_q8 * dy_q8) >> 8; // 0..=256
    let last_x = (w - 1) as i32;

    // Zoom-to-fill compensation when barrel distortion is positive so edges never clamp/streak.
    let barrel_eff = (spec.barrel_q8 * scale_q8) >> 8; // signed Q8 strength
    let zoom_q8 = if barrel_eff > 0 {
        (256 - ((barrel_eff + 3) >> 2)).max(216)
    } else {
        256
    };

    for (x, out) in dst.iter_mut().enumerate().take(w) {
        let dx_q8 = ((x as i32 - half_w) * 256) / half_w; // -256..=+256
        let r2 = ((dx_q8 * dx_q8) >> 8) + dy2; // 0 at center, ~512 at corners

        // 1. Resolution-independent zoom-to-fill radial barrel/pincushion warp (Q8 pixel coord).
        let radial_q8 = 256 + ((r2 * barrel_eff) >> 11);
        let dx_warped_q8 = (dx_q8 * zoom_q8 * radial_q8) >> 16;
        let sx_q8 = (half_w << 8) + dx_warped_q8 * half_w;

        // 2. Smooth sub-pixel resolution-proportional radial lateral chromatic aberration.
        let ca_q8 =
            ((dx_q8 as i64 * spec.lateral_ca as i64 * scale_q8 as i64 * w as i64) >> 21) as i32;
        let mut rgb = [
            sample_row_ch_q8(src, sx_q8 + ca_q8, last_x, 0),
            sample_row_ch_q8(src, sx_q8, last_x, 1),
            sample_row_ch_q8(src, sx_q8 - ca_q8, last_x, 2),
        ];

        // 3. Progressive corner softness (smooth sub-pixel ±1.5 px tap weighted by r2).
        let soft_w = ((r2 * spec.corner_soft * scale_q8) >> 17).clamp(0, 192);
        if soft_w > 0 {
            let step_q8 = 384; // 1.5 px
            for (c, val) in rgb.iter_mut().enumerate() {
                let l = sample_row_ch_q8(src, sx_q8 - step_q8, last_x, c);
                let r = sample_row_ch_q8(src, sx_q8 + step_q8, last_x, c);
                let avg = (l + (*val << 1) + r) >> 2;
                *val += ((avg - *val) * soft_w) >> 8;
            }
        }

        // 4. Radial vignette falloff + subtle veiling glare.
        let vig = ((r2 * spec.vignette * scale_q8) >> 17).clamp(0, 180);
        let veil = (spec.veil * scale_q8) >> 8;
        for (c, val) in rgb.iter_mut().enumerate() {
            let mut v = (*val * (256 - vig)) >> 8;
            if veil > 0 {
                // Warm-neutral veiling glare lifts shadows slightly.
                v += ((255 - v) * veil) >> 9;
            }
            out[c] = v.clamp(0, 255) as u8;
        }
    }
}

/// Applies an optical `LensConfig` in-place on an RGB888 buffer (zero heap, zero new BSS).
pub fn apply_lens_profile_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: LensConfig) {
    if cfg.profile == LensProfile::Off
        || cfg.strength_pct == 0
        || width < 4
        || height < 4
        || width > 8192
        || rgb.len() < width * height * 3
    {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = lens_spec(cfg.profile);
    let scale_q8 = aperture_scale_q8(cfg.aperture_f10, cfg.strength_pct);
    // SAFETY: RowScratch is padding-free byte array fitting inside scratch::WORDS * 4.
    let sc = unsafe { lease.view::<RowScratch>() };
    for y in 0..height {
        let row_start = y * width * 3;
        let row_bytes = &mut rgb[row_start..row_start + width * 3];
        let chunks = row_bytes.as_chunks_mut::<3>().0;
        sc.row[..width].copy_from_slice(chunks);
        process_row(&sc.row, chunks, y, width, height, &spec, scale_q8);
    }
}

/// Applies an optical `LensConfig` in-place on a packed YUYV (4:2:2) buffer.
pub fn apply_lens_profile_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: LensConfig) {
    if cfg.profile == LensProfile::Off
        || cfg.strength_pct == 0
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || width > 8192
        || yuyv.len() < width * height * 2
    {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = lens_spec(cfg.profile);
    let scale_q8 = aperture_scale_q8(cfg.aperture_f10, cfg.strength_pct);
    #[repr(C)]
    struct DualRow {
        src: [[u8; 3]; 8192],
        dst: [[u8; 3]; 8192],
    }
    // SAFETY: DualRow = 49,152 bytes <= 302,400 bytes scratch capacity.
    let sc = unsafe { lease.view::<DualRow>() };
    for y in 0..height {
        let row_bytes = &mut yuyv[y * width * 2..(y + 1) * width * 2];
        for (pair_idx, pair) in row_bytes.as_chunks::<4>().0.iter().enumerate() {
            let x = pair_idx * 2;
            sc.src[x] = yuv_to_rgb_u8(pair[0], pair[1], pair[3]).into();
            sc.src[x + 1] = yuv_to_rgb_u8(pair[2], pair[1], pair[3]).into();
        }
        process_row(&sc.src, &mut sc.dst, y, width, height, &spec, scale_q8);
        for (pair_idx, pair) in row_bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = pair_idx * 2;
            let (y0, u0, v0) = rgb_to_yuv_u8(sc.dst[x][0], sc.dst[x][1], sc.dst[x][2]);
            let (y1, u1, v1) = rgb_to_yuv_u8(sc.dst[x + 1][0], sc.dst[x + 1][1], sc.dst[x + 1][2]);
            pair.copy_from_slice(&[y0, u0.midpoint(u1), y1, v0.midpoint(v1)]);
        }
    }
}

/// Applies an optical `LensConfig` in-place on an NV16 frame.
pub fn apply_lens_profile_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    cfg: LensConfig,
) {
    if cfg.profile == LensProfile::Off
        || cfg.strength_pct == 0
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || width > 8192
        || y_stride < width
        || uv_stride < width
        || y.len() < y_stride * height
        || uv.len() < uv_stride * height
    {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = lens_spec(cfg.profile);
    let scale_q8 = aperture_scale_q8(cfg.aperture_f10, cfg.strength_pct);
    #[repr(C)]
    struct DualRow {
        src: [[u8; 3]; 8192],
        dst: [[u8; 3]; 8192],
    }
    let sc = unsafe { lease.view::<DualRow>() };
    for row in 0..height {
        let yr = &y[row * y_stride..row * y_stride + width];
        let cr = &uv[row * uv_stride..row * uv_stride + width];
        for p in 0..width / 2 {
            let x = p * 2;
            sc.src[x] = yuv_to_rgb_u8(yr[x], cr[x], cr[x + 1]).into();
            sc.src[x + 1] = yuv_to_rgb_u8(yr[x + 1], cr[x], cr[x + 1]).into();
        }
        process_row(&sc.src, &mut sc.dst, row, width, height, &spec, scale_q8);
        let yr = &mut y[row * y_stride..row * y_stride + width];
        let cr = &mut uv[row * uv_stride..row * uv_stride + width];
        for p in 0..width / 2 {
            let x = p * 2;
            let (y0, u0, v0) = rgb_to_yuv_u8(sc.dst[x][0], sc.dst[x][1], sc.dst[x][2]);
            let (y1, u1, v1) = rgb_to_yuv_u8(sc.dst[x + 1][0], sc.dst[x + 1][1], sc.dst[x + 1][2]);
            yr[x] = y0;
            yr[x + 1] = y1;
            cr[x] = u0.midpoint(u1);
            cr[x + 1] = v0.midpoint(v1);
        }
    }
}

/// Three common still aspect ratios (Phase 23 scope: 4:3, 3:2, 1:1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum AspectRatio {
    #[default]
    Ratio4x3 = 0,
    Ratio3x2 = 1,
    Ratio1x1 = 2,
}

impl AspectRatio {
    pub const ALL: [Self; 3] = [Self::Ratio4x3, Self::Ratio3x2, Self::Ratio1x1];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Ratio3x2,
            2 => Self::Ratio1x1,
            _ => Self::Ratio4x3,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ratio4x3 => "4:3",
            Self::Ratio3x2 => "3:2",
            Self::Ratio1x1 => "1:1",
        }
    }

    /// Computes a centered, even-aligned crop rectangle preserving both landscape and
    /// portrait orientations of `(width, height)`.
    pub const fn crop_rect(self, width: usize, height: usize) -> CropRect {
        if width == 0 || height == 0 {
            return CropRect {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            };
        }
        let landscape = width >= height;
        let (num, den) = match self {
            Self::Ratio4x3 => {
                if landscape {
                    (4, 3)
                } else {
                    (3, 4)
                }
            }
            Self::Ratio3x2 => {
                if landscape {
                    (3, 2)
                } else {
                    (2, 3)
                }
            }
            Self::Ratio1x1 => (1, 1),
        };
        let (mut cw, mut ch) = if width * den > height * num {
            // Width is wider than target ratio -> crop left/right
            (height * num / den, height)
        } else {
            // Height is taller than target ratio -> crop top/bottom
            (width, width * den / num)
        };
        // Keep width even for YUYV 4:2:2 compatibility when source width >= 2
        if width >= 2 {
            cw &= !1;
        }
        if cw == 0 {
            cw = width;
        }
        if ch == 0 {
            ch = height;
        }
        let x = ((width - cw) / 2) & !1;
        let y = (height - ch) / 2;
        CropRect {
            x,
            y,
            width: cw,
            height: ch,
        }
    }
}

/// Centered crop rectangle in source pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropRect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl CropRect {
    /// Returns `true` if `(px, py)` lies inside the crop bounds.
    pub const fn contains(self, px: usize, py: usize) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }

    /// Maps a full-frame coordinate `(px, py)` into crop-local coordinates, or `None` if outside.
    pub const fn map_point(self, px: usize, py: usize) -> Option<(usize, usize)> {
        if self.contains(px, py) {
            Some((px - self.x, py - self.y))
        } else {
            None
        }
    }
}

/// Copies the cropped region of an RGB888 image into `out` (`rect.width * rect.height * 3` bytes).
pub fn crop_rgb8_into(src: &[u8], src_w: usize, rect: CropRect, out: &mut [u8]) -> bool {
    let row_bytes = rect.width * 3;
    if out.len() < row_bytes * rect.height {
        return false;
    }
    for row in 0..rect.height {
        let sy = rect.y + row;
        let s_off = (sy * src_w + rect.x) * 3;
        let d_off = row * row_bytes;
        if s_off + row_bytes > src.len() {
            return false;
        }
        out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
    }
    true
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    #[test]
    fn lens_profiles_are_distinct_aperture_responsive_and_bypass_off() {
        let mut grid = vec![0u8; 64 * 48 * 3];
        for y in 0..48 {
            for x in 0..64 {
                let i = (y * 64 + x) * 3;
                let line = x % 8 == 0 || y % 8 == 0;
                grid[i] = if line { 235 } else { 96 };
                grid[i + 1] = if line { 230 } else { 104 };
                grid[i + 2] = if line { 220 } else { 112 };
            }
        }
        let mut off_buf = grid.clone();
        apply_lens_profile_rgb8(&mut off_buf, 64, 48, LensConfig::default());
        assert_eq!(off_buf, grid);

        let mut wide = grid.clone();
        apply_lens_profile_rgb8(
            &mut wide,
            64,
            48,
            LensConfig {
                profile: LensProfile::Helios58,
                aperture_f10: 17,
                strength_pct: 100,
            },
        );
        let mut stopped = grid.clone();
        apply_lens_profile_rgb8(
            &mut stopped,
            64,
            48,
            LensConfig {
                profile: LensProfile::Helios58,
                aperture_f10: 110,
                strength_pct: 100,
            },
        );
        assert_ne!(wide, grid);
        assert_ne!(wide, stopped);
        // Corner pixel should be darker wide open than stopped down
        assert!(wide[0] < stopped[0]);

        // YUYV path runs cleanly without panicking or OOB
        let mut yuyv = vec![128u8; 64 * 48 * 2];
        apply_lens_profile_yuyv(
            &mut yuyv,
            64,
            48,
            LensConfig {
                profile: LensProfile::CineAnamorphic,
                aperture_f10: 20,
                strength_pct: 100,
            },
        );
    }

    #[test]
    fn barrel_warp_zoom_to_fill_has_no_border_clamping_or_collapse() {
        let (w, h) = (160, 120);
        let mut ramp = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let v = ((x * 255) / (w - 1)) as u8;
                let i = (y * w + x) * 3;
                ramp[i] = v;
                ramp[i + 1] = v;
                ramp[i + 2] = v;
            }
        }
        for profile in [
            LensProfile::Summicron35,
            LensProfile::Helios58,
            LensProfile::Pancake20,
            LensProfile::SoftFocus85,
            LensProfile::CineAnamorphic,
        ] {
            let mut out = ramp.clone();
            apply_lens_profile_rgb8(
                &mut out,
                w,
                h,
                LensConfig {
                    profile,
                    aperture_f10: 17,
                    strength_pct: 100,
                },
            );
            // Mid-row green channel must preserve full horizontal dynamic range (no collapse)
            // and keep border pixels distinct (no clamped border streak).
            let mid = h / 2;
            let g_left0 = out[(mid * w) * 3 + 1];
            let g_left6 = out[(mid * w + 6) * 3 + 1];
            let g_mid = out[(mid * w + w / 2) * 3 + 1];
            let g_right6 = out[(mid * w + w - 7) * 3 + 1];
            let g_right0 = out[(mid * w + w - 1) * 3 + 1];
            assert!(
                g_left0 < g_left6 && g_left6 < g_mid && g_mid < g_right6 && g_right6 < g_right0,
                "profile {:?} violated smooth monotonic ramp: left0={} left6={} mid={} right6={} right0={}",
                profile,
                g_left0,
                g_left6,
                g_mid,
                g_right6,
                g_right0,
            );
            // Even in the corner row (y=0), barrel-warped profiles must not clamp the outer 8 px flat.
            let c_left0 = out[1];
            let c_left8 = out[8 * 3 + 1];
            assert!(
                c_left0 < c_left8,
                "profile {:?} clamped corner border flat: c_left0={} c_left8={}",
                profile,
                c_left0,
                c_left8,
            );
        }
    }

    #[test]
    fn aspect_ratios_handle_landscape_portrait_even_alignment_and_touch() {
        // 4:3 sensor (4592×3448)
        let r43 = AspectRatio::Ratio4x3.crop_rect(4592, 3448);
        assert_eq!(r43.width, 4592);
        assert_eq!(r43.height, 3444);
        assert!(r43.x.is_multiple_of(2) && r43.width.is_multiple_of(2));

        let r32 = AspectRatio::Ratio3x2.crop_rect(4592, 3448);
        assert_eq!(r32.width, 4592);
        assert_eq!(r32.height, 3061);
        assert_eq!(r32.y, (3448 - 3061) / 2);

        let r11 = AspectRatio::Ratio1x1.crop_rect(4592, 3448);
        assert_eq!(r11.width, 3448);
        assert_eq!(r11.height, 3448);
        assert!(r11.x.is_multiple_of(2));

        // Portrait orientation (480×720)
        let p32 = AspectRatio::Ratio3x2.crop_rect(480, 720);
        assert_eq!((p32.width, p32.height), (480, 720));
        let p11 = AspectRatio::Ratio1x1.crop_rect(480, 720);
        assert_eq!((p11.width, p11.height), (480, 480));
        assert_eq!(p11.map_point(10, 10), None);
        assert_eq!(p11.map_point(240, 360), Some((240, 240)));

        // RGB8 crop preserves exact pixels
        let src = vec![42u8; 64 * 48 * 3];
        let sq = AspectRatio::Ratio1x1.crop_rect(64, 48);
        let mut out = vec![0u8; sq.width * sq.height * 3];
        assert!(crop_rgb8_into(&src, 64, sq, &mut out));
        assert!(out.iter().all(|&b| b == 42));
    }
}
