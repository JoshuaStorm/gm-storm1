//! Sobel on packed YUYV. Only overwrite highlighted interior pixels.
use super::{OSD_HEIGHT, OSD_WIDTH};

pub(super) fn paint(yuyv: &[u8], fb: &mut [u32], width: usize, height: usize, color: u32) -> u32 {
    let stride = width * 2;
    let w = width.min(OSD_WIDTH as usize);
    let h = height.min(OSD_HEIGHT as usize);
    let mut hits = 0;
    for y in 1..h - 1 {
        let row = |i: usize| &yuyv[i * stride..i * stride + 2 * w];
        let (top, mid, bottom) = (row(y - 1), row(y), row(y + 1));
        let start = y * OSD_WIDTH as usize;
        let out = &mut fb[start..start + w];
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        let first = {
            // Each group writes eight centers using a 16-luma window. Advance
            // eight at a time and leave the right edge to the scalar loop.
            let groups = (w / 8).saturating_sub(1);
            if groups != 0 {
                // SAFETY: all rows have w pixels. The last load ends at
                // 8*(groups+1) <= w and the last store is at 8*groups < w-1.
                hits += unsafe {
                    sobel8(
                        top.as_ptr(),
                        mid.as_ptr(),
                        bottom.as_ptr(),
                        out.as_mut_ptr().add(1),
                        groups,
                        color,
                    )
                };
            }
            1 + 8 * groups
        };
        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        let first = 1;
        for (x, pixel) in out.iter_mut().enumerate().take(w - 1).skip(first) {
            let k = x * 2;
            let tl = top[k - 2] as i32;
            let tc = top[k] as i32;
            let tr = top[k + 2] as i32;
            let ml = mid[k - 2] as i32;
            let mr = mid[k + 2] as i32;
            let bl = bottom[k - 2] as i32;
            let bc = bottom[k] as i32;
            let br = bottom[k + 2] as i32;
            let gx = tr + 2 * mr + br - tl - 2 * ml - bl;
            let gy = bl + 2 * bc + br - tl - 2 * tc - tr;
            if gx.abs() + gy.abs() > 165 {
                *pixel = color;
                hits += 1;
            }
        }
    }
    hits
}

/// # Safety
/// For 1..=89 groups, each source must have 16*(groups+1) readable bytes.
/// The disjoint destination must have 8*groups initialized writable words.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn sobel8(
    top: *const u8,
    mid: *const u8,
    bottom: *const u8,
    dst: *mut u32,
    groups: usize,
    color: u32,
) -> u32 {
    let hits: u32;
    core::arch::asm!(
        ".fpu neon",
        "veor q3, q3, q3",
        "vld2.8 {{d16,d17}}, [{top}]!",
        "vld2.8 {{d18,d19}}, [{mid}]!",
        "vld2.8 {{d20,d21}}, [{bottom}]!",
        "2:",
        "vmov d0, d16",
        "vmov d2, d18",
        "vmov d4, d20",
        "vld2.8 {{d16,d17}}, [{top}]!",
        "vld2.8 {{d18,d19}}, [{mid}]!",
        "vld2.8 {{d20,d21}}, [{bottom}]!",
        "vext.8 d1, d0, d16, #1",
        "vext.8 d5, d4, d20, #1",
        "vext.8 d17, d0, d16, #2",
        "vext.8 d19, d2, d18, #2",
        "vext.8 d21, d4, d20, #2",
        // A = br-tl, B = tr-bl, gx = A+B+2*(mr-ml), gy = A-B+2*(bc-tc).
        "vsubl.u8 q11, d21, d0",
        "vsubl.u8 q12, d17, d4",
        "vsubl.u8 q13, d19, d2",
        "vsubl.u8 q14, d5, d1",
        "vadd.i16 q15, q11, q12",
        "vsub.i16 q11, q11, q12",
        "vshl.i16 q13, q13, #1",
        "vshl.i16 q14, q14, #1",
        "vadd.i16 q15, q15, q13",
        "vadd.i16 q11, q11, q14",
        "vabs.s16 q15, q15",
        "vabs.s16 q11, q11",
        "vadd.i16 q11, q11, q15",
        "vmov.i16 q12, #165",
        "vcgt.u16 q11, q11, q12",
        // Subtracting a true (all ones) lane adds one to its hit count.
        "vsub.i16 q3, q3, q11",
        "vmovl.s16 q0, d22",
        "vmovl.s16 q1, d23",
        "vld1.32 {{d28-d31}}, [{dst}]",
        "vdup.32 q13, {color}",
        "vbsl q0, q13, q14",
        "vbsl q1, q13, q15",
        "vst1.32 {{d0-d3}}, [{dst}]!",
        "subs {groups}, {groups}, #1",
        "bne 2b",
        "vpaddl.u16 q3, q3",
        "vpadd.u32 d6, d6, d7",
        "vpadd.u32 d6, d6, d6",
        "vmov.32 {hits}, d6[0]",
        top=inout(reg) top=>_, mid=inout(reg) mid=>_, bottom=inout(reg) bottom=>_,
        dst=inout(reg) dst=>_, groups=inout(reg) groups=>_, color=in(reg) color,
        hits=lateout(reg) hits,
        out("q0") _, out("q1") _, out("q2") _, out("q3") _,
        out("q8") _, out("q9") _, out("q10") _, out("q11") _,
        out("q12") _, out("q13") _, out("q14") _, out("q15") _,
        options(nostack),
    );
    hits
}
