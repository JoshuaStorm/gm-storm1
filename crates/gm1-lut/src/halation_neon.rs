//! ARMv7-A NEON helpers for the 720x480 YUYV halation blend hot loop.
//!
//! Uses only caller-saved NEON registers (`d0..d7`, `d16..d31`); the
//! `cegis_arm.py` ABI audit rejects any `d8..d15` / `q4..q7` use.
#![allow(dead_code)]

/// Constants for the exact Cine800T (`threshold = 200`, `D = 55`) 8-bit energy table:
/// `norm = floor(x * 1187 / 256) == floor(x * 255 / 55)` for every `x in 0..=55`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[repr(C)]
struct ExtractCineConsts {
    idx: [u8; 8],
    thresh: [u8; 8],
    c128: [u16; 8],
    c3: [u16; 8],
    c_magic: [u16; 8],
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
static EXTRACT_CINE_CONSTS: ExtractCineConsts = ExtractCineConsts {
    idx: [1, 1, 3, 3, 5, 5, 7, 7],
    thresh: [200; 8],
    c128: [128; 8],
    c3: [3; 8],
    c_magic: [1187; 8],
};

/// Exact 720x480 4x4 YUYV `highlight_energy` downsample for Cine800T (`threshold = 200`)
/// evaluated entirely in NEON lanes (2 rows per vector), with `(12 * sum + 64 * peak)`
/// weighted cell aggregation. Bit-for-bit identical to `extract_field_yuyv_4x4`.
///
/// # Safety
/// `src` must point to `720 * 480 * 2` readable bytes and `dst` to `180 * 120` writable `u16`s.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
pub(crate) unsafe fn extract_yuyv_4x4_cine_neon(src: *const u8, dst: *mut u16) -> bool {
    let src_u32 = src as usize as u32;
    let dst_u32 = dst as usize as u32;
    let c_u32 = core::ptr::addr_of!(EXTRACT_CINE_CONSTS) as usize as u32;
    let any: u32;
    core::arch::asm!(
        ".fpu neon",
        // constant registers
        "vld1.8 {{d20}}, [r2]",
        "add r2, r2, #8",
        "vld1.8 {{d21}}, [r2]",
        "add r2, r2, #8",
        "vld1.16 {{d22, d23}}, [r2]",
        "add r2, r2, #16",
        "vld1.16 {{d24, d25}}, [r2]",
        "add r2, r2, #16",
        "vld1.16 {{d26, d27}}, [r2]",
        "mov r5, r0",
        "mov r7, #0",
        "mov r3, #120",
        "2:",
        "mov r0, r5",
        "mov r4, #180",
        "1:",
        // rows 0 and 1 -> d0 even Ys, d1 odd chroma
        "vld1.8 {{d0}}, [r0]",
        "add r12, r0, #1440",
        "vld1.8 {{d1}}, [r12]",
        "vuzp.8 d0, d1",
        "vtbl.8 d4, {{d1}}, d20",
        "vmovl.u8 q8, d0",
        "vmovl.u8 q9, d4",
        "vsub.i16 q9, q9, q11",
        "vmul.i16 q9, q9, q12",
        "vshr.s16 q9, q9, #3",
        "vadd.s16 q8, q8, q9",
        "vqmovun.s16 d5, q8",
        "vqsub.u8 d6, d5, d21",
        "vmovl.u8 q8, d6",
        "vmul.i16 q8, q8, q13",
        "vshr.u16 q8, q8, #8",
        "vmul.i16 q8, q8, q8",
        "vshrn.i16 d7, q8, #8",
        "veor q14, q14, q14",
        "vaddw.u8 q14, q14, d7",
        "vmov d30, d7",
        // rows 2 and 3
        "add r12, r0, #2880",
        "vld1.8 {{d0}}, [r12]",
        "add r12, r0, #2880",
        "add r12, r12, #1440",
        "vld1.8 {{d1}}, [r12]",
        "vuzp.8 d0, d1",
        "vtbl.8 d4, {{d1}}, d20",
        "vmovl.u8 q8, d0",
        "vmovl.u8 q9, d4",
        "vsub.i16 q9, q9, q11",
        "vmul.i16 q9, q9, q12",
        "vshr.s16 q9, q9, #3",
        "vadd.s16 q8, q8, q9",
        "vqmovun.s16 d5, q8",
        "vqsub.u8 d6, d5, d21",
        "vmovl.u8 q8, d6",
        "vmul.i16 q8, q8, q13",
        "vshr.u16 q8, q8, #8",
        "vmul.i16 q8, q8, q8",
        "vshrn.i16 d7, q8, #8",
        "vaddw.u8 q14, q14, d7",
        "vmax.u8 d30, d30, d7",
        // reduce sum
        "vpadd.i16 d31, d28, d29",
        "vpadd.i16 d31, d31, d31",
        "vpadd.i16 d31, d31, d31",
        "vmov.32 r8, d31[0]",
        // reduce peak
        "vpmax.u8 d31, d30, d30",
        "vpmax.u8 d31, d31, d31",
        "vpmax.u8 d31, d31, d31",
        "vmov.32 r9, d31[0]",
        "uxtb r9, r9",
        // val = 12*sum + 64*peak
        "add r10, r8, r8, lsl #1",
        "mov r10, r10, lsl #2",
        "add r10, r10, r9, lsl #6",
        "orr r7, r7, r10",
        "strh r10, [r1]",
        "add r1, r1, #2",
        "add r0, r0, #8",
        "subs r4, r4, #1",
        "bne 1b",
        "add r5, r5, #2880",
        "add r5, r5, #2880",
        "subs r3, r3, #1",
        "bne 2b",
        "mov r0, r7",
        inlateout("r0") src_u32 => any,
        inlateout("r1") dst_u32 => _,
        inlateout("r2") c_u32 => _,
        out("r3") _,
        out("r4") _,
        out("r5") _,
        out("r7") _,
        out("r8") _,
        out("r9") _,
        out("r10") _,
        out("r12") _,
        options(nostack),
    );
    any != 0
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
static BLEND_CONSTS: [u16; 16] = [
    128, 128, 128, 128, 128, 128, 128, 128, 0xFF81, 0xFF81, 0xFF81, 0xFF81, 0xFF81, 0xFF81, 0xFF81,
    0xFF81,
];

/// Fused row-level halation blend: for each 8-pair block computes the 2D `(h_in, h_out)`
/// indices in NEON, gathers the packed `(dy, du, dv)` LUT entries, and applies the exact
/// screen-blend + attenuation chroma shift. Loads all NEON constants once for the whole span.
///
/// # Safety
/// `pa`/`pb` must point to `blocks * 8` row entries; `yp` to `blocks * 32` writable YUYV bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn halation_blend_row_neon(
    pa: *const u32,
    pb: *const u32,
    yp: *mut u8,
    blocks: usize,
    lut: *const u32,
    stride: u32,
    inv_f: u32,
    f: u32,
    in_gain: u32,
    out_gain: u32,
) {
    if blocks == 0 {
        return;
    }
    let mut buf = [0u16; 32];
    let bp = buf.as_mut_ptr();
    bp.add(24).write_unaligned(stride as u16);
    bp.add(25).write_unaligned(inv_f as u16);
    bp.add(26).write_unaligned(f as u16);
    bp.add(27).write_unaligned(in_gain as u16);
    bp.add(28).write_unaligned(out_gain as u16);
    core::arch::asm!(
        ".fpu neon",
        // load per-row params and shared NEON constants
        "ldrh r7, [r4, #48]",
        "vdup.16 d29, r7",
        "ldrh r7, [r4, #50]",
        "vdup.16 d25, r7",
        "ldrh r7, [r4, #52]",
        "vdup.16 d26, r7",
        "ldrh r7, [r4, #54]",
        "vdup.16 d27, r7",
        "ldrh r7, [r4, #56]",
        "vdup.16 d28, r7",
        "vld1.16 {{d20, d21}}, [r10]",
        "add r7, r10, #16",
        "vld1.16 {{d22, d23}}, [r7]",
        "vmov.u8 d24, #245",
        "1:",
        // row load + bilinear + gain + index for 8 pairs
        "vld2.16 {{d0, d1}}, [r0]",
        "add r9, r0, #16",
        "vld2.16 {{d2, d3}}, [r9]",
        "vld2.16 {{d4, d5}}, [r1]",
        "add r9, r1, #16",
        "vld2.16 {{d6, d7}}, [r9]",
        "vmull.u16 q8, d0, d25",
        "vmlal.u16 q8, d4, d26",
        "vshrn.i32 d0, q8, #8",
        "vmull.u16 q9, d1, d25",
        "vmlal.u16 q9, d5, d26",
        "vshrn.i32 d1, q9, #8",
        "vmull.u16 q8, d0, d27",
        "vmull.u16 q9, d1, d28",
        "vshrn.i32 d0, q8, #16",
        "vshrn.i32 d1, q9, #16",
        "vmul.i16 d0, d0, d29",
        "vadd.u16 d0, d0, d1",
        "vst1.16 {{d0}}, [r4]",
        "vmull.u16 q8, d2, d25",
        "vmlal.u16 q8, d6, d26",
        "vshrn.i32 d0, q8, #8",
        "vmull.u16 q9, d3, d25",
        "vmlal.u16 q9, d7, d26",
        "vshrn.i32 d1, q9, #8",
        "vmull.u16 q8, d0, d27",
        "vmull.u16 q9, d1, d28",
        "vshrn.i32 d0, q8, #16",
        "vshrn.i32 d1, q9, #16",
        "vmul.i16 d0, d0, d29",
        "vadd.u16 d0, d0, d1",
        "add r9, r4, #8",
        "vst1.16 {{d0}}, [r9]",
        // scalar gather 8 packed (dy,du,dv) entries into buf[16..48]
        "ldrh r7, [r4, #0]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #16]",
        "ldrh r7, [r4, #2]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #20]",
        "ldrh r7, [r4, #4]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #24]",
        "ldrh r7, [r4, #6]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #28]",
        "ldrh r7, [r4, #8]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #32]",
        "ldrh r7, [r4, #10]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #36]",
        "ldrh r7, [r4, #12]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #40]",
        "ldrh r7, [r4, #14]",
        "ldr r8, [r3, r7, lsl #2]",
        "str r8, [r4, #44]",
        // blend: load YUYV and deinterleaved LUT bytes
        "vld4.8 {{d0, d1, d2, d3}}, [r2]",
        "add r9, r4, #16",
        "vld4.8 {{d4, d5, d6, d7}}, [r9]",
        "vaddl.u8 q8, d0, d2",
        "vshr.u16 q8, q8, #1",
        "vmovn.i16 d7, q8",
        "vmull.u8 q8, d7, d24",
        "vshrn.i16 d7, q8, #8",
        "vmvn d7, d7",
        "vmvn d16, d0",
        "vmull.u8 q8, d16, d4",
        "vrshrn.i16 d16, q8, #8",
        "vadd.u8 d0, d0, d16",
        "vmvn d16, d2",
        "vmull.u8 q8, d16, d4",
        "vrshrn.i16 d16, q8, #8",
        "vadd.u8 d2, d2, d16",
        "vmovl.u8 q15, d7",
        "vmovl.s8 q8, d5",
        "vmul.i16 q8, q8, q15",
        "vshr.s16 q8, q8, #8",
        "vmax.s16 q8, q8, q11",
        "vmovl.u8 q9, d1",
        "vadd.s16 q9, q9, q8",
        "vqmovun.s16 d1, q9",
        "vmovl.s8 q8, d6",
        "vmul.i16 q8, q8, q15",
        "vshr.s16 q8, q8, #8",
        "vmax.s16 q8, q8, q11",
        "vmovl.u8 q9, d3",
        "vadd.s16 q9, q9, q8",
        "vqmovun.s16 d3, q9",
        "vst4.8 {{d0, d1, d2, d3}}, [r2]",
        "add r0, r0, #32",
        "add r1, r1, #32",
        "add r2, r2, #32",
        "subs r5, r5, #1",
        "bne 1b",
        inout("r0") pa as usize as u32 => _,
        inout("r1") pb as usize as u32 => _,
        inout("r2") yp as usize as u32 => _,
        in("r3") lut as usize as u32,
        inout("r4") bp as usize as u32 => _,
        inout("r5") blocks as usize as u32 => _,
        in("r10") BLEND_CONSTS.as_ptr() as usize as u32,
        out("r7") _,
        out("r8") _,
        out("r9") _,
        out("r12") _,
        options(nostack),
    );
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
unsafe fn iir_vert_row_sh1(prev: *const u16, curr: *mut u16) {
    core::arch::asm!(
        ".fpu neon",
        "mov r3, #45",
        "1:",
        "vld1.16 {{d0}}, [{prev}]!",
        "vld1.16 {{d1}}, [{curr}]",
        "vmovl.u16 q8, d0",
        "vmovl.u16 q9, d1",
        "vsub.i32 q9, q9, q8",
        "vshr.s32 q9, q9, #1",
        "vadd.i32 q8, q8, q9",
        "vmovn.i32 d2, q8",
        "vst1.16 {{d2}}, [{curr}]!",
        "subs r3, r3, #1",
        "bne 1b",
        prev = inout(reg) prev => _,
        curr = inout(reg) curr => _,
        out("r3") _,
        options(nostack),
    );
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
unsafe fn iir_vert_row_sh2(prev: *const u16, curr: *mut u16) {
    core::arch::asm!(
        ".fpu neon",
        "mov r3, #45",
        "1:",
        "vld1.16 {{d0}}, [{prev}]!",
        "vld1.16 {{d1}}, [{curr}]",
        "vmovl.u16 q8, d0",
        "vmovl.u16 q9, d1",
        "vsub.i32 q9, q9, q8",
        "vshr.s32 q9, q9, #2",
        "vadd.i32 q8, q8, q9",
        "vmovn.i32 d2, q8",
        "vst1.16 {{d2}}, [{curr}]!",
        "subs r3, r3, #1",
        "bne 1b",
        prev = inout(reg) prev => _,
        curr = inout(reg) curr => _,
        out("r3") _,
        options(nostack),
    );
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
pub(crate) unsafe fn expand_row_720_neon(ip: *const u16, op: *const u16, dp: *mut u16) {
    // First and last pairs pass through unweighted; blocks cover cells 0..176 (44x4).
    *dp = *ip;
    *dp.add(1) = *op;
    let src_i = ip as usize as u32;
    let src_o = op as usize as u32;
    let dst = dp.add(2) as usize as u32;
    core::arch::asm!(
        ".fpu neon",
        "mov r3, #44",
        "1:",
        "vld1.16 {{d0}}, [{pi}]",
        "add r12, {pi}, #2",
        "vld1.16 {{d1}}, [r12]",
        "vld1.16 {{d2}}, [{po}]",
        "add r12, {po}, #2",
        "vld1.16 {{d3}}, [r12]",
        "vmovl.u16 q8, d0",
        "vmovl.u16 q9, d1",
        "vmovl.u16 q10, d2",
        "vmovl.u16 q11, d3",
        "vadd.i32 q12, q8, q8",
        "vadd.i32 q12, q12, q8",
        "vadd.i32 q12, q12, q9",
        "vshrn.i32 d4, q12, #2",
        "vadd.i32 q12, q9, q9",
        "vadd.i32 q12, q12, q9",
        "vadd.i32 q12, q12, q8",
        "vshrn.i32 d6, q12, #2",
        "vadd.i32 q12, q10, q10",
        "vadd.i32 q12, q12, q10",
        "vadd.i32 q12, q12, q11",
        "vshrn.i32 d5, q12, #2",
        "vadd.i32 q12, q11, q11",
        "vadd.i32 q12, q12, q11",
        "vadd.i32 q12, q12, q10",
        "vshrn.i32 d7, q12, #2",
        "vst4.16 {{d4, d5, d6, d7}}, [{dst}]",
        "add {pi}, {pi}, #8",
        "add {po}, {po}, #8",
        "add {dst}, {dst}, #32",
        "subs r3, r3, #1",
        "bne 1b",
        pi = inout(reg) src_i => _,
        po = inout(reg) src_o => _,
        dst = inout(reg) dst => _,
        out("r3") _,
        out("r12") _,
        options(nostack),
    );
    // Remaining cells 176..179 and final passthrough pair.
    let mut ia = u32::from(*ip.add(176));
    let mut oa = u32::from(*op.add(176));
    let mut k = 176usize;
    while k < 179 {
        let ib = u32::from(*ip.add(k + 1));
        let ob = u32::from(*op.add(k + 1));
        let p1 = dp.add(k * 4 + 2);
        *p1 = ((3 * ia + ib) >> 2) as u16;
        *p1.add(1) = ((3 * oa + ob) >> 2) as u16;
        let p2 = dp.add(k * 4 + 4);
        *p2 = ((ia + 3 * ib) >> 2) as u16;
        *p2.add(1) = ((oa + 3 * ob) >> 2) as u16;
        ia = ib;
        oa = ob;
        k += 1;
    }
    *dp.add(359 * 2) = *ip.add(179);
    *dp.add(359 * 2 + 1) = *op.add(179);
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[repr(C)]
struct BlendBuildConsts {
    idx: [u16; 8],
    coeffs: [[i16; 8]; 9],
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
static BLEND_BUILD_CONSTS: BlendBuildConsts = BlendBuildConsts {
    idx: [0, 1, 2, 3, 4, 5, 6, 7],
    coeffs: [
        [77; 8], [150; 8], [29; 8], [-43; 8], [-85; 8], [128; 8], [128; 8], [-107; 8], [-21; 8],
    ],
};

/// Builds 8 consecutive tint-LUT entries `(dy, du_raw, dv_raw, 0)` in NEON 16-bit lanes.
/// `params` holds `[hi_tin_r, hi_tin_g, hi_tin_b, tout_r, tout_g, tout_b]`.
///
/// # Safety
/// `out` must be writable for 8 `u32` entries; `params` must be valid.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
pub(crate) unsafe fn build_blend8_neon(out: *mut u32, ho: u32, params: *const u16) {
    let c = core::ptr::addr_of!(BLEND_BUILD_CONSTS) as usize as u32;
    core::arch::asm!(
        ".fpu neon",
        // q0 = idx[0..8], q8 = ho vector, q1 = step/temp
        "vld1.16 {{d0, d1}}, [{c}]",
        "vdup.16 d16, {ho}",
        "vdup.16 d17, {ho}",
        "vadd.u16 q8, q0, q8",
        "add r3, {c}, #16",
        // hr in q10
        "ldrh r2, [{p}, #0]",
        "vdup.16 d20, r2",
        "vdup.16 d21, r2",
        "ldrh r2, [{p}, #6]",
        "vdup.16 d18, r2",
        "vdup.16 d19, r2",
        "vmul.i16 q9, q8, q9",
        "vqadd.u16 q10, q10, q9",
        "vshr.u16 q10, q10, #8",
        // hg in q11
        "ldrh r2, [{p}, #2]",
        "vdup.16 d22, r2",
        "vdup.16 d23, r2",
        "ldrh r2, [{p}, #8]",
        "vdup.16 d18, r2",
        "vdup.16 d19, r2",
        "vmul.i16 q9, q8, q9",
        "vqadd.u16 q11, q11, q9",
        "vshr.u16 q11, q11, #8",
        // hb in q12
        "ldrh r2, [{p}, #4]",
        "vdup.16 d24, r2",
        "vdup.16 d25, r2",
        "ldrh r2, [{p}, #10]",
        "vdup.16 d18, r2",
        "vdup.16 d19, r2",
        "vmul.i16 q9, q8, q9",
        "vqadd.u16 q12, q12, q9",
        "vshr.u16 q12, q12, #8",
        // dy in q13
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmul.i16 q13, q10, q1",
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmla.i16 q13, q11, q1",
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmla.i16 q13, q12, q1",
        "vshr.u16 q13, q13, #8",
        // du in q14
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmul.i16 q14, q10, q1",
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmla.i16 q14, q11, q1",
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmla.i16 q14, q12, q1",
        "vshr.s16 q14, q14, #8",
        // dv in q15
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmul.i16 q15, q10, q1",
        "vld1.16 {{d2, d3}}, [r3]",
        "add r3, r3, #16",
        "vmla.i16 q15, q11, q1",
        "vld1.16 {{d2, d3}}, [r3]",
        "vmla.i16 q15, q12, q1",
        "vshr.s16 q15, q15, #8",
        // narrow to 8 bytes each and interleave [dy, du, dv, 0]
        "vmovn.i16 d2, q13",
        "vmovn.i16 d3, q14",
        "vmovn.i16 d4, q15",
        "veor d5, d5, d5",
        "vst4.8 {{d2, d3, d4, d5}}, [{out}]",
        c = in(reg) c,
        ho = in(reg) ho,
        p = in(reg) params,
        out = in(reg) out,
        out("r2") _,
        out("r3") _,
        options(nostack),
    );
}

/// Safe ARMv7-A dispatch for the vertical IIR (returns false when scalar fallback is required).
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub(crate) fn iir_exp_vert_q8_arm(buf: &mut [u16; 21600], shift: u32) -> bool {
    match shift {
        1 => {
            unsafe {
                iir_exp_vert_const_arm::<1>(buf);
            }
            true
        }
        2 => {
            unsafe {
                iir_exp_vert_const_arm::<2>(buf);
            }
            true
        }
        _ => false,
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
unsafe fn iir_exp_vert_const_arm<const SHIFT: u32>(buf: &mut [u16; 21600]) {
    for y in 1..120usize {
        let (prev, curr) = buf.split_at_mut(y * 180);
        let p_row = &prev[(y - 1) * 180..];
        let c_row = &mut curr[..180];
        match SHIFT {
            1 => iir_vert_row_sh1(p_row.as_ptr(), c_row.as_mut_ptr()),
            _ => iir_vert_row_sh2(p_row.as_ptr(), c_row.as_mut_ptr()),
        }
    }
    for y in (0..119usize).rev() {
        let (head, tail) = buf.split_at_mut((y + 1) * 180);
        let c_row = &mut head[y * 180..];
        let n_row = &tail[..180];
        match SHIFT {
            1 => iir_vert_row_sh1(n_row.as_ptr(), c_row.as_mut_ptr()),
            _ => iir_vert_row_sh2(n_row.as_ptr(), c_row.as_mut_ptr()),
        }
    }
}
