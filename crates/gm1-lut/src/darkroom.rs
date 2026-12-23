//! Studio color controls are baked into the working Q12 grid once per change.
pub use crate::verified_kernels::darkroom_centered as centered;
use crate::verified_kernels::luma_rgb_i32;

fn curve(c: i32, stops: &[u8]) -> i32 {
    let x = c.clamp(0, 4096);
    let i = (x as usize / 1024).min(3);
    let t = x - i as i32 * 1024;
    let offset = |j: usize| (i32::from(stops[j]) - 8) * 64;
    x + (offset(i) * (1024 - t) + offset(i + 1) * t) / 1024
}
/// Six sectors, 256 units each.
pub(crate) fn hue([r, g, b]: [i32; 3]) -> (i32, i32, i32) {
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let c = hi - lo;
    let h = if c == 0 {
        0
    } else if hi == r {
        (g - b) * 256 / c
    } else if hi == g {
        512 + (b - r) * 256 / c
    } else {
        1024 + (r - g) * 256 / c
    };
    (h.rem_euclid(1536), c, lo)
}
fn wheel(h: i32, c: i32) -> [i32; 3] {
    let h = h.rem_euclid(1536);
    let a = c * (h % 256) / 256;
    let b = c - a;
    match h / 256 {
        0 => [c, a, 0],
        1 => [b, c, 0],
        2 => [0, c, a],
        3 => [0, b, c],
        4 => [a, 0, c],
        _ => [c, 0, b],
    }
}
fn selective(p: [i32; 3], v: &[u8; 180]) -> [i32; 3] {
    let (h, c, lo) = hue(p);
    if c == 0 {
        return p;
    }
    let band = h as usize / 192;
    let mix = |start: usize| {
        let a = i32::from(v[start + band]) - 8;
        let b = i32::from(v[start + (band + 1) % 8]) - 8;
        a * (192 - h % 192) + b * (h % 192)
    };
    let target = i32::from(v[74]) * 96;
    let distance = (h - target + 768).rem_euclid(1536) - 768;
    let range = 48 + 24 * i32::from(v[75]);
    let mask = (range - distance.abs()).max(0) * 256 / range;
    let replacement = i32::from(v[76]) * 96;
    let turn = (replacement - h + 768).rem_euclid(1536) - 768;
    if mix(50) == 0 && mix(58) == 0 && mix(66) == 0 && (mask == 0 || v[77] == 0) && v[78] == 0 {
        return p;
    }
    let new_h = h + mix(50) / 16 + turn * mask * i32::from(v[77]) / (256 * 15);
    let mid = lo + c / 2;
    let sat = (c * (3072 + mix(58)) / 3072).min(2 * mid.min(4096 - mid));
    let light = mix(66) * c / 24576;
    let grey = luma_rgb_i32(p[0], p[1], p[2]);
    let isolate = (256 - mask) * i32::from(v[78]) / 15;
    let protect = if (12..=164).contains(&h) {
        i32::from(v[79])
    } else {
        0
    };
    let mut out = wheel(new_h, sat);
    for (i, q) in out.iter_mut().enumerate() {
        let x = *q + mid - sat / 2 + light;
        let keyed = x + (grey - x) * isolate / 256;
        *q = keyed + (p[i] - keyed) * protect / 15;
    }
    out
}

pub fn bake(v: &[u8; 180], lut: &mut [[u16; 3]]) {
    let neutral = |i: usize| if centered(i) { 8 } else { 0 };
    if (10..80).all(|i| v[i] == neutral(i)) {
        return;
    }
    let v = &v.map(|x| x.min(15));
    let n = |i: usize| i32::from(v[i].min(15));
    let d = |i| n(i) - 8;
    let black = n(30) * 32;
    let white = 4096 - n(31) * 32;
    let pivot = 2048 + d(35) * 160;
    let tint = [d(39) * 48, d(40) * 40, -d(39) * 48];
    let selective_on = (50..80).any(|i| v[i] != neutral(i));
    let shadows = wheel(n(47) * 96, n(49) * 36);
    let highs = wheel(n(48) * 96, n(49) * 36);
    let weights = [n(44) + 1, n(45) + 1, n(46) + 1];
    for px in lut {
        let mut p = px.map(|x| i32::from(x.min(4096)));
        for (i, q) in p.iter_mut().enumerate() {
            let linear = ((*q - black) * 4096 / (white - black)).clamp(0, 4096);
            let mut x = curve(curve(linear, &v[10..15]), &v[15 + i * 5..20 + i * 5]);
            x += d(33) * (4096 - x).max(0) / 48 + (x - pivot) * d(34) / 32;
            let excess = (x - 2816).max(0);
            x -= excess * n(32) * excess / (15 * 4096);
            *q = (x + tint[i] - d(38) * 48).clamp(0, 4096);
        }
        if selective_on {
            p = selective(p, v)
        }
        let y = luma_rgb_i32(p[0], p[1], p[2]).clamp(0, 4096);
        let mono = (p[0] * weights[0] + p[1] * weights[1] + p[2] * weights[2])
            / weights.iter().sum::<i32>();
        let sat = 256 + d(42) * (4096 - y) / 256 + d(43) * y / 256 - n(36) * (y - 2560).max(0) / 96;
        let spread = p.iter().map(|x| (*x - y).abs()).max().unwrap();
        let gamut = 256 + n(37) * (spread - 1100).max(0) / 128;
        for i in 0..3 {
            let x = y + (p[i] - y) * sat.max(0) / gamut;
            let x = x + (mono - x) * n(41) / 15;
            let tone = ((shadows[i] - luma_rgb_i32(shadows[0], shadows[1], shadows[2]))
                * (4096 - y)
                + (highs[i] - luma_rgb_i32(highs[0], highs[1], highs[2])) * y)
                / 4096;
            px[i] = (x + tone).clamp(0, 4096) as u16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn controls() -> [u8; 180] {
        core::array::from_fn(|i| if centered(i) { 8 } else { 0 })
    }
    #[test]
    fn neutral_curves_and_bounded_output() {
        let mut samples = core::array::from_fn::<_, 257, _>(|i| {
            [(i * 16) as u16, 4096 - (i * 16) as u16, (i * 9) as u16]
        });
        let original = samples;
        bake(&controls(), &mut samples);
        assert_eq!(samples, original);
        for x in 0..=4096 {
            assert_eq!(curve(x, &[8; 5]), x);
        }
        for k in 0..32 {
            let v = core::array::from_fn(|i| ((i * 17 + k * 41 + i * k) % 16) as u8);
            let mut out = original;
            bake(&v, &mut out);
            assert!(out.iter().flatten().all(|&x| x <= 4096));
        }
        let mut v = controls();
        v[41] = 15;
        bake(&v, &mut samples);
        assert!(samples.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
    }
    fn selective_reference(p: [i32; 3], v: &[u8; 180]) -> [i32; 3] {
        let (h, c, lo) = hue(p);
        if c == 0 {
            return p;
        }
        let n = |i: usize| i64::from(v[i]);
        let band = h as usize / 192;
        let mix = |start: usize| {
            let a = n(start + band) - 8;
            let b = n(start + (band + 1) % 8) - 8;
            a * i64::from(192 - h % 192) + b * i64::from(h % 192)
        };
        let target = n(74) * 96;
        let distance = (i64::from(h) - target + 768).rem_euclid(1536) - 768;
        let range = 48 + 24 * n(75);
        let mask = (range - distance.abs()).max(0) * 256 / range;
        let replacement = n(76) * 96;
        let turn = (replacement - i64::from(h) + 768).rem_euclid(1536) - 768;
        let new_h = (i64::from(h) + mix(50) / 16 + turn * mask * n(77) / (256 * 15)) as i32;
        let mid = i64::from(lo + c / 2);
        let sat = (i64::from(c) * (3072 + mix(58)) / 3072).min(2 * mid.min(4096 - mid)) as i32;
        let light = (mix(66) * i64::from(c) / 24576) as i32;
        let grey = luma_rgb_i32(p[0], p[1], p[2]);
        let isolate = ((256 - mask) * n(78) / 15) as i32;
        let protect = if (12..=164).contains(&h) {
            i32::from(v[79])
        } else {
            0
        };
        let mut out = wheel(new_h, sat);
        for (i, q) in out.iter_mut().enumerate() {
            let x = *q + mid as i32 - sat / 2 + light;
            let keyed = x + (grey - x) * isolate / 256;
            *q = keyed + (p[i] - keyed) * protect / 15;
        }
        out
    }

    #[test]
    fn selective_matches_wide_reference_at_extrema_and_random_inputs() {
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as u8 % 16
        };
        let pixels = [
            [0, 0, 0],
            [4096, 4096, 4096],
            [4096, 0, 0],
            [0, 4096, 0],
            [0, 0, 4096],
            [4096, 4096, 0],
            [0, 4096, 4096],
            [4096, 0, 4096],
            [2048, 2048, 2048],
        ];
        for case in 0..400 {
            let v = core::array::from_fn::<_, 180, _>(|_| next());
            for px in pixels {
                assert_eq!(
                    selective(px, &v),
                    selective_reference(px, &v),
                    "case {case}"
                );
            }
            let p = [
                i32::from(next()) * 256,
                i32::from(next()) * 256,
                i32::from(next()) * 256,
            ];
            assert_eq!(
                selective(p, &v),
                selective_reference(p, &v),
                "random {case}"
            );
        }
    }

    #[test]
    fn hue_key_leaves_unselected_colors_alone() {
        let mut v = controls();
        v[76] = 8;
        v[77] = 15;
        let mut p = [[4096, 0, 0], [0, 4096, 0], [400, 400, 400]];
        bake(&v, &mut p);
        assert_eq!(p, [[0, 4096, 4096], [0, 4096, 0], [400, 400, 400]]);
        v[77] = 0;
        v[78] = 15;
        let green = selective([0, 4096, 0], &v);
        assert_eq!(green, [green[0]; 3]);
    }
}
