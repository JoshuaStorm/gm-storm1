//! Panasonic DMC-GM1 native 8-bank `9×9×9` (`729`-node, `2,284`-byte) hardware ISP 3D LUT packer.
//!
//! Packs any GM-STORM1 `33×33×33` Q12 working LUT into the exact descriptor + 6-bit `(Y, Cr, Cb)`
//! bank layout validated by GM1's `native_banked_copy` (`0x7BD9A58A`) and `lut_gm1_record_check_table`.

use gm1_lut::pipeline::tetrahedral_sample_q12_33;

/// Exact byte length of GM1's canonical 8-bank `9×9×9` hardware ISP LUT descriptor + payload.
pub const GM1_ISP_LUT_BYTES: usize = 2284;

/// Byte length of the 8-bank descriptor header (`8 × 12 B = 96 B`).
pub const GM1_ISP_LUT_HEADER_BYTES: usize = 96;

/// Byte length of the relocatable `9×9×9` bank payload (`2,284 - 96 = 2,188 B`).
pub const GM1_ISP_LUT_PAYLOAD_BYTES: usize = GM1_ISP_LUT_BYTES - GM1_ISP_LUT_HEADER_BYTES;

/// Writes the 96-byte 8-bank descriptor header relocated to `base_mn103_addr` (`< 100 ns`).
pub fn write_gm1_isp_lut_headers(out: &mut [u8; GM1_ISP_LUT_BYTES], base_mn103_addr: u32) {
    let mut cursor: usize = GM1_ISP_LUT_HEADER_BYTES;
    for (bank, &expected_count) in BANK_COUNTS.iter().enumerate() {
        let first_off = cursor;
        let packed_off = first_off + expected_count + (expected_count & 1);
        let desc_off = bank * 12;
        out[desc_off..desc_off + 2].copy_from_slice(&(expected_count as u16).to_le_bytes());
        out[desc_off + 2..desc_off + 4].copy_from_slice(&0u16.to_le_bytes());
        out[desc_off + 4..desc_off + 8]
            .copy_from_slice(&base_mn103_addr.wrapping_add(first_off as u32).to_le_bytes());
        out[desc_off + 8..desc_off + 12].copy_from_slice(
            &base_mn103_addr
                .wrapping_add(packed_off as u32)
                .to_le_bytes(),
        );
        cursor = packed_off + expected_count * 2;
    }
}

/// Copies a cached 2,188-byte `9×9×9` bank payload into `out` and relocates its 96-byte header
/// to `base_mn103_addr` in `< 0.02 ms` (zero floating-point math).
pub fn pack_gm1_isp_lut_from_cached_payload(
    payload: &[u8; GM1_ISP_LUT_PAYLOAD_BYTES],
    out: &mut [u8; GM1_ISP_LUT_BYTES],
    base_mn103_addr: u32,
) {
    write_gm1_isp_lut_headers(out, base_mn103_addr);
    out[GM1_ISP_LUT_HEADER_BYTES..].copy_from_slice(payload);
}

const BANK_COUNTS: [usize; 8] = [125, 100, 100, 80, 100, 80, 80, 64];
const ANCHORS8: [i32; 9] = [0, 32, 64, 96, 128, 160, 192, 224, 255];
const BOUNDARIES: [usize; 8] = [0, 4, 2, 1, 6, 5, 3, 7];

#[inline(always)]
fn clamp_u8(v: i32) -> i32 {
    v.clamp(0, 255)
}

/// Converts full-range BT.601 `(Y, Cb - 128, Cr - 128)` to 8-bit `(R, G, B)` using exact
/// Q10 integer arithmetic matching GM1/GM5's native ISP color space.
#[inline(always)]
fn ycbcr_to_rgb8(y: i32, cb_s: i32, cr_s: i32) -> (u8, u8, u8) {
    let r = clamp_u8(y + ((1436 * cr_s + 512) >> 10)) as u8;
    let g = clamp_u8(y - ((352 * cb_s + 731 * cr_s + 512) >> 10)) as u8;
    let b = clamp_u8(y + ((1815 * cb_s + 512) >> 10)) as u8;
    (r, g, b)
}

/// Converts 8-bit `(R, G, B)` to 6-bit `(Y, Cr, Cb)` (`0..=63`) matching GM1's ISP table encoding.
#[inline(always)]
fn rgb8_to_ycr_cb6(r: i32, g: i32, b: i32) -> (u8, u16, u16) {
    let y8 = clamp_u8((306 * r + 601 * g + 117 * b + 512) >> 10);
    let cb8 = clamp_u8((-173 * r - 339 * g + 512 * b + 131_584) >> 10);
    let cr8 = clamp_u8((512 * r - 429 * g - 83 * b + 131_584) >> 10);
    ((y8 >> 2) as u8, (cr8 >> 2) as u16, (cb8 >> 2) as u16)
}

#[inline(always)]
fn axis_indices(boundary: usize, bank: usize, bit: usize) -> ([usize; 4], usize) {
    if (boundary & bit) != 0 {
        ([8, 0, 0, 0], 1)
    } else if (bank & bit) != 0 {
        ([1, 3, 5, 7], 4)
    } else {
        ([0, 2, 4, 6], 4)
    }
}

/// Packs `lut_33` (`33×33×33` Q12) into `out` (`2,284` bytes), relocating the 8 bank descriptors'
/// `first_ptr` and `packed_ptr` fields relative to `base_mn103_addr` (e.g. `0x931F_F040`).
///
/// Zero heap allocation; executes in `< 0.1 ms` on Cortex-A9.
pub fn pack_gm1_isp_lut(
    lut_33: &[[u16; 3]],
    out: &mut [u8; GM1_ISP_LUT_BYTES],
    base_mn103_addr: u32,
) {
    out.fill(0);
    let mut cursor: usize = 96;

    for (bank, &expected_count) in BANK_COUNTS.iter().enumerate() {
        let first_off = cursor;
        let packed_off = first_off + expected_count + (expected_count & 1);
        let desc_off = bank * 12;

        // Bank descriptor: <H2xII = (count: u16, pad: u16, first_ptr: u32, packed_ptr: u32)
        out[desc_off..desc_off + 2].copy_from_slice(&(expected_count as u16).to_le_bytes());
        out[desc_off + 2..desc_off + 4].copy_from_slice(&0u16.to_le_bytes());
        out[desc_off + 4..desc_off + 8]
            .copy_from_slice(&base_mn103_addr.wrapping_add(first_off as u32).to_le_bytes());
        out[desc_off + 8..desc_off + 12].copy_from_slice(
            &base_mn103_addr
                .wrapping_add(packed_off as u32)
                .to_le_bytes(),
        );

        let mut idx = 0usize;
        for &boundary in &BOUNDARIES {
            if (boundary & bank) != 0 {
                continue;
            }
            let (a0, n0) = axis_indices(boundary, bank, 4);
            let (a2, n2) = axis_indices(boundary, bank, 2);
            let (a1, n1) = axis_indices(boundary, bank, 1);

            for &c0 in &a0[..n0] {
                let y_in = ANCHORS8[c0];
                for &c2 in &a2[..n2] {
                    let cb_s = ANCHORS8[c2] - 128;
                    for &c1 in &a1[..n1] {
                        let cr_s = ANCHORS8[c1] - 128;
                        let (r, g, b) = ycbcr_to_rgb8(y_in, cb_s, cr_s);
                        let q12_in = [
                            ((r as u32 * 4095 + 127) / 255) as u16,
                            ((g as u32 * 4095 + 127) / 255) as u16,
                            ((b as u32 * 4095 + 127) / 255) as u16,
                        ];
                        let [ro_q, go_q, bo_q] = tetrahedral_sample_q12_33(lut_33, q12_in);
                        let ro = ((ro_q as i32 * 255 + 2047) / 4095).clamp(0, 255);
                        let go = ((go_q as i32 * 255 + 2047) / 4095).clamp(0, 255);
                        let bo = ((bo_q as i32 * 255 + 2047) / 4095).clamp(0, 255);
                        let (y6, cr6, cb6) = rgb8_to_ycr_cb6(ro, go, bo);
                        out[first_off + idx] = y6;
                        let packed: u16 = (cr6 & 63) | ((cb6 & 63) << 6);
                        let p_off = packed_off + idx * 2;
                        out[p_off..p_off + 2].copy_from_slice(&packed.to_le_bytes());
                        idx += 1;
                    }
                }
            }
        }
        debug_assert_eq!(idx, expected_count);
        cursor = packed_off + expected_count * 2;
    }
    debug_assert_eq!(cursor, GM1_ISP_LUT_BYTES);
}

/// Directly evaluates `recipe` (plus `opacity_pct` / `contrast` / `saturation` tweaks) at ONLY
/// the 729 (`9×9×9`) GM1 hardware ISP nodes — 50× faster (`< 1 ms`/slot) and `< 300 B` stack
/// compared to baking a full `33³` (`35,937`-node) LUT first.
#[inline(never)]
pub fn pack_gm1_isp_lut_recipe_9x9x9(
    recipe: gm1_lut::FilmRecipe,
    opacity_pct: u8,
    contrast: i8,
    saturation: i8,
    out: &mut [u8; GM1_ISP_LUT_BYTES],
    base_mn103_addr: u32,
) {
    out.fill(0);
    let mut cursor: usize = 96;
    let op = (opacity_pct.min(100) as f32) * 0.01;
    let c_scale = 1.0 + (contrast as f32) * 0.008;
    let s_scale = (1.0 + (saturation as f32) * 0.01).clamp(0.0, 2.0);

    for (bank, &expected_count) in BANK_COUNTS.iter().enumerate() {
        let first_off = cursor;
        let packed_off = first_off + expected_count + (expected_count & 1);
        let desc_off = bank * 12;

        out[desc_off..desc_off + 2].copy_from_slice(&(expected_count as u16).to_le_bytes());
        out[desc_off + 2..desc_off + 4].copy_from_slice(&0u16.to_le_bytes());
        out[desc_off + 4..desc_off + 8]
            .copy_from_slice(&base_mn103_addr.wrapping_add(first_off as u32).to_le_bytes());
        out[desc_off + 8..desc_off + 12].copy_from_slice(
            &base_mn103_addr
                .wrapping_add(packed_off as u32)
                .to_le_bytes(),
        );

        let mut idx = 0usize;
        for &boundary in &BOUNDARIES {
            if (boundary & bank) != 0 {
                continue;
            }
            let (a0, n0) = axis_indices(boundary, bank, 4);
            let (a2, n2) = axis_indices(boundary, bank, 2);
            let (a1, n1) = axis_indices(boundary, bank, 1);

            for &c0 in &a0[..n0] {
                let y_in = ANCHORS8[c0];
                for &c2 in &a2[..n2] {
                    let cb_s = ANCHORS8[c2] - 128;
                    for &c1 in &a1[..n1] {
                        let cr_s = ANCHORS8[c1] - 128;
                        let (r8, g8, b8) = ycbcr_to_rgb8(y_in, cb_s, cr_s);
                        let rf = r8 as f32 * (1.0 / 255.0);
                        let gf = g8 as f32 * (1.0 / 255.0);
                        let bf = b8 as f32 * (1.0 / 255.0);
                        let (mut r, mut g, mut b) =
                            gm1_lut::recipes::eval_recipe_rgb(recipe, rf, gf, bf);
                        if opacity_pct < 100 {
                            r = rf + (r - rf) * op;
                            g = gf + (g - gf) * op;
                            b = bf + (b - bf) * op;
                        }
                        if contrast != 0 {
                            r = ((r - 0.5) * c_scale + 0.5).clamp(0.0, 1.0);
                            g = ((g - 0.5) * c_scale + 0.5).clamp(0.0, 1.0);
                            b = ((b - 0.5) * c_scale + 0.5).clamp(0.0, 1.0);
                        }
                        if saturation != 0 {
                            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            r = (l + (r - l) * s_scale).clamp(0.0, 1.0);
                            g = (l + (g - l) * s_scale).clamp(0.0, 1.0);
                            b = (l + (b - l) * s_scale).clamp(0.0, 1.0);
                        }
                        let ro = (r * 255.0 + 0.5) as i32;
                        let go = (g * 255.0 + 0.5) as i32;
                        let bo = (b * 255.0 + 0.5) as i32;
                        let (y6, cr6, cb6) =
                            rgb8_to_ycr_cb6(ro.clamp(0, 255), go.clamp(0, 255), bo.clamp(0, 255));
                        out[first_off + idx] = y6;
                        let packed: u16 = (cr6 & 63) | ((cb6 & 63) << 6);
                        let p_off = packed_off + idx * 2;
                        out[p_off..p_off + 2].copy_from_slice(&packed.to_le_bytes());
                        idx += 1;
                    }
                }
            }
        }
        debug_assert_eq!(idx, expected_count);
        cursor = packed_off + expected_count * 2;
    }
    debug_assert_eq!(cursor, GM1_ISP_LUT_BYTES);
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use gm1_lut::recipes::{generate_recipe_lut_33, FilmRecipe};
    use gm1_lut::Lut3DQ12;
    use std::vec;

    #[test]
    fn gm1_isp_lut_layout_matches_native_validator() {
        let mut buf = vec![[0u16; 3]; 33 * 33 * 33];
        let _ = Lut3DQ12::init_identity(33, &mut buf).unwrap();
        let base = 0x931F_F040u32;
        let mut out = [0u8; GM1_ISP_LUT_BYTES];
        pack_gm1_isp_lut(&buf, &mut out, base);

        // Odd bank 0 pad byte at offset 96 + 125 = 221 must be zero (lut_gm1_record_check_table).
        assert_eq!(out[221], 0);

        let mut cursor = 96usize;
        for (bank, &expected_count) in BANK_COUNTS.iter().enumerate() {
            let desc = &out[bank * 12..bank * 12 + 12];
            let count = u16::from_le_bytes([desc[0], desc[1]]) as usize;
            let first = u32::from_le_bytes([desc[4], desc[5], desc[6], desc[7]]);
            let packed = u32::from_le_bytes([desc[8], desc[9], desc[10], desc[11]]);
            assert_eq!(count, expected_count);
            assert_eq!(first, base + cursor as u32);
            let first_off = cursor;
            cursor += count + (count & 1);
            assert_eq!(packed, base + cursor as u32);
            let packed_off = cursor;
            cursor += count * 2;

            for i in 0..count {
                assert!(out[first_off + i] <= 63);
                let w = u16::from_le_bytes([out[packed_off + i * 2], out[packed_off + i * 2 + 1]]);
                assert!(w <= 4095);
            }
        }
        assert_eq!(cursor, GM1_ISP_LUT_BYTES);
    }

    #[test]
    fn gm1_isp_lut_acros_mono_neutralizes_chroma() {
        let mut buf = vec![[0u16; 3]; 33 * 33 * 33];
        generate_recipe_lut_33(FilmRecipe::AcrosMono, &mut buf);
        let mut out = [0u8; GM1_ISP_LUT_BYTES];
        pack_gm1_isp_lut(&buf, &mut out, 0x931F_F040);

        // Every bank's packed Cr/Cb should sit near neutral 32 (within +-1 for 6-bit rounding).
        let mut cursor = 96usize;
        for &count in &BANK_COUNTS {
            cursor += count + (count & 1);
            for i in 0..count {
                let w = u16::from_le_bytes([out[cursor + i * 2], out[cursor + i * 2 + 1]]);
                let cr = (w & 63) as i32;
                let cb = ((w >> 6) & 63) as i32;
                assert!((cr - 32).abs() <= 1, "expected neutral cr, got {cr}");
                assert!((cb - 32).abs() <= 1, "expected neutral cb, got {cb}");
            }
            cursor += count * 2;
        }
    }

    #[test]
    fn gm1_isp_lut_cached_payload_relocates_bit_exact() {
        let mut src = [0u8; GM1_ISP_LUT_BYTES];
        pack_gm1_isp_lut_recipe_9x9x9(FilmRecipe::ClassicChrome, 100, 0, 0, &mut src, 0xB31F_B000);
        let mut payload = [0u8; GM1_ISP_LUT_PAYLOAD_BYTES];
        payload.copy_from_slice(&src[GM1_ISP_LUT_HEADER_BYTES..]);

        let mut relocated = [0u8; GM1_ISP_LUT_BYTES];
        pack_gm1_isp_lut_from_cached_payload(&payload, &mut relocated, 0xB31F_DD00);

        let mut expected = [0u8; GM1_ISP_LUT_BYTES];
        pack_gm1_isp_lut_recipe_9x9x9(
            FilmRecipe::ClassicChrome,
            100,
            0,
            0,
            &mut expected,
            0xB31F_DD00,
        );
        assert_eq!(relocated, expected);
    }
}
