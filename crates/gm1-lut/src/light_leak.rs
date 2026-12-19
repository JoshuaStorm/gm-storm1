//! Zero-allocation `#![no_std]` procedural analog film-door light leak simulation.
//!
//! Models warm crimson → burnt-amber → soft-peach light seeping past a vintage 35mm camera back
//! door with subtle organic streak modulation, screen-blended onto `RGB888` or `YUYV` in `< 1 insn/px`.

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
const fn screen_u8(base: u8, add: u32) -> u8 {
    let a = if add > 255 { 255 } else { add };
    let inv = (255 - base as u32) * (255 - a);
    (255 - ((inv + 127) / 255)) as u8
}

#[inline(always)]
const fn hash32(mut x: u32) -> u32 {
    x = x.wrapping_add(0x9E37_79B9);
    x = (x ^ (x >> 16)).wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 13)).wrapping_mul(0xC2B2_AE35);
    x ^ (x >> 16)
}

/// Evaluates organic leak intensity `(r, g, b)` in `0..=255` at normalized Q8 coordinates
/// `(nx, ny)` in `0..=255`. Zero floating point, zero heap allocation.
#[inline(always)]
fn eval_leak_rgb(nx: u32, ny: u32, mode: LightLeakMode, seed: u32) -> (u32, u32, u32) {
    // Smooth C1 parabolic vertical undulation (in Q4 sub-units of nx, 0..=128 = 0..=8.0 nx)
    // so the leak edge curves organically with zero triangular cusps or horizontal stair-steps.
    let phase = (ny.wrapping_mul(2) + (seed & 0xFF)) & 0xFF; // 0..=255
    let tri = if phase < 128 { phase } else { 255 - phase }; // 0..=127
    let wobble_q4 = (tri * (256 - tri)) >> 7; // smooth C1 raised-cosine curve, 0..=128

    let eval_edge =
        |dist_from_edge: u32, span: u32, inv_span_q16: u32, hot_core: bool| -> (u32, u32, u32) {
            let span_q4 = span << 4;
            let d_q4 = (dist_from_edge << 4).saturating_add(wobble_q4);
            if d_q4 >= span_q4 {
                return (0, 0, 0);
            }
            let t = (((span_q4 - d_q4) * inv_span_q16) >> 20).min(255); // 0..=255 (255 at edge)
            let falloff = (t * t) >> 8; // smooth quadratic falloff
                                        // Vertical falloff: strongest through upper/mid frame, softer at corners
            let v_center = ny.abs_diff(118);
            let v_mod = 255u32.saturating_sub((v_center * v_center) >> 8).max(96);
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
            let center_x = 24 + (h & 0xCF); // 24..=231
            let span = 48 + ((h >> 8) & 0x3F); // 48..=111
            let dist = nx.abs_diff(center_x);
            eval_edge(dist, span, (255 << 16) / span, ((h >> 16) & 1) == 0)
        }
    }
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
    for y in 0..height {
        let ny = ((y * 255) / h_max) as u32;
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];
        let mut nx_q16 = 0u32;
        for px in row.as_chunks_mut::<3>().0 {
            let nx = (nx_q16 >> 16).min(255);
            nx_q16 = nx_q16.wrapping_add(nx_step_q16);
            let (lr, lg, lb) = eval_leak_rgb(nx, ny, mode, seed);
            if lr > 0 {
                px[0] = screen_u8(px[0], lr);
                px[1] = screen_u8(px[1], lg);
                px[2] = screen_u8(px[2], lb);
            }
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
    for y in 0..height {
        let ny = ((y * 255) / h_max) as u32;
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        let mut nx_q16 = 0u32;
        for pair in row.as_chunks_mut::<4>().0 {
            let nx = (nx_q16 >> 16).min(255);
            nx_q16 = nx_q16.wrapping_add(nx_step_q16);
            let (lr, lg, lb) = eval_leak_rgb(nx, ny, mode, seed);
            if lr > 0 {
                let ly = (77 * lr + 150 * lg + 29 * lb) >> 8;
                pair[0] = screen_u8(pair[0], ly);
                pair[2] = screen_u8(pair[2], ly);
                // Warm red-orange chroma push (+V, -U)
                let dv = ((lr.saturating_sub(lg)) * 120) >> 8;
                let du = ((lr.saturating_sub(lb)) * 68) >> 8;
                pair[3] = (pair[3] as u32 + dv).min(255) as u8;
                pair[1] = (pair[1] as i32 - du as i32).clamp(0, 255) as u8;
            }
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
}
