//! Package 16: Digital corruption family (`#![no_std]`, zero heap, zero static BSS).
//!
//! 8 deterministic, bounded pixel transformations:
//! Bitplane Avalanche, Address Scramble, JPEG Guillotine, Chroma Deserialization,
//! Palette Collapse, Memory Bleed, Floating Point, Data Weave.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DigitalMode {
    BitplaneAvalanche = 0,
    AddressScramble = 1,
    JpegGuillotine = 2,
    ChromaDeserialization = 3,
    PaletteCollapse = 4,
    MemoryBleed = 5,
    FloatingPoint = 6,
    DataWeave = 7,
}

impl DigitalMode {
    pub const ALL: [Self; 8] = [
        Self::BitplaneAvalanche,
        Self::AddressScramble,
        Self::JpegGuillotine,
        Self::ChromaDeserialization,
        Self::PaletteCollapse,
        Self::MemoryBleed,
        Self::FloatingPoint,
        Self::DataWeave,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::BitplaneAvalanche => "BITPLANE AVALANCHE",
            Self::AddressScramble => "ADDRESS SCRAMBLE",
            Self::JpegGuillotine => "JPEG GUILLOTINE",
            Self::ChromaDeserialization => "CHROMA DESERIAL",
            Self::PaletteCollapse => "PALETTE COLLAPSE",
            Self::MemoryBleed => "MEMORY BLEED",
            Self::FloatingPoint => "FLOATING POINT",
            Self::DataWeave => "DATA WEAVE",
        }
    }
}

#[inline(always)]
fn h32(x: u32) -> u32 {
    let mut v = x.wrapping_mul(0x9E37_79B1);
    v ^= v >> 15;
    v = v.wrapping_mul(0x85EB_CA77);
    v ^= v >> 13;
    v
}

#[repr(C)]
struct RowCopy {
    row: [[u8; 3]; 8192],
}
const _: () = assert!(core::mem::size_of::<RowCopy>() <= 90 * 60 * 14 * 4);

/// Applies a Package 16 digital corruption mode in-place on RGB888 (`amount` in `0..=100`).
pub fn apply_digital_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: DigitalMode,
    amount: u8,
    seed: u32,
) {
    let amt = amount.min(100);
    if amt == 0 || width == 0 || height == 0 || width > 8192 || rgb.len() < width * height * 3 {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire_lower() else {
        return;
    };
    // SAFETY: RowCopy is padding-free byte array fitting inside scratch::HALF_BYTES.
    let sc = unsafe { lease.view_lower::<RowCopy>() };
    let mix = i32::from(amt);

    match mode {
        DigitalMode::BitplaneAvalanche => {
            // Permute individual bitplanes independently across row-shifted copies
            let shift_scale = (1 + (amt as usize) / 14).min(width.max(1));
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                let row_h = h32(seed ^ (y as u32).wrapping_mul(131));
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let mut dst = [0u8; 3];
                    for bit in 0..8u32 {
                        let off = ((h32(row_h ^ bit) as usize) % (shift_scale * 2 + 1))
                            .wrapping_add(x)
                            % width;
                        let target_bit = if (h32(seed ^ bit) & 3) == 0 && amt > 40 {
                            (bit + 1) & 7
                        } else {
                            bit
                        };
                        let mask = 1u8 << bit;
                        for c in 0..3 {
                            if (sc.row[off][c] & mask) != 0 {
                                dst[c] |= 1u8 << target_bit;
                            }
                        }
                    }
                    for c in 0..3 {
                        let orig = i32::from(sc.row[x][c]);
                        let val = orig + ((i32::from(dst[c]) - orig) * mix) / 100;
                        out[c] = val.clamp(0, 255) as u8;
                    }
                }
            }
        }
        DigitalMode::AddressScramble => {
            // Permute coordinate bits into recursive rectangular structures
            let xor_mask = ((h32(seed) as usize) & 0x3F) * (amt as usize) / 100;
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                let y_xor = (y ^ (xor_mask >> 1)) & 7;
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let sx = (x ^ xor_mask ^ (y_xor << 2)) % width;
                    for c in 0..3 {
                        let orig = i32::from(sc.row[x][c]);
                        let val = orig + ((i32::from(sc.row[sx][c]) - orig) * mix) / 100;
                        out[c] = val.clamp(0, 255) as u8;
                    }
                }
            }
        }
        DigitalMode::JpegGuillotine => {
            // Cascading 8px DC/AC prediction error along scanlines
            let fault_prob = (amt as u32) * 2;
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                let mut dc_err = [0i32; 3];
                for (blk, chunk) in row.chunks_mut(24).enumerate() {
                    let r = h32(seed ^ (y as u32 * 97) ^ (blk as u32 * 31));
                    if (r & 255) < fault_prob {
                        dc_err[0] = ((r as i8) as i32 * mix) / 140;
                        dc_err[1] = (((r >> 8) as i8) as i32 * mix) / 180;
                        dc_err[2] = (((r >> 16) as i8) as i32 * mix) / 140;
                    } else {
                        for e in &mut dc_err {
                            *e = (*e * 7) / 8;
                        }
                    }
                    for px in chunk.as_chunks_mut::<3>().0 {
                        for c in 0..3 {
                            px[c] = (i32::from(px[c]) + dc_err[c]).clamp(0, 255) as u8;
                        }
                    }
                }
            }
        }
        DigitalMode::ChromaDeserialization => {
            // Read R/B chroma at mismatched spatial frequencies
            let freq_r = 2 + (amt as usize) / 20;
            let freq_b = 3 + (amt as usize) / 15;
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let xr = (x * freq_r + (seed as usize & 31)) % width;
                    let xb = (x * freq_b + ((seed >> 5) as usize & 31)) % width;
                    let r_src = i32::from(sc.row[xr][0]);
                    let b_src = i32::from(sc.row[xb][2]);
                    out[0] = (i32::from(sc.row[x][0])
                        + ((r_src - i32::from(sc.row[x][0])) * mix) / 100)
                        .clamp(0, 255) as u8;
                    out[2] = (i32::from(sc.row[x][2])
                        + ((b_src - i32::from(sc.row[x][2])) * mix) / 100)
                        .clamp(0, 255) as u8;
                }
            }
        }
        DigitalMode::PaletteCollapse => {
            // Abrupt, evolving quantized palette shifts across bands
            let levels = (16 - (amt as i32) * 13 / 100).max(2);
            let step = (255 / (levels - 1)).max(1);
            for y in 0..height {
                let band = h32(seed ^ ((y / 8) as u32).wrapping_mul(53));
                let perm = (band % 6) as usize;
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for px in row.as_chunks_mut::<3>().0 {
                    let q = [
                        ((i32::from(px[0]) / step) * step).clamp(0, 255) as u8,
                        ((i32::from(px[1]) / step) * step).clamp(0, 255) as u8,
                        ((i32::from(px[2]) / step) * step).clamp(0, 255) as u8,
                    ];
                    let mapped = match perm {
                        1 => [q[1], q[2], q[0]],
                        2 => [q[2], q[0], q[1]],
                        3 => [255 - q[0], q[1], q[2]],
                        4 => [q[0], 255 - q[1], q[2]],
                        _ => q,
                    };
                    for c in 0..3 {
                        let o = i32::from(px[c]);
                        px[c] = (o + ((i32::from(mapped[c]) - o) * mix) / 100).clamp(0, 255) as u8;
                    }
                }
            }
        }
        DigitalMode::MemoryBleed => {
            // Repeats displaced row regions across unrelated scanlines
            let slab_h = (4 + (amt as usize) / 10).min(height.max(1));
            for y in 0..height {
                let slab = y / slab_h;
                let rh = h32(seed ^ (slab as u32 * 79));
                if (rh % 100) < u32::from(amt) {
                    let src_y = (rh as usize) % height;
                    let src_off = ((rh >> 8) as usize) % width;
                    for (x, slot) in sc.row.iter_mut().enumerate().take(width) {
                        let si = (src_y * width + (x + src_off) % width) * 3;
                        *slot = [rgb[si], rgb[si + 1], rgb[si + 2]];
                    }
                    let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                    for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        for c in 0..3 {
                            let o = i32::from(px[c]);
                            px[c] = (o + ((i32::from(sc.row[x][c]) - o) * mix) / 100).clamp(0, 255)
                                as u8;
                        }
                    }
                }
            }
        }
        DigitalMode::FloatingPoint => {
            // Simulates IEEE-754 exponent bit flips / brightness jumps
            let exp_mask = ((u16::from(amt) * 7 / 100).max(1) as u8) << 4;
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let trigger = h32(seed ^ ((x / 4) as u32 * 17) ^ ((y / 4) as u32 * 43)) & 255;
                    if trigger < u32::from(amt) * 2 {
                        for ch in px.iter_mut() {
                            let v = *ch ^ exp_mask;
                            let o = i32::from(*ch);
                            *ch = (o + ((i32::from(v) - o) * mix) / 100).clamp(0, 255) as u8;
                        }
                    }
                }
            }
        }
        DigitalMode::DataWeave => {
            // Interleaves displaced horizontal/vertical fragments into digital fabric
            let stride = (2 + (amt as usize) / 12).max(2);
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                let flip = (y / stride) & 1 == 1;
                let shift = (seed as usize + y * 5) % width;
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let take_alt = ((x / stride) & 1 == 1) ^ flip;
                    if take_alt {
                        let sx = (x + shift) % width;
                        for c in 0..3 {
                            let o = i32::from(sc.row[x][c]);
                            out[c] = (o + ((i32::from(sc.row[sx][c]) - o) * mix) / 100)
                                .clamp(0, 255) as u8;
                        }
                    }
                }
            }
        }
    }
}
