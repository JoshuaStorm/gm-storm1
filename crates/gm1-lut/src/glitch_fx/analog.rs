//! Package 18: Analog video synthesis family (`#![no_std]`, zero heap, zero static BSS).
//!
//! 8 deterministic analog video/CRT transformations (still + motion via fixed seeds):
//! Vector Collapse, Deflection Failure, Genlock Loss, Chroma Oscillator,
//! RF Overdrive, Phosphor Burn, Timebase Melt, Oscilloscope.

use libm::{cosf, sinf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AnalogMode {
    VectorCollapse = 0,
    DeflectionFailure = 1,
    GenlockLoss = 2,
    ChromaOscillator = 3,
    RfOverdrive = 4,
    PhosphorBurn = 5,
    TimebaseMelt = 6,
    Oscilloscope = 7,
}

impl AnalogMode {
    pub const ALL: [Self; 8] = [
        Self::VectorCollapse,
        Self::DeflectionFailure,
        Self::GenlockLoss,
        Self::ChromaOscillator,
        Self::RfOverdrive,
        Self::PhosphorBurn,
        Self::TimebaseMelt,
        Self::Oscilloscope,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::VectorCollapse => "VECTOR COLLAPSE",
            Self::DeflectionFailure => "DEFLECTION FAIL",
            Self::GenlockLoss => "GENLOCK LOSS",
            Self::ChromaOscillator => "CHROMA OSC",
            Self::RfOverdrive => "RF OVERDRIVE",
            Self::PhosphorBurn => "PHOSPHOR BURN",
            Self::TimebaseMelt => "TIMEBASE MELT",
            Self::Oscilloscope => "OSCILLOSCOPE",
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

/// Applies a Package 18 analog video synthesis mode in-place on RGB888 (`amount` in `0..=100`).
pub fn apply_analog_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: AnalogMode,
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
    let phase = (seed & 1023) as f32 * 0.05;

    match mode {
        AnalogMode::VectorCollapse => {
            // Unstable XY trace driven by luma and chroma
            let pull = (amt as usize * width / 260).max(1);
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let p = sc.row[x];
                    let l = luma(p);
                    let dx = ((l - 128) * pull as i32) / 128;
                    let sx = (x as i32 + dx).clamp(0, width as i32 - 1) as usize;
                    let q = sc.row[sx];
                    let glow = if (l - luma(q)).abs() > 20 { 48 } else { 0 };
                    for c in 0..3 {
                        let tgt = (i32::from(q[c]) + glow).clamp(0, 255);
                        out[c] = (i32::from(p[c]) + ((tgt - i32::from(p[c])) * mix) / 100)
                            .clamp(0, 255) as u8;
                    }
                }
            }
        }
        AnalogMode::DeflectionFailure => {
            // Squeezes image vertically into bright compressed scanline bands
            let squeeze = 1.0 - (amt as f32 / 145.0);
            let cy = height as f32 * 0.5;
            let band_half = (cy * squeeze).max(1.0);
            for y in 0..height {
                let dy = (y as f32 - cy).abs();
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                if dy > band_half {
                    let fade = ((dy - band_half) / (cy - band_half + 1.0)).clamp(0.0, 1.0);
                    let keep = ((1.0 - fade * (amt as f32 / 100.0)) * 256.0) as i32;
                    for px in row.as_chunks_mut::<3>().0 {
                        for ch in px.iter_mut() {
                            *ch = ((i32::from(*ch) * keep) >> 8).clamp(0, 255) as u8;
                        }
                    }
                } else if dy > band_half - 2.0 {
                    // Hot compressed yoke-collapse bright edge
                    let boost = mix * 2;
                    for px in row.as_chunks_mut::<3>().0 {
                        for ch in px.iter_mut() {
                            *ch = (i32::from(*ch) + boost).clamp(0, 255) as u8;
                        }
                    }
                }
            }
        }
        AnalogMode::GenlockLoss => {
            // Destabilizes horizontal and vertical sync independently
            let v_roll = ((h32(seed) as usize) % height) * (amt as usize) / 100;
            for y in 0..height {
                let sy = (y + v_roll) % height;
                let h_jitter = ((sinf(y as f32 * 0.14 + phase) * (amt as f32 * 0.25)) as i32)
                    .rem_euclid(width as i32) as usize;
                for (x, slot) in sc.row.iter_mut().enumerate().take(width) {
                    let si = (sy * width + (x + h_jitter) % width) * 3;
                    *slot = [rgb[si], rgb[si + 1], rgb[si + 2]];
                }
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    for c in 0..3 {
                        let o = i32::from(out[c]);
                        out[c] =
                            (o + ((i32::from(sc.row[x][c]) - o) * mix) / 100).clamp(0, 255) as u8;
                    }
                }
            }
        }
        AnalogMode::ChromaOscillator => {
            // Drives hue & saturation cyclically from luminance
            let freq = 0.04 + (amt as f32 / 100.0) * 0.12;
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for px in row.as_chunks_mut::<3>().0 {
                    let l = luma(*px) as f32;
                    let ang = l * freq + phase;
                    let dr = (sinf(ang) * 90.0) as i32;
                    let dg = (sinf(ang + 2.094) * 90.0) as i32;
                    let db = (cosf(ang) * 90.0) as i32;
                    let d = [dr, dg, db];
                    for c in 0..3 {
                        let o = i32::from(px[c]);
                        px[c] = (o + (d[c] * mix) / 100).clamp(0, 255) as u8;
                    }
                }
            }
        }
        AnalogMode::RfOverdrive => {
            // Signal-dependent RF ghosting and herringbone interference
            let ghost_dx = (3 + (amt as usize) / 8).min(width.saturating_sub(1).max(1));
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let gx = x.saturating_sub(ghost_dx);
                    let carrier =
                        (sinf((x as f32 * 0.65) + (y as f32 * 0.35) + phase) * 38.0) as i32;
                    let rf_n = ((h32(seed ^ (x as u32 * 29) ^ (y as u32 * 101)) & 63) as i32) - 32;
                    for c in 0..3 {
                        let base = i32::from(sc.row[x][c]);
                        let ghost = i32::from(sc.row[gx][c]);
                        let combined = (base * 3 + ghost) / 4 + ((carrier + rf_n) * mix) / 100;
                        out[c] = combined.clamp(0, 255) as u8;
                    }
                }
            }
        }
        AnalogMode::PhosphorBurn => {
            // Horizontal persistence trails & overloaded phosphor bloom
            let decay = (160 + (amt as i32) * 85 / 100).clamp(160, 245);
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                let mut trail = [0i32; 3];
                for px in row.as_chunks_mut::<3>().0 {
                    for c in 0..3 {
                        let v = i32::from(px[c]);
                        trail[c] = ((trail[c] * decay) >> 8).max(v);
                        let burned = (v + ((trail[c] - v) * mix) / 100).clamp(0, 255);
                        px[c] = burned as u8;
                    }
                }
            }
        }
        AnalogMode::TimebaseMelt => {
            // Unevenly stretches scanlines with sinusoidal timebase wobble
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                let stretch = 1.0 + sinf(y as f32 * 0.11 + phase) * (amt as f32 / 140.0);
                let shift = sinf(y as f32 * 0.05 + phase * 1.3) * (amt as f32 * 0.2);
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let sx = (((x as f32 - width as f32 * 0.5) * stretch
                        + width as f32 * 0.5
                        + shift) as i32)
                        .clamp(0, width as i32 - 1) as usize;
                    out.copy_from_slice(&sc.row[sx]);
                }
            }
        }
        AnalogMode::Oscilloscope => {
            // Rebuilds horizontal detail as luminous overlapping phosphor waveforms
            let amp = (amt as f32 / 100.0) * 6.0;
            for y in 0..height {
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                    sc.row[x] = *p;
                }
                let scan_mod = (y & 3) as f32;
                for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let l = luma(sc.row[x]) as f32 / 255.0;
                    let trace =
                        ((l * amp + sinf(x as f32 * 0.15 + phase)).abs() - scan_mod * 0.45).abs();
                    let beam = ((1.0 - trace * 0.7).clamp(0.0, 1.0) * 255.0) as i32;
                    let o_r = i32::from(sc.row[x][0]);
                    let o_g = i32::from(sc.row[x][1]);
                    let o_b = i32::from(sc.row[x][2]);
                    // Classic P31 green-cyan phosphor trace blended with source
                    out[0] = (o_r + (((beam / 3) - o_r) * mix) / 100).clamp(0, 255) as u8;
                    out[1] = (o_g + ((beam - o_g) * mix) / 100).clamp(0, 255) as u8;
                    out[2] = (o_b + (((beam * 3 / 4) - o_b) * mix) / 100).clamp(0, 255) as u8;
                }
            }
        }
    }
}
