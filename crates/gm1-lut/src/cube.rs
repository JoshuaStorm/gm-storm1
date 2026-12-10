//! Zero-allocation strict Adobe `.cube` 3D LUT parser and serializer (`#![no_std]`).

use core::fmt::Write;

use crate::pipeline::{tetrahedral_sample_q12, Q12_ONE};
use crate::{Lut3DQ12, LutError, WORKING_LUT_ENTRIES, WORKING_LUT_SIZE};

/// Parsed `.cube` header metadata.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubeHeader {
    pub size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
}

fn parse_f32_strict(tok: &str, line_no: usize) -> Result<f32, LutError> {
    let v: f32 = tok.parse().map_err(|_| LutError::MalformedLine(line_no))?;
    if !v.is_finite() {
        return Err(LutError::MalformedLine(line_no));
    }
    Ok(v)
}

fn parse_triplet(
    mut parts: core::str::SplitWhitespace<'_>,
    line_no: usize,
) -> Result<[f32; 3], LutError> {
    let r = parse_f32_strict(
        parts.next().ok_or(LutError::MalformedLine(line_no))?,
        line_no,
    )?;
    let g = parse_f32_strict(
        parts.next().ok_or(LutError::MalformedLine(line_no))?,
        line_no,
    )?;
    let b = parse_f32_strict(
        parts.next().ok_or(LutError::MalformedLine(line_no))?,
        line_no,
    )?;
    if parts.next().is_some() {
        return Err(LutError::MalformedLine(line_no));
    }
    Ok([r, g, b])
}

#[inline]
fn f32_to_q12(v: f32) -> u16 {
    let clamped = v.clamp(0.0, 1.0);
    let scaled = clamped * (Q12_ONE as f32) + 0.5;
    (scaled as u32).min(Q12_ONE as u32) as u16
}

/// Parses `.cube` header fields (`LUT_3D_SIZE`, `DOMAIN_MIN`, `DOMAIN_MAX`).
pub fn parse_cube_header(input: &str) -> Result<CubeHeader, LutError> {
    let mut size: Option<usize> = None;
    let mut domain_min = [0.0f32; 3];
    let mut domain_max = [1.0f32; 3];

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        match first {
            "TITLE" => continue,
            "LUT_3D_SIZE" => {
                let sz: usize = parts
                    .next()
                    .ok_or(LutError::MalformedLine(line_no))?
                    .parse()
                    .map_err(|_| LutError::MalformedLine(line_no))?;
                if parts.next().is_some() {
                    return Err(LutError::MalformedLine(line_no));
                }
                if !matches!(sz, 17 | 33 | 65) {
                    return Err(LutError::UnsupportedSize(sz));
                }
                size = Some(sz);
            }
            "DOMAIN_MIN" => {
                domain_min = parse_triplet(parts, line_no)?;
            }
            "DOMAIN_MAX" => {
                domain_max = parse_triplet(parts, line_no)?;
            }
            _ => {
                // First numeric row marks end of header.
                if first.parse::<f32>().is_ok() {
                    break;
                }
                return Err(LutError::MalformedLine(line_no));
            }
        }
    }

    let size = size.ok_or(LutError::MissingSize)?;
    for c in 0..3 {
        if domain_min[c] >= domain_max[c]
            || !domain_min[c].is_finite()
            || !domain_max[c].is_finite()
        {
            return Err(LutError::InvalidDomain);
        }
    }
    Ok(CubeHeader {
        size,
        domain_min,
        domain_max,
    })
}

/// Parses a strict 3D `.cube` ASCII file (`17³`, `33³`, or `65³`) directly into a
/// `33³` Q12 working buffer (`WORKING_LUT_ENTRIES`) with zero heap allocation:
/// - `33³`: stored directly.
/// - `65³`: exact 2× lattice decimation `(2r, 2g, 2b) -> (r, g, b)` during streaming.
/// - `17³`: parsed into the leading `17³` entries of `dst` and upsampled in-place to `33³`.
pub fn parse_cube_into_33<'a>(
    input: &str,
    dst: &'a mut [[u16; 3]],
) -> Result<Lut3DQ12<'a>, LutError> {
    if dst.len() < WORKING_LUT_ENTRIES {
        return Err(LutError::BufferTooSmall);
    }
    let header = parse_cube_header(input)?;
    let expected_entries = header.size * header.size * header.size;
    let mut found = 0usize;

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        if matches!(first, "TITLE" | "LUT_3D_SIZE" | "DOMAIN_MIN" | "DOMAIN_MAX") {
            continue;
        }

        let r = parse_f32_strict(first, line_no)?;
        let g = parse_f32_strict(
            parts.next().ok_or(LutError::MalformedLine(line_no))?,
            line_no,
        )?;
        let b = parse_f32_strict(
            parts.next().ok_or(LutError::MalformedLine(line_no))?,
            line_no,
        )?;
        if parts.next().is_some() {
            return Err(LutError::MalformedLine(line_no));
        }

        if found >= expected_entries {
            return Err(LutError::EntryCountMismatch {
                expected: expected_entries,
                found: found + 1,
            });
        }

        let q = [f32_to_q12(r), f32_to_q12(g), f32_to_q12(b)];
        match header.size {
            33 | 17 => {
                dst[found] = q;
            }
            65 => {
                let ir = found % 65;
                let ig = (found / 65) % 65;
                let ib = found / (65 * 65);
                if (ir & 1) == 0 && (ig & 1) == 0 && (ib & 1) == 0 {
                    let dst_idx =
                        ((ib >> 1) * WORKING_LUT_SIZE + (ig >> 1)) * WORKING_LUT_SIZE + (ir >> 1);
                    dst[dst_idx] = q;
                }
            }
            other => return Err(LutError::UnsupportedSize(other)),
        }
        found += 1;
    }

    if found != expected_entries {
        return Err(LutError::EntryCountMismatch {
            expected: expected_entries,
            found,
        });
    }

    if header.size == 17 {
        // Upsample 17³ -> 33³ in-place in reverse index order.
        // Because idx = 1089*ib + 33*ig + ir >= 289*ceil(ib/2) + 17*ceil(ig/2) + ceil(ir/2)
        // for all (ir, ig, ib) in 0..=32, writing in reverse never overwrites unread 17³ nodes.
        const N17: usize = 17 * 17 * 17;
        for ib in (0..WORKING_LUT_SIZE).rev() {
            let b_q12 = ((ib as u32 * Q12_ONE as u32 + 16) / 32) as u16;
            for ig in (0..WORKING_LUT_SIZE).rev() {
                let g_q12 = ((ig as u32 * Q12_ONE as u32 + 16) / 32) as u16;
                for ir in (0..WORKING_LUT_SIZE).rev() {
                    let r_q12 = ((ir as u32 * Q12_ONE as u32 + 16) / 32) as u16;
                    let sample = tetrahedral_sample_q12(&dst[..N17], 17, [r_q12, g_q12, b_q12]);
                    let idx = (ib * WORKING_LUT_SIZE + ig) * WORKING_LUT_SIZE + ir;
                    dst[idx] = sample;
                }
            }
        }
    }

    Ok(Lut3DQ12 {
        size: WORKING_LUT_SIZE,
        domain_min: header.domain_min,
        domain_max: header.domain_max,
        data: &mut dst[..WORKING_LUT_ENTRIES],
    })
}

/// Serializes a `33³` Q12 LUT back to standard Adobe `.cube` ASCII format.
pub fn serialize_cube_33<W: Write>(
    lut: &Lut3DQ12<'_>,
    title: &str,
    out: &mut W,
) -> Result<(), LutError> {
    writeln!(out, "TITLE \"{}\"", title).map_err(|_| LutError::BufferTooSmall)?;
    writeln!(out, "LUT_3D_SIZE {}", lut.size).map_err(|_| LutError::BufferTooSmall)?;
    writeln!(
        out,
        "DOMAIN_MIN {:.6} {:.6} {:.6}",
        lut.domain_min[0], lut.domain_min[1], lut.domain_min[2]
    )
    .map_err(|_| LutError::BufferTooSmall)?;
    writeln!(
        out,
        "DOMAIN_MAX {:.6} {:.6} {:.6}",
        lut.domain_max[0], lut.domain_max[1], lut.domain_max[2]
    )
    .map_err(|_| LutError::BufferTooSmall)?;

    let inv = 1.0f32 / (Q12_ONE as f32);
    for rgb in lut.data.iter() {
        writeln!(
            out,
            "{:.6} {:.6} {:.6}",
            rgb[0] as f32 * inv,
            rgb[1] as f32 * inv,
            rgb[2] as f32 * inv
        )
        .map_err(|_| LutError::BufferTooSmall)?;
    }
    Ok(())
}
