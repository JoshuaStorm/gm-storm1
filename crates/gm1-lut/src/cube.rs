//! Zero-allocation strict Adobe `.cube` 3D LUT parser and serializer (`#![no_std]`).

use core::fmt::Write;

use crate::pipeline::{tetrahedral_sample_q12, Q12_ONE};
use crate::{Lut3DQ12, LutError, WORKING_LUT_ENTRIES, WORKING_LUT_SIZE};

/// Parsed `.cube` header metadata (supports both 3D `LUT_3D_SIZE` and 1D `LUT_1D_SIZE`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubeHeader {
    pub size: usize,
    pub is_1d: bool,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
}

/// Lightweight `#![no_std]` finite ASCII float parser (supports sign, decimal, and
/// scientific notation `[eE][+-]?digits`) without pulling `core::num::dec2flt` tables
/// (~15 KiB) into the ARMv7-A firmware payload.
fn parse_f32_ascii(tok: &str) -> Option<f32> {
    let bytes = tok.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = match bytes[i] {
        b'-' => {
            i += 1;
            true
        }
        b'+' => {
            i += 1;
            false
        }
        _ => false,
    };

    let mut mant: u64 = 0;
    let mut sig_digits: u32 = 0;
    let mut saw_digit = false;
    let mut exp10: i32 = 0;

    // Integer part
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        saw_digit = true;
        let d = (bytes[i] - b'0') as u64;
        if mant != 0 || d != 0 {
            if sig_digits < 18 {
                mant = mant * 10 + d;
                sig_digits += 1;
            } else {
                exp10 = exp10.saturating_add(1);
            }
        }
        i += 1;
    }

    // Optional fractional part
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            saw_digit = true;
            let d = (bytes[i] - b'0') as u64;
            if mant != 0 || d != 0 {
                if sig_digits < 18 {
                    mant = mant * 10 + d;
                    sig_digits += 1;
                    exp10 = exp10.saturating_sub(1);
                }
            } else {
                // Leading fractional zeros still shift the decimal point left.
                exp10 = exp10.saturating_sub(1);
            }
            i += 1;
        }
    }

    if !saw_digit {
        return None;
    }

    // Optional scientific exponent
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i >= bytes.len() {
            return None;
        }
        let exp_neg = match bytes[i] {
            b'-' => {
                i += 1;
                true
            }
            b'+' => {
                i += 1;
                false
            }
            _ => false,
        };
        if i >= bytes.len() || !bytes[i].is_ascii_digit() {
            return None;
        }
        let mut e: i32 = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            let d = (bytes[i] - b'0') as i32;
            e = e.saturating_mul(10).saturating_add(d).min(1000);
            i += 1;
        }
        if exp_neg {
            exp10 = exp10.saturating_sub(e);
        } else {
            exp10 = exp10.saturating_add(e);
        }
    }

    if i != bytes.len() {
        return None;
    }
    if mant == 0 {
        return Some(if neg { -0.0 } else { 0.0 });
    }

    let mut val = mant as f64;
    if exp10 > 0 {
        let mut p = exp10 as u32;
        let mut base = 10.0f64;
        while p > 0 {
            if p & 1 != 0 {
                val *= base;
            }
            p >>= 1;
            if p > 0 {
                base *= base;
            }
        }
    } else if exp10 < 0 {
        let mut p = (-exp10) as u32;
        let mut base = 10.0f64;
        let mut denom = 1.0f64;
        while p > 0 {
            if p & 1 != 0 {
                denom *= base;
            }
            p >>= 1;
            if p > 0 {
                base *= base;
            }
        }
        val /= denom;
    }

    let out = if neg { -(val as f32) } else { val as f32 };
    if !out.is_finite() {
        return None;
    }
    Some(out)
}

fn parse_f32_strict(tok: &str, line_no: usize) -> Result<f32, LutError> {
    parse_f32_ascii(tok).ok_or(LutError::MalformedLine(line_no))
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

/// Parses `.cube` header fields (`LUT_3D_SIZE` or `LUT_1D_SIZE`, `DOMAIN_MIN`, `DOMAIN_MAX`).
pub fn parse_cube_header(input: &str) -> Result<CubeHeader, LutError> {
    let mut size: Option<usize> = None;
    let mut is_1d = false;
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
                if !(2..=65).contains(&sz) {
                    return Err(LutError::UnsupportedSize(sz));
                }
                size = Some(sz);
                is_1d = false;
            }
            "LUT_1D_SIZE" => {
                let sz: usize = parts
                    .next()
                    .ok_or(LutError::MalformedLine(line_no))?
                    .parse()
                    .map_err(|_| LutError::MalformedLine(line_no))?;
                if parts.next().is_some() {
                    return Err(LutError::MalformedLine(line_no));
                }
                if !(2..=4096).contains(&sz) {
                    return Err(LutError::UnsupportedSize(sz));
                }
                size = Some(sz);
                is_1d = true;
            }
            "DOMAIN_MIN" => {
                domain_min = parse_triplet(parts, line_no)?;
            }
            "DOMAIN_MAX" => {
                domain_max = parse_triplet(parts, line_no)?;
            }
            _ => {
                // First numeric row marks end of header.
                if parse_f32_ascii(first).is_some() {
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
        is_1d,
        domain_min,
        domain_max,
    })
}

/// Upsamples an `n³` (`2 <= n < 33`) Q12 LUT stored in `dst[..n*n*n]` in-place to `33³`
/// using reverse index order (zero extra memory).
fn upsample_small_cube_in_place(dst: &mut [[u16; 3]], n: usize) {
    let src_len = n * n * n;
    for ib in (0..WORKING_LUT_SIZE).rev() {
        let b_q12 = ((ib as u32 * Q12_ONE as u32 + 16) / 32) as u16;
        for ig in (0..WORKING_LUT_SIZE).rev() {
            let g_q12 = ((ig as u32 * Q12_ONE as u32 + 16) / 32) as u16;
            for ir in (0..WORKING_LUT_SIZE).rev() {
                let r_q12 = ((ir as u32 * Q12_ONE as u32 + 16) / 32) as u16;
                let sample = tetrahedral_sample_q12(&dst[..src_len], n, [r_q12, g_q12, b_q12]);
                let idx = (ib * WORKING_LUT_SIZE + ig) * WORKING_LUT_SIZE + ir;
                dst[idx] = sample;
            }
        }
    }
}

/// Expands a 1D LUT (`dst[..n]`, `2 <= n <= 4096`) in-place into a separable `33³` Q12 3D LUT.
fn expand_1d_to_33_in_place(dst: &mut [[u16; 3]], n: usize) {
    let mut r_curve = [0u16; WORKING_LUT_SIZE];
    let mut g_curve = [0u16; WORKING_LUT_SIZE];
    let mut b_curve = [0u16; WORKING_LUT_SIZE];
    let max_idx = (n - 1) as u32;
    for i in 0..WORKING_LUT_SIZE {
        let pos_q12 = ((i as u32 * max_idx) << 12) / 32;
        let idx0 = (pos_q12 >> 12) as usize;
        let idx1 = (idx0 + 1).min(n - 1);
        let frac = pos_q12 & 0xFFF;
        let inv = 4096 - frac;
        let c0 = dst[idx0];
        let c1 = dst[idx1];
        r_curve[i] = ((c0[0] as u32 * inv + c1[0] as u32 * frac + 2048) >> 12) as u16;
        g_curve[i] = ((c0[1] as u32 * inv + c1[1] as u32 * frac + 2048) >> 12) as u16;
        b_curve[i] = ((c0[2] as u32 * inv + c1[2] as u32 * frac + 2048) >> 12) as u16;
    }
    let mut idx = 0usize;
    for &bv in &b_curve {
        for &gv in &g_curve {
            for &rv in &r_curve {
                dst[idx] = [rv, gv, bv];
                idx += 1;
            }
        }
    }
}

/// Parses an Adobe `.cube` ASCII file (any 3D size `2³..=65³` or 1D `2..=4096`) directly into a
/// `33³` Q12 working buffer (`WORKING_LUT_ENTRIES`) with zero heap allocation.
pub fn parse_cube_into_33<'a>(
    input: &str,
    dst: &'a mut [[u16; 3]],
) -> Result<Lut3DQ12<'a>, LutError> {
    if dst.len() < WORKING_LUT_ENTRIES {
        return Err(LutError::BufferTooSmall);
    }
    let header = parse_cube_header(input)?;
    let expected_entries = if header.is_1d {
        header.size
    } else {
        header.size * header.size * header.size
    };
    let mut found = 0usize;

    // For 34..=64 streaming decimation, map each 0..32 target axis coordinate to nearest source index.
    let mut keep_map = [0usize; WORKING_LUT_SIZE];
    if !header.is_1d && header.size > WORKING_LUT_SIZE && header.size != 65 {
        for (i, slot) in keep_map.iter_mut().enumerate() {
            *slot = (i * (header.size - 1) + 16) / 32;
        }
    }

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
        if matches!(
            first,
            "TITLE" | "LUT_3D_SIZE" | "LUT_1D_SIZE" | "DOMAIN_MIN" | "DOMAIN_MAX"
        ) {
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
        if header.is_1d || header.size <= WORKING_LUT_SIZE {
            dst[found] = q;
        } else if header.size == 65 {
            let ir = found % 65;
            let ig = (found / 65) % 65;
            let ib = found / (65 * 65);
            if (ir & 1) == 0 && (ig & 1) == 0 && (ib & 1) == 0 {
                let dst_idx =
                    ((ib >> 1) * WORKING_LUT_SIZE + (ig >> 1)) * WORKING_LUT_SIZE + (ir >> 1);
                dst[dst_idx] = q;
            }
        } else {
            let n = header.size;
            let ir = found % n;
            let ig = (found / n) % n;
            let ib = found / (n * n);
            if let (Ok(dr), Ok(dg), Ok(db)) = (
                keep_map.binary_search(&ir),
                keep_map.binary_search(&ig),
                keep_map.binary_search(&ib),
            ) {
                dst[(db * WORKING_LUT_SIZE + dg) * WORKING_LUT_SIZE + dr] = q;
            }
        }
        found += 1;
    }

    if found != expected_entries {
        return Err(LutError::EntryCountMismatch {
            expected: expected_entries,
            found,
        });
    }

    if header.is_1d {
        expand_1d_to_33_in_place(dst, header.size);
    } else if header.size < WORKING_LUT_SIZE {
        upsample_small_cube_in_place(dst, header.size);
    }

    Ok(Lut3DQ12 {
        size: WORKING_LUT_SIZE,
        domain_min: header.domain_min,
        domain_max: header.domain_max,
        data: &mut dst[..WORKING_LUT_ENTRIES],
    })
}

/// Parses a **Panasonic `.vlt`** (Varicam / Lumix Lab Real Time LUT) 12-bit integer (`0..=4095`)
/// 3D LUT file directly into a `33³` Q12 working buffer with zero heap allocation and zero floats.
pub fn parse_vlt_into_33<'a>(
    input: &str,
    dst: &'a mut [[u16; 3]],
) -> Result<Lut3DQ12<'a>, LutError> {
    if dst.len() < WORKING_LUT_ENTRIES {
        return Err(LutError::BufferTooSmall);
    }
    let mut size: usize = 17;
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
        if matches!(
            first,
            "TITLE" | "VLT" | "LUT_3D_INPUT_RANGE" | "LUT_1D_SIZE" | "DOMAIN_MIN" | "DOMAIN_MAX"
        ) {
            continue;
        }
        if first == "LUT_3D_SIZE" {
            let sz: usize = parts
                .next()
                .ok_or(LutError::MalformedLine(line_no))?
                .parse()
                .map_err(|_| LutError::MalformedLine(line_no))?;
            if !(2..=33).contains(&sz) {
                return Err(LutError::UnsupportedSize(sz));
            }
            size = sz;
            continue;
        }
        let r: u16 = first
            .parse()
            .map_err(|_| LutError::MalformedLine(line_no))?;
        let g: u16 = parts
            .next()
            .ok_or(LutError::MalformedLine(line_no))?
            .parse()
            .map_err(|_| LutError::MalformedLine(line_no))?;
        let b: u16 = parts
            .next()
            .ok_or(LutError::MalformedLine(line_no))?
            .parse()
            .map_err(|_| LutError::MalformedLine(line_no))?;
        if parts.next().is_some() {
            return Err(LutError::MalformedLine(line_no));
        }
        let expected = size * size * size;
        if found >= expected {
            return Err(LutError::EntryCountMismatch {
                expected,
                found: found + 1,
            });
        }
        // Native 12-bit integer (0..=4095) maps 1:1 into Q12!
        dst[found] = [r.min(Q12_ONE), g.min(Q12_ONE), b.min(Q12_ONE)];
        found += 1;
    }

    let expected = size * size * size;
    if found != expected {
        return Err(LutError::EntryCountMismatch { expected, found });
    }
    if size < WORKING_LUT_SIZE {
        upsample_small_cube_in_place(dst, size);
    }
    Ok(Lut3DQ12 {
        size: WORKING_LUT_SIZE,
        domain_min: [0.0; 3],
        domain_max: [1.0; 3],
        data: &mut dst[..WORKING_LUT_ENTRIES],
    })
}

/// Parses an **Autodesk / Kodak `.3dl`** 10-bit or 12-bit integer 3D LUT directly into `33³` Q12.
pub fn parse_3dl_into_33<'a>(
    input: &str,
    dst: &'a mut [[u16; 3]],
) -> Result<Lut3DQ12<'a>, LutError> {
    if dst.len() < WORKING_LUT_ENTRIES {
        return Err(LutError::BufferTooSmall);
    }
    let mut found = 0usize;
    let mut max_val = 0u16;

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("Mesh") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(t0) = parts.next() else {
            continue;
        };
        let Some(t1) = parts.next() else {
            continue;
        };
        let Some(t2) = parts.next() else {
            continue;
        };
        // Skip the optional 1D input shaper line (has > 3 integer columns, e.g. `0 64 128 ... 1023`)
        if parts.next().is_some() {
            continue;
        }
        let r: u16 = t0.parse().map_err(|_| LutError::MalformedLine(line_no))?;
        let g: u16 = t1.parse().map_err(|_| LutError::MalformedLine(line_no))?;
        let b: u16 = t2.parse().map_err(|_| LutError::MalformedLine(line_no))?;
        if found >= WORKING_LUT_ENTRIES {
            return Err(LutError::BufferTooSmall);
        }
        max_val = max_val.max(r).max(g).max(b);
        dst[found] = [r, g, b];
        found += 1;
    }

    // Infer cubic grid dimension `n` where `n³ == found` (`2 <= n <= 33`)
    let mut size = 0usize;
    for cand in 2..=WORKING_LUT_SIZE {
        if cand * cand * cand == found {
            size = cand;
            break;
        }
    }
    if size == 0 {
        return Err(LutError::UnsupportedSize(found));
    }

    // Normalize 10-bit (0..=1023) -> Q12 (0..=4095) if max <= 1023; else treat as 12-bit Q12
    if max_val <= 1023 {
        for rgb in &mut dst[..found] {
            rgb[0] = ((rgb[0] as u32 * Q12_ONE as u32 + 511) / 1023) as u16;
            rgb[1] = ((rgb[1] as u32 * Q12_ONE as u32 + 511) / 1023) as u16;
            rgb[2] = ((rgb[2] as u32 * Q12_ONE as u32 + 511) / 1023) as u16;
        }
    } else {
        for rgb in &mut dst[..found] {
            rgb[0] = rgb[0].min(Q12_ONE);
            rgb[1] = rgb[1].min(Q12_ONE);
            rgb[2] = rgb[2].min(Q12_ONE);
        }
    }

    if size < WORKING_LUT_SIZE {
        upsample_small_cube_in_place(dst, size);
    }
    Ok(Lut3DQ12 {
        size: WORKING_LUT_SIZE,
        domain_min: [0.0; 3],
        domain_max: [1.0; 3],
        data: &mut dst[..WORKING_LUT_ENTRIES],
    })
}

/// Unified `#![no_std]` LUT parser dispatching by file extension (`cube`, `vlt`, `3dl`).
pub fn parse_any_lut_into_33<'a>(
    ext: &str,
    input: &str,
    dst: &'a mut [[u16; 3]],
) -> Result<Lut3DQ12<'a>, LutError> {
    let data = dst
        .get_mut(..WORKING_LUT_ENTRIES)
        .ok_or(LutError::BufferTooSmall)?;
    let mut lease = crate::scratch::Lease::acquire().ok_or(LutError::ArenaExhausted)?;
    // SAFETY: padding-free u16 triples. All successful decoders initialize
    // every entry before publication, including in-place expansion.
    let stage = unsafe { lease.view::<[[u16; 3]; WORKING_LUT_ENTRIES]>() };
    let parsed = if ext.eq_ignore_ascii_case("vlt") {
        parse_vlt_into_33(input, stage)
    } else if ext.eq_ignore_ascii_case("3dl") {
        parse_3dl_into_33(input, stage)
    } else {
        parse_cube_into_33(input, stage)
    }?;
    data.copy_from_slice(parsed.data);
    Ok(Lut3DQ12 {
        size: parsed.size,
        domain_min: parsed.domain_min,
        domain_max: parsed.domain_max,
        data,
    })
}

/// Formats a finite `f32` to 6 decimal places without pulling in `core::fmt::float`
/// (~10.4 KiB `flt2dec` tables) into the ARMv7-A firmware payload.
fn write_f32_fixed6<W: Write>(out: &mut W, v: f32) -> core::fmt::Result {
    let neg = v < 0.0;
    let scaled = ((v.abs() as f64) * 1_000_000.0 + 0.5) as u64;
    let whole = scaled / 1_000_000;
    let frac = scaled % 1_000_000;
    if neg && scaled != 0 {
        write!(out, "-{whole}.{frac:06}")
    } else {
        write!(out, "{whole}.{frac:06}")
    }
}

/// Formats a Q12 (`0..=4095`) sample as `0.000000..=1.000000` using pure integer math.
fn write_q12_fixed6<W: Write>(out: &mut W, q12: u16) -> core::fmt::Result {
    let scaled =
        (u32::from(q12.min(Q12_ONE)) * 1_000_000 + u32::from(Q12_ONE / 2)) / u32::from(Q12_ONE);
    write!(out, "{}.{:06}", scaled / 1_000_000, scaled % 1_000_000)
}

/// Serializes a `33³` Q12 LUT back to standard Adobe `.cube` ASCII format.
pub fn serialize_cube_33<W: Write>(
    lut: &Lut3DQ12<'_>,
    title: &str,
    out: &mut W,
) -> Result<(), LutError> {
    writeln!(out, "TITLE \"{}\"", title).map_err(|_| LutError::BufferTooSmall)?;
    writeln!(out, "LUT_3D_SIZE {}", lut.size).map_err(|_| LutError::BufferTooSmall)?;
    out.write_str("DOMAIN_MIN ")
        .map_err(|_| LutError::BufferTooSmall)?;
    write_f32_fixed6(out, lut.domain_min[0]).map_err(|_| LutError::BufferTooSmall)?;
    out.write_str(" ").map_err(|_| LutError::BufferTooSmall)?;
    write_f32_fixed6(out, lut.domain_min[1]).map_err(|_| LutError::BufferTooSmall)?;
    out.write_str(" ").map_err(|_| LutError::BufferTooSmall)?;
    write_f32_fixed6(out, lut.domain_min[2]).map_err(|_| LutError::BufferTooSmall)?;
    out.write_str("\nDOMAIN_MAX ")
        .map_err(|_| LutError::BufferTooSmall)?;
    write_f32_fixed6(out, lut.domain_max[0]).map_err(|_| LutError::BufferTooSmall)?;
    out.write_str(" ").map_err(|_| LutError::BufferTooSmall)?;
    write_f32_fixed6(out, lut.domain_max[1]).map_err(|_| LutError::BufferTooSmall)?;
    out.write_str(" ").map_err(|_| LutError::BufferTooSmall)?;
    write_f32_fixed6(out, lut.domain_max[2]).map_err(|_| LutError::BufferTooSmall)?;
    out.write_str("\n").map_err(|_| LutError::BufferTooSmall)?;

    for rgb in lut.data.iter() {
        write_q12_fixed6(out, rgb[0]).map_err(|_| LutError::BufferTooSmall)?;
        out.write_str(" ").map_err(|_| LutError::BufferTooSmall)?;
        write_q12_fixed6(out, rgb[1]).map_err(|_| LutError::BufferTooSmall)?;
        out.write_str(" ").map_err(|_| LutError::BufferTooSmall)?;
        write_q12_fixed6(out, rgb[2]).map_err(|_| LutError::BufferTooSmall)?;
        out.write_str("\n").map_err(|_| LutError::BufferTooSmall)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;
    #[allow(unused_imports)]
    use std::fmt::Write as _;
    use std::string::String;
    use std::vec;

    use super::*;

    #[test]
    fn mutated_lut_inputs_do_not_cross_destination() {
        let mut guarded = vec![[0xbeef; 3]; WORKING_LUT_ENTRIES + 2];
        let source = b"LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";
        for i in 0..source.len() {
            for byte in [0, b'-', b'9', b'e', b'.', b' ', b'\n'] {
                let mut input = *source;
                input[i] = byte;
                let text = core::str::from_utf8(&input).unwrap();
                for ext in ["cube", "vlt", "3dl"] {
                    let before = guarded.clone();
                    if let Ok(lut) =
                        parse_any_lut_into_33(ext, text, &mut guarded[1..=WORKING_LUT_ENTRIES])
                    {
                        assert!(lut.data.iter().flatten().all(|&x| x <= Q12_ONE));
                    } else {
                        assert!(guarded == before);
                    }
                    assert_eq!(guarded[0], [0xbeef; 3]);
                    assert_eq!(guarded[WORKING_LUT_ENTRIES + 1], [0xbeef; 3]);
                }
            }
        }
    }

    #[test]
    fn test_arbitrary_cube_sizes_and_1d_cube_and_vlt_and_3dl() {
        let mut dst = vec![[0u16; 3]; WORKING_LUT_ENTRIES];

        // 1. 25³ Adobe .cube
        let mut cube25 = String::from("TITLE \"TEST_25\"\nLUT_3D_SIZE 25\n");
        for b in 0..25 {
            for g in 0..25 {
                for r in 0..25 {
                    let _ = writeln!(
                        cube25,
                        "{:.5} {:.5} {:.5}",
                        r as f32 / 24.0,
                        g as f32 / 24.0,
                        b as f32 / 24.0
                    );
                }
            }
        }
        let lut25 = parse_cube_into_33(&cube25, &mut dst).unwrap();
        assert_eq!(lut25.size, WORKING_LUT_SIZE);
        assert_eq!(lut25.data[0], [0, 0, 0]);
        assert!((lut25.data[WORKING_LUT_ENTRIES - 1][0] as i32 - Q12_ONE as i32).abs() <= 2);

        // 2. 1D .cube (LUT_1D_SIZE 256, warm gamma curve)
        let mut cube1d = String::from("TITLE \"WARM_1D\"\nLUT_1D_SIZE 256\n");
        for i in 0..256 {
            let x = i as f32 / 255.0;
            let _ = writeln!(cube1d, "{:.5} {:.5} {:.5}", (x * 1.05).min(1.0), x, x * 0.9);
        }
        let lut1d = parse_cube_into_33(&cube1d, &mut dst).unwrap();
        let mid = lut1d.data[(16 * 33 + 16) * 33 + 16];
        assert!(mid[0] > mid[1] && mid[1] > mid[2]);

        // 3. Panasonic .vlt (17³ 12-bit integer)
        let mut vlt = String::from("# Panasonic Lumix Lab VLT\nVLT 1\nLUT_3D_SIZE 17\n");
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    let _ = writeln!(
                        vlt,
                        "{} {} {}",
                        (r * 4095) / 16,
                        (g * 4095) / 16,
                        (b * 4095) / 16
                    );
                }
            }
        }
        let lut_vlt = parse_any_lut_into_33("vlt", &vlt, &mut dst).unwrap();
        assert_eq!(lut_vlt.data[0], [0, 0, 0]);
        assert!((lut_vlt.data[WORKING_LUT_ENTRIES - 1][2] as i32 - 4095).abs() <= 2);

        // 4. Autodesk .3dl (17³ 10-bit integer with shaper header line)
        let mut f3dl = String::from(
            "# Kodak 3DL\n0 64 128 192 256 320 384 448 512 576 640 704 768 832 896 960 1023\n",
        );
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    let _ = writeln!(
                        f3dl,
                        "{} {} {}",
                        (r * 1023) / 16,
                        (g * 1023) / 16,
                        (b * 1023) / 16
                    );
                }
            }
        }
        let lut_3dl = parse_any_lut_into_33("3dl", &f3dl, &mut dst).unwrap();
        assert_eq!(lut_3dl.data[0], [0, 0, 0]);
        assert!((lut_3dl.data[WORKING_LUT_ENTRIES - 1][1] as i32 - Q12_ONE as i32).abs() <= 2);
    }

    #[test]
    fn parse_f32_ascii_and_fixed6_format_cover_edge_cases() {
        let cases = [
            ("0", 0.0f32),
            ("-0.0", 0.0f32),
            ("1", 1.0),
            ("+0.5", 0.5),
            (".25", 0.25),
            ("1.", 1.0),
            ("-0.125", -0.125),
            ("0.000244140625", 1.0 / 4096.0),
            ("1.25e-4", 1.25e-4),
            ("-3.5E+2", -350.0),
            ("1e0", 1.0),
            ("0.999755859", 0.999_755_86),
        ];
        for (s, expected) in cases {
            let got = parse_f32_ascii(s).unwrap_or_else(|| panic!("should parse {s:?}"));
            assert!(
                (got - expected).abs() <= 1e-6 * expected.abs().max(1.0),
                "parse_f32_ascii({s:?}) = {got}, expected {expected}"
            );
        }
        for bad in [
            "", ".", "+", "-", "e5", "1e", "1e+", "1.2.3", "NaN", "inf", "-inf", "1.0f", "1e999",
        ] {
            assert!(
                parse_f32_ascii(bad).is_none(),
                "parse_f32_ascii({bad:?}) should fail"
            );
        }

        let mut buf = String::new();
        write_f32_fixed6(&mut buf, -0.25).unwrap();
        assert_eq!(buf, "-0.250000");
        buf.clear();
        write_q12_fixed6(&mut buf, 0).unwrap();
        assert_eq!(buf, "0.000000");
        buf.clear();
        write_q12_fixed6(&mut buf, Q12_ONE).unwrap();
        assert_eq!(buf, "1.000000");
    }
}
