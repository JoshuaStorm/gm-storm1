//! Zero-allocation `#![no_std]` retro hardware dithering modes:
//! - **1984 Macintosh Plus 1-Bit Atkinson Dither** (`MAC_1984_1BIT`)
//! - **1998 Game Boy Camera 4-Shade Olive Bayer Dither** (`GAMEBOY_1998`)
//!
//! Uses a fixed 3-row `.bss` error-diffusion ring buffer (supports widths up to `4608 px`
//! / 16 MP stills with `0 B` heap and `<= 64 B` stack on ARMv7-A).

/// Maximum supported image width for in-place 3-row Atkinson error diffusion (16 MP MFT = 4592 px).
const MAX_DITHER_W: usize = 4608;

/// Retro hardware halftone / pixel-dither mode attached to retro Film Recipes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum RetroDitherMode {
    #[default]
    Off = 0,
    /// 1984 Macintosh Plus 1-bit Bill Atkinson (6/8) error-diffusion halftone.
    Mac1984Atkinson = 1,
    /// 1998 Game Boy Camera 4-shade olive LCD + 4×4 Bayer ordered dither.
    GameBoy1998 = 2,
}

impl RetroDitherMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Mac1984Atkinson,
            2 => Self::GameBoy1998,
            _ => Self::Off,
        }
    }

    /// Maps built-in recipe names to their retro hardware dither mode (`Off` for standard film sims).
    pub fn from_recipe_name(name: &str) -> Self {
        match name {
            "MAC_1984_1BIT" => Self::Mac1984Atkinson,
            "GAMEBOY_1998" => Self::GameBoy1998,
            _ => Self::Off,
        }
    }
}

/// 1998 Game Boy DMG/Pocket 4-shade olive RGB palette.
const GB_PALETTE_RGB: [[u8; 3]; 4] = [[15, 56, 15], [48, 98, 48], [139, 172, 15], [155, 188, 15]];

/// Matching BT.601 YUV values `[Y, U, V]` for the 4 Game Boy olive shades.
const GB_PALETTE_YUV: [[u8; 3]; 4] = [
    [43, 112, 108],
    [82, 109, 104],
    [144, 56, 124],
    [160, 48, 124],
];

const BAYER4: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Applies retro hardware dithering in-place to an `RGB888` buffer.
pub fn apply_retro_dither_rgb8(rgb: &mut [u8], width: usize, height: usize, mode: RetroDitherMode) {
    if mode == RetroDitherMode::Off || width < 2 || height < 2 || rgb.len() < width * height * 3 {
        return;
    }
    match mode {
        RetroDitherMode::Off => {}
        RetroDitherMode::Mac1984Atkinson => apply_atkinson_rgb8(rgb, width, height),
        RetroDitherMode::GameBoy1998 => apply_gameboy_rgb8(rgb, width, height),
    }
}

/// Applies retro hardware dithering in-place to a `YUYV` buffer (ARMv7-A live view & capture).
pub fn apply_retro_dither_yuyv(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    mode: RetroDitherMode,
) {
    if mode == RetroDitherMode::Off
        || width < 2
        || height < 2
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    match mode {
        RetroDitherMode::Off => {}
        RetroDitherMode::Mac1984Atkinson => apply_atkinson_yuyv(yuyv, width, height),
        RetroDitherMode::GameBoy1998 => apply_gameboy_yuyv(yuyv, width, height),
    }
}

fn apply_atkinson_rgb8(rgb: &mut [u8], width: usize, height: usize) {
    let w = width.min(MAX_DITHER_W);
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: tightly packed integer arrays, initialized by this stage.
    let ring = unsafe { lease.view::<[[i16; MAX_DITHER_W]; 3]>() };
    for row in ring.iter_mut() {
        row[..w].fill(0);
    }

    for y in 0..height {
        let r0 = y % 3;
        let r1 = (y + 1) % 3;
        let r2 = (y + 2) % 3;
        ring[r2][..w].fill(0);
        let base = y * width * 3;
        for x in 0..w {
            let i = base + x * 3;
            let lum = ((77 * rgb[i] as i32 + 150 * rgb[i + 1] as i32 + 29 * rgb[i + 2] as i32)
                >> 8)
                + (ring[r0][x] as i32 >> 4);
            let on = lum >= 122;
            let new_v = if on { 255i32 } else { 0i32 };
            // Authentic Bill Atkinson 6/8 error diffusion (1/8 per neighbor in Q4 = (err * 2))
            let q = ((lum - new_v) * 2) as i16;
            if on {
                rgb[i] = 238;
                rgb[i + 1] = 240;
                rgb[i + 2] = 232;
            } else {
                rgb[i] = 22;
                rgb[i + 1] = 24;
                rgb[i + 2] = 28;
            }
            if x + 1 < w {
                ring[r0][x + 1] = ring[r0][x + 1].saturating_add(q);
                ring[r1][x + 1] = ring[r1][x + 1].saturating_add(q);
            }
            if x + 2 < w {
                ring[r0][x + 2] = ring[r0][x + 2].saturating_add(q);
            }
            if x > 0 {
                ring[r1][x - 1] = ring[r1][x - 1].saturating_add(q);
            }
            ring[r1][x] = ring[r1][x].saturating_add(q);
            ring[r2][x] = ring[r2][x].saturating_add(q);
        }
    }
}

fn apply_atkinson_yuyv(yuyv: &mut [u8], width: usize, height: usize) {
    let w = width.min(MAX_DITHER_W) & !1;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: tightly packed integer arrays, initialized by this stage.
    let ring = unsafe { lease.view::<[[i16; MAX_DITHER_W]; 3]>() };
    for row in ring.iter_mut() {
        row[..w].fill(0);
    }

    for y in 0..height {
        let r0 = y % 3;
        let r1 = (y + 1) % 3;
        let r2 = (y + 2) % 3;
        ring[r2][..w].fill(0);
        let base = y * width * 2;
        for x in 0..w {
            let y_idx = base + x * 2;
            let lum = yuyv[y_idx] as i32 + (ring[r0][x] as i32 >> 4);
            let on = lum >= 122;
            let new_v = if on { 255i32 } else { 0i32 };
            let q = ((lum - new_v) * 2) as i16;
            yuyv[y_idx] = if on { 238 } else { 22 };
            if (x & 1) == 0 {
                yuyv[y_idx + 1] = 128; // neutral U
                yuyv[y_idx + 3] = 128; // neutral V
            }
            if x + 1 < w {
                ring[r0][x + 1] = ring[r0][x + 1].saturating_add(q);
                ring[r1][x + 1] = ring[r1][x + 1].saturating_add(q);
            }
            if x + 2 < w {
                ring[r0][x + 2] = ring[r0][x + 2].saturating_add(q);
            }
            if x > 0 {
                ring[r1][x - 1] = ring[r1][x - 1].saturating_add(q);
            }
            ring[r1][x] = ring[r1][x].saturating_add(q);
            ring[r2][x] = ring[r2][x].saturating_add(q);
        }
    }
}

fn apply_gameboy_rgb8(rgb: &mut [u8], width: usize, height: usize) {
    // Scale chunky pixel block cleanly for both 720x480 live view (3px) and 2160x1440+ stills (6px)
    let block = (width / 240).clamp(2, 12);
    let mut y = 0usize;
    while y < height {
        let bh = block.min(height - y);
        let mut x = 0usize;
        while x < width {
            let bw = block.min(width - x);
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for dy in 0..bh {
                let row = (y + dy) * width;
                for dx in 0..bw {
                    let i = (row + x + dx) * 3;
                    sum += (77 * rgb[i] as u32 + 150 * rgb[i + 1] as u32 + 29 * rgb[i + 2] as u32)
                        >> 8;
                    cnt += 1;
                }
            }
            let lum = (sum / cnt.max(1)) as i32;
            let threshold = (BAYER4[(y / block) & 3][(x / block) & 3] - 8) * 5;
            let q = (((lum + threshold).clamp(0, 255) * 3 + 127) / 255).clamp(0, 3) as usize;
            let col = GB_PALETTE_RGB[q];
            for dy in 0..bh {
                let row = (y + dy) * width;
                for dx in 0..bw {
                    let i = (row + x + dx) * 3;
                    rgb[i] = col[0];
                    rgb[i + 1] = col[1];
                    rgb[i + 2] = col[2];
                }
            }
            x += block;
        }
        y += block;
    }
}

fn apply_gameboy_yuyv(yuyv: &mut [u8], width: usize, height: usize) {
    let block = ((width / 240).clamp(2, 12)) & !1;
    let block = block.max(2);
    let mut y = 0usize;
    while y < height {
        let bh = block.min(height - y);
        let mut x = 0usize;
        while x < width {
            let bw = block.min(width - x);
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for dy in 0..bh {
                let row = (y + dy) * width;
                for dx in 0..bw {
                    sum += yuyv[(row + x + dx) * 2] as u32;
                    cnt += 1;
                }
            }
            let lum = (sum / cnt.max(1)) as i32;
            let threshold = (BAYER4[(y / block) & 3][(x / block) & 3] - 8) * 5;
            let q = (((lum + threshold).clamp(0, 255) * 3 + 127) / 255).clamp(0, 3) as usize;
            let yuv = GB_PALETTE_YUV[q];
            for dy in 0..bh {
                let row = (y + dy) * width;
                let mut dx = 0usize;
                while dx + 1 < bw {
                    let i = (row + x + dx) * 2;
                    yuyv[i] = yuv[0];
                    yuyv[i + 1] = yuv[1];
                    yuyv[i + 2] = yuv[0];
                    yuyv[i + 3] = yuv[2];
                    dx += 2;
                }
            }
            x += block;
        }
        y += block;
    }
}

/// Applies retro hardware dithering in-place to an NV16 frame.
pub fn apply_retro_dither_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    mode: RetroDitherMode,
) {
    if mode == RetroDitherMode::Off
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
    match mode {
        RetroDitherMode::Off => {}
        RetroDitherMode::Mac1984Atkinson => {
            apply_atkinson_nv16(y, uv, y_stride, uv_stride, width, height)
        }
        RetroDitherMode::GameBoy1998 => {
            apply_gameboy_nv16(y, uv, y_stride, uv_stride, width, height)
        }
    }
}

fn apply_atkinson_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    width: usize,
    height: usize,
) {
    let w = width.min(MAX_DITHER_W) & !1;
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let ring = unsafe { lease.view::<[[i16; MAX_DITHER_W]; 3]>() };
    for row in ring.iter_mut() {
        row[..w].fill(0);
    }
    for row in 0..height {
        let r0 = row % 3;
        let r1 = (row + 1) % 3;
        let r2 = (row + 2) % 3;
        ring[r2][..w].fill(0);
        for x in 0..w {
            let yi = row * ys + x;
            let lum = y[yi] as i32 + (ring[r0][x] as i32 >> 4);
            let on = lum >= 122;
            let new_v = if on { 255i32 } else { 0i32 };
            let q = ((lum - new_v) * 2) as i16;
            y[yi] = if on { 238 } else { 22 };
            if x & 1 == 0 {
                let ci = row * cs + x;
                uv[ci] = 128;
                uv[ci + 1] = 128;
            }
            if x + 1 < w {
                ring[r0][x + 1] = ring[r0][x + 1].saturating_add(q);
                ring[r1][x + 1] = ring[r1][x + 1].saturating_add(q);
            }
            if x + 2 < w {
                ring[r0][x + 2] = ring[r0][x + 2].saturating_add(q);
            }
            if x > 0 {
                ring[r1][x - 1] = ring[r1][x - 1].saturating_add(q);
            }
            ring[r1][x] = ring[r1][x].saturating_add(q);
            ring[r2][x] = ring[r2][x].saturating_add(q);
        }
    }
}

fn apply_gameboy_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    ys: usize,
    cs: usize,
    width: usize,
    height: usize,
) {
    let block = ((width / 240).clamp(2, 12) + 1) & !1;
    let block = block.max(2);
    let mut row0 = 0usize;
    while row0 < height {
        let bh = block.min(height - row0);
        let mut x0 = 0usize;
        while x0 < width {
            let bw = block.min(width - x0);
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for dy in 0..bh {
                let row = row0 + dy;
                for dx in 0..bw.min(width - x0) {
                    sum += y[row * ys + x0 + dx] as u32;
                    cnt += 1;
                }
            }
            let lum = (sum / cnt.max(1)) as i32;
            let threshold = (BAYER4[(row0 / block) & 3][(x0 / block) & 3] - 8) * 5;
            let q = (((lum + threshold).clamp(0, 255) * 3 + 127) / 255).clamp(0, 3) as usize;
            let col = GB_PALETTE_YUV[q];
            for dy in 0..bh {
                let row = row0 + dy;
                let mut dx = 0usize;
                while dx + 1 < bw && x0 + dx + 1 < width {
                    let yi = row * ys + x0 + dx;
                    let ci = row * cs + x0 + dx;
                    y[yi] = col[0];
                    y[yi + 1] = col[0];
                    uv[ci] = col[1];
                    uv[ci + 1] = col[2];
                    dx += 2;
                }
            }
            x0 += block;
        }
        row0 += block;
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn test_retro_dither_mac1984_and_gameboy1998_rgb_and_yuyv() {
        let (w, h) = (32usize, 24usize);
        let mut base_rgb = vec![0u8; w * h * 3];
        let mut base_yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                let v = ((x * 255) / w) as u8;
                let i = (y * w + x) * 3;
                base_rgb[i] = v;
                base_rgb[i + 1] = ((y * 255) / h) as u8;
                base_rgb[i + 2] = 128;
                base_yuyv[(y * w + x) * 2] = v;
            }
        }
        for mode in [
            RetroDitherMode::Mac1984Atkinson,
            RetroDitherMode::GameBoy1998,
        ] {
            let mut rgb = base_rgb.clone();
            apply_retro_dither_rgb8(&mut rgb, w, h, mode);
            assert_ne!(rgb, base_rgb);
            let mut yuyv = base_yuyv.clone();
            apply_retro_dither_yuyv(&mut yuyv, w, h, mode);
            assert_ne!(yuyv, base_yuyv);
        }
        assert_eq!(
            RetroDitherMode::from_recipe_name("MAC_1984_1BIT"),
            RetroDitherMode::Mac1984Atkinson
        );
        assert_eq!(
            RetroDitherMode::from_recipe_name("GAMEBOY_1998"),
            RetroDitherMode::GameBoy1998
        );
        assert_eq!(
            RetroDitherMode::from_recipe_name("KODAK_GOLD_200"),
            RetroDitherMode::Off
        );
    }
}
