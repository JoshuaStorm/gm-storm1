//! ARMv7-A NEON kernels for the YUYV glitch hot paths.
//!
//! All helpers use only caller-saved NEON registers (`d0..d7`, `d16..d31`); the
//! `cegis_arm.py` ABI audit rejects any `d8..d15` / `q4..q7` use. Integer results
//! are bit-for-bit identical to the scalar reference loops in `glitch.rs`.
#![allow(dead_code)]

#[cfg(all(target_arch = "arm", target_os = "none"))]
const ROUND16: [u16; 8] = [128; 8];

/// Applies the PIN MATRIX transform (`lerp_u8(v, short_bus_byte(v, topo), mix)`)
/// to `blocks * 32` bytes of YUYV data, 16 pixels per iteration.
///
/// `base` selects the topology triple: Y lanes use `base`, U `base+1`, V `base+2`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
pub(crate) unsafe fn pin_matrix_span_neon(
    ptr: *mut u8,
    blocks: usize,
    base: u32,
    mix: u32,
) -> bool {
    if blocks == 0 || mix == 0 {
        return true;
    }
    if mix >= 256 {
        return false;
    }
    let inv8 = [(256 - mix) as u8; 8];
    let m8 = [mix as u8; 8];
    match base & 3 {
        0 => pin_span_8_base0(ptr, blocks, inv8.as_ptr(), m8.as_ptr()),
        1 => pin_span_8_base1(ptr, blocks, inv8.as_ptr(), m8.as_ptr()),
        2 => pin_span_8_base2(ptr, blocks, inv8.as_ptr(), m8.as_ptr()),
        _ => pin_span_8_base3(ptr, blocks, inv8.as_ptr(), m8.as_ptr()),
    }
    true
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
unsafe fn pin_span_8_base0(ptr: *mut u8, cnt: usize, inv: *const u8, mul: *const u8) {
    core::arch::asm!(
            ".fpu neon",
            "vld1.16 {{d20, d21}}, [{rnd}]",
            "vld1.8 {{d22}}, [{inv}]",
            "vld1.8 {{d23}}, [{mul}]",
            "vmov.u8 d26, #64",
            "vmov.u8 d27, #32",
            "vmov.u8 d28, #128",
            "vmov.u8 d29, #8",
            "vmov.u8 d30, #16",
            "vmov.u8 d7, #140",
            "1:",
            "vld4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "vshl.i8 d5, d0, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d0, #2",
            "vand d6, d6, d27",
            "vorr d4, d0, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d0, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d0, q8",
            "vshr.u8 d5, d1, #2",
            "vand d5, d1, d5",
            "vshl.i8 d5, d5, #4",
            "vand d5, d5, d28",
            "vshl.i8 d6, d1, #1",
            "vand d6, d6, d26",
            "veor d4, d1, d5",
            "vorr d4, d4, d6",
            "vmull.u8 q8, d1, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d1, q8",
            "vshl.i8 d5, d2, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d2, #2",
            "vand d6, d6, d27",
            "vorr d4, d2, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d2, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d2, q8",
            "vshl.i8 d5, d3, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d3, #2",
            "vand d6, d6, d30",
            "vorr d4, d5, d6",
            "vorr d5, d26, d30",
            "vbic d5, d3, d5",
            "vorr d4, d4, d5",
            "vcgt.u8 d5, d3, d7",
            "vand d5, d5, d29",
            "vorr d4, d4, d5",
            "vmull.u8 q8, d3, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d3, q8",
            "vst4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "add {ptr}, {ptr}, #32",
            "subs {cnt}, {cnt}, #1",
            "bne 1b",
            ptr = inout(reg) ptr => _,
            cnt = inout(reg) cnt => _,
            rnd = in(reg) ROUND16.as_ptr(),
            inv = in(reg) inv,
            mul = in(reg) mul,
            options(nostack),
    );
}
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
unsafe fn pin_span_8_base1(ptr: *mut u8, cnt: usize, inv: *const u8, mul: *const u8) {
    core::arch::asm!(
            ".fpu neon",
            "vld1.16 {{d20, d21}}, [{rnd}]",
            "vld1.8 {{d22}}, [{inv}]",
            "vld1.8 {{d23}}, [{mul}]",
            "vmov.u8 d26, #64",
            "vmov.u8 d27, #32",
            "vmov.u8 d28, #128",
            "vmov.u8 d29, #8",
            "vmov.u8 d30, #16",
            "vmov.u8 d7, #140",
            "1:",
            "vld4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "vshr.u8 d5, d0, #2",
            "vand d5, d0, d5",
            "vshl.i8 d5, d5, #4",
            "vand d5, d5, d28",
            "vshl.i8 d6, d0, #1",
            "vand d6, d6, d26",
            "veor d4, d0, d5",
            "vorr d4, d4, d6",
            "vmull.u8 q8, d0, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d0, q8",
            "vshl.i8 d5, d1, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d1, #2",
            "vand d6, d6, d30",
            "vorr d4, d5, d6",
            "vorr d5, d26, d30",
            "vbic d5, d1, d5",
            "vorr d4, d4, d5",
            "vcgt.u8 d5, d1, d7",
            "vand d5, d5, d29",
            "vorr d4, d4, d5",
            "vmull.u8 q8, d1, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d1, q8",
            "vshr.u8 d5, d2, #2",
            "vand d5, d2, d5",
            "vshl.i8 d5, d5, #4",
            "vand d5, d5, d28",
            "vshl.i8 d6, d2, #1",
            "vand d6, d6, d26",
            "veor d4, d2, d5",
            "vorr d4, d4, d6",
            "vmull.u8 q8, d2, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d2, q8",
            "vshl.i8 d5, d3, #3",
            "vand d5, d5, d28",
            "vshl.i8 d6, d3, #1",
            "vand d6, d6, d26",
            "veor d4, d3, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d3, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d3, q8",
            "vst4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "add {ptr}, {ptr}, #32",
            "subs {cnt}, {cnt}, #1",
            "bne 1b",
            ptr = inout(reg) ptr => _,
            cnt = inout(reg) cnt => _,
            rnd = in(reg) ROUND16.as_ptr(),
            inv = in(reg) inv,
            mul = in(reg) mul,
            options(nostack),
    );
}
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
unsafe fn pin_span_8_base2(ptr: *mut u8, cnt: usize, inv: *const u8, mul: *const u8) {
    core::arch::asm!(
            ".fpu neon",
            "vld1.16 {{d20, d21}}, [{rnd}]",
            "vld1.8 {{d22}}, [{inv}]",
            "vld1.8 {{d23}}, [{mul}]",
            "vmov.u8 d26, #64",
            "vmov.u8 d27, #32",
            "vmov.u8 d28, #128",
            "vmov.u8 d29, #8",
            "vmov.u8 d30, #16",
            "vmov.u8 d7, #140",
            "1:",
            "vld4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "vshl.i8 d5, d0, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d0, #2",
            "vand d6, d6, d30",
            "vorr d4, d5, d6",
            "vorr d5, d26, d30",
            "vbic d5, d0, d5",
            "vorr d4, d4, d5",
            "vcgt.u8 d5, d0, d7",
            "vand d5, d5, d29",
            "vorr d4, d4, d5",
            "vmull.u8 q8, d0, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d0, q8",
            "vshl.i8 d5, d1, #3",
            "vand d5, d5, d28",
            "vshl.i8 d6, d1, #1",
            "vand d6, d6, d26",
            "veor d4, d1, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d1, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d1, q8",
            "vshl.i8 d5, d2, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d2, #2",
            "vand d6, d6, d30",
            "vorr d4, d5, d6",
            "vorr d5, d26, d30",
            "vbic d5, d2, d5",
            "vorr d4, d4, d5",
            "vcgt.u8 d5, d2, d7",
            "vand d5, d5, d29",
            "vorr d4, d4, d5",
            "vmull.u8 q8, d2, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d2, q8",
            "vshl.i8 d5, d3, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d3, #2",
            "vand d6, d6, d27",
            "vorr d4, d3, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d3, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d3, q8",
            "vst4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "add {ptr}, {ptr}, #32",
            "subs {cnt}, {cnt}, #1",
            "bne 1b",
            ptr = inout(reg) ptr => _,
            cnt = inout(reg) cnt => _,
            rnd = in(reg) ROUND16.as_ptr(),
            inv = in(reg) inv,
            mul = in(reg) mul,
            options(nostack),
    );
}
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
unsafe fn pin_span_8_base3(ptr: *mut u8, cnt: usize, inv: *const u8, mul: *const u8) {
    core::arch::asm!(
            ".fpu neon",
            "vld1.16 {{d20, d21}}, [{rnd}]",
            "vld1.8 {{d22}}, [{inv}]",
            "vld1.8 {{d23}}, [{mul}]",
            "vmov.u8 d26, #64",
            "vmov.u8 d27, #32",
            "vmov.u8 d28, #128",
            "vmov.u8 d29, #8",
            "vmov.u8 d30, #16",
            "vmov.u8 d7, #140",
            "1:",
            "vld4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "vshl.i8 d5, d0, #3",
            "vand d5, d5, d28",
            "vshl.i8 d6, d0, #1",
            "vand d6, d6, d26",
            "veor d4, d0, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d0, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d0, q8",
            "vshl.i8 d5, d1, #2",
            "vand d5, d5, d26",
            "vshr.u8 d6, d1, #2",
            "vand d6, d6, d27",
            "vorr d4, d1, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d1, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d1, q8",
            "vshl.i8 d5, d2, #3",
            "vand d5, d5, d28",
            "vshl.i8 d6, d2, #1",
            "vand d6, d6, d26",
            "veor d4, d2, d5",
            "veor d4, d4, d6",
            "vmull.u8 q8, d2, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d2, q8",
            "vshr.u8 d5, d3, #2",
            "vand d5, d3, d5",
            "vshl.i8 d5, d5, #4",
            "vand d5, d5, d28",
            "vshl.i8 d6, d3, #1",
            "vand d6, d6, d26",
            "veor d4, d3, d5",
            "vorr d4, d4, d6",
            "vmull.u8 q8, d3, d22",
            "vmull.u8 q9, d4, d23",
            "vadd.i16 q8, q8, q9",
            "vadd.i16 q8, q8, q10",
            "vshr.u16 q8, q8, #8",
            "vmovn.i16 d3, q8",
            "vst4.8 {{d0, d1, d2, d3}}, [{ptr}]",
            "add {ptr}, {ptr}, #32",
            "subs {cnt}, {cnt}, #1",
            "bne 1b",
            ptr = inout(reg) ptr => _,
            cnt = inout(reg) cnt => _,
            rnd = in(reg) ROUND16.as_ptr(),
            inv = in(reg) inv,
            mul = in(reg) mul,
            options(nostack),
    );
}
/// Rotates/zippers the chroma bytes of one YUYV row (16 bytes/iteration).
/// `odd` selects the odd-row phase pattern, matching `glitch_bayer_slip_yuyv`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
pub(crate) unsafe fn bayer_zipper_row_neon(ptr: *mut u8, blocks16: usize, odd: bool) {
    if blocks16 == 0 {
        return;
    }
    let idx: [u8; 8] = [0, 3, 2, 1, 4, 7, 6, 5];
    let mask: [u8; 8] = if odd {
        [0, 0, 0, 0, 0, 0xFF, 0, 0xFF]
    } else {
        [0, 0xFF, 0, 0xFF, 0, 0, 0, 0]
    };
    let ptr = ptr;
    let cnt = blocks16;
    core::arch::asm!(
        ".fpu neon",
        "vld1.8 {{d2}}, [{idx}]",
        "vld1.8 {{d3}}, [{mask}]",
        "1:",
        "vld1.8 {{d0, d1}}, [{ptr}]",
        "vtbl.8 d4, {{d0}}, d2",
        "vtbl.8 d5, {{d1}}, d2",
        "veor d4, d4, d3",
        "veor d5, d5, d3",
        "vst1.8 {{d4, d5}}, [{ptr}]",
        "add {ptr}, {ptr}, #16",
        "subs {cnt}, {cnt}, #1",
        "bne 1b",
        ptr = inout(reg) ptr => _,
        cnt = inout(reg) cnt => _,
        idx = in(reg) idx.as_ptr(),
        mask = in(reg) mask.as_ptr(),
        options(nostack),
    );
}

/// Safe wrapper for the PIN MATRIX NEON span. Returns false when the caller must use its
/// scalar LUT fallback (32-bit-host builds or full-scale `mix == 256`).
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub(crate) fn pin_matrix_span(band: &mut [u8], blocks: usize, base: u32, mix: u32) -> bool {
    if blocks == 0 || mix == 0 || mix >= 256 || band.len() < blocks * 32 {
        return false;
    }
    unsafe { pin_matrix_span_neon(band.as_mut_ptr(), blocks, base, mix) }
}

#[cfg(not(all(target_arch = "arm", target_os = "none")))]
pub(crate) fn pin_matrix_span(_band: &mut [u8], _blocks: usize, _base: u32, _mix: u32) -> bool {
    false
}
