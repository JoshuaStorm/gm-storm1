//! Package 19: Organic & chemical destruction family (`#![no_std]`, zero heap, zero static BSS).
//!
//! 8 bounded organic/chemical film-destruction transformations:
//! Emulsion Lift, Reticulation, Chemical Burn, Developer Surge,
//! Bleach Infection, Dye Migration, Film Melt, Fungal Bloom.

use libm::sinf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum OrganicMode {
    EmulsionLift = 0,
    Reticulation = 1,
    ChemicalBurn = 2,
    DeveloperSurge = 3,
    BleachInfection = 4,
    DyeMigration = 5,
    FilmMelt = 6,
    FungalBloom = 7,
}

impl OrganicMode {
    pub const ALL: [Self; 8] = [
        Self::EmulsionLift,
        Self::Reticulation,
        Self::ChemicalBurn,
        Self::DeveloperSurge,
        Self::BleachInfection,
        Self::DyeMigration,
        Self::FilmMelt,
        Self::FungalBloom,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::EmulsionLift => "EMULSION LIFT",
            Self::Reticulation => "RETICULATION",
            Self::ChemicalBurn => "CHEMICAL BURN",
            Self::DeveloperSurge => "DEV SURGE",
            Self::BleachInfection => "BLEACH INFECT",
            Self::DyeMigration => "DYE MIGRATION",
            Self::FilmMelt => "FILM MELT",
            Self::FungalBloom => "FUNGAL BLOOM",
        }
    }
}

#[repr(C)]
struct RowCopy {
    row: [[u8; 3]; 8192],
}
const _: () = assert!(core::mem::size_of::<RowCopy>() <= 90 * 60 * 14 * 4);

#[inline(always)]
fn h32(x: u32) -> u32 {
    let mut v = x.wrapping_mul(0x9E37_79B1);
    v ^= v >> 15;
    v = v.wrapping_mul(0x85EB_CA77);
    v ^ (v >> 13)
}

#[inline(always)]
fn luma(p: [u8; 3]) -> i32 {
    (77 * i32::from(p[0]) + 150 * i32::from(p[1]) + 29 * i32::from(p[2])) >> 8
}

/// Applies a Package 19 organic/chemical destruction mode in-place on RGB888 (`amount` in `0..=100`).
pub fn apply_organic_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: OrganicMode,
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
    // SAFETY: RowCopy fits inside scratch::HALF_BYTES.
    let sc = unsafe { lease.view_lower::<RowCopy>() };
    let mix = i32::from(amt);

    match mode {
        OrganicMode::EmulsionLift => {
            // Peels floating wavy strips of emulsion away from the backing
            let max_shift = (amt as f32 / 100.0) * (width as f32 * 0.14);
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                let peel = sinf(y as f32 * 0.08 + (seed & 255) as f32 * 0.1) * max_shift;
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let edge_curl = sinf((x as f32 + y as f32) * 0.06) * (amt as f32 * 0.08);
                    let sx =
                        (x as i32 + (peel + edge_curl) as i32).clamp(0, width as i32 - 1) as usize;
                    let fold_tint = if (peel.abs() as usize) > (width / 18).max(2) {
                        18
                    } else {
                        0
                    };
                    for c in 0..3 {
                        out[c] = (i32::from(sc.row[sx][c]) + fold_tint).clamp(0, 255) as u8;
                    }
                }
            }
        }
        OrganicMode::Reticulation => {
            // Cracks emulsion surface into distorted micro-cells
            let cell = 7usize;
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let cx = x / cell;
                    let cy = y / cell;
                    let mut d1 = i32::MAX;
                    let mut d2 = i32::MAX;
                    for dy in 0..=2usize {
                        for dx in 0..=2usize {
                            let gx = cx + dx;
                            let gy = cy + dy;
                            let h = h32(seed ^ (gx as u32 * 73) ^ (gy as u32 * 199));
                            let px = (gx * cell) as i32 + (h & 7) as i32 - cell as i32;
                            let py = (gy * cell) as i32 + ((h >> 4) & 7) as i32 - cell as i32;
                            let d = (x as i32 - px).pow(2) + (y as i32 - py).pow(2);
                            if d < d1 {
                                d2 = d1;
                                d1 = d;
                            } else if d < d2 {
                                d2 = d;
                            }
                        }
                    }
                    let crack = if d2 - d1 < 5 { -48 } else { d1.min(24) - 8 };
                    for c in 0..3 {
                        let v = i32::from(sc.row[x][c]) + (crack * mix) / 100;
                        out[c] = v.clamp(0, 255) as u8;
                    }
                }
            }
        }
        OrganicMode::ChemicalBurn => {
            // Destroys color along expanding dark/amber chemical contours
            let cx = ((h32(seed) as usize) % width) as i32;
            let cy = ((h32(seed ^ 19) as usize) % height) as i32;
            let rad = ((width.min(height) as i32) * mix / 180).max(4);
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let d = ((x as i32 - cx).pow(2) + (y as i32 - cy).pow(2)) as f32;
                    let dist = libm::sqrtf(d) as i32
                        + ((h32(seed ^ (x as u32 / 3) ^ (y as u32 * 17)) & 7) as i32 - 4);
                    if dist < rad {
                        let rim = (rad - dist).min(8);
                        if rim < 4 {
                            // Charred orange-brown burn rim
                            px[0] = (i32::from(px[0]) + 75 * mix / 100).clamp(0, 255) as u8;
                            px[1] = (i32::from(px[1]) * (100 - mix / 2) / 100).clamp(0, 255) as u8;
                            px[2] =
                                (i32::from(px[2]) * (100 - mix * 4 / 5) / 100).clamp(0, 255) as u8;
                        } else {
                            // Solarized / bleached chemical interior
                            for ch in px.iter_mut() {
                                let inv = 255 - i32::from(*ch);
                                *ch = (i32::from(*ch) + ((inv - i32::from(*ch)) * mix) / 100)
                                    .clamp(0, 255) as u8;
                            }
                        }
                    }
                }
            }
        }
        OrganicMode::DeveloperSurge => {
            // Directional sprocket-hole vertical density streaks
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let col_h = h32(seed ^ ((x / 3) as u32 * 59));
                    let streak = ((col_h & 63) as i32 - 32)
                        + (sinf(y as f32 * 0.05 + (col_h & 15) as f32) * 20.0) as i32;
                    let delta = (streak * mix) / 100;
                    for ch in px.iter_mut() {
                        *ch = (i32::from(*ch) + delta).clamp(0, 255) as u8;
                    }
                }
            }
        }
        OrganicMode::BleachInfection => {
            // Highlights consume adjacent darker pixels along rows
            let reach = (2 + (amt as usize) / 10).min(width.max(1));
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                let mut bleach = 0i32;
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let l = luma(sc.row[x]);
                    if l > 180 {
                        bleach = ((l - 160) * 3).min(255);
                    } else {
                        bleach = (bleach - (255 / reach as i32).max(4)).max(0);
                    }
                    let lift = (bleach * mix) / 130;
                    for c in 0..3 {
                        out[c] = (i32::from(sc.row[x][c]) + lift).clamp(0, 255) as u8;
                    }
                }
            }
        }
        OrganicMode::DyeMigration => {
            // Moves R, G, B dyes along luminance-gradient-driven offsets
            let span = (1 + (amt as i32) / 12).max(1);
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let grad =
                        luma(sc.row[(x + 1).min(width - 1)]) - luma(sc.row[x.saturating_sub(1)]);
                    let shift = (grad * span / 48).clamp(-span, span);
                    let xr = (x as i32 + shift).clamp(0, width as i32 - 1) as usize;
                    let xb = (x as i32 - shift).clamp(0, width as i32 - 1) as usize;
                    out[0] = sc.row[xr][0];
                    out[1] = sc.row[x][1];
                    out[2] = sc.row[xb][2];
                }
            }
        }
        OrganicMode::FilmMelt => {
            // Buckles geometry downward around bright hot spots
            for x in 0..width {
                let mut melt = 0i32;
                for y in 0..height {
                    let idx = (y * width + x) * 3;
                    let p = [rgb[idx], rgb[idx + 1], rgb[idx + 2]];
                    let l = luma(p);
                    if l > 175 {
                        melt = (melt + (l - 165) * mix / 400).min(height as i32 / 3);
                    } else {
                        melt = (melt - 1).max(0);
                    }
                    if melt > 0 {
                        let sy = (y as i32 - melt).clamp(0, height as i32 - 1) as usize;
                        let si = (sy * width + x) * 3;
                        let q = [rgb[si], rgb[si + 1], rgb[si + 2]];
                        for c in 0..3 {
                            rgb[idx + c] =
                                ((i32::from(p[c]) + i32::from(q[c]) * 3) / 4).clamp(0, 255) as u8;
                        }
                    }
                }
            }
        }
        OrganicMode::FungalBloom => {
            // Grows branching warm/cyan fungal filament patterns across dark/midtone regions
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let b1 = ((x ^ y) as u32).wrapping_add(seed);
                    let branch = (h32(b1 / 3) & 255) as i32;
                    let ridge = sinf((x as f32 * 0.13) + sinf(y as f32 * 0.17))
                        * sinf((y as f32 * 0.11) - sinf(x as f32 * 0.19));
                    if ridge > 0.42 && branch < mix * 2 + 40 {
                        let strength = ((ridge - 0.42) * 2.2 * amt as f32) as i32;
                        px[0] = (i32::from(px[0]) + strength / 2).clamp(0, 255) as u8;
                        px[1] = (i32::from(px[1]) + strength).clamp(0, 255) as u8;
                        px[2] = (i32::from(px[2]) + strength * 3 / 4).clamp(0, 255) as u8;
                    }
                }
            }
        }
    }
}
