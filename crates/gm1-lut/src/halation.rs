//! `#![no_std]` zero-allocation analog film halation simulation (CineStill 800T / remjet-free
//! Vision3 red-orange specular scatter).
//!
//! Implements two complementary pipelines:
//! - **Option 2 (`apply_halation_yuyv` / `apply_halation_rgb8`):** Dual-scale 2D forward+backward
//!   exponential IIR scatter (tight fiery-orange inner core + wide deep-red outer skirt) computed
//!   on a fixed low-frequency optical scatter field (`180×120`, zero heap allocation, < 512 B
//!   stack on ARMv7-A) and screen-blended into YUYV or RGB888 so bright centers stay white.
//! - **Option 3 (`apply_halation_linear_rgb`):** Linear-light RAW halation applied before OETF
//!   tone-mapping in `gm1-sim`, where true specular highlights (`> 1.0` linear) naturally drive
//!   authentic red-orange emulsion scatter while diffuse white surfaces remain clean.

/// Selectable analog film halation strength/character preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum HalationMode {
    #[default]
    Off = 0,
    /// Gentle Portra / Vision3 red-edge warmth around high-contrast speculars.
    Subtle = 1,
    /// Classic CineStill 800T remjet-removed red-orange neon/tungsten halation.
    Cine800T = 2,
    /// Strong experimental remjet-removed glow for dramatic night & backlit scenes.
    Strong = 3,
}

impl HalationMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Subtle, Self::Cine800T, Self::Strong];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Subtle,
            2 => Self::Cine800T,
            3 => Self::Strong,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Subtle => "SUBTLE",
            Self::Cine800T => "CINE800T",
            Self::Strong => "STRONG",
        }
    }

    /// `(threshold_u8, inner_gain_q8, outer_gain_q8)` for 8-bit YUYV / RGB888 halation.
    const fn params_u8(self) -> (u8, u16, u16) {
        match self {
            Self::Off => (255, 0, 0),
            Self::Subtle => (218, 96, 56),
            Self::Cine800T => (200, 176, 118),
            Self::Strong => (182, 240, 176),
        }
    }

    /// `(threshold_lin, inner_gain, outer_gain)` for linear-light RAW halation.
    const fn params_linear(self) -> (f32, f32, f32) {
        match self {
            Self::Off => (10.0, 0.0, 0.0),
            Self::Subtle => (0.58, 0.45, 0.28),
            Self::Cine800T => (0.44, 0.95, 0.62),
            Self::Strong => (0.34, 1.55, 1.05),
        }
    }
}

/// Fixed scatter-field dimensions (`180×120` = 21,600 cells).
/// Halation is a smooth low-frequency optical scatter (~1–4% of frame width), so computing the
/// dual-scale exponential IIR on `180×120` and bilinearly upsampling yields identical optical
/// smoothness across both `720×480` live view and 16 MP stills with zero heap allocation.
const FIELD_W: usize = 180;
const FIELD_H: usize = 120;
const FIELD_LEN: usize = FIELD_W * FIELD_H;

/// Reusable scratch planes for dual-scale exponential IIR halation (`86 KiB` total).
/// Lives in `.bss` on bare-metal ARMv7-A (0 B stack, 0 B flash).
struct HalationField {
    inner: [u16; FIELD_LEN],
    outer: [u16; FIELD_LEN],
}

impl HalationField {
    const fn zeroed() -> Self {
        Self {
            inner: [0; FIELD_LEN],
            outer: [0; FIELD_LEN],
        }
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
static mut HALATION_FIELD_ARM: HalationField = HalationField::zeroed();

/// 2D forward + backward exponential IIR filter in-place over a `FIELD_W × FIELD_H` Q8 field.
/// `shift` controls decay radius (`shift = 1` -> tight core, `shift = 3` -> wide skirt).
/// Strictly O(1) per pixel, overflow-free (`u16` in `0..=65280`), zero divisions.
fn iir_exp_2d_q8(buf: &mut [u16; FIELD_LEN], shift: u32) {
    // Horizontal forward + backward
    for y in 0..FIELD_H {
        let row = y * FIELD_W;
        let mut acc = buf[row] as i32;
        for x in 0..FIELD_W {
            let v = buf[row + x] as i32;
            acc += (v - acc) >> shift;
            buf[row + x] = acc.clamp(0, 65280) as u16;
        }
        acc = buf[row + FIELD_W - 1] as i32;
        for x in (0..FIELD_W).rev() {
            let v = buf[row + x] as i32;
            acc += (v - acc) >> shift;
            buf[row + x] = acc.clamp(0, 65280) as u16;
        }
    }
    // Vertical forward + backward
    for x in 0..FIELD_W {
        let mut acc = buf[x] as i32;
        for y in 0..FIELD_H {
            let idx = y * FIELD_W + x;
            let v = buf[idx] as i32;
            acc += (v - acc) >> shift;
            buf[idx] = acc.clamp(0, 65280) as u16;
        }
        acc = buf[(FIELD_H - 1) * FIELD_W + x] as i32;
        for y in (0..FIELD_H).rev() {
            let idx = y * FIELD_W + x;
            let v = buf[idx] as i32;
            acc += (v - acc) >> shift;
            buf[idx] = acc.clamp(0, 65280) as u16;
        }
    }
}

/// Bilinearly samples a `FIELD_W × FIELD_H` Q8 scatter field at `(fx_q8, fy_q8)`.
#[inline(always)]
fn sample_field_q8(buf: &[u16; FIELD_LEN], fx_q8: usize, fy_q8: usize) -> u16 {
    let x0 = (fx_q8 >> 8).min(FIELD_W - 1);
    let y0 = (fy_q8 >> 8).min(FIELD_H - 1);
    let x1 = (x0 + 1).min(FIELD_W - 1);
    let y1 = (y0 + 1).min(FIELD_H - 1);
    let wx = (fx_q8 & 0xFF) as u32;
    let wy = (fy_q8 & 0xFF) as u32;
    let iwx = 256 - wx;
    let iwy = 256 - wy;

    let r0 = y0 * FIELD_W;
    let r1 = y1 * FIELD_W;
    let v00 = buf[r0 + x0] as u32;
    let v10 = buf[r0 + x1] as u32;
    let v01 = buf[r1 + x0] as u32;
    let v11 = buf[r1 + x1] as u32;

    let top = (v00 * iwx + v10 * wx) >> 8;
    let bot = (v01 * iwx + v11 * wx) >> 8;
    ((top * iwy + bot * wy) >> 8) as u16
}

/// Screen-blends an 8-bit scatter amount `halo` onto `dst` (`dst + halo * (255 - dst) / 255`),
/// keeping specular cores cleanly white instead of hard-clipping to flat red.
#[inline(always)]
fn screen_blend_u8(dst: u8, halo: u32) -> u8 {
    let h = halo.min(255);
    let inv = (255 - dst as u32) * h;
    let add = (inv + 128) >> 8;
    (dst as u32 + add).min(255) as u8
}

/// Runs the dual-scale exponential IIR scatter on `field` (assumes `field.inner` holds raw Q8 mask).
fn solve_dual_scale_field(field: &mut HalationField) {
    field.outer.copy_from_slice(&field.inner);
    // Tight fiery-orange inner scatter (1 pass, shift=1 -> sharp exponential peak)
    iir_exp_2d_q8(&mut field.inner, 1);
    // Wide deep-red outer skirt (2 passes, shift=2 -> smooth long-tail remjet scatter)
    iir_exp_2d_q8(&mut field.outer, 2);
    iir_exp_2d_q8(&mut field.outer, 2);
}

fn apply_halation_yuyv_with_field(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    mode: HalationMode,
    field: &mut HalationField,
) {
    let (thresh, inner_gain, outer_gain) = mode.params_u8();
    if width < 2 || height < 2 || yuyv.len() < width * height * 2 {
        return;
    }

    // 1. Downsample highlight excess mask into `field.inner` (Q8: 0..=65280)
    let span = (255u32 - thresh as u32).max(1);
    let row_bytes = width * 2;
    for fy in 0..FIELD_H {
        let sy = (fy * height) / FIELD_H;
        let src_row = &yuyv[sy * row_bytes..sy * row_bytes + row_bytes];
        let dst_row = fy * FIELD_W;
        for fx in 0..FIELD_W {
            let sx = (fx * width) / FIELD_W;
            let y_val = src_row[sx * 2];
            if y_val > thresh {
                let ex = (y_val - thresh) as u32;
                // Quadratic highlight knee so true speculars dominate over diffuse brights
                let norm = (ex * 255) / span;
                let quad = (norm * norm) >> 8;
                field.inner[dst_row + fx] = ((quad << 8).min(65280)) as u16;
            } else {
                field.inner[dst_row + fx] = 0;
            }
        }
    }

    // 2. Solve dual-scale exponential IIR scatter
    solve_dual_scale_field(field);

    // 3. Bilinearly upsample and screen-blend warm red-orange halation into YUYV macropixels
    let step_x_q8 = ((FIELD_W - 1) << 8) / width.max(1);
    let step_y_q8 = ((FIELD_H - 1) << 8) / height.max(1);
    for sy in 0..height {
        let fy_q8 = sy * step_y_q8;
        let row = &mut yuyv[sy * row_bytes..sy * row_bytes + row_bytes];
        let mut fx_q8 = 0usize;
        for pair in row.chunks_exact_mut(4) {
            let h_in =
                (sample_field_q8(&field.inner, fx_q8, fy_q8) as u32 * inner_gain as u32) >> 16;
            let h_out =
                (sample_field_q8(&field.outer, fx_q8, fy_q8) as u32 * outer_gain as u32) >> 16;
            let total = (h_in + h_out).min(255);
            if total > 0 {
                // Screen-blend luma (+Y) gently and push chroma strongly toward red-orange (+V, -U)
                let y0 = pair[0];
                let y1 = pair[2];
                pair[0] = screen_blend_u8(y0, (total * 96) >> 8);
                pair[2] = screen_blend_u8(y1, (total * 96) >> 8);
                let y_avg = ((y0 as u32 + y1 as u32) >> 1).min(255);
                let atten = 255 - ((y_avg * 180) >> 8); // keep pure-white cores neutral white
                let dv = (((h_in * 140 + h_out * 180) >> 8) * atten) >> 8;
                let du = (((h_in * 72 + h_out * 52) >> 8) * atten) >> 8;
                pair[3] = (pair[3] as u32 + dv).min(255) as u8;
                pair[1] = (pair[1] as i32 - du as i32).clamp(0, 255) as u8;
            }
            fx_q8 += step_x_q8 * 2;
        }
    }
}

/// Applies dual-scale exponential IIR halation in-place to a YUYV buffer (`ModeB` / `ModeC` still
/// capture and ARMv7-A live view). Zero heap allocation; uses `.bss` scratch on ARMv7-A.
pub fn apply_halation_yuyv(yuyv: &mut [u8], width: usize, height: usize, mode: HalationMode) {
    if mode == HalationMode::Off {
        return;
    }
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        // SAFETY: Single-threaded bare-metal ARMv7-A capture/preview hook.
        let field = unsafe { &mut *core::ptr::addr_of_mut!(HALATION_FIELD_ARM) };
        apply_halation_yuyv_with_field(yuyv, width, height, mode, field);
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let mut field = HalationField::zeroed();
        apply_halation_yuyv_with_field(yuyv, width, height, mode, &mut field);
    }
}

/// Applies dual-scale exponential IIR halation in-place to an RGB888 buffer (for `gm1-sim`
/// JPEG/PNG live preview and export).
pub fn apply_halation_rgb8(rgb: &mut [u8], width: usize, height: usize, mode: HalationMode) {
    if mode == HalationMode::Off || width < 2 || height < 2 || rgb.len() < width * height * 3 {
        return;
    }
    let (thresh, inner_gain, outer_gain) = mode.params_u8();
    let span = (255u32 - thresh as u32).max(1);
    let mut field = HalationField::zeroed();
    let row_bytes = width * 3;

    for fy in 0..FIELD_H {
        let sy = (fy * height) / FIELD_H;
        let src_row = &rgb[sy * row_bytes..sy * row_bytes + row_bytes];
        let dst_row = fy * FIELD_W;
        for fx in 0..FIELD_W {
            let sx = (fx * width) / FIELD_W;
            let p = sx * 3;
            // Weight red slightly higher than green/blue (warm tungsten lights trigger strongest)
            let luma = ((src_row[p] as u32 * 90
                + src_row[p + 1] as u32 * 136
                + src_row[p + 2] as u32 * 30)
                >> 8) as u8;
            if luma > thresh {
                let ex = (luma - thresh) as u32;
                let norm = (ex * 255) / span;
                let quad = (norm * norm) >> 8;
                field.inner[dst_row + fx] = ((quad << 8).min(65280)) as u16;
            }
        }
    }

    solve_dual_scale_field(&mut field);

    let step_x_q8 = ((FIELD_W - 1) << 8) / width.max(1);
    let step_y_q8 = ((FIELD_H - 1) << 8) / height.max(1);
    for sy in 0..height {
        let fy_q8 = sy * step_y_q8;
        let row = &mut rgb[sy * row_bytes..sy * row_bytes + row_bytes];
        let mut fx_q8 = 0usize;
        for px in row.chunks_exact_mut(3) {
            let h_in =
                (sample_field_q8(&field.inner, fx_q8, fy_q8) as u32 * inner_gain as u32) >> 16;
            let h_out =
                (sample_field_q8(&field.outer, fx_q8, fy_q8) as u32 * outer_gain as u32) >> 16;
            let halo_r = (h_in + h_out).min(255);
            if halo_r > 0 {
                // Physical CineStill spectrum: strong red, warm inner orange-green, minimal blue
                let halo_g = ((h_in * 108 + h_out * 36) >> 8).min(255);
                let halo_b = ((h_in * 18) >> 8).min(255);
                px[0] = screen_blend_u8(px[0], halo_r);
                px[1] = screen_blend_u8(px[1], halo_g);
                px[2] = screen_blend_u8(px[2], halo_b);
            }
            fx_q8 += step_x_q8;
        }
    }
}

/// Option 3 — Linear-light RAW halation applied to scene-referred linear `f32` RGB (`0.0..4.0+`)
/// **before** the OETF tone curve and 3D LUT. True bright speculars (`> 1.0`) naturally drive
/// authentic remjet-removed red-orange scatter while diffuse bright surfaces stay clean.
pub fn apply_halation_linear_rgb(
    lin_rgb: &mut [f32],
    width: usize,
    height: usize,
    mode: HalationMode,
) {
    if mode == HalationMode::Off || width < 2 || height < 2 || lin_rgb.len() < width * height * 3 {
        return;
    }
    let (thresh, inner_gain, outer_gain) = mode.params_linear();
    let mut field = HalationField::zeroed();
    let row_len = width * 3;

    // Extract linear specular excess (clamped to 4.0 EV headroom -> Q8 u16)
    for fy in 0..FIELD_H {
        let sy = (fy * height) / FIELD_H;
        let src_row = &lin_rgb[sy * row_len..sy * row_len + row_len];
        let dst_row = fy * FIELD_W;
        for fx in 0..FIELD_W {
            let sx = (fx * width) / FIELD_W;
            let p = sx * 3;
            let y_lin = 0.35 * src_row[p] + 0.55 * src_row[p + 1] + 0.10 * src_row[p + 2];
            if y_lin > thresh {
                let ex = (y_lin - thresh).min(3.0);
                // Soft shouldered excess so extreme +3 EV speculars bloom richly without blowing up
                let energy = (ex * 21_000.0).min(65_280.0);
                field.inner[dst_row + fx] = energy as u16;
            }
        }
    }

    solve_dual_scale_field(&mut field);

    let step_x_q8 = ((FIELD_W - 1) << 8) / width.max(1);
    let step_y_q8 = ((FIELD_H - 1) << 8) / height.max(1);
    let inv_scale = 1.0 / 21_000.0;
    for sy in 0..height {
        let fy_q8 = sy * step_y_q8;
        let row = &mut lin_rgb[sy * row_len..sy * row_len + row_len];
        let mut fx_q8 = 0usize;
        for px in row.chunks_exact_mut(3) {
            let h_in = sample_field_q8(&field.inner, fx_q8, fy_q8) as f32 * inv_scale * inner_gain;
            let h_out = sample_field_q8(&field.outer, fx_q8, fy_q8) as f32 * inv_scale * outer_gain;
            let hr = h_in + h_out;
            if hr > 1e-4 {
                // Pure additive optical scatter in linear light (R >> G > B)
                px[0] += hr;
                px[1] += h_in * 0.24 + h_out * 0.06;
                px[2] += h_in * 0.02;
            }
            fx_q8 += step_x_q8;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn test_halation_modes_bloom_red_orange_around_specular_and_preserve_off() {
        // Dark 64×48 scene with a bright white specular lamp in the center
        let (w, h) = (64usize, 48usize);
        let mut rgb = vec![16u8; w * h * 3];
        for y in 20..28 {
            for x in 28..36 {
                let p = (y * w + x) * 3;
                rgb[p] = 255;
                rgb[p + 1] = 255;
                rgb[p + 2] = 255;
            }
        }

        // Off mode leaves buffer untouched
        let mut off_buf = rgb.clone();
        apply_halation_rgb8(&mut off_buf, w, h, HalationMode::Off);
        assert_eq!(off_buf, rgb);

        // Cine800T creates a warm red-dominant halo around the specular (R > G > B)
        let mut cine_buf = rgb.clone();
        apply_halation_rgb8(&mut cine_buf, w, h, HalationMode::Cine800T);
        let ring = (24 * w + 38) * 3; // 2 px right of specular edge
        assert!(
            cine_buf[ring] > rgb[ring] + 10,
            "Expected red halation bloom at ring pixel, got {:?}",
            &cine_buf[ring..ring + 3]
        );
        assert!(cine_buf[ring] > cine_buf[ring + 1]);
        assert!(cine_buf[ring + 1] >= cine_buf[ring + 2]);

        // YUYV halation increases V (red chroma) around specular
        let mut yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                yuyv[(y * w + x) * 2] = if (20..28).contains(&y) && (28..36).contains(&x) {
                    255
                } else {
                    20
                };
            }
        }
        apply_halation_yuyv(&mut yuyv, w, h, HalationMode::Strong);
        // In YUYV [Y0, U, Y1, V], even x holds U and odd x holds V
        let u_ring = yuyv[(24 * w + 38) * 2 + 1];
        let v_ring = yuyv[(24 * w + 39) * 2 + 1];
        assert!(
            u_ring < 126,
            "Expected warm -U shift in YUYV, got U={u_ring}"
        );
        assert!(
            v_ring > 132,
            "Expected red +V shift in YUYV, got V={v_ring}"
        );

        // Option 3 linear-light RAW halation adds red-dominant linear scatter
        let mut lin = vec![0.05f32; w * h * 3];
        for y in 20..28 {
            for x in 28..36 {
                let p = (y * w + x) * 3;
                lin[p] = 2.5;
                lin[p + 1] = 2.5;
                lin[p + 2] = 2.5;
            }
        }
        apply_halation_linear_rgb(&mut lin, w, h, HalationMode::Cine800T);
        assert!(lin[ring] > 0.15);
        assert!(lin[ring] > lin[ring + 1]);
        assert!(lin[ring + 1] > lin[ring + 2]);
    }
}
