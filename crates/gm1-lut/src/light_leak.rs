//! Zero-allocation `#![no_std]` procedural analog film-door light leak simulation.
//!
//! Models warm crimson → burnt-amber → soft-peach light seeping past a vintage 35mm camera back
//! door with subtle organic streak modulation, screen-blended onto `RGB888` or `YUYV` in `< 1 insn/px`.

use crate::verified_kernels::{
    light_leak_div255_fast as div255_fast, light_leak_screen_u8 as screen_u8,
    light_leak_screen_u8_inv as screen_u8_inv, light_leak_v_mod, light_leak_wobble_q4,
    splitmix32 as hash32,
};

/// Selectable analog film light leak style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LightLeakMode {
    /// Clean image — bit-exact no-op.
    #[default]
    Off = 0,
    /// Warm crimson-to-amber vertical light leak along the left film-door hinge.
    LeftWarm = 1,
    /// Golden burnt-orange & peach light leak along the right take-up spool edge.
    RightAmber = 2,
    /// Subtle dual-edge crimson/amber film-door leak framing both edges.
    DualEdge = 3,
    /// Seeded organic leak with randomized position, warmth, and streak width.
    Random = 4,
}

impl LightLeakMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::LeftWarm,
            2 => Self::RightAmber,
            3 => Self::DualEdge,
            4 => Self::Random,
            _ => Self::Off,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        let idx = (self as i8 + delta).rem_euclid(5) as u8;
        Self::from_u8(idx)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::LeftWarm => "LEFT WARM",
            Self::RightAmber => "RIGHT AMBER",
            Self::DualEdge => "DUAL EDGE",
            Self::Random => "RANDOM",
        }
    }
}

#[inline(always)]
const fn row_leak_params(ny: u32, seed: u32) -> (u32, u32) {
    // Smooth C1 parabolic vertical undulation (in Q4 sub-units of nx, 0..=128 = 0..=8.0 nx)
    // so the leak edge curves organically with zero triangular cusps or horizontal stair-steps.
    (light_leak_wobble_q4(ny, seed), light_leak_v_mod(ny))
}

#[inline(always)]
const fn eval_edge_active(
    dist_from_edge: u32,
    span_q4: u32,
    inv_span_q16: u32,
    wobble_q4: u32,
    v_mod: u32,
    hot_core: bool,
) -> (u32, u32, u32) {
    let d_q4 = (dist_from_edge << 4).saturating_add(wobble_q4);
    if d_q4 >= span_q4 {
        return (0, 0, 0);
    }
    let raw_t = ((span_q4 - d_q4) * inv_span_q16) >> 20;
    let t = if raw_t > 255 { 255 } else { raw_t };
    let falloff = (t * t) >> 8;
    let e = (falloff * v_mod) >> 8;
    if hot_core {
        // Crimson-red outer -> vivid burnt-orange -> warm peach core
        let r = (e * 235) >> 8;
        let g = (e * ((e * 150) >> 8)) >> 8;
        let b = (e * ((e * 52) >> 8)) >> 8;
        (r, g, b)
    } else {
        // Golden amber-orange leak
        let r = (e * 225) >> 8;
        let g = (e * 128) >> 8;
        let b = (e * ((e * 48) >> 8)) >> 8;
        (r, g, b)
    }
}

#[inline(always)]
const fn eval_yuyv_deltas(
    dist: u32,
    span_q4: u32,
    inv_span_q16: u32,
    wobble_q4: u32,
    v_mod: u32,
    hot_core: bool,
) -> (bool, u32, u8, u8) {
    let (lr, lg, lb) = eval_edge_active(dist, span_q4, inv_span_q16, wobble_q4, v_mod, hot_core);
    if lr == 0 {
        return (false, 255, 0, 0);
    }
    let ly = (77 * lr + 150 * lg + 29 * lb) >> 8;
    let dv = (((lr.saturating_sub(lg)) * 120) >> 8) as u8;
    let du = (((lr.saturating_sub(lb)) * 68) >> 8) as u8;
    (true, 255 - ly, du, dv)
}

#[inline(always)]
fn blend_yuyv_pair(pair: &mut [u8; 4], inv_ly: u32, du: u8, dv: u8) {
    pair[0] = screen_u8_inv(pair[0], inv_ly);
    pair[2] = screen_u8_inv(pair[2], inv_ly);
    pair[1] = pair[1].saturating_sub(du);
    pair[3] = pair[3].saturating_add(dv);
}

struct EdgeSpan {
    center_x: u32,
    span: u32,
    inv_span_q16: u32,
    hot_core: bool,
    from_right: bool,
}

/// Unified span applier for LeftWarm (`center_x=0`), RightAmber (`center_x=255`), DualEdge,
/// and Random (`center_x=r_cx`) across 1 row (or 2 adjacent same-`ny` rows), with a 1-entry
/// `dist` register cache so repeated `nx` pairs skip re-evaluating the curve.
#[inline(never)]
fn apply_span_yuyv(
    row0: &mut [[u8; 4]],
    row1: Option<&mut [[u8; 4]]>,
    nx_step_q16: u32,
    spec: &EdgeSpan,
    wobble_q4: u32,
    v_mod: u32,
) {
    let center_x = spec.center_x;
    let inv_span_q16 = spec.inv_span_q16;
    let hot_core = spec.hot_core;
    let from_right = spec.from_right;
    let span_q4 = spec.span << 4;
    let count = row0.len();
    if wobble_q4 >= span_q4 || count == 0 {
        return;
    }
    let max_dist = (span_q4 - wobble_q4 - 1) >> 4;
    let lo_nx = center_x.saturating_sub(max_dist);

    let (mut idx, step_idx, nx_delta): (isize, isize, u32) = if from_right {
        ((count - 1) as isize, -1, nx_step_q16.wrapping_neg())
    } else if lo_nx == 0 {
        (0, 1, nx_step_q16)
    } else {
        let mut i = (div255_fast(lo_nx * (count - 1) as u32) as usize).saturating_sub(1);
        while i > 0 && (((i as u32).wrapping_mul(nx_step_q16) >> 16).min(255)) >= lo_nx {
            i -= 1;
        }
        (i as isize, 1, nx_step_q16)
    };
    let mut nx_q16 = (idx as u32).wrapping_mul(nx_step_q16);
    let mut prev_dist = u32::MAX;
    let mut active = false;
    let mut inv_ly = 255u32;
    let mut du = 0u8;
    let mut dv = 0u8;

    let p0 = row0.as_mut_ptr();
    let p1 = row1.map_or(core::ptr::null_mut(), |r| r.as_mut_ptr());

    while idx >= 0 && (idx as usize) < count {
        let nx = (nx_q16 >> 16).min(255);
        nx_q16 = nx_q16.wrapping_add(nx_delta);
        let dist = nx.abs_diff(center_x);
        if dist > max_dist {
            if from_right || nx >= center_x {
                break;
            }
        } else {
            if dist != prev_dist {
                prev_dist = dist;
                (active, inv_ly, du, dv) =
                    eval_yuyv_deltas(dist, span_q4, inv_span_q16, wobble_q4, v_mod, hot_core);
            }
            if active {
                // SAFETY: `0 <= idx < count == row0.len()` (and `row1.len()` when non-null).
                unsafe {
                    blend_yuyv_pair(&mut *p0.offset(idx), inv_ly, du, dv);
                    if !p1.is_null() {
                        blend_yuyv_pair(&mut *p1.offset(idx), inv_ly, du, dv);
                    }
                }
            }
        }
        idx += step_idx;
    }
}

#[inline(always)]
const fn random_frame_params(seed: u32) -> (u32, u32, u32, bool) {
    let h = hash32(seed);
    let center_x = 24 + (h & 0xCF); // 24..=231
    let span = 48 + ((h >> 8) & 0x3F); // 48..=111
    (center_x, span, (255 << 16) / span, ((h >> 16) & 1) == 0)
}

/// Applies procedural analog film light leak in-place to an `RGB888` buffer.
pub fn apply_light_leak_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: LightLeakMode,
    seed: u32,
) {
    if mode == LightLeakMode::Off || width < 2 || height < 2 || rgb.len() < width * height * 3 {
        return;
    }
    let nx_step_q16 = ((255u32 << 16) / (width - 1).max(1) as u32).max(1);
    let h_max = (height - 1).max(1);
    let row_bytes = width * 3;
    let (r_cx, r_span, r_inv, r_hot) = if mode == LightLeakMode::Random {
        random_frame_params(seed)
    } else {
        (0, 1, 0, false)
    };
    let blend_px = |px: &mut [u8; 3], lr: u32, lg: u32, lb: u32| {
        if lr > 0 {
            px[0] = screen_u8(px[0], lr);
            px[1] = screen_u8(px[1], lg);
            px[2] = screen_u8(px[2], lb);
        }
    };
    for y in 0..height {
        let ny = ((y * 255) / h_max) as u32;
        let (wobble_q4, v_mod) = row_leak_params(ny, seed);
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];
        let pixels = row.as_chunks_mut::<3>().0;
        let mut nx_q16 = 0u32;
        for px in pixels.iter_mut() {
            let nx = (nx_q16 >> 16).min(255);
            nx_q16 = nx_q16.wrapping_add(nx_step_q16);
            let (lr, lg, lb) = match mode {
                LightLeakMode::Off => (0, 0, 0),
                LightLeakMode::LeftWarm => {
                    eval_edge_active(nx, 92 << 4, (255 << 16) / 92, wobble_q4, v_mod, true)
                }
                LightLeakMode::RightAmber => {
                    eval_edge_active(255 - nx, 96 << 4, (255 << 16) / 96, wobble_q4, v_mod, false)
                }
                LightLeakMode::DualEdge => {
                    // Left (nx < 72) and right (nx > 179) windows are strictly disjoint.
                    if nx < 72 {
                        eval_edge_active(nx, 72 << 4, (255 << 16) / 72, wobble_q4, v_mod, true)
                    } else if nx >= 180 {
                        eval_edge_active(
                            255 - nx,
                            76 << 4,
                            (255 << 16) / 76,
                            wobble_q4,
                            v_mod,
                            false,
                        )
                    } else {
                        (0, 0, 0)
                    }
                }
                LightLeakMode::Random => eval_edge_active(
                    nx.abs_diff(r_cx),
                    r_span << 4,
                    r_inv,
                    wobble_q4,
                    v_mod,
                    r_hot,
                ),
            };
            blend_px(px, lr, lg, lb);
        }
    }
}

/// Applies procedural analog film light leak in-place to a `YUYV` buffer (ARMv7-A capture).
pub fn apply_light_leak_yuyv(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    mode: LightLeakMode,
    seed: u32,
) {
    if mode == LightLeakMode::Off
        || width < 2
        || height < 2
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    let pairs = width / 2;
    let nx_step_q16 = ((255u32 << 16) / (pairs - 1).max(1) as u32).max(1);
    let h_max = (height - 1).max(1);
    let row_bytes = width * 2;
    let (spec_a, spec_b): (EdgeSpan, Option<EdgeSpan>) = match mode {
        LightLeakMode::Off => return,
        LightLeakMode::LeftWarm => (
            EdgeSpan {
                center_x: 0,
                span: 92,
                inv_span_q16: (255 << 16) / 92,
                hot_core: true,
                from_right: false,
            },
            None,
        ),
        LightLeakMode::RightAmber => (
            EdgeSpan {
                center_x: 255,
                span: 96,
                inv_span_q16: (255 << 16) / 96,
                hot_core: false,
                from_right: true,
            },
            None,
        ),
        LightLeakMode::DualEdge => (
            // Left (nx < 72) and right (nx > 179) spans are strictly disjoint (72 + 76 < 255).
            EdgeSpan {
                center_x: 0,
                span: 72,
                inv_span_q16: (255 << 16) / 72,
                hot_core: true,
                from_right: false,
            },
            Some(EdgeSpan {
                center_x: 255,
                span: 76,
                inv_span_q16: (255 << 16) / 76,
                hot_core: false,
                from_right: true,
            }),
        ),
        LightLeakMode::Random => {
            let (r_cx, r_span, r_inv, r_hot) = random_frame_params(seed);
            (
                EdgeSpan {
                    center_x: r_cx,
                    span: r_span,
                    inv_span_q16: r_inv,
                    hot_core: r_hot,
                    from_right: false,
                },
                None,
            )
        }
    };

    let mut y = 0usize;
    while y < height {
        let ny = ((y * 255) / h_max) as u32;
        let pair_next = y + 1 < height && (((y + 1) * 255) / h_max) as u32 == ny;
        let (wobble_q4, v_mod) = row_leak_params(ny, seed);
        let base = y * row_bytes;
        let (r0_bytes, r1_bytes) = if pair_next {
            let (a, b) = yuyv[base..base + row_bytes * 2].split_at_mut(row_bytes);
            (a, Some(b))
        } else {
            (&mut yuyv[base..base + row_bytes], None)
        };
        let chunks0 = r0_bytes.as_chunks_mut::<4>().0;
        let mut chunks1 = r1_bytes.map(|b| b.as_chunks_mut::<4>().0);

        apply_span_yuyv(
            chunks0,
            chunks1.as_deref_mut(),
            nx_step_q16,
            &spec_a,
            wobble_q4,
            v_mod,
        );
        if let Some(ref sb) = spec_b {
            apply_span_yuyv(chunks0, chunks1, nx_step_q16, sb, wobble_q4, v_mod);
        }
        y += if pair_next { 2 } else { 1 };
    }
}

/// Applies procedural analog film light leak in-place to an NV16 frame.
#[allow(clippy::too_many_arguments)]
pub fn apply_light_leak_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    mode: LightLeakMode,
    seed: u32,
) {
    if mode == LightLeakMode::Off
        || width < 2
        || height < 2
        || !width.is_multiple_of(2)
        || y_stride < width
        || uv_stride < width
        || y.len() < y_stride * height
        || uv.len() < uv_stride * height
    {
        return;
    }
    let pairs = width / 2;
    let nx_step_q16 = ((255u32 << 16) / (pairs - 1).max(1) as u32).max(1);
    let h_max = (height - 1).max(1);
    let (spec_a, spec_b): (EdgeSpan, Option<EdgeSpan>) = match mode {
        LightLeakMode::Off => return,
        LightLeakMode::LeftWarm => (
            EdgeSpan {
                center_x: 0,
                span: 92,
                inv_span_q16: (255 << 16) / 92,
                hot_core: true,
                from_right: false,
            },
            None,
        ),
        LightLeakMode::RightAmber => (
            EdgeSpan {
                center_x: 255,
                span: 96,
                inv_span_q16: (255 << 16) / 96,
                hot_core: false,
                from_right: true,
            },
            None,
        ),
        LightLeakMode::DualEdge => (
            EdgeSpan {
                center_x: 0,
                span: 72,
                inv_span_q16: (255 << 16) / 72,
                hot_core: true,
                from_right: false,
            },
            Some(EdgeSpan {
                center_x: 255,
                span: 76,
                inv_span_q16: (255 << 16) / 76,
                hot_core: false,
                from_right: true,
            }),
        ),
        LightLeakMode::Random => {
            let (cx, span, inv, hot) = random_frame_params(seed);
            (
                EdgeSpan {
                    center_x: cx,
                    span,
                    inv_span_q16: inv,
                    hot_core: hot,
                    from_right: false,
                },
                None,
            )
        }
    };
    let apply = |y: &mut [u8], uv: &mut [u8], row: usize, spec: &EdgeSpan, ny: u32| {
        let (wobble_q4, v_mod) = row_leak_params(ny, seed);
        let span_q4 = spec.span << 4;
        if wobble_q4 >= span_q4 {
            return;
        }
        let max_dist = (span_q4 - wobble_q4) >> 4;
        let mut prev_dist = u32::MAX;
        let mut active = false;
        let mut inv_ly = 256u32;
        let mut du = 0u8;
        let mut dv = 0u8;
        for p in 0..pairs {
            let nx = ((p as u32).wrapping_mul(nx_step_q16) >> 16).min(255);
            let dist = nx.abs_diff(spec.center_x);
            if dist > max_dist {
                if !spec.from_right && nx >= spec.center_x {
                    break;
                }
                continue;
            }
            if dist != prev_dist {
                prev_dist = dist;
                (active, inv_ly, du, dv) = eval_yuyv_deltas(
                    dist,
                    span_q4,
                    spec.inv_span_q16,
                    wobble_q4,
                    v_mod,
                    spec.hot_core,
                );
            }
            if !active {
                continue;
            }
            let yi = row * y_stride + p * 2;
            let ci = row * uv_stride + p * 2;
            let mut pair = [y[yi], uv[ci], y[yi + 1], uv[ci + 1]];
            blend_yuyv_pair(&mut pair, inv_ly, du, dv);
            y[yi] = pair[0];
            uv[ci] = pair[1];
            y[yi + 1] = pair[2];
            uv[ci + 1] = pair[3];
        }
    };
    for row in 0..height {
        let ny = ((row * 255) / h_max) as u32;
        apply(y, uv, row, &spec_a, ny);
        if let Some(ref sb) = spec_b {
            apply(y, uv, row, sb, ny);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn test_light_leak_modes_warm_edges_and_preserve_off() {
        let (w, h) = (64usize, 48usize);
        let base_rgb = vec![40u8; w * h * 3];
        let mut off = base_rgb.clone();
        apply_light_leak_rgb8(&mut off, w, h, LightLeakMode::Off, 1);
        assert_eq!(off, base_rgb);

        for mode in [
            LightLeakMode::LeftWarm,
            LightLeakMode::RightAmber,
            LightLeakMode::DualEdge,
            LightLeakMode::Random,
        ] {
            let mut rgb = base_rgb.clone();
            apply_light_leak_rgb8(&mut rgb, w, h, mode, 1337);
            assert_ne!(rgb, base_rgb);

            let mut yuyv = vec![128u8; w * h * 2];
            for i in (0..yuyv.len()).step_by(2) {
                yuyv[i] = 40;
            }
            let base_yuyv = yuyv.clone();
            apply_light_leak_yuyv(&mut yuyv, w, h, mode, 1337);
            assert_ne!(yuyv, base_yuyv);
            assert_eq!(LightLeakMode::from_u8(mode as u8), mode);
            assert!(!mode.label().is_empty());
        }
        assert_eq!(LightLeakMode::Off.cycle(1), LightLeakMode::LeftWarm);
        assert_eq!(LightLeakMode::Off.cycle(-1), LightLeakMode::Random);
    }

    #[test]
    fn light_leak_vertical_edge_is_smooth_without_stair_steps() {
        let (w, h) = (160, 120);
        let mut rgb = vec![64u8; w * h * 3];
        apply_light_leak_rgb8(&mut rgb, w, h, LightLeakMode::LeftWarm, 17);
        let mut max_row_jump = 0u8;
        for y in 1..h {
            for x in 0..w {
                let p0 = ((y - 1) * w + x) * 3;
                let p1 = (y * w + x) * 3;
                for c in 0..3 {
                    let d = rgb[p0 + c].abs_diff(rgb[p1 + c]);
                    if d > max_row_jump {
                        max_row_jump = d;
                    }
                }
            }
        }
        assert!(
            max_row_jump <= 6,
            "vertical light leak edge has stair-step jump of {max_row_jump}"
        );
    }

    #[test]
    fn screen_u8_is_bit_exact_with_integer_division() {
        for base in 0u8..=255 {
            for add in 0u32..=300 {
                let a = add.min(255);
                let inv = (255 - base as u32) * (255 - a);
                let expected = (255 - ((inv + 127) / 255)) as u8;
                assert_eq!(screen_u8(base, add), expected, "base={base}, add={add}");
            }
        }
    }

    #[test]
    fn optimized_light_leak_matches_naive_reference_bit_for_bit() {
        fn ref_eval(nx: u32, ny: u32, mode: LightLeakMode, seed: u32) -> (u32, u32, u32) {
            let phase = (ny.wrapping_mul(2) + (seed & 0xFF)) & 0xFF;
            let tri = if phase < 128 { phase } else { 255 - phase };
            let wobble_q4 = (tri * (256 - tri)) >> 7;
            let eval_edge = |dist: u32, span: u32, inv_span_q16: u32, hot: bool| {
                let span_q4 = span << 4;
                let d_q4 = (dist << 4).saturating_add(wobble_q4);
                if d_q4 >= span_q4 {
                    return (0, 0, 0);
                }
                let t = (((span_q4 - d_q4) * inv_span_q16) >> 20).min(255);
                let falloff = (t * t) >> 8;
                let v_center = ny.abs_diff(118);
                let v_mod = 255u32.saturating_sub((v_center * v_center) >> 8).max(96);
                let e = (falloff * v_mod) >> 8;
                if hot {
                    (
                        (e * 235) >> 8,
                        (e * ((e * 150) >> 8)) >> 8,
                        (e * ((e * 52) >> 8)) >> 8,
                    )
                } else {
                    ((e * 225) >> 8, (e * 128) >> 8, (e * ((e * 48) >> 8)) >> 8)
                }
            };
            match mode {
                LightLeakMode::Off => (0, 0, 0),
                LightLeakMode::LeftWarm => eval_edge(nx, 92, (255 << 16) / 92, true),
                LightLeakMode::RightAmber => eval_edge(255 - nx, 96, (255 << 16) / 96, false),
                LightLeakMode::DualEdge => {
                    let (r1, g1, b1) = eval_edge(nx, 72, (255 << 16) / 72, true);
                    let (r2, g2, b2) = eval_edge(255 - nx, 76, (255 << 16) / 76, false);
                    ((r1 + r2).min(240), (g1 + g2).min(200), (b1 + b2).min(120))
                }
                LightLeakMode::Random => {
                    let h = hash32(seed);
                    let center_x = 24 + (h & 0xCF);
                    let span = 48 + ((h >> 8) & 0x3F);
                    eval_edge(
                        nx.abs_diff(center_x),
                        span,
                        (255 << 16) / span,
                        ((h >> 16) & 1) == 0,
                    )
                }
            }
        }

        for &(w, h) in &[(64usize, 48usize), (720usize, 480usize)] {
            let base_yuyv: std::vec::Vec<u8> = (0..w * h * 2)
                .map(|i| ((i * 37 + 13) & 0xFF) as u8)
                .collect();
            let base_rgb: std::vec::Vec<u8> = (0..w * h * 3)
                .map(|i| ((i * 29 + 7) & 0xFF) as u8)
                .collect();

            for mode in [
                LightLeakMode::LeftWarm,
                LightLeakMode::RightAmber,
                LightLeakMode::DualEdge,
                LightLeakMode::Random,
            ] {
                for &seed in &[0u32, 42, 1337, 0xDEAD_BEEF] {
                    // YUYV parity
                    let mut got_y = base_yuyv.clone();
                    apply_light_leak_yuyv(&mut got_y, w, h, mode, seed);
                    let mut ref_y = base_yuyv.clone();
                    let pairs = w / 2;
                    let nx_step = ((255u32 << 16) / (pairs - 1).max(1) as u32).max(1);
                    let h_max = (h - 1).max(1);
                    for y in 0..h {
                        let ny = ((y * 255) / h_max) as u32;
                        let mut nx_q16 = 0u32;
                        for x in 0..pairs {
                            let nx = (nx_q16 >> 16).min(255);
                            nx_q16 = nx_q16.wrapping_add(nx_step);
                            let (lr, lg, lb) = ref_eval(nx, ny, mode, seed);
                            if lr > 0 {
                                let idx = (y * w + x * 2) * 2;
                                let ly = (77 * lr + 150 * lg + 29 * lb) >> 8;
                                ref_y[idx] = screen_u8(ref_y[idx], ly);
                                ref_y[idx + 2] = screen_u8(ref_y[idx + 2], ly);
                                let dv = ((lr.saturating_sub(lg)) * 120) >> 8;
                                let du = ((lr.saturating_sub(lb)) * 68) >> 8;
                                ref_y[idx + 3] = (ref_y[idx + 3] as u32 + dv).min(255) as u8;
                                ref_y[idx + 1] =
                                    (ref_y[idx + 1] as i32 - du as i32).clamp(0, 255) as u8;
                            }
                        }
                    }
                    assert_eq!(
                        got_y, ref_y,
                        "YUYV mismatch for {mode:?} seed={seed} {w}x{h}"
                    );

                    // RGB8 parity (skip 720x480 for speed on debug builds — 64x48 covers all edges)
                    if w <= 64 {
                        let mut got_r = base_rgb.clone();
                        apply_light_leak_rgb8(&mut got_r, w, h, mode, seed);
                        let mut ref_r = base_rgb.clone();
                        let nx_step_r = ((255u32 << 16) / (w - 1).max(1) as u32).max(1);
                        for y in 0..h {
                            let ny = ((y * 255) / h_max) as u32;
                            let mut nx_q16 = 0u32;
                            for x in 0..w {
                                let nx = (nx_q16 >> 16).min(255);
                                nx_q16 = nx_q16.wrapping_add(nx_step_r);
                                let (lr, lg, lb) = ref_eval(nx, ny, mode, seed);
                                if lr > 0 {
                                    let idx = (y * w + x) * 3;
                                    ref_r[idx] = screen_u8(ref_r[idx], lr);
                                    ref_r[idx + 1] = screen_u8(ref_r[idx + 1], lg);
                                    ref_r[idx + 2] = screen_u8(ref_r[idx + 2], lb);
                                }
                            }
                        }
                        assert_eq!(
                            got_r, ref_r,
                            "RGB mismatch for {mode:?} seed={seed} {w}x{h}"
                        );
                    }
                }
            }
        }
    }
}
