//! Core LUT evaluation pipelines:
//! - `ModeA_HybridIsp`: 1D 256-entry shaper curves + 10×10×10 residual 3D core (+ 9×9×9 GM1 packer)
//! - `ModeB_SoftwareNeon`: Capture-only fixed-point Q12 tetrahedral interpolation (ARM NEON + scalar fallback)
//! - `ModeC_DualPipeline`: ModeA for 60fps live preview + ModeB for pre-JPEG YUV baking
//! - In-camera LUT parameter stack (Opacity, Contrast, Highlights, Shadows, Sat, Hue, WB, Dual-LUT)

use gm1_hal::CacheControl;
use libm::{cosf, powf, sinf};

use crate::glitch::GlitchLayer;
use crate::grain::{GrainAlgorithm, GrainSize, GrainStrength};
use crate::halation::HalationMode;
use crate::light_leak::LightLeakMode;
use crate::{LutEngineMode, L1_LUT_ENTRIES, L1_LUT_SIZE, WORKING_LUT_ENTRIES, WORKING_LUT_SIZE};

/// Q12 fixed-point unit (`1.0` == `4096`, `>> 12` normalization).
pub const Q12_ONE: u16 = 4096;
pub const Q12_MAX: u16 = 4096;
pub const SHAPER_LEN: usize = 256;
pub const RESIDUAL_SIZE: usize = 10;
pub const GM1_ISP_9X9X9_BYTES: usize = 2188;

/// Converts an 8-bit channel (`0..=255`) to Q12 (`0..=4096`).
#[inline]
pub fn u8_to_q12(v: u8) -> u16 {
    crate::verified_kernels::u8_to_q12_exact(v)
}

/// Converts a Q12 channel (`0..=4096`) to 8-bit (`0..=255`).
#[inline]
pub fn q12_to_u8(v: u16) -> u8 {
    crate::verified_kernels::q12_to_u8_exact(v)
}

/// Fixed-point Q12 Sakamoto 6-tetrahedra 3D LUT interpolation.
/// `data` has `size³` entries in R-fastest order: `(b * size + g) * size + r`.
#[inline]
pub fn tetrahedral_sample_q12(data: &[[u16; 3]], size: usize, rgb: [u16; 3]) -> [u16; 3] {
    let max_idx = (size - 1) as u32;

    // Scale Q12 [0..=4096] into [0 .. (size-1)*4096]
    let sr = (rgb[0].min(Q12_MAX) as u32) * max_idx;
    let sg = (rgb[1].min(Q12_MAX) as u32) * max_idx;
    let sb = (rgb[2].min(Q12_MAX) as u32) * max_idx;

    let r0 = ((sr >> 12) as usize).min(size - 1);
    let g0 = ((sg >> 12) as usize).min(size - 1);
    let b0 = ((sb >> 12) as usize).min(size - 1);

    let r1 = (r0 + 1).min(size - 1);
    let g1 = (g0 + 1).min(size - 1);
    let b1 = (b0 + 1).min(size - 1);

    let fr = if r0 == size - 1 {
        0
    } else {
        (sr & 0xFFF) as i32
    };
    let fg = if g0 == size - 1 {
        0
    } else {
        (sg & 0xFFF) as i32
    };
    let fb = if b0 == size - 1 {
        0
    } else {
        (sb & 0xFFF) as i32
    };

    let stride_g = size;
    let stride_b = size * size;
    let idx = |r: usize, g: usize, b: usize| b * stride_b + g * stride_g + r;

    let c000 = data[idx(r0, g0, b0)];
    let c111 = data[idx(r1, g1, b1)];

    // Select one of the 6 Sakamoto tetrahedra based on (fr, fg, fb) ordering
    let (v1, v2, w1, w2, w3) = if fr >= fg {
        if fg >= fb {
            // T1: fr >= fg >= fb -> (1,0,0), (1,1,0)
            (
                data[idx(r1, g0, b0)],
                data[idx(r1, g1, b0)],
                fr - fg,
                fg - fb,
                fb,
            )
        } else if fr >= fb {
            // T2: fr >= fb > fg -> (1,0,0), (1,0,1)
            (
                data[idx(r1, g0, b0)],
                data[idx(r1, g0, b1)],
                fr - fb,
                fb - fg,
                fg,
            )
        } else {
            // T3: fb > fr >= fg -> (0,0,1), (1,0,1)
            (
                data[idx(r0, g0, b1)],
                data[idx(r1, g0, b1)],
                fb - fr,
                fr - fg,
                fg,
            )
        }
    } else if fb > fg {
        // T4: fb > fg > fr -> (0,0,1), (0,1,1)
        (
            data[idx(r0, g0, b1)],
            data[idx(r0, g1, b1)],
            fb - fg,
            fg - fr,
            fr,
        )
    } else if fb > fr {
        // T5: fg >= fb > fr -> (0,1,0), (0,1,1)
        (
            data[idx(r0, g1, b0)],
            data[idx(r0, g1, b1)],
            fg - fb,
            fb - fr,
            fr,
        )
    } else {
        // T6: fg > fr >= fb -> (0,1,0), (1,1,0)
        (
            data[idx(r0, g1, b0)],
            data[idx(r1, g1, b0)],
            fg - fr,
            fr - fb,
            fb,
        )
    };

    let w0 = 4096 - w1 - w2 - w3;
    let mut out = [0u16; 3];
    for c in 0..3 {
        let acc = w0 * (c000[c] as i32)
            + w1 * (v1[c] as i32)
            + w2 * (v2[c] as i32)
            + w3 * (c111[c] as i32);
        out[c] = ((acc + 2048) >> 12).clamp(0, Q12_MAX as i32) as u16;
    }
    out
}

/// Division-free BT.601 full-range YUV (8-bit Y, U, V) to Q12 RGB.
#[inline(always)]
pub fn yuv8_to_rgb_q12(y: u8, u: u8, v: u8) -> [u16; 3] {
    [
        crate::verified_kernels::bt601_yuv_to_r_q12(y, v),
        crate::verified_kernels::bt601_yuv_to_g_q12(y, u, v),
        crate::verified_kernels::bt601_yuv_to_b_q12(y, u),
    ]
}

/// Converts Q12 RGB to BT.601 full-range 8-bit YUV.
#[inline(always)]
pub fn rgb_q12_to_yuv8(rgb: [u16; 3]) -> [u8; 3] {
    let r = q12_to_u8(rgb[0]);
    let g = q12_to_u8(rgb[1]);
    let b = q12_to_u8(rgb[2]);
    [
        crate::verified_kernels::bt601_rgb_to_y_u8(r, g, b),
        crate::verified_kernels::bt601_rgb_to_u_u8(r, g, b),
        crate::verified_kernels::bt601_rgb_to_v_u8(r, g, b),
    ]
}

/// Selects the base index, two interior vertex offsets, and ordered fractional weights
/// `(base, o1, o2, d1, d2, d3)` for a `33³` Q12 tetrahedral lookup (`rgb[c] <= 4095`).
///
/// Used by monotone 3D-grid LUT baking (`tetrahedral_sample_q12_33`), where branch prediction
/// is ~99% accurate. Real-photo pixel processing (`apply_mode_b_yuyv`) uses the Lean-proven
/// branchless `select_tetrahedron_33_packed`.
#[inline(always)]
fn select_tetrahedron_33(rgb: [u16; 3]) -> (usize, usize, usize, i32, i32, i32) {
    // Verified by `cargo-anneal` (`verified_kernels::tet_base_33`) to clamp `rgb[c]` to `0..=4095`
    // so `base + 1123 <= 35_936 < WORKING_LUT_ENTRIES` unconditionally.
    let base = crate::verified_kernels::tet_base_33(rgb[0], rgb[1], rgb[2]) as usize;
    let r = rgb[0].min(4095);
    let g = rgb[1].min(4095);
    let b = rgb[2].min(4095);
    let fr = ((r & 0x7F) as i32) << 5;
    let fg = ((g & 0x7F) as i32) << 5;
    let fb = ((b & 0x7F) as i32) << 5;

    select_cell::<33>(base, fr, fg, fb)
}

/// Return the two intermediate vertices and descending fractions together.
/// Keeping both in one decision tree prevents the offset and weight orders drifting.
#[inline(always)]
fn select_cell<const N: usize>(
    base: usize,
    fr: i32,
    fg: i32,
    fb: i32,
) -> (usize, usize, usize, i32, i32, i32) {
    let blue = N * N;
    if fr >= fg {
        if fg >= fb {
            (base, 1, 1 + N, fr, fg, fb)
        } else if fr >= fb {
            (base, 1, 1 + blue, fr, fb, fg)
        } else {
            (base, blue, 1 + blue, fb, fr, fg)
        }
    } else if fb > fg {
        (base, blue, N + blue, fb, fg, fr)
    } else if fb > fr {
        (base, N, N + blue, fg, fb, fr)
    } else {
        (base, N, 1 + N, fg, fr, fb)
    }
}

/// Branchless 8-entry interior vertex offset table `(o1, o2)` (for host tests & verification
/// against `formal/Gm1Formal/Tetrahedron.lean` and `tools/superopt/cegis_arm.py`).
#[cfg(test)]
const TET_OFFSETS_33: [(u16, u16); 8] = [
    (1089, 1122), // 0: fr < fg < fb
    (1089, 1090), // 1: fg <= fr < fb
    (33, 1122),   // 2: fr < fb <= fg
    (1089, 1090), // 3: unreachable (safe in-bounds fallback)
    (1089, 1090), // 4: unreachable (safe in-bounds fallback)
    (1, 1090),    // 5: fg < fb <= fr
    (33, 34),     // 6: fb <= fr < fg
    (1, 34),      // 7: fb <= fg <= fr
];

/// Packed branchless selector for ARMv7-A NEON using a 3-comparison packed-stride sorting
/// network (`(f << 16) | byte_stride`): returns `(base_entry_idx, packed_byte_offsets, w_ab, w_c)`
/// with **zero** table lookups, **zero** memory loads, and only 3 comparisons total.
/// Proven in `formal/Gm1Formal/Tetrahedron.lean` (`packed_stride_sort_valid`).
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
#[inline(always)]
fn select_tetrahedron_33_packed(rgb: [u16; 3]) -> (usize, u32, u32, u32) {
    let base =
        ((rgb[2] >> 7) as usize) * 1089 + ((rgb[1] >> 7) as usize) * 33 + ((rgb[0] >> 7) as usize);
    // Strides are stored as 16-bit complements so equal weights break ties R > G > B,
    // exactly matching the readable scalar 6-tetrahedra selector.
    let mut a = (((rgb[0] & 0x7F) as u32) << 16) | (0xFFFF - 6); // R byte stride 6
    let mut b = (((rgb[1] & 0x7F) as u32) << 16) | (0xFFFF - 198); // G byte stride 198
    let mut c = (((rgb[2] & 0x7F) as u32) << 16) | (0xFFFF - 6534); // B byte stride 6534

    // 3-step branchless descending sort (carries priority-complemented strides in [15:0])
    if a < b {
        core::mem::swap(&mut a, &mut b);
    }
    if b < c {
        core::mem::swap(&mut b, &mut c);
    }
    if a < b {
        core::mem::swap(&mut a, &mut b);
    }

    let s1 = (!a) & 0xFFFF;
    let s2 = (!b) & 0xFFFF;
    let o2 = s1 + s2;
    let off = s1 | (o2 << 16);
    let w_ab = (a >> 16) | (b & 0xFFFF_0000);
    let w_c = c >> 16;

    (base, off, w_ab, w_c)
}

/// Specialized Q12 tetrahedral lookup for `33³` (`max_idx = 32 = 1 << 5`, `stride_g = 33`, `stride_b = 1089`).
///
/// Since `rgb[c] <= 4095`, `sr = rgb[c] << 5 <= 131_040 < 32 * 4096`, so `r0, g0, b0 <= 31`
/// unconditionally and `base + 1123 <= 35_936 < 35_937` with zero boundary branches.
#[inline(always)]
pub fn tetrahedral_sample_q12_33(data: &[[u16; 3]], rgb: [u16; 3]) -> [u16; 3] {
    debug_assert!(data.len() >= WORKING_LUT_ENTRIES);
    let (base, o1, o2, d1, d2, d3) = select_tetrahedron_33(rgb);

    let vertices = &data[base..=base + 1123];
    let (c000, v1, v2, c111) = (vertices[0], vertices[o1], vertices[o2], vertices[1123]);

    // Convex combination of Q12 vertices in [0,4096].
    [
        (c000[0] as i32
            + ((d1 * (v1[0] as i32 - c000[0] as i32)
                + d2 * (v2[0] as i32 - v1[0] as i32)
                + d3 * (c111[0] as i32 - v2[0] as i32)
                + 2048)
                >> 12)) as u16,
        (c000[1] as i32
            + ((d1 * (v1[1] as i32 - c000[1] as i32)
                + d2 * (v2[1] as i32 - v1[1] as i32)
                + d3 * (c111[1] as i32 - v2[1] as i32)
                + 2048)
                >> 12)) as u16,
        (c000[2] as i32
            + ((d1 * (v1[2] as i32 - c000[2] as i32)
                + d2 * (v2[2] as i32 - v1[2] as i32)
                + d3 * (c111[2] as i32 - v2[2] as i32)
                + 2048)
                >> 12)) as u16,
    ]
}

/// Processes an interleaved RGB888 buffer in-place using `ModeB_SoftwareNeon` Q12 tetrahedral interpolation.
pub fn apply_mode_b_rgb8(lut_33: &[[u16; 3]], pixels_rgb: &mut [u8]) {
    if lut_33.len() < WORKING_LUT_ENTRIES {
        return;
    }
    for chunk in pixels_rgb.as_chunks_mut::<3>().0 {
        let q = [
            u8_to_q12(chunk[0]),
            u8_to_q12(chunk[1]),
            u8_to_q12(chunk[2]),
        ];
        let out = tetrahedral_sample_q12_33(lut_33, q);
        chunk[0] = q12_to_u8(out[0]);
        chunk[1] = q12_to_u8(out[1]);
        chunk[2] = q12_to_u8(out[2]);
    }
}

/// BT.601 RGB8 → YUYV422 signed 16-bit coefficient rows `[cY, cU, cV]` (lane 3 = 0 so
/// garbage in `d0[3]` / `d1[3]` from 8-byte `vld1.16` loads is always masked out).
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[repr(align(8))]
#[allow(dead_code)]
struct Bt601NeonCoeffs([[i16; 4]; 3]);

#[cfg(all(target_arch = "arm", target_os = "none"))]
static BT601_RGB_TO_YUV_COEFFS: Bt601NeonCoeffs = Bt601NeonCoeffs([
    [306, 601, 117, 0],   // Y  (>> 10 rounded)
    [-173, -339, 512, 0], // U  (>> 11 rounded + 128, averaged over 2 px)
    [512, -429, -83, 0],  // V  (>> 11 rounded + 128, averaged over 2 px)
]);

/// First half of fused 2-pixel ARMv7-A NEON `33³` Q12 tetrahedral lookup: computes pixel 0's
/// 8-bit RGB `[r0, g0, b0, _]` into caller-saved NEON register `d16`.
///
/// Using only 4 ARM GPR inputs avoids register spilling in `apply_mode_b_yuyv`. Because
/// `armv7a-none-eabi` compiles soft-float without `+neon`, LLVM never emits NEON instructions
/// between `tetrahedral_px0_to_d16_neon` and `tetrahedral_px1_and_yuyv_neon`.
///
/// # Safety
/// `p0` must point to a valid base vertex in a `33³` LUT with `len > 35_937`, and `off0`
/// must hold valid packed byte offsets `(o1*6) | ((o2*6)<<16)`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn tetrahedral_px0_to_d16_neon(p0: *const [u16; 3], off0: u32, w0_ab: u32, w0_c: u32) {
    core::arch::asm!(
        ".fpu neon",
        "vld1.16 {{d0}}, [{p0}]",
        "uxth r12, {off0}",
        "add r12, {p0}, r12",
        "vld1.16 {{d1}}, [r12]",
        "add r12, {p0}, {off0}, lsr #16",
        "vld1.16 {{d2}}, [r12]",
        "movw r12, #6738",
        "add r12, {p0}, r12",
        "vld1.16 {{d3}}, [r12]",
        "vmov d7, {w0_ab}, {w0_c}",
        "vshl.i16 d7, d7, #5",
        "vsub.i16 d4, d1, d0",
        "vsub.i16 d5, d2, d1",
        "vsub.i16 d6, d3, d2",
        "vmull.s16 q8, d4, d7[0]",
        "vmlal.s16 q8, d5, d7[1]",
        "vmlal.s16 q8, d6, d7[2]",
        "vrshr.s32 q8, q8, #12",
        "vmovn.i32 d4, q8",
        "vadd.i16 d0, d0, d4",
        "vshr.u16 d16, d0, #4",
        p0 = in(reg) p0,
        off0 = in(reg) off0,
        w0_ab = in(reg) w0_ab,
        w0_c = in(reg) w0_c,
        out("r12") _,
        options(readonly, nostack),
    );
}

/// Second half of fused 2-pixel ARMv7-A NEON `33³` Q12 tetrahedral lookup + BT.601 RGB8→YUYV422:
/// computes pixel 1 into `d17`, consumes pixel 0 from `d16`, and writes `[Y0, U, Y1, V]` directly
/// to `out_yuyv` with zero NEON→ARM register transfers (`0` `vmov.u16` stalls) and saturating
/// `vqmovun.s16` (eliminating the `U/V = 256` corner case proven in `formal/Gm1Formal/YuvRgb.lean`).
///
/// Uses only caller-saved NEON registers (`d0..d7`, `q8..q11`) and 6 ARM GPR inputs.
///
/// # Safety
/// Must be called immediately after `tetrahedral_px0_to_d16_neon` with valid `p1`/`off1`
/// and 4 writable bytes at `out_yuyv`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn tetrahedral_px1_and_yuyv_neon(
    p1: *const [u16; 3],
    off1: u32,
    w1_ab: u32,
    w1_c: u32,
    out_yuyv: *mut u8,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld1.16 {{d0}}, [{p1}]",
        "uxth r12, {off1}",
        "add r12, {p1}, r12",
        "vld1.16 {{d1}}, [r12]",
        "add r12, {p1}, {off1}, lsr #16",
        "vld1.16 {{d2}}, [r12]",
        "movw r12, #6738",
        "add r12, {p1}, r12",
        "vld1.16 {{d3}}, [r12]",
        "vmov d7, {w1_ab}, {w1_c}",
        "vshl.i16 d7, d7, #5",
        "vsub.i16 d4, d1, d0",
        "vsub.i16 d5, d2, d1",
        "vsub.i16 d6, d3, d2",
        "vmull.s16 q9, d4, d7[0]",
        "vmlal.s16 q9, d5, d7[1]",
        "vmlal.s16 q9, d6, d7[2]",
        "vrshr.s32 q9, q9, #12",
        "vmovn.i32 d4, q9",
        "vadd.i16 d0, d0, d4",
        "vshr.u16 d17, d0, #4",
        // --- Fused BT.601 RGB8 -> YUYV422 (zero NEON->ARM stalls) ---
        // Coefficient rows are preloaded in d24..d26 once per frame.
        "vadd.i16 d2, d16, d17",         // d2 = [r0+r1, g0+g1, b0+b1, _]
        "vmull.s16 q9, d17, d24",        // q9  = Y1 terms
        "vmull.s16 q8, d16, d24",        // q8  = Y0 terms
        "vmull.s16 q10, d2, d25",        // q10 = U terms
        "vmull.s16 q11, d2, d26",        // q11 = V terms
        "vpadd.i32 d16, d16, d17",
        "vpadd.i32 d18, d18, d19",
        "vpadd.i32 d20, d20, d21",
        "vpadd.i32 d22, d22, d23",
        "vpadd.i32 d16, d16, d18",       // d16 = [dot_Y0, dot_Y1]
        "vpadd.i32 d17, d20, d22",       // d17 = [dot_U,  dot_V]
        "vrshr.s32 d16, d16, #10",
        "vrshr.s32 d17, d17, #11",
        "vmov.i32 d18, #128",
        "vadd.i32 d17, d17, d18",
        "vmovn.i32 d16, q8",             // d16 = i16x4 [Y0, Y1, U, V]
        "vqmovun.s16 d16, q8",           // d16 = u8x4  [Y0, Y1, U, V] clamped [0..255]
        "vext.8 d17, d16, d16, #2",      // d17 = u8x4  [U, V, ...]
        "vzip.8 d16, d17",               // d16 = u8x4  [Y0, U, Y1, V]
        "vst1.32 {{d16[0]}}, [{out_yuyv}]",
        p1 = in(reg) p1,
        off1 = in(reg) off1,
        w1_ab = in(reg) w1_ab,
        w1_c = in(reg) w1_c,
        out_yuyv = in(reg) out_yuyv,
        out("r12") _,
        options(nostack),
    );
}

/// Processes a packed YUYV (YUV422) buffer in-place using `ModeB_SoftwareNeon` Q12 tetrahedral interpolation.
/// Capture-only: live preview uses the `ModeA_HybridIsp` hardware-ISP path.
/// Shares U/V chroma offsets across each 2-pixel YUYV pair and uses division-free Q12 math
/// (accelerated by fused 2-pixel ARMv7-A NEON SIMD on `target_os = "none"`).
pub fn apply_mode_b_yuyv(lut_33: &[[u16; 3]], yuyv: &mut [u8]) {
    if lut_33.len() < WORKING_LUT_ENTRIES {
        return;
    }
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    if lut_33.len() > WORKING_LUT_ENTRIES {
        let lut_ptr = lut_33.as_ptr();
        let coeffs = &BT601_RGB_TO_YUV_COEFFS as *const Bt601NeonCoeffs;
        let pairs = yuyv.len() & !3;
        let mut p = yuyv.as_mut_ptr();
        let end = unsafe { p.add(pairs) };
        // Load the shared BT.601 RGB->YUYV coefficient rows once per frame into caller-saved
        // NEON registers (`d24..d26`), so the hot loop avoids repeated literal loads + vld1.
        unsafe {
            core::arch::asm!(
                ".fpu neon",
                "vld1.16 {{d24, d25, d26}}, [{coeffs}]",
                coeffs = in(reg) coeffs,
                options(readonly, nostack),
            );
        }
        while p < end {
            // Single 32-bit load for [Y0, U, Y1, V] instead of 4 byte loads.
            let w: u32;
            unsafe {
                core::arch::asm!(
                    "ldr {w}, [{p}]",
                    w = out(reg) w,
                    p = in(reg) p,
                    options(readonly, nostack, preserves_flags),
                );
            }
            let y0 = ((w & 0xFF) as i32) << 4;
            let ui = (((w >> 8) & 0xFF) as i32) - 128;
            let y1 = (((w >> 16) & 0xFF) as i32) << 4;
            let vi = ((w >> 24) as i32) - 128;

            let cr_r = (1436 * vi + 32) >> 6;
            let cb_cg = (352 * ui + 731 * vi + 32) >> 6;
            let cb_b = (1815 * ui + 32) >> 6;

            let to_q12 = |v: i32| -> u16 {
                let scaled = v + (v >> 8);
                let out: u32;
                unsafe {
                    core::arch::asm!(
                        "usat {o}, #12, {i}",
                        o = out(reg) out,
                        i = in(reg) scaled,
                        options(pure, nomem, nostack, preserves_flags),
                    );
                }
                out as u16
            };

            let q0 = [to_q12(y0 + cr_r), to_q12(y0 - cb_cg), to_q12(y0 + cb_b)];
            let (b0, off0, w0_ab, w0_c) = select_tetrahedron_33_packed(q0);
            unsafe {
                tetrahedral_px0_to_d16_neon(lut_ptr.add(b0), off0, w0_ab, w0_c);
            }

            let q1 = [to_q12(y1 + cr_r), to_q12(y1 - cb_cg), to_q12(y1 + cb_b)];
            let (b1, off1, w1_ab, w1_c) = select_tetrahedron_33_packed(q1);
            unsafe {
                tetrahedral_px1_and_yuyv_neon(lut_ptr.add(b1), off1, w1_ab, w1_c, p);
                p = p.add(4);
            }
        }
        return;
    }

    for chunk in yuyv.as_chunks_mut::<4>().0 {
        let y0 = (chunk[0] as i32) << 4;
        let ui = (chunk[1] as i32) - 128;
        let y1 = (chunk[2] as i32) << 4;
        let vi = (chunk[3] as i32) - 128;

        let cr_r = (1436 * vi + 32) >> 6;
        let cb_cg = (352 * ui + 731 * vi + 32) >> 6;
        let cb_b = (1815 * ui + 32) >> 6;

        let to_q12 = |v: i32| -> u16 {
            let c = v.clamp(0, 4080);
            (c + (c >> 8)) as u16
        };

        let q0 = [to_q12(y0 + cr_r), to_q12(y0 - cb_cg), to_q12(y0 + cb_b)];
        let q1 = [to_q12(y1 + cr_r), to_q12(y1 - cb_cg), to_q12(y1 + cb_b)];

        let rgb0 = tetrahedral_sample_q12_33(lut_33, q0);
        let rgb1 = tetrahedral_sample_q12_33(lut_33, q1);
        let (r0, g0, b0) = (
            (rgb0[0] >> 4) as i32,
            (rgb0[1] >> 4) as i32,
            (rgb0[2] >> 4) as i32,
        );
        let (r1, g1, b1) = (
            (rgb1[0] >> 4) as i32,
            (rgb1[1] >> 4) as i32,
            (rgb1[2] >> 4) as i32,
        );

        // Q12 white (4096) shifts to 256. Saturate after the dot product,
        // matching the ARM vqmovun, so the white endpoint cannot wrap to black.
        chunk[0] = ((306 * r0 + 601 * g0 + 117 * b0 + 512) >> 10).min(255) as u8;
        chunk[2] = ((306 * r1 + 601 * g1 + 117 * b1 + 512) >> 10).min(255) as u8;
        let r_avg = r0 + r1;
        let g_avg = g0 + g1;
        let b_avg = b0 + b1;
        chunk[1] = (((-173 * r_avg - 339 * g_avg + 512 * b_avg + 1024) >> 11) + 128).min(255) as u8;
        chunk[3] = (((512 * r_avg - 429 * g_avg - 83 * b_avg + 1024) >> 11) + 128).min(255) as u8;
    }
}

/// Fused pre-JPEG still pipeline: runs `ModeB_SoftwareNeon` LUT grading followed by
/// NEON film grain over the same YUYV buffer in one call.
pub fn apply_mode_b_yuyv_with_grain(
    lut_33: &[[u16; 3]],
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    grain: crate::GrainConfig,
) {
    apply_mode_b_yuyv(lut_33, yuyv);
    if grain.algo != crate::GrainAlgorithm::Off && grain.strength != crate::GrainStrength::Off {
        crate::apply_grain_yuyv(yuyv, width, height, grain);
    }
}

/// `ModeA_HybridIsp`: Three 256-entry 1D shaper curves + a 10×10×10 residual 3D core.
#[derive(Clone)]
pub struct HybridIspLut {
    pub shaper: [[u16; SHAPER_LEN]; 3],
    pub residual_10: [[[[u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE],
}

impl HybridIspLut {
    /// Writes an identity hybrid ISP LUT in-place (zero stack allocation for `Self`).
    pub fn init_identity(&mut self) {
        for i in 0..SHAPER_LEN {
            let v = crate::verified_kernels::u8_to_q12_exact(i as u8);
            for ch in &mut self.shaper {
                ch[i] = v;
            }
        }
        for (b, plane) in self.residual_10.iter_mut().enumerate() {
            let bv = ((b as u32 * Q12_ONE as u32 + 4) / 9) as u16;
            for (g, row) in plane.iter_mut().enumerate() {
                let gv = ((g as u32 * Q12_ONE as u32 + 4) / 9) as u16;
                for (r, cell) in row.iter_mut().enumerate() {
                    let rv = ((r as u32 * Q12_ONE as u32 + 4) / 9) as u16;
                    *cell = [rv, gv, bv];
                }
            }
        }
    }

    /// Identity hybrid ISP LUT.
    pub fn identity() -> Self {
        let mut out = Self {
            shaper: [[0u16; SHAPER_LEN]; 3],
            residual_10: [[[[0u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE],
        };
        out.init_identity();
        out
    }

    /// Decomposes a `33³` Q12 LUT in-place into `self` (3 × 256-entry 1D shaper curves +
    /// 10×10×10 residual 3D core), avoiding a 7.5 KiB stack copy of `HybridIspLut` on ARMv7-A.
    pub fn solve_from_33_into(&mut self, lut_33: &[[u16; 3]]) {
        // Pure integer Q16 shaper solve (zero soft-float f32 calls on ARMv7-A):
        // Step 1: Sample marginal + neutral diagonal response across 256 levels in Q16 (0..=65536).
        let mut shaper_q16 = [[0u32; SHAPER_LEN]; 3];
        for i in 0..SHAPER_LEN {
            let t = u8_to_q12(i as u8);
            let diag = tetrahedral_sample_q12_33(lut_33, [t, t, t]);
            let mid = Q12_ONE / 2;
            let mr = tetrahedral_sample_q12_33(lut_33, [t, mid, mid])[0];
            let mg = tetrahedral_sample_q12_33(lut_33, [mid, t, mid])[1];
            let mb = tetrahedral_sample_q12_33(lut_33, [mid, mid, t])[2];

            let marg = [mr, mg, mb];
            // 65% neutral diagonal + 25% mid-slice marginal + 10% identity (exact integer Q16;
            // reciprocal multiply avoids 768 software `__aeabi_uidiv` calls on ARMv7-A).
            for (c, ch_curve) in shaper_q16.iter_mut().enumerate() {
                let sum = (65 * diag[c] as u32) + (25 * marg[c] as u32) + (10 * t as u32);
                let num = ((sum << 4) + 50) as u64;
                ch_curve[i] = ((num * 0x51EB_851Fu64) >> 37) as u32;
            }
        }

        // Step 2: Normalize to [0, 65536] and enforce strict monotonicity (min step = 0.15/255 ≈ 39 in Q16).
        // Hoist reciprocal multiplies outside the 256-entry loops to eliminate 1,536 64-bit software divisions.
        for (c, q16_ch) in shaper_q16.iter_mut().enumerate() {
            let lo = q16_ch[0];
            let hi = q16_ch[SHAPER_LEN - 1];
            let span = hi.saturating_sub(lo).max(3277); // >= 0.05 in Q16
            let inv_span = ((1u64 << 32) + ((span as u64) >> 1)) / (span as u64);
            q16_ch[0] = 0;
            for i in 1..SHAPER_LEN {
                let norm = ((q16_ch[i].saturating_sub(lo) as u64) * inv_span) >> 16;
                let norm_u32 = (norm as u32).min(65536);
                let min_step = q16_ch[i - 1] + 39;
                q16_ch[i] = norm_u32.max(min_step);
            }
            let max_v = q16_ch[SHAPER_LEN - 1].max(1);
            let inv_max = ((1u64 << 32) + ((max_v as u64) >> 1)) / (max_v as u64);
            for (q16_slot, shaper_slot) in q16_ch.iter_mut().zip(self.shaper[c].iter_mut()) {
                let v = (((*q16_slot as u64) * inv_max) >> 16).min(65536) as u32;
                *q16_slot = v;
                *shaper_slot = (((v + 8) >> 4).min(Q12_ONE as u32)) as u16;
            }
            self.shaper[c][0] = 0;
            self.shaper[c][SHAPER_LEN - 1] = Q12_ONE;
        }

        // Step 3: Invert each 1D shaper at the 10 lattice nodes (integer binary search) and sample 33³ LUT.
        let mut inv_nodes = [[0u16; RESIDUAL_SIZE]; 3];
        for (c, nodes) in inv_nodes.iter_mut().enumerate() {
            for (k, node) in nodes.iter_mut().enumerate() {
                let target_q16 = ((k as u32) << 16) / ((RESIDUAL_SIZE - 1) as u32);
                *node = invert_monotonic_curve_q16(&shaper_q16[c], target_q16);
            }
        }

        for b in 0..RESIDUAL_SIZE {
            for g in 0..RESIDUAL_SIZE {
                for r in 0..RESIDUAL_SIZE {
                    let src_rgb = [inv_nodes[0][r], inv_nodes[1][g], inv_nodes[2][b]];
                    self.residual_10[b][g][r] = tetrahedral_sample_q12_33(lut_33, src_rgb);
                }
            }
        }
    }

    /// Decomposes a `33³` Q12 LUT into 3 × 256-entry 1D shaper curves + a 10×10×10 residual 3D core.
    pub fn solve_from_33(lut_33: &[[u16; 3]]) -> Self {
        let mut out = Self {
            shaper: [[0u16; SHAPER_LEN]; 3],
            residual_10: [[[[0u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE],
        };
        out.solve_from_33_into(lut_33);
        out
    }

    /// Evaluates the hybrid ISP pipeline (`1D shaper -> 10³ residual tetrahedral`).
    #[inline]
    pub fn eval_q12(&self, rgb: [u16; 3]) -> [u16; 3] {
        let shaped = [
            eval_shaper_q12(&self.shaper[0], rgb[0]),
            eval_shaper_q12(&self.shaper[1], rgb[1]),
            eval_shaper_q12(&self.shaper[2], rgb[2]),
        ];
        // Flatten 10×10×10 slice view without copying.
        let flat: &[[u16; 3]] = unsafe {
            core::slice::from_raw_parts(
                self.residual_10.as_ptr() as *const [u16; 3],
                RESIDUAL_SIZE * RESIDUAL_SIZE * RESIDUAL_SIZE,
            )
        };
        tetrahedral_sample_q12(flat, RESIDUAL_SIZE, shaped)
    }

    /// Evaluates an RGB888 buffer in-place using `ModeA_HybridIsp`.
    pub fn apply_rgb8(&self, pixels_rgb: &mut [u8]) {
        for chunk in pixels_rgb.as_chunks_mut::<3>().0 {
            let q = [
                u8_to_q12(chunk[0]),
                u8_to_q12(chunk[1]),
                u8_to_q12(chunk[2]),
            ];
            let out = self.eval_q12(q);
            chunk[0] = q12_to_u8(out[0]);
            chunk[1] = q12_to_u8(out[1]);
            chunk[2] = q12_to_u8(out[2]);
        }
    }

    /// Packs the residual table into the GM1's native 9×9×9 6-bit ISP hardware format (2,188 bytes).
    pub fn pack_gm1_isp_9x9x9(&self, out: &mut [u8; GM1_ISP_9X9X9_BYTES]) {
        let mut idx = 0usize;
        let mut checksum: u8 = 0;
        for b in 0..9 {
            let bq = ((b as u32 * Q12_ONE as u32 + 4) / 8) as u16;
            for g in 0..9 {
                let gq = ((g as u32 * Q12_ONE as u32 + 4) / 8) as u16;
                for r in 0..9 {
                    let rq = ((r as u32 * Q12_ONE as u32 + 4) / 8) as u16;
                    let rgb = self.eval_q12([rq, gq, bq]);
                    for &ch in &rgb {
                        // Quantize Q12 [0..=4096] -> 6-bit [0..=63]
                        let v6 = (((ch as u32) * 63 + 2048) >> 12).min(63) as u8;
                        out[idx] = v6;
                        checksum = checksum.wrapping_add(v6);
                        idx += 1;
                    }
                }
            }
        }
        out[GM1_ISP_9X9X9_BYTES - 1] = checksum;
    }

    /// Fast incremental 10³-only live slider preview: applies opacity, contrast, WB, and
    /// saturation directly onto a cached `HybridIspLut` (`1,000` nodes instead of `35,937`)
    /// with zero inner-loop divisions so rear-dial detents update in `< 0.5 ms` on GM1 hardware.
    pub fn apply_fast_slider_preview(&self, params: &LutParams, out: &mut Self) {
        /// Exact rounded `((i * 4096 + 4) / 9)` Q12 identity grid for `RESIDUAL_SIZE == 10`.
        const ID_10_Q12: [i32; RESIDUAL_SIZE] =
            [0, 455, 910, 1365, 1820, 2276, 2731, 3186, 3641, 4096];

        out.shaper = self.shaper;
        let opacity_q12 = ((params.opacity_pct.min(100) as i32) * 4096 + 50) / 100;
        let inv_opacity_q12 = 4096 - opacity_q12;
        let contrast_q12 = 4096 + (params.contrast as i32 * 33);
        let sat_q12 = 4096 + ((params.saturation as i32 * 4096) / 100);
        let wb_r_q12 = 4096 + (params.wb_temp as i32 * 10) + (params.wb_tint as i32 * 6);
        let wb_g_q12 = 4096 - (params.wb_tint as i32 * 8);
        let wb_b_q12 = 4096 - (params.wb_temp as i32 * 10) + (params.wb_tint as i32 * 6);
        let has_wb = params.wb_temp != 0 || params.wb_tint != 0;

        #[inline(always)]
        fn sat12(v: i32) -> u16 {
            #[cfg(all(target_arch = "arm", target_os = "none"))]
            {
                let o: u32;
                unsafe {
                    core::arch::asm!(
                        "usat {o}, #12, {i}",
                        o = out(reg) o,
                        i = in(reg) v,
                        options(pure, nomem, nostack, preserves_flags),
                    );
                }
                o as u16
            }
            #[cfg(not(all(target_arch = "arm", target_os = "none")))]
            {
                v.clamp(0, Q12_MAX as i32) as u16
            }
        }

        for (b, &id_b) in ID_10_Q12.iter().enumerate() {
            let id_b_inv = id_b * inv_opacity_q12 + 2048;
            for (g, &id_g) in ID_10_Q12.iter().enumerate() {
                let id_g_inv = id_g * inv_opacity_q12 + 2048;
                for (r, &id_r) in ID_10_Q12.iter().enumerate() {
                    let src = self.residual_10[b][g][r];
                    let mut rv = src[0] as i32;
                    let mut gv = src[1] as i32;
                    let mut bv = src[2] as i32;

                    if opacity_q12 != 4096 {
                        rv = (id_r * inv_opacity_q12 + 2048 + rv * opacity_q12) >> 12;
                        gv = (id_g_inv + gv * opacity_q12) >> 12;
                        bv = (id_b_inv + bv * opacity_q12) >> 12;
                    }
                    if has_wb {
                        rv = (rv * wb_r_q12 + 2048) >> 12;
                        gv = (gv * wb_g_q12 + 2048) >> 12;
                        bv = (bv * wb_b_q12 + 2048) >> 12;
                    }
                    if params.contrast != 0 {
                        rv = (((rv - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                        gv = (((gv - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                        bv = (((bv - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                    }
                    if params.saturation != 0 {
                        let luma = (871 * rv + 2929 * gv + 296 * bv) >> 12;
                        rv = luma + (((rv - luma) * sat_q12 + 2048) >> 12);
                        gv = luma + (((gv - luma) * sat_q12 + 2048) >> 12);
                        bv = luma + (((bv - luma) * sat_q12 + 2048) >> 12);
                    }
                    out.residual_10[b][g][r] = [sat12(rv), sat12(gv), sat12(bv)];
                }
            }
        }
    }

    /// Uploads shaper curves and 10³ residual buffer to ISP memory and flushes ARMv7 D-cache
    /// (`DCCMVAC` + `DSB` + `ISB`) to eliminate DMA colored-line artifacts.
    ///
    /// # Safety
    /// `dst_shaper` and `dst_residual` must point to valid DMA-accessible ISP RAM regions.
    pub unsafe fn upload_to_isp<C: CacheControl>(
        &self,
        cache: &C,
        dst_shaper: &mut [[u16; SHAPER_LEN]; 3],
        dst_residual: &mut [[[[u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE],
    ) {
        *dst_shaper = self.shaper;
        *dst_residual = self.residual_10;
        cache.clean_dcache_range(
            dst_shaper.as_ptr() as *const u8,
            core::mem::size_of_val(dst_shaper),
        );
        cache.clean_dcache_range(
            dst_residual.as_ptr() as *const u8,
            core::mem::size_of_val(dst_residual),
        );
    }
}

#[inline]
fn eval_shaper_q12(curve: &[u16; SHAPER_LEN], x: u16) -> u16 {
    let sx = (x.min(Q12_MAX) as u32) * ((SHAPER_LEN - 1) as u32);
    let idx = ((sx >> 12) as usize).min(SHAPER_LEN - 1);
    let next = (idx + 1).min(SHAPER_LEN - 1);
    let frac = sx & 0xFFF;
    let y0 = curve[idx] as u32;
    let y1 = curve[next] as u32;
    ((y0 * (4096 - frac) + y1 * frac + 2048) >> 12).min(Q12_MAX as u32) as u16
}

fn invert_monotonic_curve_q16(curve: &[u32; SHAPER_LEN], target_y: u32) -> u16 {
    let first = curve[0];
    let last = curve[SHAPER_LEN - 1];
    if target_y <= first {
        return 0;
    }
    if target_y >= last {
        return Q12_ONE;
    }
    let mut lo = 0usize;
    let mut hi = SHAPER_LEN - 1;
    while hi - lo > 1 {
        let mid = (lo + hi) >> 1;
        if curve[mid] <= target_y {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let y0 = curve[lo];
    let y1 = curve[hi];
    // The two endpoint checks and each bisection maintain
    // y0 <= target_y < y1, even on plateaus. Hence 0 <= d < den.
    let den = y1 - y0;
    let d = target_y - y0;
    let frac_q12 = if d < (1 << 20) {
        (d << 12) / den
    } else {
        (((d as u64) << 12) / (den as u64)) as u32
    };
    let pos_q12 = ((lo as u32) << 12) + frac_q12;
    ((pos_q12 + 127) / ((SHAPER_LEN - 1) as u32)).min(Q12_ONE as u32) as u16
}

/// Fujifilm-inspired Color Chrome Effect: deepens luminance on hyper-saturated colors (vivid reds,
/// blues, greens) during LUT baking so saturated subjects keep tonal depth instead of clipping flat.
/// Costs `0 ms` post-shot because it bakes directly into the 3D LUT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ColorChromeEffect {
    #[default]
    Off = 0,
    Weak = 1,
    Strong = 2,
}

impl ColorChromeEffect {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Weak,
            2 => Self::Strong,
            _ => Self::Off,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        let idx = (self as i8 + delta).rem_euclid(3) as u8;
        Self::from_u8(idx)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Weak => "WEAK",
            Self::Strong => "STRONG",
        }
    }
}

/// In-camera LUT adjustment parameters (Lumix L10-inspired editor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LutParams {
    /// LUT Opacity / Intensity (`0..=100` in `5%` increments).
    pub opacity_pct: u8,
    /// Contrast (`-100..=100`).
    pub contrast: i8,
    /// Highlights (`-100..=100`).
    pub highlights: i8,
    /// Shadows (`-100..=100`).
    pub shadows: i8,
    /// Saturation (`-100..=100`).
    pub saturation: i8,
    /// Hue Shift in degrees (`-180..=180`).
    pub hue_shift_deg: i16,
    /// White Balance Temperature offset (`-100..=100`, negative = cooler, positive = warmer).
    pub wb_temp: i8,
    /// White Balance Tint offset (`-100..=100`, negative = green, positive = magenta).
    pub wb_tint: i8,
    /// Dual-LUT A/B Blend ratio (`0..=100`, 0 = 100% LUT A, 100 = 100% LUT B).
    pub dual_blend_pct: u8,
    /// Film grain simulation algorithm.
    pub grain_algo: GrainAlgorithm,
    /// Fuji-style film grain strength (`Off`, `Weak`, `Strong`).
    pub grain_strength: GrainStrength,
    /// Fuji-style film grain particle size (`Small`, `Large`).
    pub grain_size: GrainSize,
    /// Analog remjet-free film halation preset (`Off`, `Subtle`, `Cine800T`, `Strong`).
    pub halation: crate::halation::HalationMode,
    /// Fujifilm-inspired Color Chrome Effect (`Off`, `Weak`, `Strong`, 0 ms post-shot).
    pub color_chrome: ColorChromeEffect,
    /// Procedural analog film-door light leak (`Off`, `LeftWarm`, `RightAmber`, `DualEdge`, `Random`).
    pub light_leak: LightLeakMode,
    /// Multi-layer modular circuit-bend / datamosh Glitch Rack.
    pub glitch_rack: crate::glitch::GlitchRack,
    /// Optional HDRnet `int8` spatial Neural Look (isolated removable feature).
    #[cfg(feature = "neural-look")]
    pub neural_look: crate::neural::NeuralLookMode,
    /// 1990s Analog Quartz-Date film back stamp with red-orange emulsion halation.
    pub date_stamp: crate::date_stamp::DateStampMode,
}

impl Default for LutParams {
    fn default() -> Self {
        Self {
            opacity_pct: 100,
            contrast: 0,
            highlights: 0,
            shadows: 0,
            saturation: 0,
            hue_shift_deg: 0,
            wb_temp: 0,
            wb_tint: 0,
            dual_blend_pct: 0,
            grain_algo: GrainAlgorithm::Off,
            grain_strength: GrainStrength::Off,
            grain_size: GrainSize::Small,
            halation: crate::halation::HalationMode::Off,
            color_chrome: ColorChromeEffect::Off,
            light_leak: LightLeakMode::Off,
            glitch_rack: crate::glitch::GlitchRack::default(),
            #[cfg(feature = "neural-look")]
            neural_look: crate::neural::NeuralLookMode::Off,
            date_stamp: crate::date_stamp::DateStampMode::Off,
        }
    }
}

impl LutParams {
    /// Clamps all fields to their valid specification bounds (opacity snapped to 5% steps).
    pub fn clamp(&mut self) {
        self.opacity_pct = ((self.opacity_pct.min(100) + 2) / 5) * 5;
        self.contrast = self.contrast.clamp(-100, 100);
        self.highlights = self.highlights.clamp(-100, 100);
        self.shadows = self.shadows.clamp(-100, 100);
        self.saturation = self.saturation.clamp(-100, 100);
        self.hue_shift_deg = self.hue_shift_deg.clamp(-180, 180);
        self.wb_temp = self.wb_temp.clamp(-100, 100);
        self.wb_tint = self.wb_tint.clamp(-100, 100);
        self.dual_blend_pct = self.dual_blend_pct.min(100);
    }
}

/// Initial R-axis Q12 identity ramp `[0, 128, 256, 384]` for 4-entry NEON `bake_working_lut`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[repr(align(8))]
#[allow(dead_code)]
struct BakeRamp4([u16; 4]);

#[cfg(all(target_arch = "arm", target_os = "none"))]
static BAKE_R_RAMP4: BakeRamp4 = BakeRamp4([0, 128, 256, 384]);

/// ARMv7-A NEON 4-entry (`vld3.16` / `vst3.16`) row baker for `ir = 0..32` of `bake_working_lut`
/// (single LUT + opacity + contrast). Uses only caller-saved `d0..d7`, `q8..q14` (zero `q4..q7`).
/// Overflow-freedom & signed-extension exactness proven in `formal/Gm1Formal/Tetrahedron.lean`
/// (`neon_bake_contrast_no_overflow`).
///
/// # Safety
/// `src` and `dst` must each point to at least 32 valid `[u16; 3]` entries.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn bake_row_32_opacity_contrast_neon(
    src: *const [u16; 3],
    dst: *mut [u16; 3],
    id_gb: u32,
    op_inv: u32,
    contrast_q12: i32,
    ramp_ptr: *const BakeRamp4,
) {
    let blocks: u32 = 8; // 8 * 4 = 32 entries (ir = 0..32)
    core::arch::asm!(
        ".fpu neon",
        "vld1.16 {{d3}}, [{ramp}]",       // d3  = [0, 128, 256, 384]
        "vmov.i16 d4, #512",              // d4  = [512, 512, 512, 512]
        "vmov d7, {id_gb}, {op_inv}",     // d7  = [id_g, id_b, op, inv_op]
        "vdup.16 d5, d7[0]",              // d5  = id_g
        "vdup.16 d6, d7[1]",              // d6  = id_b
        "vmov.i16 d24, #2048",            // d24 = 2048
        "vdup.16 d25, {contrast}",        // d25 = contrast_q12
        "vmov.i16 d26, #0",               // d26 = 0
        "vadd.i16 d27, d24, d24",         // d27 = 4096
        "vmov.i16 d28, #1",
        "vsub.i16 d27, d27, d28",         // d27 = 4095
        "2:",
        "vld3.16 {{d0, d1, d2}}, [{src}]!",
        // Opacity blend: (a * op + id * inv_op + 2048) >> 12
        "vmull.u16 q8, d0, d7[2]",
        "vmlal.u16 q8, d3, d7[3]",
        "vmull.u16 q9, d1, d7[2]",
        "vmlal.u16 q9, d5, d7[3]",
        "vmull.u16 q10, d2, d7[2]",
        "vmlal.u16 q10, d6, d7[3]",
        "vrshr.u32 q8, q8, #12",
        "vrshr.u32 q9, q9, #12",
        "vrshr.u32 q10, q10, #12",
        "vmovn.i32 d0, q8",
        "vmovn.i32 d1, q9",
        "vmovn.i32 d2, q10",
        // Contrast: (((v - 2048) * contrast_q12 + 2048) >> 12) + 2048
        "vsub.i16 d0, d0, d24",
        "vsub.i16 d1, d1, d24",
        "vsub.i16 d2, d2, d24",
        "vmull.s16 q8, d0, d25",
        "vmull.s16 q9, d1, d25",
        "vmull.s16 q10, d2, d25",
        "vrshr.s32 q8, q8, #12",
        "vrshr.s32 q9, q9, #12",
        "vrshr.s32 q10, q10, #12",
        "vmovn.i32 d0, q8",
        "vmovn.i32 d1, q9",
        "vmovn.i32 d2, q10",
        "vadd.i16 d0, d0, d24",
        "vadd.i16 d1, d1, d24",
        "vadd.i16 d2, d2, d24",
        // Clamp [0..4095]
        "vmax.s16 d0, d0, d26",
        "vmax.s16 d1, d1, d26",
        "vmax.s16 d2, d2, d26",
        "vmin.s16 d0, d0, d27",
        "vmin.s16 d1, d1, d27",
        "vmin.s16 d2, d2, d27",
        "vst3.16 {{d0, d1, d2}}, [{dst}]!",
        "vadd.u16 d3, d3, d4",            // id_r += 512
        "subs {rem}, {rem}, #1",
        "bne 2b",
        src = inout(reg) src => _,
        dst = inout(reg) dst => _,
        rem = inout(reg) blocks => _,
        id_gb = in(reg) id_gb,
        op_inv = in(reg) op_inv,
        contrast = in(reg) contrast_q12,
        ramp = in(reg) ramp_ptr,
        options(nostack),
    );
}

/// Applies `LutParams` (Dual-LUT A/B blend, Opacity, WB, Contrast, Highlights/Shadows, Sat, Hue)
/// to produce a baked `33³` Q12 working LUT using pure integer Q12 math (zero soft-float calls in loop).
pub fn bake_working_lut(
    base_a: &[[u16; 3]],
    base_b: Option<&[[u16; 3]]>,
    params: &LutParams,
    out_33: &mut [[u16; 3]],
) {
    debug_assert!(base_a.len() >= WORKING_LUT_ENTRIES);
    debug_assert!(out_33.len() >= WORKING_LUT_ENTRIES);

    let opacity_q12 = ((params.opacity_pct.min(100) as i32) * 4096 + 50) / 100;
    let inv_opacity_q12 = 4096 - opacity_q12;
    let dual_b_q12 = if base_b.is_some() {
        ((params.dual_blend_pct.min(100) as i32) * 4096 + 50) / 100
    } else {
        0
    };
    let inv_dual_b_q12 = 4096 - dual_b_q12;

    // Precompute integer Q12 multipliers once outside the 35,937-entry loop
    let contrast_q12 = 4096 + (params.contrast as i32 * 33); // 0.008 * 4096 ≈ 32.77
    let hi_q12 = (params.highlights as i32 * 16) + ((params.highlights as i32 * 38) >> 7); // 0.004 * 4096 ≈ 16.38
    let sh_q12 = (params.shadows as i32 * 16) + ((params.shadows as i32 * 38) >> 7);
    let sat_q12 = 4096 + ((params.saturation as i32 * 4096) / 100);
    let wb_r_q12 = 4096 + (params.wb_temp as i32 * 10) + (params.wb_tint as i32 * 6);
    let wb_g_q12 = 4096 - (params.wb_tint as i32 * 8);
    let wb_b_q12 = 4096 - (params.wb_temp as i32 * 10) + (params.wb_tint as i32 * 6);

    let has_wb = params.wb_temp != 0 || params.wb_tint != 0;
    let has_contrast = params.contrast != 0;
    let has_hi_sh = params.highlights != 0 || params.shadows != 0;
    let has_sat = params.saturation != 0;
    let has_hue = params.hue_shift_deg != 0;
    let has_chrome = params.color_chrome != ColorChromeEffect::Off;
    let chrome_strength_q12: i32 = match params.color_chrome {
        ColorChromeEffect::Off => 0,
        ColorChromeEffect::Weak => 620, // ~15% max luma deepening at full chroma
        ColorChromeEffect::Strong => 1120, // ~27% max luma deepening at full chroma
    };

    let (m00, m01, m02, m10, m11, m12, m20, m21, m22) = if has_hue {
        let hue_rad = (params.hue_shift_deg as f32) * (core::f32::consts::PI / 180.0);
        let cos_h = cosf(hue_rad);
        let sin_h = sinf(hue_rad);
        let k = (1.0 - cos_h) / 3.0;
        let s = sin_h * 0.577_350_26;
        let to_q = |x: f32| (x * 4096.0) as i32;
        (
            to_q(cos_h + k),
            to_q(k - s),
            to_q(k + s),
            to_q(k + s),
            to_q(cos_h + k),
            to_q(k - s),
            to_q(k - s),
            to_q(k + s),
            to_q(cos_h + k),
        )
    } else {
        (4096, 0, 0, 0, 4096, 0, 0, 0, 4096)
    };

    if base_a.len() < WORKING_LUT_ENTRIES || out_33.len() < WORKING_LUT_ENTRIES {
        return;
    }

    #[inline(always)]
    fn clamp_q12(v: i32) -> u16 {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        {
            let out: u32;
            unsafe {
                core::arch::asm!(
                    "usat {o}, #12, {i}",
                    o = out(reg) out,
                    i = in(reg) v,
                    options(pure, nomem, nostack, preserves_flags),
                );
            }
            out as u16
        }
        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        {
            v.clamp(0, Q12_MAX as i32) as u16
        }
    }

    // Fast branchless path for the most common live-slider adjustment (single LUT + opacity/contrast).
    if base_b.is_none() && !has_wb && !has_hi_sh && !has_sat && !has_hue && !has_chrome {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        {
            let op_inv = (opacity_q12 as u32) | ((inv_opacity_q12 as u32) << 16);
            let ramp_ptr = &BAKE_R_RAMP4 as *const BakeRamp4;
            let src_base = base_a.as_ptr();
            let dst_base = out_33.as_mut_ptr();
            let mut row_off = 0usize;
            for ib in 0..WORKING_LUT_SIZE {
                let id_b = (ib as i32) << 7;
                let id_b_inv = id_b * inv_opacity_q12 + 2048;
                for ig in 0..WORKING_LUT_SIZE {
                    let id_g = (ig as i32) << 7;
                    let id_gb = (id_g as u32) | ((id_b as u32) << 16);
                    // SAFETY: `row_off + 32 < WORKING_LUT_ENTRIES <= base_a.len(), out_33.len()`.
                    unsafe {
                        bake_row_32_opacity_contrast_neon(
                            src_base.add(row_off),
                            dst_base.add(row_off),
                            id_gb,
                            op_inv,
                            contrast_q12,
                            ramp_ptr,
                        );
                        // Scalar tail for ir = 32 (id_r = 4096)
                        let idx = row_off + 32;
                        let a = *src_base.add(idx);
                        let mut r =
                            (4096 * inv_opacity_q12 + 2048 + (a[0] as i32) * opacity_q12) >> 12;
                        let mut g =
                            (id_g * inv_opacity_q12 + 2048 + (a[1] as i32) * opacity_q12) >> 12;
                        let mut b = (id_b_inv + (a[2] as i32) * opacity_q12) >> 12;
                        if has_contrast {
                            r = (((r - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                            g = (((g - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                            b = (((b - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                        }
                        *dst_base.add(idx) = [clamp_q12(r), clamp_q12(g), clamp_q12(b)];
                    }
                    row_off += WORKING_LUT_SIZE;
                }
            }
            return;
        }

        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        {
            let mut idx = 0usize;
            for ib in 0..WORKING_LUT_SIZE {
                let id_b_inv = ((ib as i32) << 7) * inv_opacity_q12 + 2048;
                for ig in 0..WORKING_LUT_SIZE {
                    let id_g_inv = ((ig as i32) << 7) * inv_opacity_q12 + 2048;
                    for ir in 0..WORKING_LUT_SIZE {
                        // SAFETY: `idx < WORKING_LUT_ENTRIES <= base_a.len(), out_33.len()`.
                        let a = unsafe { *base_a.get_unchecked(idx) };
                        let mut r = a[0] as i32;
                        let mut g = a[1] as i32;
                        let mut b = a[2] as i32;
                        if opacity_q12 != 4096 {
                            let id_r_inv = ((ir as i32) << 7) * inv_opacity_q12 + 2048;
                            r = (id_r_inv + r * opacity_q12) >> 12;
                            g = (id_g_inv + g * opacity_q12) >> 12;
                            b = (id_b_inv + b * opacity_q12) >> 12;
                        }
                        if has_contrast {
                            r = (((r - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                            g = (((g - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                            b = (((b - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                        }
                        unsafe {
                            *out_33.get_unchecked_mut(idx) =
                                [clamp_q12(r), clamp_q12(g), clamp_q12(b)];
                        }
                        idx += 1;
                    }
                }
            }
            return;
        }
    }

    let mut idx = 0usize;
    for ib in 0..WORKING_LUT_SIZE {
        let id_b = (ib as i32) << 7; // ib * 4096 / 32 = ib * 128
        for ig in 0..WORKING_LUT_SIZE {
            let id_g = (ig as i32) << 7;
            for ir in 0..WORKING_LUT_SIZE {
                let id_r = (ir as i32) << 7;

                // SAFETY: `idx < WORKING_LUT_ENTRIES <= base_a.len()`.
                let a = unsafe { *base_a.get_unchecked(idx) };
                let mut r = a[0] as i32;
                let mut g = a[1] as i32;
                let mut b = a[2] as i32;

                if let Some(bb) = base_b {
                    if dual_b_q12 > 0 {
                        let bv = unsafe { *bb.get_unchecked(idx) };
                        r = (r * inv_dual_b_q12 + bv[0] as i32 * dual_b_q12 + 2048) >> 12;
                        g = (g * inv_dual_b_q12 + bv[1] as i32 * dual_b_q12 + 2048) >> 12;
                        b = (b * inv_dual_b_q12 + bv[2] as i32 * dual_b_q12 + 2048) >> 12;
                    }
                }

                // Opacity blend against identity
                if opacity_q12 != 4096 {
                    r = (id_r * inv_opacity_q12 + r * opacity_q12 + 2048) >> 12;
                    g = (id_g * inv_opacity_q12 + g * opacity_q12 + 2048) >> 12;
                    b = (id_b * inv_opacity_q12 + b * opacity_q12 + 2048) >> 12;
                }

                // White balance temp/tint
                if has_wb {
                    r = (r * wb_r_q12 + 2048) >> 12;
                    g = (g * wb_g_q12 + 2048) >> 12;
                    b = (b * wb_b_q12 + 2048) >> 12;
                }

                // Contrast around midpoint 2048 (0.5 in Q12)
                if has_contrast {
                    r = (((r - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                    g = (((g - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                    b = (((b - 2048) * contrast_q12 + 2048) >> 12) + 2048;
                }

                // Highlights / Shadows smooth tone curves
                if has_hi_sh {
                    let luma = ((871 * r + 2929 * g + 296 * b) >> 12).clamp(0, 4096);
                    let hi_mask = (luma * luma) >> 12;
                    let inv_l = 4096 - luma;
                    let sh_mask = (inv_l * inv_l) >> 12;
                    let delta = (hi_q12 * hi_mask + sh_q12 * sh_mask) >> 12;
                    r += delta;
                    g += delta;
                    b += delta;
                }

                // Saturation
                if has_sat {
                    let luma = (871 * r + 2929 * g + 296 * b) >> 12;
                    r = luma + (((r - luma) * sat_q12 + 2048) >> 12);
                    g = luma + (((g - luma) * sat_q12 + 2048) >> 12);
                    b = luma + (((b - luma) * sat_q12 + 2048) >> 12);
                }

                // Hue rotation around (1,1,1) luminance axis
                if has_hue {
                    let nr = (r * m00 + g * m01 + b * m02 + 2048) >> 12;
                    let ng = (r * m10 + g * m11 + b * m12 + 2048) >> 12;
                    let nb = (r * m20 + g * m21 + b * m22 + 2048) >> 12;
                    r = nr;
                    g = ng;
                    b = nb;
                }

                // Color Chrome Effect: deepen luminance proportionally to chroma squared
                // so hyper-saturated reds/greens/blues keep rich tonal texture (0 ms post-shot).
                if has_chrome {
                    let cr = r.clamp(0, 4096);
                    let cg = g.clamp(0, 4096);
                    let cb = b.clamp(0, 4096);
                    let cmax = cr.max(cg).max(cb);
                    let cmin = cr.min(cg).min(cb);
                    let chroma = cmax - cmin; // 0..=4096
                    if chroma > 512 {
                        let chroma_sq = (chroma * chroma) >> 12; // 0..=4096
                        let gain = 4096 - ((chroma_sq * chrome_strength_q12) >> 12);
                        r = (r * gain + 2048) >> 12;
                        g = (g * gain + 2048) >> 12;
                        b = (b * gain + 2048) >> 12;
                    }
                }

                // SAFETY: `idx < WORKING_LUT_ENTRIES <= out_33.len()`.
                unsafe {
                    *out_33.get_unchecked_mut(idx) = [clamp_q12(r), clamp_q12(g), clamp_q12(b)];
                }
                idx += 1;
            }
        }
    }
}

/// Applies the shared allocation-free camera grade stages to a 33³ working LUT:
/// LUT parameters -> Analog Lab develop -> print chemistry -> darkroom -> camera profile.
/// Firmware and simulator both call this so equivalent inputs produce identical entries.
pub fn bake_grade_33(
    base_a: &[[u16; 3]],
    base_b: Option<&[[u16; 3]]>,
    params: &LutParams,
    lab: &crate::lab::Lab,
    studio: &[u8; 180],
    out_33: &mut [[u16; 3]],
) {
    if base_a.len() < WORKING_LUT_ENTRIES || out_33.len() < WORKING_LUT_ENTRIES {
        return;
    }
    let out = &mut out_33[..WORKING_LUT_ENTRIES];
    bake_working_lut(base_a, base_b, params, out);
    lab.develop(out);
    crate::chemistry::print(studio, out);
    crate::darkroom::bake(studio, out);
    let profile = studio[150];
    if profile != 0 {
        for p in out.iter_mut() {
            *p = crate::shooting::grade(*p, profile);
        }
    }
}

/// Solves the shared `ModeA_HybridIsp` fit into an existing buffer and returns its metrics.
pub fn fit_hybrid_isp_into(working_33: &[[u16; 3]], hybrid: &mut HybridIspLut) -> LutFitMetrics {
    hybrid.solve_from_33_into(working_33);
    hybrid.measure_fit_error_vs_33(working_33)
}

/// Converts a measured warm ARM instruction slope (instructions per pixel) to a rough
/// 16 MP still latency using the same 220 MIPS assumption as `estimate_shot_latency_ms`.
pub const fn measured_ipp_to_still_ms(ipp: u32) -> u32 {
    (ipp as u64 * 15_833_216).div_ceil(220_000) as u32
}

/// High-level LUT execution controller supporting `ModeA`, `ModeB`, and `ModeC_DualPipeline`.
/// Off-lattice fit error metrics comparing `ModeA_HybridIsp` (`1D + 10³`) against the exact
/// `33³` working LUT across a deterministic `9³ = 729`-point probe grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LutFitMetrics {
    /// Mean 8-bit channel error multiplied by 100 (e.g. `55` = `0.55 LSB`).
    pub mean_err_lsb_x100: u16,
    /// Worst-case 8-bit channel error across all 729 off-lattice probes (`0..=255`).
    pub max_err_lsb: u8,
    /// `true` when `ModeA` exceeds smooth-LUT tolerance (e.g. selective-hue Aerochrome LUT)
    /// and `AutoHybrid` should automatically promote still capture to `ModeB17_L1Cache`.
    pub recommend_l1_17: bool,
}

impl HybridIspLut {
    /// Measures `ModeA_HybridIsp` (`1D + 10³`) fit error against `working_33` across `9³ = 729`
    /// off-lattice midpoints (`< 0.3 ms` on Cortex-A9). Smooth film recipes pass with
    /// `recommend_l1_17 == false` (`0 ms` ISP capture); selective-hue LUTs like Aerochrome spike
    /// above threshold and auto-promote to `17³` L1-cache software capture.
    pub fn measure_fit_error_vs_33(&self, working_33: &[[u16; 3]]) -> LutFitMetrics {
        if working_33.len() < WORKING_LUT_ENTRIES {
            return LutFitMetrics::default();
        }
        // 9 probe indices in 0..=32 deliberately chosen off the 10³ knot grid (including mid-gray 16)
        const PROBES: [usize; 9] = [2, 6, 10, 14, 16, 18, 22, 26, 30];
        let mut sum_err: u32 = 0;
        let mut max_err: u8 = 0;
        for &ib in &PROBES {
            let bq = (ib << 7) as u16;
            for &ig in &PROBES {
                let gq = (ig << 7) as u16;
                for &ir in &PROBES {
                    let rq = (ir << 7) as u16;
                    let ref_q = working_33[(ib * WORKING_LUT_SIZE + ig) * WORKING_LUT_SIZE + ir];
                    let hyb_q = self.eval_q12([rq, gq, bq]);
                    for c in 0..3 {
                        let d = q12_to_u8(ref_q[c]).abs_diff(q12_to_u8(hyb_q[c]));
                        sum_err += d as u32;
                        if d > max_err {
                            max_err = d;
                        }
                    }
                }
            }
        }
        // 729 * 3 = 2187 channel samples
        let mean_x100 = ((sum_err * 100 + 1093) / 2187).min(u16::MAX as u32) as u16;
        let recommend_l1_17 = max_err > 14 || mean_x100 > 200;
        LutFitMetrics {
            mean_err_lsb_x100: mean_x100,
            max_err_lsb: max_err,
            recommend_l1_17,
        }
    }
}

/// Downsamples a `33³` Q12 working LUT into an L1-cache-resident `17³` LUT (`29,478 B`, fitting
/// completely inside the Cortex-A9's `32 KiB` L1 D-cache) via exact `2×` lattice stride.
pub fn downsample_33_to_17(lut_33: &[[u16; 3]], out_17: &mut [[u16; 3]]) {
    if lut_33.len() < WORKING_LUT_ENTRIES || out_17.len() < L1_LUT_ENTRIES {
        return;
    }
    let mut dst = 0usize;
    for b in 0..L1_LUT_SIZE {
        let b33 = (b * 2) * WORKING_LUT_SIZE * WORKING_LUT_SIZE;
        for g in 0..L1_LUT_SIZE {
            let bg33 = b33 + (g * 2) * WORKING_LUT_SIZE;
            for r in 0..L1_LUT_SIZE {
                // SAFETY: `b, g, r < 17 => 2*b, 2*g, 2*r <= 32 < 33` and `dst < 4913`.
                unsafe {
                    *out_17.get_unchecked_mut(dst) = *lut_33.get_unchecked(bg33 + r * 2);
                }
                dst += 1;
            }
        }
    }
}

/// The general sampler handles upper faces, including exact white.
pub fn tetrahedral_sample_q12_17(data: &[[u16; 3]], rgb: [u16; 3]) -> [u16; 3] {
    tetrahedral_sample_q12(data, L1_LUT_SIZE, rgb)
}

/// Each 17³ cell spans 256 Q12 values. Dividing all four weights and the
/// rounding bias by 16 is exact because every original weight is a multiple of 16.
#[inline(always)]
fn tetrahedral_sample_q12_17_interior(data: &[[u16; 3]], [r, g, b]: [u16; 3]) -> [u16; 3] {
    let ri = r as u32;
    let gi = g as u32;
    let bi = b as u32;
    let rx = (ri >> 8) as usize;
    let ry = (gi >> 8) as usize;
    let rz = (bi >> 8) as usize;
    let xf = (ri & 255) as i32;
    let yf = (gi & 255) as i32;
    let zf = (bi & 255) as i32;
    let base = (rz * 17 + ry) * 17 + rx;
    let (_, ia, ib, xa, ya, za) = select_cell::<17>(base, xf, yf, zf);
    let wa = 256 - xa;
    let wb = xa - ya;
    let wc = ya - za;
    let p = data[base];
    let q = data[base + ia];
    let t = data[base + ib];
    let u = data[base + 307];
    let s0 = wa * p[0] as i32 + wb * q[0] as i32 + wc * t[0] as i32 + za * u[0] as i32;
    let s1 = wa * p[1] as i32 + wb * q[1] as i32 + wc * t[1] as i32 + za * u[1] as i32;
    let s2 = wa * p[2] as i32 + wb * q[2] as i32 + wc * t[2] as i32 + za * u[2] as i32;
    [
        ((s0 + 128) >> 8) as u16,
        ((s1 + 128) >> 8) as u16,
        ((s2 + 128) >> 8) as u16,
    ]
}

/// Applies an L1-cache-resident `17³` Q12 LUT in-place to a YUYV buffer (`ModeB17_L1Cache`).
pub fn apply_mode_b17_yuyv(lut_17: &[[u16; 3]], yuyv: &mut [u8]) {
    if lut_17.len() < L1_LUT_ENTRIES {
        return;
    }
    for chunk in yuyv.as_chunks_mut::<4>().0 {
        let u = chunk[1] as i32 - 128;
        let v = chunk[3] as i32 - 128;
        let rv = (359 * v + 128) >> 8;
        let guv = (88 * u + 183 * v + 128) >> 8;
        let bu = (454 * u + 128) >> 8;

        let y0 = chunk[0] as i32;
        let p0r = ((y0 + rv).clamp(0, 255) as u32) << 4;
        let p0g = ((y0 - guv).clamp(0, 255) as u32) << 4;
        let p0b = ((y0 + bu).clamp(0, 255) as u32) << 4;

        let y1 = chunk[2] as i32;
        let p1r = ((y1 + rv).clamp(0, 255) as u32) << 4;
        let p1g = ((y1 - guv).clamp(0, 255) as u32) << 4;
        let p1b = ((y1 + bu).clamp(0, 255) as u32) << 4;

        let q0 = tetrahedral_sample_q12_17_interior(lut_17, [p0r as u16, p0g as u16, p0b as u16]);
        let q1 = tetrahedral_sample_q12_17_interior(lut_17, [p1r as u16, p1g as u16, p1b as u16]);
        let o0 = rgb_q12_to_yuv8(q0);
        let o1 = rgb_q12_to_yuv8(q1);

        chunk[0] = o0[0];
        chunk[1] = (((o0[1] as u32) + (o1[1] as u32) + 1) >> 1) as u8;
        chunk[2] = o1[0];
        chunk[3] = (((o0[2] as u32) + (o1[2] as u32) + 1) >> 1) as u8;
    }
}

/// Estimates expected 16 MP post-shot processing latency (milliseconds) on DMC-GM1 hardware,
/// Rounded warm shutter costs from tools/recipe_bench.py --full, at an assumed
/// 220 MIPS. Uses organic grain for the luma family and Cine800T for scatter.
/// Leak, glitch and neural costs remain provisional. Excludes JPEG and SD I/O.
pub const fn estimate_shot_latency_ms(resolved_mode: LutEngineMode, params: &LutParams) -> u16 {
    let lut_ms: u16 = match resolved_mode {
        LutEngineMode::ModeA_HybridIsp => 0,
        LutEngineMode::ModeB17_L1Cache => 11160,
        LutEngineMode::ModeB_SoftwareNeon | LutEngineMode::ModeC_DualPipeline => 6560,
        LutEngineMode::AutoHybrid => 0,
    };
    let grain_ms: u16 = match (params.grain_algo, params.grain_strength) {
        (GrainAlgorithm::Off, _) | (_, GrainStrength::Off) => 0,
        (
            GrainAlgorithm::FastHashLuma
            | GrainAlgorithm::OrganicHalide
            | GrainAlgorithm::BlueNoiseDither
            | GrainAlgorithm::TabularTGrain
            | GrainAlgorithm::PrintScanGrain
            | GrainAlgorithm::FujiXTrans
            | GrainAlgorithm::AnisoGabor,
            _,
        ) => 260,
        (GrainAlgorithm::HalideCoprime | GrainAlgorithm::PoissonBoolean, _) => 300,
        (GrainAlgorithm::ColorDyeCloud | GrainAlgorithm::TripackCmy, _) => 640,
    };
    let halation_ms: u16 = match params.halation {
        HalationMode::Off => 0,
        _ => 6550,
    };
    let leak_ms: u16 = match params.light_leak {
        LightLeakMode::Off => 0,
        _ => 40,
    };
    let mut glitch_ms: u16 = 0;
    let mask = params.glitch_rack.enabled_mask & crate::glitch::GlitchRack::MASK_ALL;
    if (mask & GlitchLayer::PixelSort.bit()) != 0 {
        glitch_ms += 950;
    }
    let other_glitch = (mask & !GlitchLayer::PixelSort.bit()).count_ones() as u16;
    glitch_ms += other_glitch * 75;
    #[cfg(feature = "neural-look")]
    let neural_ms: u16 = match params.neural_look {
        crate::neural::NeuralLookMode::Off => 0,
        _ => 260,
    };
    #[cfg(not(feature = "neural-look"))]
    let neural_ms: u16 = 0;
    lut_ms + grain_ms + halation_ms + leak_ms + glitch_ms + neural_ms
}

pub struct LutPipeline {
    pub mode: LutEngineMode,
    pub hybrid: HybridIspLut,
    pub fit: LutFitMetrics,
}

impl LutPipeline {
    pub fn from_working_33(mode: LutEngineMode, working_33: &[[u16; 3]]) -> Self {
        let mut hybrid = HybridIspLut::identity();
        let fit = fit_hybrid_isp_into(working_33, &mut hybrid);
        Self { mode, hybrid, fit }
    }

    /// Resolves `AutoHybrid` to the concrete capture engine (`ModeA_HybridIsp` or `ModeB17_L1Cache`).
    pub const fn resolved_mode(&self) -> LutEngineMode {
        match self.mode {
            LutEngineMode::AutoHybrid => {
                if self.fit.recommend_l1_17 {
                    LutEngineMode::ModeB17_L1Cache
                } else {
                    LutEngineMode::ModeA_HybridIsp
                }
            }
            other => other,
        }
    }

    /// Processes a live-view preview RGB888 buffer using `ModeA_HybridIsp`.
    ///
    /// Software `ModeB` (`17³`/`33³`) is capture-only; live preview never runs it so the
    /// hardware-ISP hybrid path remains the 60 fps preview engine for every slot mode.
    pub fn process_live_preview_rgb8(&self, _working_33: &[[u16; 3]], pixels_rgb: &mut [u8]) {
        self.hybrid.apply_rgb8(pixels_rgb);
    }

    /// Processes a pre-JPEG still-capture YUYV buffer according to `self.resolved_mode()`.
    pub fn process_still_capture_yuyv(&self, working_33: &[[u16; 3]], yuyv: &mut [u8]) {
        match self.resolved_mode() {
            LutEngineMode::ModeA_HybridIsp | LutEngineMode::AutoHybrid => {
                for chunk in yuyv.as_chunks_mut::<4>().0 {
                    let y0 = chunk[0];
                    let u = chunk[1];
                    let y1 = chunk[2];
                    let v = chunk[3];
                    let o0 = rgb_q12_to_yuv8(self.hybrid.eval_q12(yuv8_to_rgb_q12(y0, u, v)));
                    let o1 = rgb_q12_to_yuv8(self.hybrid.eval_q12(yuv8_to_rgb_q12(y1, u, v)));
                    chunk[0] = o0[0];
                    chunk[1] = ((o0[1] as u16 + o1[1] as u16 + 1) >> 1) as u8;
                    chunk[2] = o1[0];
                    chunk[3] = ((o0[2] as u16 + o1[2] as u16 + 1) >> 1) as u8;
                }
            }
            LutEngineMode::ModeB17_L1Cache => {
                let mut lut_17 = [[0u16; 3]; L1_LUT_ENTRIES];
                downsample_33_to_17(working_33, &mut lut_17);
                apply_mode_b17_yuyv(&lut_17, yuyv);
            }
            LutEngineMode::ModeB_SoftwareNeon | LutEngineMode::ModeC_DualPipeline => {
                apply_mode_b_yuyv(working_33, yuyv);
            }
        }
    }
}

/// Generates a synthetic filmic S-curve + subtle warm/teal split-tone `33³` LUT for tests & simulator demos.
pub fn generate_filmic_demo_lut_33(out: &mut [[u16; 3]]) {
    for ib in 0..WORKING_LUT_SIZE {
        let bf = ib as f32 / 32.0;
        for ig in 0..WORKING_LUT_SIZE {
            let gf = ig as f32 / 32.0;
            for ir in 0..WORKING_LUT_SIZE {
                let rf = ir as f32 / 32.0;
                // Filmic S-curve (gamma/lift/shoulder) + gentle warm highlights / cool shadows
                let curve = |x: f32| -> f32 {
                    let s = x * x * (3.0 - 2.0 * x);
                    (0.65 * x + 0.35 * s).clamp(0.0, 1.0)
                };
                let mut r = powf(curve(rf), 0.96);
                let mut g = curve(gf);
                let mut b = powf(curve(bf), 1.04);

                let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                // Warm highlights, subtle teal shadows
                r = (r + 0.025 * luma - 0.015 * (1.0 - luma)).clamp(0.0, 1.0);
                g = (g + 0.008 * luma).clamp(0.0, 1.0);
                b = (b - 0.020 * luma + 0.025 * (1.0 - luma)).clamp(0.0, 1.0);

                let idx = (ib * WORKING_LUT_SIZE + ig) * WORKING_LUT_SIZE + ir;
                out[idx] = [
                    ((r * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32) as u16,
                    ((g * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32) as u16,
                    ((b * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32) as u16,
                ];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    mod fidelity;
    #[cfg(not(miri))]
    mod packed;
    extern crate std;
    use std::string::String;
    use std::vec;

    use super::*;

    #[test]
    fn inverse_shaper_uses_last_plateau_sample_and_wide_interpolation() {
        let curve = core::array::from_fn(|i| ((i as u32 / 4) + 1) << 22);
        let last = curve[SHAPER_LEN - 1];
        assert_eq!(invert_monotonic_curve_q16(&curve, curve[0]), 0);
        assert_eq!(invert_monotonic_curve_q16(&curve, last), Q12_ONE);
        for target in [curve[0] + 1, curve[4], curve[4] + (1 << 20), last - 1] {
            let lo = curve.iter().rposition(|&v| v <= target).unwrap();
            let fraction =
                u64::from(target - curve[lo]) * 4096 / u64::from(curve[lo + 1] - curve[lo]);
            let expected = (lo as u64 * 4096 + fraction + 127) / (SHAPER_LEN as u64 - 1);
            assert_eq!(invert_monotonic_curve_q16(&curve, target), expected as u16);
        }
    }
    use crate::{parse_cube_into_33, Lut3DQ12, LutArena, LutError, MAX_LUT_ARENA_BYTES};

    /// 24 standard Macbeth ColorChecker sRGB patches (0..=255).
    const MACBETH_24_SRGB: [[u8; 3]; 24] = [
        [115, 82, 68],   // Dark Skin
        [194, 150, 130], // Light Skin
        [98, 122, 157],  // Blue Sky
        [87, 108, 67],   // Foliage
        [133, 128, 177], // Blue Flower
        [103, 189, 170], // Bluish Green
        [214, 126, 44],  // Orange
        [80, 91, 166],   // Purplish Blue
        [193, 90, 99],   // Moderate Red
        [94, 60, 108],   // Purple
        [157, 188, 64],  // Yellow Green
        [224, 163, 46],  // Orange Yellow
        [56, 61, 150],   // Blue
        [70, 148, 73],   // Green
        [175, 54, 60],   // Red
        [231, 199, 31],  // Yellow
        [187, 86, 149],  // Magenta
        [8, 133, 161],   // Cyan
        [243, 243, 242], // White 9.5
        [200, 200, 200], // Neutral 8
        [160, 160, 160], // Neutral 6.5
        [122, 122, 121], // Neutral 5
        [85, 85, 85],    // Neutral 3.5
        [52, 52, 52],    // Black 2
    ];

    /// Reference `f64` tetrahedral 3D LUT interpolation.
    fn tetrahedral_sample_f64(data: &[[u16; 3]], size: usize, rgb: [f64; 3]) -> [f64; 3] {
        let max_i = (size - 1) as f64;
        let sx = rgb[0].clamp(0.0, 1.0) * max_i;
        let sy = rgb[1].clamp(0.0, 1.0) * max_i;
        let sz = rgb[2].clamp(0.0, 1.0) * max_i;

        let r0 = (sx.floor() as usize).min(size - 1);
        let g0 = (sy.floor() as usize).min(size - 1);
        let b0 = (sz.floor() as usize).min(size - 1);
        let r1 = (r0 + 1).min(size - 1);
        let g1 = (g0 + 1).min(size - 1);
        let b1 = (b0 + 1).min(size - 1);

        let fr = sx - r0 as f64;
        let fg = sy - g0 as f64;
        let fb = sz - b0 as f64;

        let get = |r: usize, g: usize, b: usize| -> [f64; 3] {
            let v = data[(b * size + g) * size + r];
            [
                v[0] as f64 / Q12_ONE as f64,
                v[1] as f64 / Q12_ONE as f64,
                v[2] as f64 / Q12_ONE as f64,
            ]
        };

        let c000 = get(r0, g0, b0);
        let c111 = get(r1, g1, b1);

        let (v1, v2, w1, w2, w3) = if fr >= fg {
            if fg >= fb {
                (get(r1, g0, b0), get(r1, g1, b0), fr - fg, fg - fb, fb)
            } else if fr >= fb {
                (get(r1, g0, b0), get(r1, g0, b1), fr - fb, fb - fg, fg)
            } else {
                (get(r0, g0, b1), get(r1, g0, b1), fb - fr, fr - fg, fg)
            }
        } else if fb > fg {
            (get(r0, g0, b1), get(r0, g1, b1), fb - fg, fg - fr, fr)
        } else if fb > fr {
            (get(r0, g1, b0), get(r0, g1, b1), fg - fb, fb - fr, fr)
        } else {
            (get(r0, g1, b0), get(r1, g1, b0), fg - fr, fr - fb, fb)
        };
        let w0 = 1.0 - w1 - w2 - w3;
        [
            w0 * c000[0] + w1 * v1[0] + w2 * v2[0] + w3 * c111[0],
            w0 * c000[1] + w1 * v1[1] + w2 * v2[1] + w3 * c111[1],
            w0 * c000[2] + w1 * v1[2] + w2 * v2[2] + w3 * c111[2],
        ]
    }

    fn srgb_to_lab(rgb: [f64; 3]) -> [f64; 3] {
        let lin = |c: f64| -> f64 {
            let c = c.clamp(0.0, 1.0);
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let r = lin(rgb[0]);
        let g = lin(rgb[1]);
        let b = lin(rgb[2]);

        // sRGB D65 -> XYZ
        let x = (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047;
        let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
        let z = (0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883;

        let f = |t: f64| -> f64 {
            if t > 0.008856 {
                t.cbrt()
            } else {
                7.787 * t + 16.0 / 116.0
            }
        };
        let fx = f(x);
        let fy = f(y);
        let fz = f(z);
        [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
    }

    /// Standard CIEDE2000 (ΔE00) color difference formula.
    fn delta_e_2000(lab1: [f64; 3], lab2: [f64; 3]) -> f64 {
        let (l1, a1, b1) = (lab1[0], lab1[1], lab1[2]);
        let (l2, a2, b2) = (lab2[0], lab2[1], lab2[2]);

        let c1 = (a1 * a1 + b1 * b1).sqrt();
        let c2 = (a2 * a2 + b2 * b2).sqrt();
        let c_bar = 0.5 * (c1 + c2);
        let c_bar7 = c_bar.powi(7);
        let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + 25.0_f64.powi(7))).sqrt());

        let a1p = (1.0 + g) * a1;
        let a2p = (1.0 + g) * a2;
        let c1p = (a1p * a1p + b1 * b1).sqrt();
        let c2p = (a2p * a2p + b2 * b2).sqrt();

        let hp = |b: f64, ap: f64| -> f64 {
            if b == 0.0 && ap == 0.0 {
                0.0
            } else {
                let deg = b.atan2(ap).to_degrees();
                if deg < 0.0 {
                    deg + 360.0
                } else {
                    deg
                }
            }
        };
        let h1p = hp(b1, a1p);
        let h2p = hp(b2, a2p);

        let dlp = l2 - l1;
        let dcp = c2p - c1p;
        let dhp = if c1p * c2p == 0.0 {
            0.0
        } else if (h2p - h1p).abs() <= 180.0 {
            h2p - h1p
        } else if h2p - h1p > 180.0 {
            h2p - h1p - 360.0
        } else {
            h2p - h1p + 360.0
        };
        let d_big_hp = 2.0 * (c1p * c2p).sqrt() * (dhp * 0.5).to_radians().sin();

        let l_bar_p = 0.5 * (l1 + l2);
        let c_bar_p = 0.5 * (c1p + c2p);
        let h_bar_p = if c1p * c2p == 0.0 {
            h1p + h2p
        } else if (h1p - h2p).abs() <= 180.0 {
            0.5 * (h1p + h2p)
        } else if h1p + h2p < 360.0 {
            0.5 * (h1p + h2p + 360.0)
        } else {
            0.5 * (h1p + h2p - 360.0)
        };

        let t = 1.0 - 0.17 * (h_bar_p - 30.0).to_radians().cos()
            + 0.24 * (2.0 * h_bar_p).to_radians().cos()
            + 0.32 * (3.0 * h_bar_p + 6.0).to_radians().cos()
            - 0.20 * (4.0 * h_bar_p - 63.0).to_radians().cos();

        let d_theta = 30.0 * (-(((h_bar_p - 275.0) / 25.0).powi(2))).exp();
        let c_bar_p7 = c_bar_p.powi(7);
        let r_c = 2.0 * (c_bar_p7 / (c_bar_p7 + 25.0_f64.powi(7))).sqrt();
        let l50 = (l_bar_p - 50.0).powi(2);
        let s_l = 1.0 + (0.015 * l50) / (20.0 + l50).sqrt();
        let s_c = 1.0 + 0.045 * c_bar_p;
        let s_h = 1.0 + 0.015 * c_bar_p * t;
        let r_t = -(2.0 * d_theta).to_radians().sin() * r_c;

        let term_l = dlp / s_l;
        let term_c = dcp / s_c;
        let term_h = d_big_hp / s_h;
        (term_l * term_l + term_c * term_c + term_h * term_h + r_t * term_c * term_h).sqrt()
    }

    #[test]
    fn white_endpoint_and_pair_tail() {
        let lut = vec![[Q12_ONE; 3]; WORKING_LUT_ENTRIES];
        for n in 0..=11 {
            let mut buf = [77u8; 14];
            apply_mode_b_yuyv(&lut, &mut buf[1..1 + n]);
            assert_eq!(buf[0], 77);
            for p in buf[1..1 + n].as_chunks::<4>().0 {
                assert_eq!(p, &[255, 128, 255, 128]);
            }
            assert!(buf[1 + n / 4 * 4..].iter().all(|&b| b == 77));
        }
    }

    #[test]
    fn test_arena_zero_alloc_budget() {
        let mut backing = vec![0u8; MAX_LUT_ARENA_BYTES];
        let mut arena = LutArena::new(&mut backing);
        let _a = arena.alloc_rgb_q12(WORKING_LUT_ENTRIES).unwrap();
        let _b = arena.alloc_rgb_q12(WORKING_LUT_ENTRIES).unwrap();
        let _c = arena.alloc_rgb_q12(WORKING_LUT_ENTRIES).unwrap();
        let _d = arena.alloc_rgb_q12(WORKING_LUT_ENTRIES).unwrap();
        assert!(arena.used_bytes() <= MAX_LUT_ARENA_BYTES);
        assert_eq!(
            arena.alloc_rgb_q12(WORKING_LUT_ENTRIES).unwrap_err(),
            LutError::ArenaExhausted
        );
        assert!(arena.remaining_bytes() < WORKING_LUT_ENTRIES * 6);
        arena.reset();
        assert_eq!(arena.used_bytes(), 0);
        assert_eq!(arena.remaining_bytes(), MAX_LUT_ARENA_BYTES);
        // Exercise non-33 identity LUT + BufferTooSmall error path
        let mut small = [[0u16; 3]; 8];
        assert_eq!(
            Lut3DQ12::init_identity(17, &mut small).unwrap_err(),
            LutError::BufferTooSmall
        );
        let id2 = Lut3DQ12::init_identity(2, &mut small).unwrap();
        assert_eq!(id2.get(1, 1, 1), [Q12_ONE, Q12_ONE, Q12_ONE]);
        // Exercise Profile v2 Anneal-verified pointer load under host & Miri tests.
        let word: u32 = 0x5354_4F31; // "STO1"
        assert_eq!(
            unsafe { crate::verified_ptr_kernels::load_lut_word_u32(&word as *const u32) },
            0x5354_4F31
        );
    }

    #[test]
    fn test_arena_alloc_odd_alignment_overflow_and_disjoint_miri() {
        // Test both even and odd base alignments, zero-count, overflow, and disjointness.
        for start_offset in [0usize, 1usize] {
            let mut backing = [0xAAu8; 64];
            let sub = &mut backing[start_offset..];
            let base_addr = sub.as_ptr() as usize;
            let mut arena = LutArena::new(sub);

            // Zero-count allocation must succeed with valid 2-byte aligned pointer.
            let z = arena.alloc_rgb_q12(0).unwrap();
            assert_eq!(z.len(), 0);
            assert_eq!((z.as_ptr() as usize) % core::mem::align_of::<[u16; 3]>(), 0);

            // Overflowing count must fail cleanly without advancing cursor.
            let used_before = arena.used_bytes();
            assert_eq!(
                arena.alloc_rgb_q12(usize::MAX).unwrap_err(),
                LutError::ArenaExhausted
            );
            assert_eq!(arena.used_bytes(), used_before);

            // Two consecutive allocations must be aligned, writable, and strictly disjoint.
            let (p1, len1) = {
                let s1 = arena.alloc_rgb_q12(4).unwrap();
                assert_eq!((s1.as_ptr() as usize) % 2, 0);
                for (i, slot) in s1.iter_mut().enumerate() {
                    *slot = [i as u16, (i as u16) + 10, (i as u16) + 20];
                }
                (s1.as_ptr() as usize, core::mem::size_of_val(s1))
            };
            let (p2, len2) = {
                let s2 = arena.alloc_rgb_q12(4).unwrap();
                assert_eq!((s2.as_ptr() as usize) % 2, 0);
                for (i, slot) in s2.iter_mut().enumerate() {
                    *slot = [100 + i as u16, 200 + i as u16, 300 + i as u16];
                }
                (s2.as_ptr() as usize, core::mem::size_of_val(s2))
            };
            assert!(p1 >= base_addr);
            assert!(p1 + len1 <= p2);
            assert!(p2 + len2 <= base_addr + (64 - start_offset));

            // Next 4-entry allocation (24 bytes) exceeds remaining <= 15 bytes and fails cleanly.
            let used_before_fail = arena.used_bytes();
            assert_eq!(
                arena.alloc_rgb_q12(4).unwrap_err(),
                LutError::ArenaExhausted
            );
            assert_eq!(arena.used_bytes(), used_before_fail);
        }
    }

    #[test]
    fn test_apply_mode_b_yuyv_boundary_lengths_and_lut_sizes_miri() {
        // Undersized LUT (< 35_937) must be a clean no-op without reading out of bounds.
        let tiny_lut = [[0u16; 3]; 16];
        let mut untouched = [16u8, 128, 235, 128, 0x5A, 0xA5];
        let snapshot = untouched;
        apply_mode_b_yuyv(&tiny_lut, &mut untouched);
        assert_eq!(untouched, snapshot);

        // Build both exact (35_937) and padded (35_938) identity 33^3 LUTs.
        let mut lut_padded = vec![[0u16; 3]; WORKING_LUT_ENTRIES + 1];
        let _ = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut lut_padded).unwrap();
        let lut_exact = &lut_padded[..WORKING_LUT_ENTRIES];

        // Exercise lengths 0..=15 (testing 0, trailing 1..3 tail bytes, and extreme Y/U/V corners).
        let seed_pattern: [u8; 16] = [
            0, 128, 255, 128, // black & white neutral
            0, 0, 255, 255, // extreme chroma min/max
            128, 255, 128, 0, // opposite chroma extremes
            64, 96, 192, 160, // midtones
        ];
        for len in 0..=15 {
            let mut a = vec![0x77u8; len + 3];
            a[..len].copy_from_slice(&seed_pattern[..len]);
            let mut b = a.clone();
            apply_mode_b_yuyv(lut_exact, &mut a[..len]);
            apply_mode_b_yuyv(&lut_padded, &mut b[..len]);
            assert_eq!(a, b, "exact and padded LUT must agree at len={len}");
            // Trailing unaligned bytes inside `len` and guard bytes after `len` stay untouched.
            let pairs = len & !3;
            assert_eq!(&a[pairs..len], &seed_pattern[pairs..len]);
            assert!(a[len..].iter().all(|&v| v == 0x77));
        }
    }

    #[test]
    fn test_cube_parse_17_33_65_and_serialize_roundtrip() {
        // Build a valid 17³ .cube string
        let mut cube17 = String::from("# Test 17^3\nTITLE \"Test17\"\nLUT_3D_SIZE 17\nDOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n");
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    let _ = core::fmt::Write::write_fmt(
                        &mut cube17,
                        format_args!(
                            "{:.6} {:.6} {:.6}\n",
                            r as f32 / 16.0,
                            g as f32 / 16.0,
                            b as f32 / 16.0
                        ),
                    );
                }
            }
        }
        let mut buf = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let lut = parse_cube_into_33(&cube17, &mut buf).unwrap();
        assert_eq!(lut.size, 33);
        assert_eq!(lut.get(0, 0, 0), [0, 0, 0]);
        assert_eq!(lut.get(32, 32, 32), [Q12_ONE, Q12_ONE, Q12_ONE]);
        assert!((lut.get(16, 16, 16)[0] as i32 - 2048).abs() <= 1);

        // Serialize 33³ and re-parse (skip 35,937-line float re-parse under Miri)
        #[cfg(not(miri))]
        {
            let mut cube33 = String::new();
            crate::serialize_cube_33(&lut, "RoundTrip33", &mut cube33).unwrap();
            let mut buf2 = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
            let lut2 = parse_cube_into_33(&cube33, &mut buf2).unwrap();
            assert_eq!(lut2.data, lut.data);
        }

        // Reject out-of-range size (> 65)
        let mut buf2 = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let bad = "LUT_3D_SIZE 128\n0 0 0\n";
        assert_eq!(
            parse_cube_into_33(bad, &mut buf2).unwrap_err(),
            LutError::UnsupportedSize(128)
        );

        // Verify 65³ streaming decimation into 33³ without extra heap/arena
        // (skip 274k-line string formatting under Miri to keep CI fast)
        #[cfg(not(miri))]
        {
            let mut cube65 = String::from("LUT_3D_SIZE 65\n");
            for b in 0..65 {
                for g in 0..65 {
                    for r in 0..65 {
                        let _ = core::fmt::Write::write_fmt(
                            &mut cube65,
                            format_args!(
                                "{:.5} {:.5} {:.5}\n",
                                r as f32 / 64.0,
                                g as f32 / 64.0,
                                b as f32 / 64.0
                            ),
                        );
                    }
                }
            }
            let lut65 = parse_cube_into_33(&cube65, &mut buf2).unwrap();
            assert_eq!(lut65.size, 33);
            assert_eq!(lut65.get(0, 0, 0), [0, 0, 0]);
            assert_eq!(lut65.get(16, 16, 16), [2048, 2048, 2048]);
            assert_eq!(lut65.get(32, 32, 32), [Q12_ONE, Q12_ONE, Q12_ONE]);
        }
    }

    #[test]
    fn test_mode_b_live_preview_uses_mode_a_hybrid_not_software_33() {
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        generate_filmic_demo_lut_33(&mut lut);
        let pipe_a = LutPipeline::from_working_33(LutEngineMode::ModeA_HybridIsp, &lut);
        let pipe_b = LutPipeline::from_working_33(LutEngineMode::ModeB_SoftwareNeon, &lut);
        let pipe_c = LutPipeline::from_working_33(LutEngineMode::ModeC_DualPipeline, &lut);
        let src = [20u8, 100, 180, 140, 220, 90, 70, 200];
        let (mut a, mut b, mut c) = (src, src, src);
        pipe_a.process_live_preview_rgb8(&lut, &mut a);
        pipe_b.process_live_preview_rgb8(&lut, &mut b);
        pipe_c.process_live_preview_rgb8(&lut, &mut c);
        assert_eq!(b, a, "ModeB preview must use the ModeA hybrid path");
        assert_eq!(c, a, "ModeC preview must use the ModeA hybrid path");
        let mut fixed = src;
        apply_mode_b_rgb8(&lut, &mut fixed);
        assert_ne!(
            fixed, a,
            "ModeB software 33^3 remains distinct on capture/eval"
        );
    }

    #[test]
    fn test_mode_c_dual_pipeline_preview_and_yuyv_capture() {
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        generate_filmic_demo_lut_33(&mut lut);
        let pipe = LutPipeline::from_working_33(LutEngineMode::ModeC_DualPipeline, &lut);

        let mut rgb = [128u8, 128, 128, 200, 100, 50];
        pipe.process_live_preview_rgb8(&lut, &mut rgb);
        assert_ne!(rgb, [128, 128, 128, 200, 100, 50]);

        let mut yuyv = [128u8, 128, 180, 128];
        pipe.process_still_capture_yuyv(&lut, &mut yuyv);
        assert!(yuyv[2] > yuyv[0]);
    }

    #[cfg(not(miri))]
    fn assert_lut_accuracy(name: &str, lut: &[[u16; 3]]) {
        let hybrid = HybridIspLut::solve_from_33(lut);
        let mut sum_de = 0.0f64;
        let mut max_q12_err = 0i32;

        for patch in MACBETH_24_SRGB {
            let q_in = [
                u8_to_q12(patch[0]),
                u8_to_q12(patch[1]),
                u8_to_q12(patch[2]),
            ];
            let f_in = [
                q_in[0] as f64 / Q12_ONE as f64,
                q_in[1] as f64 / Q12_ONE as f64,
                q_in[2] as f64 / Q12_ONE as f64,
            ];
            let ref_f64 = tetrahedral_sample_f64(lut, WORKING_LUT_SIZE, f_in);

            // ModeB Q12 parity check (<= 1 LSB)
            let got_b = tetrahedral_sample_q12(lut, WORKING_LUT_SIZE, q_in);
            for c in 0..3 {
                let exp_q12 = (ref_f64[c] * Q12_ONE as f64).round() as i32;
                let err = (got_b[c] as i32 - exp_q12).abs();
                if err > max_q12_err {
                    max_q12_err = err;
                }
            }

            // ModeA HybridIsp CIEDE2000 check (< 1.5)
            let got_a = hybrid.eval_q12(q_in);
            let got_a_f64 = [
                got_a[0] as f64 / Q12_ONE as f64,
                got_a[1] as f64 / Q12_ONE as f64,
                got_a[2] as f64 / Q12_ONE as f64,
            ];
            sum_de += delta_e_2000(srgb_to_lab(ref_f64), srgb_to_lab(got_a_f64));
        }

        let mean_de = sum_de / 24.0;
        assert!(
            max_q12_err <= 1,
            "[{name}] ModeB max Q12 error {max_q12_err} exceeds +-1 LSB"
        );
        assert!(
            mean_de < 1.5,
            "[{name}] ModeA mean Delta-E00 = {mean_de:.4} exceeds 1.5"
        );
    }

    #[test]
    #[cfg(not(miri))]
    fn test_torture_mode_a_and_b_across_diverse_luts() {
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];

        // 1. Strong S-curve + shadow lift + highlight roll-off
        for ib in 0..WORKING_LUT_SIZE {
            for ig in 0..WORKING_LUT_SIZE {
                for ir in 0..WORKING_LUT_SIZE {
                    let s = |x: f32| {
                        let lift = 0.04 + 0.92 * x;
                        let sc = lift * lift * (3.0 - 2.0 * lift);
                        (0.35 * lift + 0.65 * sc).clamp(0.0, 1.0)
                    };
                    let idx = (ib * WORKING_LUT_SIZE + ig) * WORKING_LUT_SIZE + ir;
                    lut[idx] = [
                        ((s(ir as f32 / 32.0) * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32)
                            as u16,
                        ((s(ig as f32 / 32.0) * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32)
                            as u16,
                        ((s(ib as f32 / 32.0) * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32)
                            as u16,
                    ];
                }
            }
        }
        assert_lut_accuracy("strong_s_curve_lift", &lut);

        // 2. High-contrast silver-gelatin monochrome (B&W)
        for ib in 0..WORKING_LUT_SIZE {
            for ig in 0..WORKING_LUT_SIZE {
                for ir in 0..WORKING_LUT_SIZE {
                    let y = (0.299 * (ir as f32 / 32.0)
                        + 0.587 * (ig as f32 / 32.0)
                        + 0.114 * (ib as f32 / 32.0))
                        .clamp(0.0, 1.0);
                    let sc = (0.4 * y + 0.6 * y * y * (3.0 - 2.0 * y)).clamp(0.0, 1.0);
                    let q = ((sc * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32) as u16;
                    lut[(ib * WORKING_LUT_SIZE + ig) * WORKING_LUT_SIZE + ir] = [q, q, q];
                }
            }
        }
        assert_lut_accuracy("silver_monochrome", &lut);

        // 3. Saturation boost (+25) + Hue rotation (+15 deg) + Warm WB (+20)
        let mut id = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let _ = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut id).unwrap();
        let params = LutParams {
            opacity_pct: 100,
            contrast: 15,
            saturation: 25,
            hue_shift_deg: 15,
            wb_temp: 20,
            wb_tint: -10,
            ..LutParams::default()
        };
        bake_working_lut(&id, None, &params, &mut lut);
        assert_lut_accuracy("sat_hue_wb_grade", &lut);

        // 4. Curated FilmRecipe profiles (1 under Miri to stay fast, all 5 natively)
        let recipes = if cfg!(miri) {
            &crate::recipes::FilmRecipe::ALL[..1]
        } else {
            &crate::recipes::FilmRecipe::ALL[..]
        };
        for &recipe in recipes {
            crate::recipes::generate_recipe_lut_33(recipe, &mut lut);
            assert_lut_accuracy(recipe.name(), &lut);
        }
    }

    #[test]
    fn test_cube_parser_strict_error_and_domain_torture() {
        let mut buf = vec![[0u16; 3]; WORKING_LUT_ENTRIES];

        assert_eq!(
            parse_cube_into_33("DOMAIN_MIN 0 0 0\n0 0 0\n", &mut buf).unwrap_err(),
            LutError::MissingSize
        );
        assert_eq!(
            parse_cube_into_33(
                "LUT_3D_SIZE 17\nDOMAIN_MIN 1.0 0.0 0.0\nDOMAIN_MAX 0.5 1.0 1.0\n",
                &mut buf
            )
            .unwrap_err(),
            LutError::InvalidDomain
        );
        assert_eq!(
            parse_cube_into_33("LUT_3D_SIZE 17\nNaN 0.0 0.0\n", &mut buf).unwrap_err(),
            LutError::MalformedLine(2)
        );
        assert_eq!(
            parse_cube_into_33("LUT_3D_SIZE 17\ninf 0.0 0.0\n", &mut buf).unwrap_err(),
            LutError::MalformedLine(2)
        );
        assert_eq!(
            parse_cube_into_33("LUT_3D_SIZE 17\n0.0 0.0 0.0\n", &mut buf).unwrap_err(),
            LutError::EntryCountMismatch {
                expected: 4913,
                found: 1,
            }
        );

        // Non-default valid domain bounds preserved
        let mut custom =
            String::from("LUT_3D_SIZE 17\nDOMAIN_MIN -0.1 -0.1 -0.1\nDOMAIN_MAX 1.2 1.2 1.2\n");
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    let _ = core::fmt::Write::write_fmt(
                        &mut custom,
                        format_args!(
                            "{:.4} {:.4} {:.4}\n",
                            r as f32 / 16.0,
                            g as f32 / 16.0,
                            b as f32 / 16.0
                        ),
                    );
                }
            }
        }
        let parsed = parse_cube_into_33(&custom, &mut buf).unwrap();
        assert_eq!(parsed.domain_min, [-0.1, -0.1, -0.1]);
        assert_eq!(parsed.domain_max, [1.2, 1.2, 1.2]);
    }

    #[test]
    fn test_mode_b_q12_parity_within_1_lsb_of_f64() {
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        generate_filmic_demo_lut_33(&mut lut);

        let mut max_err_lsb = 0i32;
        for patch in MACBETH_24_SRGB {
            let q_in = [
                u8_to_q12(patch[0]),
                u8_to_q12(patch[1]),
                u8_to_q12(patch[2]),
            ];
            let f_in = [
                q_in[0] as f64 / Q12_ONE as f64,
                q_in[1] as f64 / Q12_ONE as f64,
                q_in[2] as f64 / Q12_ONE as f64,
            ];
            let got = tetrahedral_sample_q12(&lut, WORKING_LUT_SIZE, q_in);
            let expected = tetrahedral_sample_f64(&lut, WORKING_LUT_SIZE, f_in);
            for c in 0..3 {
                let exp_q12 = (expected[c] * Q12_ONE as f64).round() as i32;
                let err = (got[c] as i32 - exp_q12).abs();
                if err > max_err_lsb {
                    max_err_lsb = err;
                }
            }
        }
        assert!(
            max_err_lsb <= 1,
            "ModeB Q12 max error {} LSB exceeds +-1 LSB spec",
            max_err_lsb
        );
    }

    #[test]
    fn test_mode_a_hybrid_isp_delta_e_00_under_1_5() {
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        generate_filmic_demo_lut_33(&mut lut);

        let hybrid = HybridIspLut::solve_from_33(&lut);
        let mut sum_de = 0.0f64;
        for patch in MACBETH_24_SRGB {
            let q_in = [
                u8_to_q12(patch[0]),
                u8_to_q12(patch[1]),
                u8_to_q12(patch[2]),
            ];
            let f_in = [
                q_in[0] as f64 / Q12_ONE as f64,
                q_in[1] as f64 / Q12_ONE as f64,
                q_in[2] as f64 / Q12_ONE as f64,
            ];
            let got_q12 = hybrid.eval_q12(q_in);
            let got_f64 = [
                got_q12[0] as f64 / Q12_ONE as f64,
                got_q12[1] as f64 / Q12_ONE as f64,
                got_q12[2] as f64 / Q12_ONE as f64,
            ];
            let ref_f64 = tetrahedral_sample_f64(&lut, WORKING_LUT_SIZE, f_in);
            let de = delta_e_2000(srgb_to_lab(ref_f64), srgb_to_lab(got_f64));
            sum_de += de;
        }
        let mean_de = sum_de / 24.0;
        assert!(
            mean_de < 1.5,
            "ModeA_HybridIsp mean Delta-E00 = {:.4} exceeds 1.5 spec",
            mean_de
        );
    }

    #[test]
    fn test_film_stocks_and_dev_processes_mode_a_hybrid_isp_delta_e_00() {
        use crate::film_stock::{apply_film_stock_lut33, DevProcess, FilmDevConfig, FilmStock};

        let mut cases = std::vec::Vec::new();
        for &stock in FilmStock::ALL.iter().skip(1) {
            cases.push((stock, DevProcess::StandardC41, 0i8));
        }
        cases.push((FilmStock::Portra400, DevProcess::BleachBypass, 0));
        cases.push((FilmStock::Portra400, DevProcess::CrossProcessE6, 0));
        cases.push((FilmStock::Portra400, DevProcess::HighTempPush, 2));

        for (stock, process, push) in cases {
            let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
            let mut idx = 0usize;
            for b in 0..33u16 {
                for g in 0..33u16 {
                    for r in 0..33u16 {
                        lut[idx] = [
                            ((r as u32 * 4095 + 16) / 32) as u16,
                            ((g as u32 * 4095 + 16) / 32) as u16,
                            ((b as u32 * 4095 + 16) / 32) as u16,
                        ];
                        idx += 1;
                    }
                }
            }
            let cfg = FilmDevConfig {
                stock,
                process,
                push_pull_stops: push,
                ..FilmDevConfig::default()
            };
            apply_film_stock_lut33(cfg, &mut lut);
            let hybrid = HybridIspLut::solve_from_33(&lut);
            let mut sum_de = 0.0f64;
            let mut max_de = 0.0f64;
            for patch in MACBETH_24_SRGB {
                let q_in = [
                    u8_to_q12(patch[0]),
                    u8_to_q12(patch[1]),
                    u8_to_q12(patch[2]),
                ];
                let f_in = [
                    q_in[0] as f64 / Q12_ONE as f64,
                    q_in[1] as f64 / Q12_ONE as f64,
                    q_in[2] as f64 / Q12_ONE as f64,
                ];
                let got_q12 = hybrid.eval_q12(q_in);
                let got_f64 = [
                    got_q12[0] as f64 / Q12_ONE as f64,
                    got_q12[1] as f64 / Q12_ONE as f64,
                    got_q12[2] as f64 / Q12_ONE as f64,
                ];
                let ref_f64 = tetrahedral_sample_f64(&lut, WORKING_LUT_SIZE, f_in);
                let de = delta_e_2000(srgb_to_lab(ref_f64), srgb_to_lab(got_f64));
                sum_de += de;
                max_de = max_de.max(de);
            }
            let mean_de = sum_de / 24.0;
            std::eprintln!(
                "ISP bake {:?} / {:?} (push {:+}): mean dE00={:.3}, max dE00={:.3}",
                stock,
                process,
                push,
                mean_de,
                max_de
            );
            assert!(
                mean_de < 1.5,
                "{:?}/{:?} ModeA_HybridIsp mean dE00={:.4} exceeds 1.5 spec",
                stock,
                process,
                mean_de
            );
        }
    }

    #[test]
    fn test_isp_upload_invokes_cache_clean_and_9x9x9_packer() {
        use core::cell::Cell;

        struct MockCache {
            calls: Cell<usize>,
            total_bytes: Cell<usize>,
        }
        impl CacheControl for MockCache {
            unsafe fn clean_dcache_range(&self, _addr: *const u8, len: usize) {
                self.calls.set(self.calls.get() + 1);
                self.total_bytes.set(self.total_bytes.get() + len);
            }
        }

        let hybrid = HybridIspLut::identity();
        let mut dst_shaper = [[0u16; SHAPER_LEN]; 3];
        let mut dst_res = [[[[0u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE];
        let mock = MockCache {
            calls: Cell::new(0),
            total_bytes: Cell::new(0),
        };
        unsafe {
            hybrid.upload_to_isp(&mock, &mut dst_shaper, &mut dst_res);
        }
        assert_eq!(mock.calls.get(), 2);
        assert_eq!(
            mock.total_bytes.get(),
            core::mem::size_of_val(&dst_shaper) + core::mem::size_of_val(&dst_res)
        );

        let mut isp_buf = [0u8; GM1_ISP_9X9X9_BYTES];
        hybrid.pack_gm1_isp_9x9x9(&mut isp_buf);
        assert_eq!(isp_buf[0], 0);
        assert_eq!(isp_buf[729 * 3 - 1], 63);
    }

    #[test]
    fn test_lut_params_opacity_and_dual_blend() {
        let mut id_buf = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let _id = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut id_buf).unwrap();
        let mut filmic = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        generate_filmic_demo_lut_33(&mut filmic);

        let mut out = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let params_zero = LutParams {
            opacity_pct: 0,
            ..LutParams::default()
        };
        bake_working_lut(&filmic, None, &params_zero, &mut out);
        assert_eq!(out, id_buf);

        let params_half = LutParams {
            opacity_pct: 100,
            dual_blend_pct: 50,
            ..LutParams::default()
        };
        bake_working_lut(&id_buf, Some(&filmic), &params_half, &mut out);
        let mid_idx = (16 * 33 + 16) * 33 + 16;
        let expected = ((id_buf[mid_idx][0] as i32 + filmic[mid_idx][0] as i32) / 2) as i32;
        assert!((out[mid_idx][0] as i32 - expected).abs() <= 2);
    }

    #[test]
    fn test_branchless_tetrahedron_parity_and_uv_saturation() {
        // Exhaustively verify the Lean-proven branchless 3-bit table + sorting network
        // against select_tetrahedron_33 across all 128/8 fractional combinations.
        let (sr, sg, sb) = if cfg!(miri) {
            (511, 521, 541)
        } else {
            (37, 53, 61)
        };
        for r in (0u16..=4095).step_by(sr) {
            for g in (0u16..=4095).step_by(sg) {
                for b in (0u16..=4095).step_by(sb) {
                    let (base, o1, o2, d1, d2, d3) = select_tetrahedron_33([r, g, b]);
                    let fr = ((r & 0x7F) as i32) << 5;
                    let fg = ((g & 0x7F) as i32) << 5;
                    let fb = ((b & 0x7F) as i32) << 5;
                    let idx = ((fr >= fg) as usize)
                        | (((fg >= fb) as usize) << 1)
                        | (((fr >= fb) as usize) << 2);
                    let (bo1, bo2) = TET_OFFSETS_33[idx];
                    let (lo, hi) = if fr < fg { (fr, fg) } else { (fg, fr) };
                    let bd1 = if hi < fb { fb } else { hi };
                    let bd3 = if lo < fb { lo } else { fb };
                    let bd2 = fr + fg + fb - bd1 - bd3;
                    assert_eq!(
                        (bo1 as usize, bo2 as usize, bd1, bd2, bd3),
                        (o1, o2, d1, d2, d3)
                    );
                    assert!(base + 1123 < WORKING_LUT_ENTRIES);
                }
            }
        }

        // Verify pure-red and pure-blue corners do not wrap U/V from 256 -> 0
        // (corner case caught by formal/Gm1Formal/YuvRgb.lean).
        let mut id = vec![[0u16; 3]; WORKING_LUT_ENTRIES + 1];
        Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut id[..WORKING_LUT_ENTRIES]).unwrap();
        let mut red_yuyv = [76u8, 84, 76, 255]; // pure sRGB red in BT.601 YUYV
        apply_mode_b_yuyv(&id, &mut red_yuyv);
        assert!(
            red_yuyv[3] >= 250,
            "pure red V wrapped around: {:?}",
            red_yuyv
        );

        let mut blue_yuyv = [29u8, 255, 29, 107]; // pure sRGB blue in BT.601 YUYV
        apply_mode_b_yuyv(&id, &mut blue_yuyv);
        assert!(
            blue_yuyv[1] >= 250,
            "pure blue U wrapped around: {:?}",
            blue_yuyv
        );
    }

    #[test]
    fn lut17_all_orders_ties_and_boundaries_match_reference() {
        // A nonlinear cube exposes swapped vertices even where identity cancels them.
        let lut: std::vec::Vec<_> = (0..L1_LUT_ENTRIES)
            .map(|i| [37, 271, 801].map(|k| ((i * k + i * i) % 4097) as u16))
            .collect();
        let values = [
            0, 1, 16, 32, 64, 127, 192, 240, 255, 256, 257, 1493, 3840, 4095, 4096,
        ];
        for r in values {
            for g in values {
                for b in values {
                    let rgb = [r, g, b];
                    let reference = tetrahedral_sample_q12(&lut, 17, rgb);
                    assert_eq!(tetrahedral_sample_q12_17(&lut, rgb), reference, "{rgb:?}");
                    if r.max(g).max(b) < 4096 {
                        assert_eq!(
                            tetrahedral_sample_q12_17_interior(&lut, rgb),
                            reference,
                            "{rgb:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_auto_mode_detection_17cube_l1_and_latency_estimator() {
        // 1. Smooth film recipe (CineStill 800T) -> AutoHybrid resolves to 0ms ModeA_HybridIsp
        let mut cine_33 = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        crate::recipes::generate_recipe_lut_33(crate::FilmRecipe::Cinestill800T, &mut cine_33);
        let pipe_cine = LutPipeline::from_working_33(LutEngineMode::AutoHybrid, &cine_33);
        assert!(
            !pipe_cine.fit.recommend_l1_17,
            "Smooth film recipe should stay in 0ms ModeA, got {:?}",
            pipe_cine.fit
        );
        assert_eq!(pipe_cine.resolved_mode(), LutEngineMode::ModeA_HybridIsp);

        // 2. Selective-hue Aerochrome LUT -> AutoHybrid auto-promotes to 17³ L1-cache ModeB17
        let mut aero_33 = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        for b in 0..WORKING_LUT_SIZE {
            let bf = b as f32 / 32.0;
            for g in 0..WORKING_LUT_SIZE {
                let gf = g as f32 / 32.0;
                for r in 0..WORKING_LUT_SIZE {
                    let rf = r as f32 / 32.0;
                    let green_ex = (gf - rf.max(bf)).max(0.0);
                    let mask = (green_ex * 5.2).clamp(0.0, 1.0);
                    let l = 0.25 * rf + 0.65 * gf + 0.10 * bf;
                    let rr =
                        (rf * (1.0 - mask) + (l * 1.38 + 0.06).min(1.0) * mask).clamp(0.0, 1.0);
                    let gg = (gf * (1.0 - mask) + (l * 0.24) * mask).clamp(0.0, 1.0);
                    let bb =
                        (bf * (1.0 - mask) + (l * 0.34 + 0.02).min(1.0) * mask).clamp(0.0, 1.0);
                    aero_33[(b * 33 + g) * 33 + r] = [
                        (rr * 4096.0) as u16,
                        (gg * 4096.0) as u16,
                        (bb * 4096.0) as u16,
                    ];
                }
            }
        }
        let pipe_aero = LutPipeline::from_working_33(LutEngineMode::AutoHybrid, &aero_33);
        assert!(
            pipe_aero.fit.recommend_l1_17,
            "Selective-hue Aerochrome should promote to 17³ L1-cache, got {:?}",
            pipe_aero.fit
        );
        assert_eq!(pipe_aero.resolved_mode(), LutEngineMode::ModeB17_L1Cache);

        // 3. 17³ L1-cache evaluator matches generic tetrahedral_sample_q12(..., 17, ...) bit-for-bit
        let mut lut_17 = vec![[0u16; 3]; L1_LUT_ENTRIES];
        downsample_33_to_17(&aero_33, &mut lut_17);
        for &(r, g, b) in &[
            (0u16, 0, 0),
            (4096, 4096, 4096),
            (512, 3400, 700),
            (2048, 2048, 2048),
        ] {
            assert_eq!(
                tetrahedral_sample_q12_17(&lut_17, [r, g, b]),
                tetrahedral_sample_q12(&lut_17, L1_LUT_SIZE, [r, g, b])
            );
        }
        let mut yuyv = [120u8, 90, 140, 110, 200, 128, 210, 128];
        apply_mode_b17_yuyv(&lut_17, &mut yuyv);
        assert_ne!(yuyv, [120u8, 90, 140, 110, 200, 128, 210, 128]);

        // 4. Post-shot latency estimator ordering: ModeA < ModeC < ModeB17
        let p = LutParams {
            grain_algo: GrainAlgorithm::ColorDyeCloud,
            grain_strength: GrainStrength::Weak,
            halation: HalationMode::Cine800T,
            ..LutParams::default()
        };
        let ms_a = estimate_shot_latency_ms(LutEngineMode::ModeA_HybridIsp, &p);
        let ms_17 = estimate_shot_latency_ms(LutEngineMode::ModeB17_L1Cache, &p);
        let ms_33 = estimate_shot_latency_ms(LutEngineMode::ModeC_DualPipeline, &p);
        assert_eq!(ms_a, 7190); // 640 dye grain + 6550 scatter
        assert!(ms_a < ms_33 && ms_33 < ms_17);
    }
    #[test]
    fn packed_tetrahedron_selector_matches_scalar_including_ties() {
        let mut values: std::vec::Vec<u16> = std::vec::Vec::new();
        for v in [0u16, 1, 2, 31, 32, 63, 64, 95, 96, 126, 127] {
            values.push(v << 5);
        }
        for &fr in &values {
            for &fg in &values {
                for &fb in &values {
                    let rgb = [fr | 0x1F, fg | 0x1F, fb | 0x1F];
                    let (base, o1, o2, d1, d2, d3) = select_tetrahedron_33(rgb);
                    let (pbase, off, w_ab, w_c) = select_tetrahedron_33_packed(rgb);
                    assert_eq!(pbase, base);
                    let p_o1 = (off & 0xFFFF) as usize / 6;
                    let p_o2 = (off >> 16) as usize / 6;
                    assert_eq!((p_o1, p_o2), (o1, o2), "tie ordering mismatch for {rgb:?}");
                    let p_d1 = ((w_ab & 0xFFFF) as i32) << 5;
                    let p_d2 = ((w_ab >> 16) as i32) << 5;
                    let p_d3 = (w_c as i32) << 5;
                    assert_eq!(
                        (p_d1, p_d2, p_d3),
                        (d1, d2, d3),
                        "weights mismatch for {rgb:?}"
                    );
                }
            }
        }
    }
}
