//! Scene-relative masks and local contrast from a fixed 180×120 overview.
use crate::darkroom::hue;
use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};
use crate::verified_kernels::luma_rgb_i32;
type Grid = [[u8; 3]; 180 * 120];
fn sample(data: &[u8], i: usize, packed: bool) -> [u8; 3] {
    if packed {
        let j = i / 2 * 4;
        yuv_to_rgb_u8(data[i * 2], data[j + 1], data[j + 3]).into()
    } else {
        data[i * 3..i * 3 + 3].try_into().unwrap()
    }
}
struct Local<'a> {
    v: [i32; 20],
    grid: Option<&'a Grid>,
}
impl Local<'_> {
    fn render(&self, p: [u8; 3], x: i32, y: i32) -> [u8; 3] {
        let v = &self.v;
        let rgb = p.map(i32::from);
        let lum = luma_rgb_i32(rgb[0], rgb[1], rgb[2]);
        let mut mask = 256;
        if v[6] > 0 {
            let distance = (lum - v[5] * 17).abs();
            mask = mask * (v[6] * 17 - distance).max(0) / (v[6] * 17);
        }
        if v[8] > 0 {
            let (h, c, _) = hue(rgb);
            let distance = ((h - v[7] * 96 + 768).rem_euclid(1536) - 768).abs();
            mask = mask * (v[8] * 50 - distance).max(0) / (v[8] * 50) * c.min(32) / 32;
        }
        if v[9] > 0 {
            mask = 256 - mask
        }
        if mask == 0 {
            return p;
        }
        let avg = if let Some(grid) = self.grid {
            let at = |a: i32, b: i32| {
                grid[(b.clamp(0, 119) * 180 + a.clamp(0, 179)) as usize].map(i32::from)
            };
            let radius = 1 + v[16] / 3;
            let mut blur = [0; 3];
            for pixel in [
                at(x - radius, y),
                at(x + radius, y),
                at(x, y - radius),
                at(x, y + radius),
            ] {
                for (b, c) in blur.iter_mut().zip(pixel) {
                    *b += c
                }
            }
            blur.map(|c| c / 4)
        } else {
            rgb
        };
        let dx = x - v[2] * 12;
        let dy = y - v[3] * 8;
        let r = 8 + v[4] * 7;
        let radial = (r * r - dx * dx - dy * dy).max(0) * 256 / (r * r);
        let grad = match v[1] {
            1 => y * 256 / 119,
            2 => (179 - x) * 256 / 179,
            3 => x * 256 / 179,
            _ => (119 - y) * 256 / 119,
        };
        let exposure = (v[0] - 8) * grad + (v[10] - 8) * radial + (v[17] - 8) * 256;
        let clarity = (lum - luma_rgb_i32(avg[0], avg[1], avg[2])) * (v[11] - 8) / 8;
        let haze = (lum - 140) * v[12] / 32;
        let glow = (luma_rgb_i32(avg[0], avg[1], avg[2]) - 164).max(0) * v[13] / 32;
        let split = (128 - lum).max(0) * v[14] / 64;
        let mut out = p;
        for (i, c) in rgb.into_iter().enumerate() {
            let change = c * exposure / 2048
                + clarity
                + haze
                + glow
                + [-split, 0, split][i]
                + (c - lum) * (v[15] - 8) / 8
                + (avg[i] - c) * v[18] / 24
                + (c - avg[i]) * v[19] / 32;
            out[i] = (c + change * mask / 256).clamp(0, 255) as u8;
        }
        out
    }
}
/// `true` when any local adjustment or mask control would run the spatial pass.
pub fn active(settings: &[u8; 180]) -> bool {
    let v = core::array::from_fn::<_, 20, _>(|i| i32::from(settings[80 + i].min(15)));
    !([0, 10, 11, 15, 17].iter().all(|&i| v[i] == 8)
        && [12, 13, 14, 18, 19].iter().all(|&i| v[i] == 0))
}

/// Measured warm ARM slope (instructions/pixel) for the full graduated local pass.
pub const MEASURED_STILL_IPP: u32 = 356;

/// Rough 16 MP still latency estimate for the measured local pass.
pub fn estimated_still_ms(settings: &[u8; 180]) -> u32 {
    if active(settings) {
        crate::pipeline::measured_ipp_to_still_ms(MEASURED_STILL_IPP)
    } else {
        0
    }
}

pub fn apply(settings: &[u8; 180], data: &mut [u8], w: usize, h: usize, packed: bool) -> bool {
    let v = core::array::from_fn(|i| i32::from(settings[80 + i].min(15)));
    if !active(settings) {
        return false;
    }
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || packed && !w.is_multiple_of(2) {
        return false;
    }
    let stride = if packed { 2 } else { 3 };
    if data.len() < w * h * stride {
        return false;
    }
    let neighbor = v[11] != 8 || v[13] != 0 || v[18] != 0 || v[19] != 0;
    let mut lease = if neighbor {
        match crate::scratch::Lease::acquire() {
            Some(lease) => Some(lease),
            None => return false,
        }
    } else {
        None
    };
    let grid = lease.as_mut().map(|lease| {
        // SAFETY: integer grid is completely overwritten before filtering.
        let grid = unsafe { lease.view::<Grid>() };
        for (i, p) in grid.iter_mut().enumerate() {
            *p = sample(data, (i / 180 * h / 120) * w + i % 180 * w / 180, packed);
        }
        &*grid
    });
    let filter = Local { v, grid };
    for y in 0..h {
        let gy = (y * 120 / h) as i32;
        let row = &mut data[y * w * stride..(y + 1) * w * stride];
        for (i, p) in row.chunks_exact_mut(if packed { 4 } else { 3 }).enumerate() {
            let x = if packed { i * 2 } else { i };
            if packed {
                let p0: [u8; 3] = yuv_to_rgb_u8(p[0], p[1], p[3]).into();
                let p1: [u8; 3] = yuv_to_rgb_u8(p[2], p[1], p[3]).into();
                let a = filter.render(p0, (x * 180 / w) as i32, gy);
                let b = filter.render(p1, ((x + 1) * 180 / w) as i32, gy);
                if a == p0 && b == p1 {
                    continue;
                }
                let [(l, u, v), (r, s, t)] = [a, b].map(|[r, g, b]| rgb_to_yuv_u8(r, g, b));
                p.copy_from_slice(&[l, u.midpoint(s), r, v.midpoint(t)]);
            } else {
                let a = filter.render([p[0], p[1], p[2]], (x * 180 / w) as i32, gy);
                p.copy_from_slice(&a);
            }
        }
    }
    true
}

#[test]
fn masks_preserve_excluded_pixels_and_guards() {
    let mut v = core::array::from_fn(|i| if crate::darkroom::centered(i) { 8 } else { 0 });
    let mut rgb = [110u8; 180 * 3 + 3];
    assert!(!apply(&v, &mut rgb, 180, 1, false));
    v[90] = 15;
    v[82] = 8;
    v[84] = 3;
    assert!(apply(&v, &mut rgb, 180, 1, false));
    assert!(rgb[96 * 3] > 110);
    assert_eq!(&rgb[..3], &[110; 3]);
    assert_eq!(&rgb[180 * 3..], &[110; 3]);
    let mut packed = [100, 128, 100, 128, 88, 99];
    v[85] = 15;
    v[86] = 1;
    assert!(apply(&v, &mut packed, 2, 1, true));
    assert_eq!(packed, [100, 128, 100, 128, 88, 99]);
    v[89] = 1;
    v[97] = 15;
    assert!(apply(&v, &mut packed, 2, 1, true));
    assert!(packed[0] > 100);
    assert_eq!(&packed[4..], &[88, 99]);
    assert!(!apply(&v, &mut packed, 3, 1, true));
}
