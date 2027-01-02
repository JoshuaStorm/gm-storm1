//! Native NV16 (semi-planar YUV 4:2:2: full-res `Y` plane + interleaved `CbCr` plane)
//! effect adapters for full-resolution Panasonic JPEG stills.
//!
//! Zero heap allocation; scratch buffers use the shared `scratch::Lease` workspace.
#![allow(clippy::too_many_arguments)]
use crate::glitch::{
    dct8x8_quantize_roundtrip, rgb_to_yuv_u8, GlitchLayer, GlitchRack, CONTOUR_PALETTE, FDBK_H,
    FDBK_LEN, FDBK_W, RUTT_MAX_H, WARP_SIN_Q8,
};
use crate::verified_kernels::{
    glitch_lerp_u8 as lerp_u8, glitch_short_bus_byte as short_bus_byte,
    glitch_triangle_fold_u8 as triangle_fold_u8, glitch_twirl_angle_index as twirl_angle_index,
    glitch_warp_wave as warp_wave, splitmix32 as hash32,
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
        GlitchLayer::RuttEtra => glitch_rutt_etra(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::DctCrush => glitch_dct_crush(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::Trinitron => glitch_trinitron(y, uv, ys, cs, w, h, amt),
        GlitchLayer::Feedback => glitch_feedback(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::IsoContour => glitch_iso_contour(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::LensWarp => glitch_lens_warp(y, uv, ys, cs, w, h, amt),
        GlitchLayer::Ripple => glitch_ripple(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::Twirl => glitch_twirl(y, uv, ys, cs, w, h, amt, seed),
        GlitchLayer::Mirror => glitch_mirror(y, uv, ys, cs, w, h, amt, seed),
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

fn rutt_etra_nv16_pass(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
    col: &mut [[u8; 3]; RUTT_MAX_H],
) {
    let h_clamped = h.min(RUTT_MAX_H);
    let stride = (h_clamped / 54).clamp(6, 26);
    let beam_r = (stride / 3).clamp(2, 6);
    let halo_r = beam_r + (beam_r >> 1).max(1);
    let max_lift = (h_clamped * (12 + (amt * 16) / 100)) / 100;
    let mix = ((amt as u32 * 300) / 100).min(256);
    let void_yuv: [u8; 3] = [8, 134, 126];
    let drift_amp = ((seed & 7) as usize) + 1;

    for x in (0..w).step_by(2) {
        for px in col.iter_mut().take(h_clamped) {
            *px = void_yuv;
        }
        let x_ripple = (((x / 16) + (seed as usize)) & 3) % drift_amp;
        let mut sy = 0usize;
        while sy < h_clamped {
            let yi = sy * ys + x;
            let ci = sy * cs + x;
            let luma = ((y[yi] as usize + y[yi + 1] as usize) >> 1) as u8;
            let u = uv[ci];
            let v = uv[ci + 1];
            let lift = ((luma as usize * max_lift) >> 8) + x_ripple;
            let dy = sy.saturating_sub(lift);

            let occ_start = (dy + beam_r).min(h_clamped);
            let occ_end = (sy + stride).min(h_clamped);
            for px in col.iter_mut().take(occ_end).skip(occ_start) {
                *px = void_yuv;
            }

            let beam_y = ((luma as u32 * 450) >> 8).clamp(88, 255) as u8;
            let core = [beam_y, u, v];
            let glow = [((beam_y as u32 * 165) >> 8) as u8, u, v];
            let y_top = dy.saturating_sub(halo_r);
            let y_bot = (dy + halo_r).min(h_clamped - 1);
            for (yy, px) in col.iter_mut().enumerate().take(y_bot + 1).skip(y_top) {
                let dist = yy.abs_diff(dy);
                if dist < beam_r {
                    *px = core;
                } else if glow[0] > px[0] {
                    *px = glow;
                }
            }
            sy += stride;
        }

        for (row, px) in col.iter().enumerate().take(h_clamped) {
            let yi = row * ys + x;
            let ci = row * cs + x;
            y[yi] = lerp_u8(y[yi], px[0], mix);
            y[yi + 1] = lerp_u8(y[yi + 1], px[0], mix);
            uv[ci] = lerp_u8(uv[ci], px[1], mix);
            uv[ci + 1] = lerp_u8(uv[ci + 1], px[2], mix);
        }
    }
}

fn glitch_rutt_etra(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: tightly packed integer array, fully overwritten before read.
    let col = unsafe { lease.view::<[[u8; 3]; RUTT_MAX_H]>() };
    rutt_etra_nv16_pass(y, uv, ys, cs, w, h, amt, seed, col);
}

fn glitch_dct_crush(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let q_scale_q4 = 16 + ((amt as i32 * 82) / 100);
    let mix = ((amt as u32 * 256) / 100).min(256);
    let cq = (6 + (amt as i32 / 8)).max(4);
    let mut by = 0usize;
    while by + 8 <= h {
        let mut bx = 0usize;
        while bx + 8 <= w {
            let mut y_blk = [[0i32; 8]; 8];
            let mut u_sum = 0i32;
            let mut v_sum = 0i32;
            for (dy, y_row) in y_blk.iter_mut().enumerate() {
                let y_off = (by + dy) * ys + bx;
                let c_off = (by + dy) * cs + bx;
                for dx in (0..8).step_by(2) {
                    y_row[dx] = y[y_off + dx] as i32 - 128;
                    y_row[dx + 1] = y[y_off + dx + 1] as i32 - 128;
                    u_sum += uv[c_off + dx] as i32;
                    v_sum += uv[c_off + dx + 1] as i32;
                }
            }
            let b_seed = hash32(seed ^ ((bx as u32) << 12) ^ (by as u32));
            dct8x8_quantize_roundtrip(&mut y_blk, q_scale_q4, b_seed);
            let avg_u = ((((u_sum >> 5) - 128) / cq) * cq + 128).clamp(0, 255) as u8;
            let avg_v = ((((v_sum >> 5) - 128) / cq) * cq + 128).clamp(0, 255) as u8;

            for (dy, y_row) in y_blk.iter().enumerate() {
                let y_off = (by + dy) * ys + bx;
                let c_off = (by + dy) * cs + bx;
                for dx in (0..8).step_by(2) {
                    let ny0 = (y_row[dx] + 128).clamp(0, 255) as u8;
                    let ny1 = (y_row[dx + 1] + 128).clamp(0, 255) as u8;
                    y[y_off + dx] = lerp_u8(y[y_off + dx], ny0, mix);
                    y[y_off + dx + 1] = lerp_u8(y[y_off + dx + 1], ny1, mix);
                    uv[c_off + dx] = lerp_u8(uv[c_off + dx], avg_u, mix);
                    uv[c_off + dx + 1] = lerp_u8(uv[c_off + dx + 1], avg_v, mix);
                }
            }
            bx += 8;
        }
        by += 8;
    }
}

/// Exact Q8 BT.601 YCbCr linear transform `M_rgb2yuv * diag(kr, kg, kb) * M_yuv2rgb`
/// for direct-YCbCr high-resolution (`>= 2048px`) Trinitron aperture-grille rendering.
#[derive(Clone, Copy)]
struct TrinitronYuvMat {
    ay: i32,
    by: i32,
    cy: i32,
    au: i32,
    bu: i32,
    cu: i32,
    av: i32,
    bv: i32,
    cv: i32,
}

impl TrinitronYuvMat {
    fn from_rgb_gains(kr: i32, kg: i32, kb: i32) -> Self {
        Self {
            ay: (77 * kr + 150 * kg + 29 * kb) >> 8,
            by: (-150 * 88 * kg + 29 * 454 * kb) >> 16,
            cy: (77 * 359 * kr - 150 * 183 * kg) >> 16,
            au: (-43 * kr - 85 * kg + 128 * kb) >> 8,
            bu: (85 * 88 * kg + 128 * 454 * kb) >> 16,
            cu: (-43 * 359 * kr + 85 * 183 * kg) >> 16,
            av: (128 * kr - 107 * kg - 21 * kb) >> 8,
            bv: (107 * 88 * kg - 21 * 454 * kb) >> 16,
            cv: (128 * 359 * kr + 107 * 183 * kg) >> 16,
        }
    }

    #[inline(always)]
    unsafe fn apply_pair(&self, yp: *mut u8, cp: *mut u8) {
        let y0 = i32::from(*yp);
        let y1 = i32::from(*yp.add(1));
        let u = i32::from(*cp) - 128;
        let v = i32::from(*cp.add(1)) - 128;
        let yb = self.by * u + self.cy * v;
        *yp = ((self.ay * y0 + yb) >> 8).clamp(0, 255) as u8;
        *yp.add(1) = ((self.ay * y1 + yb) >> 8).clamp(0, 255) as u8;
        let y_avg = (y0 + y1) >> 1;
        *cp = (128 + ((self.au * y_avg + self.bu * u + self.cu * v) >> 8)).clamp(0, 255) as u8;
        *cp.add(1) =
            (128 + ((self.av * y_avg + self.bv * u + self.cv * v) >> 8)).clamp(0, 255) as u8;
    }
}

#[inline(never)]
fn glitch_trinitron_hi_res_yuv(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    mix: u32,
    scan_h: usize,
) {
    let m = mix as i32;
    let inv_m = 256 - m;
    let hi_norm = (inv_m * 256 + m * 330) >> 8;
    let lo_norm = (inv_m * 256 + m * 135) >> 8;
    let hi_gap = (inv_m * 256 + m * ((330 * 145) >> 8)) >> 8;
    let lo_gap = (inv_m * 256 + m * ((135 * 145) >> 8)) >> 8;
    let mats_norm = [
        TrinitronYuvMat::from_rgb_gains(hi_norm, lo_norm, lo_norm),
        TrinitronYuvMat::from_rgb_gains(lo_norm, hi_norm, lo_norm),
        TrinitronYuvMat::from_rgb_gains(lo_norm, lo_norm, hi_norm),
    ];
    let mats_gap = [
        TrinitronYuvMat::from_rgb_gains(hi_gap, lo_gap, lo_gap),
        TrinitronYuvMat::from_rgb_gains(lo_gap, hi_gap, lo_gap),
        TrinitronYuvMat::from_rgb_gains(lo_gap, lo_gap, hi_gap),
    ];
    let pairs = w / 2;
    let y_base = y.as_mut_ptr();
    let uv_base = uv.as_mut_ptr();
    let mut scan_rem = 0usize;
    for row in 0..h {
        let is_gap = scan_rem + 1 == scan_h;
        scan_rem += 1;
        if scan_rem == scan_h {
            scan_rem = 0;
        }
        let mats = if is_gap { &mats_gap } else { &mats_norm };
        let mut yp = unsafe { y_base.add(row * ys) };
        let mut cp = unsafe { uv_base.add(row * cs) };
        let mut slot = 0usize;
        let mut p = 0usize;
        while p < pairs {
            unsafe {
                mats.get_unchecked(slot).apply_pair(yp, cp);
                yp = yp.add(2);
                cp = cp.add(2);
            }
            slot += 1;
            if slot == 3 {
                slot = 0;
            }
            p += 1;
        }
    }
}

#[inline(never)]
fn glitch_trinitron(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
) {
    let mix = ((amt as u32 * 245) / 100).min(256);
    let scan_h = (h / 220).max(2);
    if w >= 2048 {
        glitch_trinitron_hi_res_yuv(y, uv, ys, cs, w, h, mix, scan_h);
        return;
    }
    // Precompute bit-exact 256-entry phosphor triad + scanline-gap LUTs once per frame
    // (`1 KiB` stack, zero per-pixel divisions or `lerp_u8` arithmetic across 15.8M pixels).
    let mut lut_hi_norm = [0u8; 256];
    let mut lut_lo_norm = [0u8; 256];
    let mut lut_hi_gap = [0u8; 256];
    let mut lut_lo_gap = [0u8; 256];
    for i in 0..256u32 {
        let b = i as u8;
        let hi = (i * 330) >> 8;
        let lo = (i * 135) >> 8;
        lut_hi_norm[i as usize] = lerp_u8(b, hi.min(255) as u8, mix);
        lut_lo_norm[i as usize] = lerp_u8(b, lo.min(255) as u8, mix);
        lut_hi_gap[i as usize] = lerp_u8(b, ((hi * 145) >> 8).min(255) as u8, mix);
        lut_lo_gap[i as usize] = lerp_u8(b, ((lo * 145) >> 8).min(255) as u8, mix);
    }

    let pairs = w / 2;
    let mut scan_rem = 0usize;
    for row in 0..h {
        let is_gap = scan_rem + 1 == scan_h;
        scan_rem += 1;
        if scan_rem == scan_h {
            scan_rem = 0;
        }
        let (hi_ptr, lo_ptr) = if is_gap {
            (lut_hi_gap.as_ptr(), lut_lo_gap.as_ptr())
        } else {
            (lut_hi_norm.as_ptr(), lut_lo_norm.as_ptr())
        };
        let y_row = &mut y[row * ys..row * ys + w];
        let uv_row = &mut uv[row * cs..row * cs + w];
        let y_ptr = y_row.as_mut_ptr();
        let uv_ptr = uv_row.as_mut_ptr();
        let mut slot = 0u32;
        let mut p = 0usize;
        while p < pairs {
            unsafe {
                let x = p * 2;
                let yp = y_ptr.add(x);
                let cp = uv_ptr.add(x);
                let yi0 = *yp as i32;
                let yi1 = *yp.add(1) as i32;
                let ui = *cp as i32 - 128;
                let vi = *cp.add(1) as i32 - 128;
                let dr = (359 * vi + 128) >> 8;
                let dg = (88 * ui + 183 * vi + 128) >> 8;
                let db = (454 * ui + 128) >> 8;
                let r0 = (yi0 + dr).clamp(0, 255) as usize;
                let g0 = (yi0 - dg).clamp(0, 255) as usize;
                let b0 = (yi0 + db).clamp(0, 255) as usize;
                let r1 = (yi1 + dr).clamp(0, 255) as usize;
                let g1 = (yi1 - dg).clamp(0, 255) as usize;
                let b1 = (yi1 + db).clamp(0, 255) as usize;

                let (rp, gp, bp) = match slot {
                    0 => (hi_ptr, lo_ptr, lo_ptr),
                    1 => (lo_ptr, hi_ptr, lo_ptr),
                    _ => (lo_ptr, lo_ptr, hi_ptr),
                };
                slot += 1;
                if slot == 3 {
                    slot = 0;
                }
                let nr0 = *rp.add(r0);
                let ng0 = *gp.add(g0);
                let nb0 = *bp.add(b0);
                let nr1 = *rp.add(r1);
                let ng1 = *gp.add(g1);
                let nb1 = *bp.add(b1);

                let (ny0, nu0, nv0) = rgb_to_yuv_u8(nr0, ng0, nb0);
                let (ny1, nu1, nv1) = rgb_to_yuv_u8(nr1, ng1, nb1);
                *yp = ny0;
                *yp.add(1) = ny1;
                *cp = ((nu0 as u16 + nu1 as u16) >> 1) as u8;
                *cp.add(1) = ((nv0 as u16 + nv1 as u16) >> 1) as u8;
            }
            p += 1;
        }
    }
}

fn glitch_feedback(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: tightly packed byte scratch, fully initialized before sampling.
    let small = unsafe { lease.view::<[u8; FDBK_LEN]>() };

    for fy in 0..FDBK_H {
        let sy = (fy * h) / FDBK_H;
        let y_row = sy * ys;
        let c_row = sy * cs;
        let dst_row = fy * FDBK_W * 3;
        for fx in 0..FDBK_W {
            let sx = ((fx * w) / FDBK_W) & !1;
            let di = dst_row + fx * 3;
            small[di] = y[y_row + sx];
            small[di + 1] = uv[c_row + sx];
            small[di + 2] = uv[c_row + sx + 1];
        }
    }

    let bounces = 3 + (amt / 34).min(2);
    let rot_sign: i32 = if (seed & 1) == 0 { 1 } else { -1 };
    let base_gain = 100 + ((amt as u32 * 140) / 100);
    let cx = (w as i32) >> 1;
    let cy = (h as i32) >> 1;
    let inv_w_q12 = ((FDBK_W as i32) << 12) / (w.max(1) as i32);
    let inv_h_q12 = ((FDBK_H as i32) << 12) / (h.max(1) as i32);

    for row in 0..h {
        let dy = row as i32 - cy;
        let y_off = row * ys;
        let c_off = row * cs;
        for x in (0..w).step_by(2) {
            let dx = x as i32 - cx;
            let mut acc_y = y[y_off + x] as u32;
            let mut acc_u = uv[c_off + x];
            let mut acc_v = uv[c_off + x + 1];

            for k in 0..bounces {
                let zoom_q8 = 256 + ((k as i32 + 1) * 26);
                let sin_step = rot_sign * ((k as i32 + 1) * 16);
                let sx = cx + ((dx * zoom_q8 - dy * sin_step) >> 8);
                let sy = cy + ((dx * sin_step + dy * zoom_q8) >> 8);
                if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                    continue;
                }
                let fx = ((sx * inv_w_q12) >> 12).clamp(0, (FDBK_W - 1) as i32) as usize;
                let fy = ((sy * inv_h_q12) >> 12).clamp(0, (FDBK_H - 1) as i32) as usize;
                let si = (fy * FDBK_W + fx) * 3;
                let g = (base_gain * (210u32.saturating_sub((k as u32) * 34))) >> 8;
                let ey = ((small[si] as u32) * g) >> 8;
                if ey > acc_y {
                    acc_y = ey.min(255);
                    if (k & 1) == 0 {
                        acc_u = 255u8.saturating_sub(small[si + 2]);
                        acc_v = small[si + 1];
                    } else {
                        acc_u = small[si + 2];
                        acc_v = 255u8.saturating_sub(small[si + 1]);
                    }
                }
            }
            y[y_off + x] = acc_y as u8;
            y[y_off + x + 1] = acc_y.max(y[y_off + x + 1] as u32) as u8;
            uv[c_off + x] = acc_u;
            uv[c_off + x + 1] = acc_v;
        }
    }
}

fn glitch_iso_contour(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let levels = (5 + (amt / 14)) as u32;
    let mix = ((amt as u32 * 250) / 100).min(256);
    let step = ((w / 480).max(1) * 2).min(w.saturating_sub(2));
    let pal_off = (seed as usize) & 7;

    for row in (1..h).rev() {
        let y_row = row * ys;
        let y_up = (row - 1) * ys;
        let c_row = row * cs;
        let mut x = w - 2;
        while x >= step {
            let bc = (y[y_row + x] as u32 * levels) >> 8;
            let bl = (y[y_row + x - step] as u32 * levels) >> 8;
            let bu = (y[y_up + x] as u32 * levels) >> 8;
            if bc != bl || bc != bu {
                let c = CONTOUR_PALETTE[(bc as usize + pal_off) & 7];
                let (cy, cu, cv) = rgb_to_yuv_u8(c[0], c[1], c[2]);
                y[y_row + x] = lerp_u8(y[y_row + x], cy, mix);
                y[y_row + x + 1] = lerp_u8(y[y_row + x + 1], cy, mix);
                uv[c_row + x] = lerp_u8(uv[c_row + x], cu, mix);
                uv[c_row + x + 1] = lerp_u8(uv[c_row + x + 1], cv, mix);
            } else {
                y[y_row + x] = lerp_u8(y[y_row + x], ((y[y_row + x] as u32 * 100) >> 8) as u8, mix);
                y[y_row + x + 1] = lerp_u8(
                    y[y_row + x + 1],
                    ((y[y_row + x + 1] as u32 * 100) >> 8) as u8,
                    mix,
                );
            }
            if x < 2 {
                break;
            }
            x -= 2;
        }
    }
}

fn glitch_lens_warp(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
) {
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is overwritten per row before sampling.
    let buf = unsafe { lease.view::<[u8; MAX_W * 2]>() };
    let (y_tmp, uv_tmp) = buf.split_at_mut(MAX_W);
    let strength = (amt as i32).min(100) * 2;
    let cx = (w as i32 - 1) / 2;
    let cy = (h as i32 - 1) / 2;
    for row in 0..h.min(MAX_W) {
        let y_line = row_y_mut(y, ys, w, row);
        let c_line = row_uv_mut(uv, cs, w, row);
        y_tmp[..w].copy_from_slice(y_line);
        uv_tmp[..w].copy_from_slice(c_line);
        let ny = (row as i32 - cy) * 1024 / cy.max(1);
        for pair in 0..w / 2 {
            let x = pair * 2;
            let nx = (x as i32 - cx) * 1024 / cx.max(1);
            let r2 = (nx * nx + ny * ny) / 4096;
            let factor = (1024 - r2 * strength / 512).max(128);
            let sx = ((x as i32 - cx) * factor / 1024 + cx).clamp(0, w as i32 - 2) as usize & !1;
            y_line[x] = y_tmp[sx];
            y_line[x + 1] = y_tmp[sx + 1];
            c_line[x] = uv_tmp[sx];
            c_line[x + 1] = uv_tmp[sx + 1];
        }
    }
}

fn glitch_ripple(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: byte scratch is overwritten per row before sampling.
    let buf = unsafe { lease.view::<[u8; MAX_W * 2]>() };
    let (y_tmp, uv_tmp) = buf.split_at_mut(MAX_W);
    let amp = ((w.min(MAX_W) as i32) * (amt.min(100) as i32) / 600).max(1);
    let freq = 6 + ((seed as usize) & 7) as i32;
    let phase = (seed as i32) & 511;
    for row in 0..h.min(MAX_W) {
        let y_line = row_y_mut(y, ys, w, row);
        let c_line = row_uv_mut(uv, cs, w, row);
        y_tmp[..w].copy_from_slice(y_line);
        uv_tmp[..w].copy_from_slice(c_line);
        let shift = warp_wave(row as i32 * freq + phase) * amp / 128
            + warp_wave(row as i32 * (freq / 2 + 1) + phase * 3) * amp / 256;
        for pair in 0..w / 2 {
            let x = pair * 2;
            let sx = ((x as i32 + shift).rem_euclid(w as i32) as usize) & !1;
            y_line[x] = y_tmp[sx];
            y_line[x + 1] = y_tmp[sx + 1];
            c_line[x] = uv_tmp[sx];
            c_line[x + 1] = uv_tmp[sx + 1];
        }
    }
}

fn glitch_twirl(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    const B: usize = 16;
    if w < B || h < B {
        return;
    }
    let cx = w as i32 / 2;
    let cy = h as i32 / 2;
    let max_r = (cx * cx + cy * cy).max(1);
    let mut cell_y = [0u8; B * B];
    let mut cell_uv = [0u8; B * B];
    let step = 4 + ((seed as usize) & 3);
    for by in (0..h - B + 1).step_by(step) {
        for bx in (0..w - B + 1).step_by(2 * step) {
            let bx_i = bx as i32 + 8 - cx;
            let by_i = by as i32 + 8 - cy;
            let r2 = (bx_i * bx_i + by_i * by_i).min(max_r);
            let idx = twirl_angle_index(r2, max_r, amt);
            let (sn, cs_v) = (WARP_SIN_Q8[idx], WARP_SIN_Q8[(idx + 8) & 31]);
            for dy in 0..B {
                let y_off = (by + dy) * ys + bx;
                let c_off = (by + dy) * cs + bx;
                cell_y[dy * B..dy * B + B].copy_from_slice(&y[y_off..y_off + B]);
                cell_uv[dy * B..dy * B + B].copy_from_slice(&uv[c_off..c_off + B]);
            }
            for dy in 0..B {
                let y_off = (by + dy) * ys + bx;
                let c_off = (by + dy) * cs + bx;
                for pair in 0..B / 2 {
                    let dx = pair as i32 * 2 - 8;
                    let dy_i = dy as i32 - 8;
                    let sx =
                        (((dx * cs_v + dy_i * sn) / 256) + 8).clamp(0, B as i32 - 2) as usize & !1;
                    let sy = (((dy_i * cs_v - dx * sn) / 256) + 8).clamp(0, B as i32 - 1) as usize;
                    let si = sy * B + sx;
                    let x = pair * 2;
                    y[y_off + x] = cell_y[si];
                    y[y_off + x + 1] = cell_y[si + 1];
                    uv[c_off + x] = cell_uv[si];
                    uv[c_off + x + 1] = cell_uv[si + 1];
                }
            }
        }
    }
}

fn glitch_mirror(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    w: usize,
    h: usize,
    amt: usize,
    seed: u32,
) {
    let mix = ((amt.min(100) as u32) * 256 / 100).min(256);
    if seed & 1 == 0 {
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        // SAFETY: byte scratch is overwritten per row before sampling.
        let buf = unsafe { lease.view::<[u8; MAX_W * 2]>() };
        let (y_tmp, uv_tmp) = buf.split_at_mut(MAX_W);
        let half = w / 2;
        for row in 0..h.min(MAX_W) {
            let y_line = row_y_mut(y, ys, w, row);
            let c_line = row_uv_mut(uv, cs, w, row);
            y_tmp[..w].copy_from_slice(y_line);
            uv_tmp[..w].copy_from_slice(c_line);
            for pair in 0..w / 2 {
                let x = pair * 2;
                let sx = if x < half { x } else { (w - 2 - x) & !1 };
                y_line[x] = lerp_u8(y_line[x], y_tmp[sx + 1], mix);
                y_line[x + 1] = lerp_u8(y_line[x + 1], y_tmp[sx], mix);
                c_line[x] = lerp_u8(c_line[x], uv_tmp[sx], mix);
                c_line[x + 1] = lerp_u8(c_line[x + 1], uv_tmp[sx + 1], mix);
            }
        }
    } else {
        let half_h = h / 2;
        for row in half_h..h.min(MAX_W) {
            let sy = h - 1 - row;
            for x in 0..w {
                y[row * ys + x] = lerp_u8(y[row * ys + x], y[sy * ys + x], mix);
                uv[row * cs + x] = lerp_u8(uv[row * cs + x], uv[sy * cs + x], mix);
            }
        }
    }
}

/// Converts between Panasonic UniPhier signed `i8` `CbCr` (`0x00` = neutral) and standard
/// unsigned `u8` `CbCr` (`0x80` = neutral) in-place (involution: calling twice restores original).
#[inline(never)]
pub fn xor_chroma_sign_bit(uv: &mut [u8], uv_stride: usize, width: usize, height: usize) {
    if uv_stride < width || uv.len() < uv_stride.saturating_mul(height) {
        return;
    }
    const MASK: u32 = 0x8080_8080;
    for row in 0..height {
        let line = &mut uv[row * uv_stride..row * uv_stride + width];
        // SAFETY: `u32` has no invalid bit patterns; `align_to_mut` yields strictly 4-byte
        // aligned middle words so ARMv7-A emits native `LDR`/`EOR`/`STR` (never `__aeabi_uread4`).
        let (head, words, tail) = unsafe { line.align_to_mut::<u32>() };
        for b in head {
            *b ^= 0x80;
        }
        for w in words {
            *w ^= MASK;
        }
        for b in tail {
            *b ^= 0x80;
        }
    }
}

fn permute_rows_in_place(
    buf: &mut [u8],
    row_stride: usize,
    total_rows: usize,
    next_dst: impl Fn(usize) -> usize,
) -> bool {
    const MAX_ROWS: usize = 9216; // Supports height up to 4608 (2 * 4608 = 9216)
    if total_rows == 0
        || total_rows > MAX_ROWS
        || row_stride == 0
        || row_stride > MAX_W
        || buf.len() < row_stride.saturating_mul(total_rows)
    {
        return false;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return false;
    };
    // SAFETY: byte scratch is overwritten before read for every cycle step.
    let tmp = unsafe { lease.view::<[u8; MAX_W * 2]>() };
    let (cur_buf, nxt_buf) = tmp.split_at_mut(MAX_W);
    let mut visited = [0u32; MAX_ROWS / 32];

    for start in 0..total_rows {
        if (visited[start >> 5] & (1u32 << (start & 31))) != 0 {
            continue;
        }
        let dst0 = next_dst(start);
        if dst0 == start {
            visited[start >> 5] |= 1u32 << (start & 31);
            continue;
        }
        cur_buf[..row_stride].copy_from_slice(&buf[start * row_stride..(start + 1) * row_stride]);
        let mut idx = start;
        loop {
            visited[idx >> 5] |= 1u32 << (idx & 31);
            let dst = next_dst(idx);
            let dst_off = dst * row_stride;
            if dst == start {
                buf[dst_off..dst_off + row_stride].copy_from_slice(&cur_buf[..row_stride]);
                break;
            }
            nxt_buf[..row_stride].copy_from_slice(&buf[dst_off..dst_off + row_stride]);
            buf[dst_off..dst_off + row_stride].copy_from_slice(&cur_buf[..row_stride]);
            cur_buf[..row_stride].copy_from_slice(&nxt_buf[..row_stride]);
            idx = dst;
        }
    }
    true
}

/// Deinterleaves Panasonic `format == 1` line-interleaved YUV 4:2:2 (`[Y_0, UV_0, Y_1, UV_1, ...]`)
/// in-place into contiguous semi-planar NV16 (`[Y_0..Y_{h-1}, UV_0..UV_{h-1}]`).
#[inline(never)]
pub fn deinterleave_line_yuv422_in_place(buf: &mut [u8], row_stride: usize, height: usize) -> bool {
    permute_rows_in_place(buf, row_stride, height.saturating_mul(2), |src| {
        if (src & 1) == 0 {
            src >> 1
        } else {
            height + (src >> 1)
        }
    })
}

/// Reinterleaves contiguous semi-planar NV16 (`[Y_0..Y_{h-1}, UV_0..UV_{h-1}]`) back into
/// Panasonic `format == 1` line-interleaved YUV 4:2:2 (`[Y_0, UV_0, Y_1, UV_1, ...]`).
#[inline(never)]
pub fn reinterleave_line_yuv422_in_place(buf: &mut [u8], row_stride: usize, height: usize) -> bool {
    permute_rows_in_place(buf, row_stride, height.saturating_mul(2), |src| {
        if src < height {
            src << 1
        } else {
            ((src - height) << 1) + 1
        }
    })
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
            assert!(
                a_y != y_src || a_uv != uv_src,
                "layer {:?} should modify frame",
                layer
            );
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
    }

    #[test]
    fn line_yuv422_deinterleave_reinterleave_and_chroma_xor_roundtrip() {
        for &(h, stride) in &[(7usize, 16usize), (16, 24), (1080, 32)] {
            let mut orig = vec![0u8; h * 2 * stride + 16];
            for row in 0..h {
                for x in 0..stride {
                    orig[(row * 2) * stride + x] = ((row * 13 + x) & 0xFF) as u8;
                    orig[(row * 2 + 1) * stride + x] = ((row * 29 + x + 0x80) & 0xFF) as u8;
                }
            }
            for t in 0..16 {
                orig[h * 2 * stride + t] = 0xCC;
            }
            let mut buf = orig.clone();
            assert!(deinterleave_line_yuv422_in_place(&mut buf, stride, h));
            for row in 0..h {
                for x in 0..stride {
                    assert_eq!(buf[row * stride + x], orig[(row * 2) * stride + x]);
                    assert_eq!(
                        buf[(h + row) * stride + x],
                        orig[(row * 2 + 1) * stride + x]
                    );
                }
            }
            let uv_off = h * stride;
            xor_chroma_sign_bit(&mut buf[uv_off..uv_off + h * stride], stride, stride - 2, h);
            assert_eq!(
                buf[uv_off],
                orig[stride] ^ 0x80,
                "signed<->unsigned chroma XOR"
            );
            xor_chroma_sign_bit(&mut buf[uv_off..uv_off + h * stride], stride, stride - 2, h);
            assert!(reinterleave_line_yuv422_in_place(&mut buf, stride, h));
            assert_eq!(buf, orig, "round-trip must be bit-exact (h={h})");
        }
    }

    #[test]
    fn glitch_trinitron_lut_fast_path_is_bit_exact_with_scalar_reference() {
        use crate::glitch::yuv_to_rgb_u8;
        for &(w, h, amt) in &[(14usize, 9usize, 50usize), (66, 480, 100), (128, 25, 17)] {
            let ys = w + 6;
            let cs = w + 10;
            let mut y_fast = vec![0u8; ys * h];
            let mut uv_fast = vec![0u8; cs * h];
            for r in 0..h {
                for x in 0..ys {
                    y_fast[r * ys + x] = ((r * 37 + x * 19 + 11) & 0xFF) as u8;
                }
                for x in 0..cs {
                    uv_fast[r * cs + x] = ((r * 53 + x * 23 + 90) & 0xFF) as u8;
                }
            }
            let mut y_ref = y_fast.clone();
            let mut uv_ref = uv_fast.clone();

            glitch_trinitron(&mut y_fast, &mut uv_fast, ys, cs, w, h, amt);

            let mix = ((amt as u32 * 245) / 100).min(256);
            let scan_h = (h / 220).max(2);
            for row in 0..h {
                let y_off = row * ys;
                let c_off = row * cs;
                let is_gap = (row % scan_h) == scan_h - 1;
                for x in (0..w).step_by(2) {
                    let y0 = y_ref[y_off + x];
                    let y1 = y_ref[y_off + x + 1];
                    let u = uv_ref[c_off + x];
                    let v = uv_ref[c_off + x + 1];
                    let (r0, g0, b0) = yuv_to_rgb_u8(y0, u, v);
                    let (r1, g1, b1) = yuv_to_rgb_u8(y1, u, v);
                    let slot = (x >> 1) % 3;
                    let apply_mask = |r: u8, g: u8, b: u8| -> (u8, u8, u8) {
                        let (mut pr, mut pg, mut pb) = match slot {
                            0 => (
                                (r as u32 * 330) >> 8,
                                (g as u32 * 135) >> 8,
                                (b as u32 * 135) >> 8,
                            ),
                            1 => (
                                (r as u32 * 135) >> 8,
                                (g as u32 * 330) >> 8,
                                (b as u32 * 135) >> 8,
                            ),
                            _ => (
                                (r as u32 * 135) >> 8,
                                (g as u32 * 135) >> 8,
                                (b as u32 * 330) >> 8,
                            ),
                        };
                        if is_gap {
                            pr = (pr * 145) >> 8;
                            pg = (pg * 145) >> 8;
                            pb = (pb * 145) >> 8;
                        }
                        (
                            lerp_u8(r, pr.min(255) as u8, mix),
                            lerp_u8(g, pg.min(255) as u8, mix),
                            lerp_u8(b, pb.min(255) as u8, mix),
                        )
                    };
                    let (nr0, ng0, nb0) = apply_mask(r0, g0, b0);
                    let (nr1, ng1, nb1) = apply_mask(r1, g1, b1);
                    let (ny0, nu0, nv0) = rgb_to_yuv_u8(nr0, ng0, nb0);
                    let (ny1, nu1, nv1) = rgb_to_yuv_u8(nr1, ng1, nb1);
                    y_ref[y_off + x] = ny0;
                    y_ref[y_off + x + 1] = ny1;
                    uv_ref[c_off + x] = ((nu0 as u16 + nu1 as u16) >> 1) as u8;
                    uv_ref[c_off + x + 1] = ((nv0 as u16 + nv1 as u16) >> 1) as u8;
                }
            }

            assert_eq!(y_fast, y_ref, "Y mismatch at ({w}x{h}, amt={amt})");
            assert_eq!(uv_fast, uv_ref, "UV mismatch at ({w}x{h}, amt={amt})");
        }
    }
}
