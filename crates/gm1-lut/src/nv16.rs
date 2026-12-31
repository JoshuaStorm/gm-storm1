//! Native NV16 (semi-planar YUV 4:2:2: full-res `Y` plane + interleaved `CbCr` plane)
//! effect adapters for full-resolution Panasonic JPEG stills.
//!
//! Zero heap allocation; scratch buffers use the shared `scratch::Lease` workspace.
#![allow(clippy::too_many_arguments)]
use crate::glitch::{GlitchLayer, GlitchRack};
use crate::verified_kernels::{
    glitch_lerp_u8 as lerp_u8, glitch_short_bus_byte as short_bus_byte,
    glitch_triangle_fold_u8 as triangle_fold_u8, splitmix32 as hash32,
};

const MAX_W: usize = 8192;

#[inline]
fn row_y_mut(y: &mut [u8], stride: usize, w: usize, row: usize) -> &mut [u8] {
    let start = row * stride;
    &mut y[start..start + w]
}
#[inline]
fn row_uv_mut(uv: &mut [u8], stride: usize, w: usize, row: usize) -> &mut [u8] {
    let start = row * stride;
    &mut uv[start..start + w]
}

fn gcd_usize(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Applies all enabled modular Glitch Rack layers to an NV16 frame in-place.
pub fn apply_glitch_rack_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    rack: GlitchRack,
) {
    if !rack.is_active()
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || width > MAX_W
        || y_stride < width
        || uv_stride < width
        || y.len() < y_stride * height
        || uv.len() < uv_stride * height
    {
        return;
    }
    for layer in GlitchLayer::ALL {
        if !rack.is_layer_on(layer) {
            continue;
        }
        let amt = rack.amounts[layer.index()].min(100) as usize;
        if amt == 0 {
            continue;
        }
        let seed = (rack.seed as u32) ^ ((layer.index() as u32).wrapping_mul(0x9E37_79B9));
        apply_layer(y, uv, y_stride, uv_stride, width, height, layer, amt, seed);
    }
}

fn apply_layer(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    layer: GlitchLayer,
    amt: usize,
    seed: u32,
) {
    match layer {
        GlitchLayer::PixelSort => glitch_pixel_sort(y, ys, w, h, amt),
        GlitchLayer::BlockMosh => glitch_block_mosh(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::SyncTear => glitch_sync_tear(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::StairEcho => glitch_stair_echo(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::BitBend => glitch_bit_bend(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::PinMatrix => glitch_pin_matrix(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::ChromaBend => glitch_chroma_bend(uv, cs, w, h, amt, seed),
        GlitchLayer::RgbSplit => glitch_rgb_split(uv, cs, w, h, amt, seed),
        GlitchLayer::BayerSlip => glitch_bayer_slip(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::NtscVhs => glitch_ntsc_vhs(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::VHoldRoll => glitch_vhold_roll(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::WaveFold => glitch_wave_fold(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::SludgeFold => glitch_sludge_fold(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::RuttEtra => {}
        GlitchLayer::DctCrush => {}
        GlitchLayer::Trinitron => {}
        GlitchLayer::Feedback => {}
        GlitchLayer::IsoContour => {}
        GlitchLayer::LensWarp => {}
        GlitchLayer::Ripple => {}
        GlitchLayer::Twirl => {}
        GlitchLayer::Mirror => {}
    }
}

fn glitch_pixel_sort(y: &mut [u8], ys: usize, w: usize, h: usize, amt: usize) {
    let pairs = w / 2;
    let lo = (165usize.saturating_sub(amt)).max(45) as u8;
    let hi = (210usize + (amt * 45) / 100).min(255) as u8;
    let max_span = ((h * (12 + amt / 2)) / 100).clamp(8.min(h), h);
    for p in 0..pairs {
        let mut row = 0usize;
        while row < h {
            let lum = ((y[row * ys + p * 2] as u16 + y[row * ys + p * 2 + 1] as u16) >> 1) as u8;
            if lum < lo || lum > hi {
                row += 1;
                continue;
            }
            let start = row;
            row += 1;
            while row < h && (row - start) < max_span {
                let l = ((y[row * ys + p * 2] as u16 + y[row * ys + p * 2 + 1] as u16) >> 1) as u8;
                if l < lo || l > hi {
                    break;
                }
                row += 1;
            }
            let len = row - start;
            if len < 3 {
                continue;
            }
            let mut gap = len / 2;
            while gap > 0 {
                for i in gap..len {
                    let di = (start + i) * ys + p * 2;
                    let t0 = y[di];
                    let t1 = y[di + 1];
                    let tk = (t0 as u16 + t1 as u16) >> 1;
                    let mut j = i;
                    while j >= gap {
                        let pi = (start + j - gap) * ys + p * 2;
                        let pk = (y[pi] as u16 + y[pi + 1] as u16) >> 1;
                        if pk <= tk {
                            break;
                        }
                        let ci = (start + j) * ys + p * 2;
                        y[ci] = y[pi];
                        y[ci + 1] = y[pi + 1];
                        j -= gap;
                    }
                    let put = (start + j) * ys + p * 2;
                    y[put] = t0;
                    y[put + 1] = t1;
                }
                gap /= 2;
            }
        }
    }
}

fn glitch_block_mosh(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let blk = ((w * 16 / 720).clamp(8, 64) + 1) & !1;
    let blk_p = (blk / 2).max(1);
    let pairs = w / 2;
    let cols = pairs / blk_p;
    let rows = h / blk;
    if cols < 2 || rows < 2 {
        return;
    }
    let prob = ((amt as u32 * 95) / 100).max(12);
    for by in 0..rows {
        for bx in 0..cols {
            let bh = hash32(
                ((by as u32) << 16)
                    .wrapping_add(bx as u32)
                    .wrapping_mul(0x045D_9F3B)
                    ^ seed,
            );
            if (bh & 0xFF) >= prob {
                continue;
            }
            let dx = (((bh >> 8) & 7) as isize) - 3;
            let dy = (((bh >> 11) & 7) as isize) - 3;
            let sxb = (bx as isize + dx).clamp(0, cols as isize - 1) as usize;
            let syb = (by as isize + dy).clamp(0, rows as isize - 1) as usize;
            if sxb == bx && syb == by {
                continue;
            }
            let chroma_only = ((bh >> 16) & 3) == 0;
            let dst_p0 = bx * blk_p;
            let src_p0 = sxb * blk_p;
            let dst_y0 = by * blk;
            let src_y0 = syb * blk;
            for ly in 0..blk.min(h - dst_y0.max(src_y0)) {
                let dy = dst_y0 + ly;
                let sy = (src_y0 + ly).min(h - 1);
                for lp in 0..blk_p.min(pairs - dst_p0.max(src_p0)) {
                    let dp = (dy * cs) + (dst_p0 + lp) * 2;
                    let sp = (sy * cs) + (src_p0 + lp) * 2;
                    if chroma_only {
                        uv[dp] = uv[sp];
                        uv[dp + 1] = uv[sp + 1];
                    } else {
                        let ydp = dy * ys + (dst_p0 + lp) * 2;
                        let ysp = sy * ys + (src_p0 + lp) * 2;
                        let t0 = y[ysp];
                        let t1 = y[ysp + 1];
                        let u = uv[sp];
                        let v = uv[sp + 1];
                        y[ydp] = t0;
                        y[ydp + 1] = t1;
                        uv[dp] = u;
                        uv[dp + 1] = v;
                    }
                }
            }
        }
    }
}

fn glitch_sync_tear(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let pairs = w / 2;
    let max_shift_p = ((pairs * (8 + amt * 2)) / 1000).max(2).min(pairs / 2);
    let band_h = (h / 24).max(2);
    for row in 0..h {
        let bh = hash32(((row / band_h) as u32).wrapping_mul(0x27D4_EB2D) ^ seed);
        if (bh & 0xFF) >= ((amt as u32 * 140) / 100).max(20) {
            continue;
        }
        let shift_p = ((bh >> 8) as usize % max_shift_p).min(pairs - 1);
        let shift_px = shift_p * 2;
        let yr = row_y_mut(y, ys, w, row);
        let cr = row_uv_mut(uv, cs, w, row);
        if ((bh >> 20) & 1) == 0 {
            yr.rotate_right(shift_px);
            cr.rotate_right(shift_px);
        } else {
            yr.rotate_left(shift_px);
            cr.rotate_left(shift_px);
        }
    }
}

fn glitch_stair_echo(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let slices = 2 + amt / 22;
    let step_x = (((w * (6 + amt / 8)) / 720).max(4) & !1).min((w / 5) & !1);
    let step_y = ((h * (4 + amt / 12)) / 480).max(2).min(h / 6);
    let mix = ((amt as u32 * 210) / 100).min(230);
    if step_x == 0 {
        return;
    }
    for s in 0..slices {
        let hs = hash32(seed.wrapping_add((s as u32).wrapping_mul(0x517C_C1B7)));
        let y0 = ((hs as usize) % (h - step_y.max(2))).max(step_y);
        let slice_h = ((h / 10) + ((hs >> 8) as usize % (h / 8).max(4))).min(h - y0);
        for row in y0..(y0 + slice_h) {
            let sy = row - step_y;
            for x in (step_x..w).step_by(2) {
                let d = row * ys + x;
                let s = sy * ys + (x - step_x);
                let d0 = lerp_u8(y[d], y[s], mix);
                let d1 = lerp_u8(y[d + 1], y[s + 1], mix);
                let cu = row * cs + x;
                let su = sy * cs + (x - step_x);
                let du = lerp_u8(uv[cu], uv[su], mix);
                let dv = lerp_u8(uv[cu + 1], uv[su + 1], mix);
                y[d] = d0;
                y[d + 1] = d1;
                uv[cu] = du;
                uv[cu + 1] = dv;
            }
        }
    }
}

fn glitch_bit_bend(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let shift = if amt >= 75 {
        5u8
    } else if amt >= 40 {
        4u8
    } else {
        3u8
    };
    let mask = !((1u8 << shift) - 1);
    let xor_thresh = (235usize.saturating_sub(amt)).max(115) as u8;
    let band_h = (h / 40).max(1);
    for row in 0..h {
        let bh = hash32(((row / band_h) as u32).wrapping_mul(0x7FEB_352D) ^ seed);
        let pin_fault = (bh & 0xFF) < ((amt as u32 * 55) / 100);
        for p in 0..w / 2 {
            let i = row * ys + p * 2;
            let c = row * cs + p * 2;
            let y0 = y[i] & mask;
            let y1 = y[i + 1] & mask;
            y[i] = if y0 > xor_thresh { y0 ^ 0x60 } else { y0 };
            y[i + 1] = if y1 > xor_thresh { y1 ^ 0x60 } else { y1 };
            uv[c] &= mask;
            uv[c + 1] &= mask;
            if y0 > xor_thresh || pin_fault {
                uv[c + 1] ^= 0x40;
            }
        }
    }
}

fn glitch_pin_matrix(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let mix = ((amt as u32 * 256) / 100).min(256);
    let soft = mix >> 2;
    let band_h = (h / 18).max(2);
    let topo0 = seed & 3;
    let salt = seed.wrapping_mul(0x045D_9F3B);
    let thresh = 70 + amt as u32 * 2;
    let mut bi = 0u32;
    let mut row0 = 0usize;
    while row0 < h {
        let stop = (row0 + band_h).min(h);
        let bhash = hash32(bi ^ salt);
        let on = (bhash & 255) < thresh;
        let base = if on {
            (topo0 + (bhash >> 8)) & 3
        } else {
            topo0
        };
        let m = if on { mix } else { soft };
        for row in row0..stop {
            for x in 0..w {
                let yi = row * ys + x;
                let ci = row * cs + (x & !1);
                let t = match x & 1 {
                    0 => base,
                    _ => base,
                };
                y[yi] = lerp_u8(y[yi], short_bus_byte(y[yi], t), m);
                if x & 1 == 0 {
                    uv[ci] = lerp_u8(uv[ci], short_bus_byte(uv[ci], base + 1), m);
                    uv[ci + 1] = lerp_u8(uv[ci + 1], short_bus_byte(uv[ci + 1], base + 2), m);
                }
            }
        }
        row0 = stop;
        bi += 1;
    }
}

fn glitch_chroma_bend(uv: &mut [u8], cs: usize, w: usize, h: usize, amt: usize, seed: u32) {
    let pairs = w / 2;
    let base_shift = ((pairs * (4 + amt / 4)) / 360).max(1);
    let band_h = (h / 28).max(2);
    for row in 0..h {
        let bh = hash32(((row / band_h) as u32).wrapping_mul(0x9E37_79B1) ^ seed);
        let fault = (bh & 0xFF) < ((amt as u32 * 135) / 100).max(18);
        let swap_uv = fault && ((bh >> 8) & 7) < 3;
        let invert_v = fault && ((bh >> 11) & 7) < 2;
        let shift_p = if fault {
            base_shift + ((bh >> 16) as usize % (base_shift * 2 + 1))
        } else {
            (base_shift / 2).max(1)
        };
        let row_slice = row_uv_mut(uv, cs, w, row);
        for p in (0..pairs).rev() {
            let sp = p.saturating_sub(shift_p);
            let mut u = row_slice[sp * 2];
            let mut v = row_slice[sp * 2 + 1];
            if swap_uv {
                core::mem::swap(&mut u, &mut v);
            }
            if invert_v {
                v = 255u8.saturating_sub(v);
            }
            if fault {
                u = ((u as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                v = ((v as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
            }
            row_slice[p * 2] = u;
            row_slice[p * 2 + 1] = v;
        }
    }
}

fn glitch_rgb_split(uv: &mut [u8], cs: usize, w: usize, h: usize, amt: usize, seed: u32) {
    let pairs = w / 2;
    let max_dp = ((pairs * (2 + amt / 5)) / 360).max(1).min(pairs / 4);
    let mut y = 0usize;
    while y < h {
        let end = (y + 6).min(h);
        let wave = hash32(((y / 6) as u32).wrapping_add(seed)) & 3;
        let dp = (max_dp + wave as usize).min(pairs - 1);
        for row in y..end {
            let slice = row_uv_mut(uv, cs, w, row);
            for p in (dp..pairs).rev() {
                slice[p * 2 + 1] = slice[(p - dp) * 2 + 1];
            }
            for p in 0..pairs - dp {
                slice[p * 2] = slice[(p + dp) * 2];
            }
        }
        y = end;
    }
}

fn glitch_bayer_slip(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let band_h = (h / 20).max(2);
    let prob = (45 + amt * 2).min(220) as u32;
    let pairs = w / 2;
    let band_salt = seed.wrapping_mul(0x27D4_EB2D);
    let col_salt = seed.wrapping_mul(0x1656_67B1);
    let streak_thresh = (amt as u32 / 12).max(1);
    let mut row0 = 0usize;
    let mut bi = 0u32;
    while row0 < h {
        let stop = (row0 + band_h).min(h);
        let bh = hash32(bi ^ band_salt);
        if (bh & 255) < prob {
            for row in row0..stop {
                let odd = (row & 1) != 0;
                let slice = row_uv_mut(uv, cs, w, row);
                for p in 0..pairs {
                    let u = slice[p * 2];
                    let v = slice[p * 2 + 1];
                    let complement = ((p & 1) == 1) == odd;
                    if complement {
                        slice[p * 2] = 255u8.wrapping_sub(v);
                        slice[p * 2 + 1] = 255u8.wrapping_sub(u);
                    } else {
                        slice[p * 2] = v;
                        slice[p * 2 + 1] = u;
                    }
                }
            }
        }
        row0 = stop;
        bi += 1;
    }
    for col in 0..pairs {
        let col_h = hash32(col as u32 ^ col_salt);
        if (col_h & 511) < streak_thresh {
            let streak = ((col_h >> 10) & 63) as u8;
            if streak != 0 {
                for row in 0..h {
                    let i = row * ys + col * 2;
                    y[i] = y[i].saturating_add(streak);
                    y[i + 1] = y[i + 1].saturating_add(streak);
                }
            }
        }
    }
}

fn glitch_ntsc_vhs(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let alpha = ((20 + amt * 2) as i32).min(235);
    let inv_a = 256 - alpha;
    let scan_dim = (256 - (amt as u32 * 72) / 100) as i32;
    let dot_amp = (amt as i32 / 10).max(1);
    for row in 0..h {
        let odd = (row & 1) == 1;
        let mut u_acc = 128i32 << 8;
        let mut v_acc = 128i32 << 8;
        let jitter = ((hash32(row as u32 ^ seed) & 3) as i32) - 1;
        for p in 0..w / 2 {
            let ci = row * cs + p * 2;
            u_acc = (u_acc * alpha + ((uv[ci] as i32) << 8) * inv_a) >> 8;
            v_acc = (v_acc * alpha + ((uv[ci + 1] as i32) << 8) * inv_a) >> 8;
            let yi = row * ys + p * 2;
            let mut y0 = y[yi] as i32 + dot_amp + jitter;
            let mut y1 = y[yi + 1] as i32 - dot_amp + jitter;
            if odd {
                y0 = (y0 * scan_dim) >> 8;
                y1 = (y1 * scan_dim) >> 8;
            }
            y[yi] = y0.clamp(0, 255) as u8;
            y[yi + 1] = y1.clamp(0, 255) as u8;
            uv[ci] = (u_acc >> 8).clamp(0, 255) as u8;
            uv[ci + 1] = (v_acc >> 8).clamp(0, 255) as u8;
        }
    }
}

fn rotate_rows(plane: &mut [u8], stride: usize, len: usize, h: usize, roll: usize) {
    let cycles = gcd_usize(h, roll);
    for start in 0..cycles {
        for bx in 0..len {
            let saved = plane[start * stride + bx];
            let mut cur = start;
            loop {
                let next = (cur + h - roll) % h;
                if next == start {
                    plane[cur * stride + bx] = saved;
                    break;
                }
                plane[cur * stride + bx] = plane[next * stride + bx];
                cur = next;
            }
        }
    }
}

fn glitch_vhold_roll(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let roll = ((h * (8 + amt / 2)) / 100 + (hash32(seed) as usize % (h / 5).max(1))) % h;
    if roll == 0 {
        return;
    }
    rotate_rows(y, ys, w, h, roll);
    rotate_rows(uv, cs, w, h, roll);
    let bar_h = (h / 28).max(2);
    for dy in 0..bar_h {
        let row = (roll + dy) % h;
        for x in 0..w {
            y[row * ys + x] >>= 3;
        }
        for x in 0..w {
            uv[row * cs + x] = 128;
        }
    }
}

fn glitch_wave_fold(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let gain_q8 = 330 + (amt as u32 * 640) / 100;
    let mix = ((amt as u32 * 240) / 100).min(256);
    let phase = (seed & 63) * 3;
    for row in 0..h {
        for p in 0..w / 2 {
            let yi = row * ys + p * 2;
            let ci = row * cs + p * 2;
            let y0 = y[yi];
            let y1 = y[yi + 1];
            let u = uv[ci];
            let v = uv[ci + 1];
            let fy0 = triangle_fold_u8(((y0 as u32 * gain_q8) >> 8) + phase);
            let fy1 = triangle_fold_u8(((y1 as u32 * gain_q8) >> 8) + phase);
            let fu = triangle_fold_u8(((u as u32 * gain_q8) >> 8) + (y0 as u32 >> 1));
            let fv = triangle_fold_u8(((v as u32 * gain_q8) >> 8) + (y1 as u32 >> 1));
            y[yi] = lerp_u8(y0, fy0, mix);
            y[yi + 1] = lerp_u8(y1, fy1, mix);
            uv[ci] = lerp_u8(u, fu, mix);
            uv[ci + 1] = lerp_u8(v, fv, mix);
        }
    }
}

fn acid_fold(v: u8, gain_q8: u32, phase: u32, mod_v: u8, grit: i32) -> u8 {
    let s1 = triangle_fold_u8(((v as u32 * gain_q8) >> 8) + phase + ((mod_v as u32) >> 1));
    let s2_in = (s1 as u32 * 390) >> 8;
    let mut s2 = triangle_fold_u8(s2_in + (phase >> 1)) as i32;
    if s2 > 188 {
        s2 = 248 + ((s2 - 188) >> 3);
    } else if s2 < 48 {
        s2 >>= 2;
    } else {
        s2 = (s2 & !0x1F) + ((s2 & 0x1F) >> 2);
    }
    (s2 + grit).clamp(0, 255) as u8
}

fn glitch_sludge_fold(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let gain_q8 = 610 + (amt as u32 * 980) / 100;
    let mix = ((amt as u32 * 250) / 100).min(256);
    let step = (2 + (amt / 18)) & !1;
    let step = step.max(2);
    let base_phase = (seed & 127) * 2;
    let grit_shift = if amt > 60 { 2 } else { 3 };
    for row in 0..h {
        let line_h = hash32(seed ^ (row as u32).wrapping_mul(0x045D_9F3B));
        let hum = ((row as u32 * 7 + (line_h & 15)) & 63) * 2;
        let mut hy = 0u8;
        let mut hu = 128u8;
        let mut hv = 128u8;
        for p in 0..w / 2 {
            let x = p * 2;
            let yi = row * ys + x;
            let ci = row * cs + x;
            let y0 = y[yi];
            let y1 = y[yi + 1];
            let u = uv[ci];
            let v = uv[ci + 1];
            if x % step == 0 || x == 0 {
                let n = hash32(seed ^ ((x as u32) << 12) ^ (row as u32));
                let grit = (((n & 0xFF) as i32) - 128) >> grit_shift;
                let ph = base_phase + hum;
                hy = acid_fold(y0, gain_q8, ph, v, grit);
                hu = acid_fold(u, gain_q8 + 110, ph + 89, y0, grit >> 1);
                hv = acid_fold(v, gain_q8 + 160, ph + 167, y1, -grit);
            }
            y[yi] = lerp_u8(y0, hy, mix);
            y[yi + 1] = lerp_u8(y0, hy, mix).max(lerp_u8(y1, hy, mix));
            uv[ci] = lerp_u8(u, hu, mix);
            uv[ci + 1] = lerp_u8(v, hv, mix);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::glitch::GlitchRack;
    use std::vec;

    #[test]
    fn nv16_glitch_layers_modify_frame_deterministically_and_preserve_guards() {
        let w = 32usize;
        let h = 24usize;
        let ys = w + 8;
        let cs = w + 8;
        let mut y_src = vec![0u8; ys * h + 16];
        let mut uv_src = vec![0u8; cs * h + 16];
        for row in 0..h {
            for x in 0..w {
                y_src[row * ys + x] = ((x * 7 + row * 11) & 0xFF) as u8;
                if x & 1 == 0 {
                    uv_src[row * cs + x] = ((x * 3 + row * 5 + 64) & 0xFF) as u8;
                    uv_src[row * cs + x + 1] = ((x * 5 + row * 13 + 96) & 0xFF) as u8;
                }
            }
        }
        for tail in 0..16 {
            y_src[ys * h + tail] = 0xA5;
            uv_src[cs * h + tail] = 0x5A;
        }
        let mut noop_y = y_src.clone();
        let mut noop_uv = uv_src.clone();
        apply_glitch_rack_nv16(
            &mut noop_y,
            &mut noop_uv,
            ys,
            cs,
            w,
            h,
            GlitchRack::default(),
        );
        assert_eq!(noop_y, y_src);
        assert_eq!(noop_uv, uv_src);

        let supported = [
            GlitchLayer::PixelSort,
            GlitchLayer::BlockMosh,
            GlitchLayer::SyncTear,
            GlitchLayer::StairEcho,
            GlitchLayer::BitBend,
            GlitchLayer::PinMatrix,
            GlitchLayer::ChromaBend,
            GlitchLayer::RgbSplit,
            GlitchLayer::BayerSlip,
            GlitchLayer::NtscVhs,
            GlitchLayer::VHoldRoll,
            GlitchLayer::WaveFold,
            GlitchLayer::SludgeFold,
        ];
        for layer in GlitchLayer::ALL {
            let mut rack = GlitchRack::default();
            rack.set_layer(layer, true, 70);
            let mut a_y = y_src.clone();
            let mut a_uv = uv_src.clone();
            apply_glitch_rack_nv16(&mut a_y, &mut a_uv, ys, cs, w, h, rack);
            let mut b_y = y_src.clone();
            let mut b_uv = uv_src.clone();
            apply_glitch_rack_nv16(&mut b_y, &mut b_uv, ys, cs, w, h, rack);
            assert_eq!(a_y, b_y, "layer {:?} nondeterministic Y", layer);
            assert_eq!(a_uv, b_uv, "layer {:?} nondeterministic UV", layer);
            assert_eq!(
                &a_y[ys * h..],
                &y_src[ys * h..],
                "layer {:?} Y guard",
                layer
            );
            assert_eq!(
                &a_uv[cs * h..],
                &uv_src[cs * h..],
                "layer {:?} UV guard",
                layer
            );
            if supported.contains(&layer) {
                assert!(
                    a_y != y_src || a_uv != uv_src,
                    "layer {:?} should modify frame",
                    layer
                );
            }
        }
    }

    #[test]
    fn nv16_core_fx_adapters_modify_planes_and_preserve_guards() {
        let w = 64usize;
        let h = 48usize;
        let ys = w + 4;
        let cs = w + 4;
        let mut y_src = vec![96u8; ys * h + 8];
        let mut uv_src = vec![128u8; cs * h + 8];
        for row in 0..h {
            for x in 0..w {
                y_src[row * ys + x] = if (16..48).contains(&x) && (12..36).contains(&row) {
                    240
                } else {
                    96
                };
            }
        }
        for i in 0..8 {
            y_src[ys * h + i] = 0xA5;
            uv_src[cs * h + i] = 0x5A;
        }
        let mut y = y_src.clone();
        let mut uv = uv_src.clone();
        crate::halation::apply_halation_nv16_tuned(
            &mut y,
            &mut uv,
            ys,
            cs,
            w,
            h,
            crate::HalationMode::Cine800T,
            crate::HalationTuning::default(),
        );
        assert!(y != y_src || uv != uv_src);
        assert_eq!(&y[ys * h..], &y_src[ys * h..]);
        assert_eq!(&uv[cs * h..], &uv_src[cs * h..]);

        let mut y = y_src.clone();
        let mut uv = uv_src.clone();
        crate::grain::apply_grain_nv16(
            &mut y,
            &mut uv,
            ys,
            cs,
            w,
            h,
            crate::GrainConfig {
                algo: crate::GrainAlgorithm::OrganicHalide,
                strength: crate::GrainStrength::Strong,
                size: crate::GrainSize::Small,
                seed: 7,
            },
        );
        assert!(y != y_src);
        assert_eq!(&y[ys * h..], &y_src[ys * h..]);

        let mut y = y_src.clone();
        let mut uv = uv_src.clone();
        crate::light_leak::apply_light_leak_nv16(
            &mut y,
            &mut uv,
            ys,
            cs,
            w,
            h,
            crate::LightLeakMode::DualEdge,
            42,
        );
        assert!(y != y_src || uv != uv_src);

        let mut y = y_src.clone();
        let mut uv = uv_src.clone();
        crate::date_stamp::apply_date_stamp_nv16(
            &mut y,
            &mut uv,
            ys,
            cs,
            w,
            h,
            crate::DateStampMode::Quartz90s,
            crate::StampDate::default(),
        );
        assert!(y != y_src);
        assert_eq!(&y[ys * h..], &y_src[ys * h..]);

        let mut y = y_src.clone();
        let mut uv = uv_src.clone();
        crate::diffusion::apply_diffusion_nv16(
            &mut y,
            &mut uv,
            ys,
            cs,
            w,
            h,
            crate::diffusion::DiffusionProfile::Champagne,
            crate::diffusion::DiffusionGrade::Grade1_2,
        );
        assert!(y != y_src || uv != uv_src);

        let mut y = y_src.clone();
        let mut uv = uv_src.clone();
        crate::lens::apply_lens_profile_nv16(
            &mut y,
            &mut uv,
            ys,
            cs,
            w,
            h,
            crate::lens::LensConfig::default(),
        );
        assert_eq!(y, y_src);
    }
}
