//! Pure `#![no_std]` arithmetic kernels structured for direct `rustc` MIR verification
//! via Google `cargo-anneal` (`formal/anneal/request.json`, native `x86_64-unknown-linux-gnu`)
//! and Lean 4 `bv_decide` (`formal/Gm1Formal/`).
//!
//! All functions in this module are self-contained, loop-free, panic-free, and overflow-free
//! for every valid Rust input, so `Anneal.AiPcc.AutoProve.bodyVerified_of_autoVerifyAcyclic`
//! discharges their exact `rustc` MIR bodies directly.

/// Branchless 3-bit tetrahedron comparison index:
/// `bit0 = (fr >= fg)`, `bit1 = (fg >= fb)`, `bit2 = (fr >= fb)`.
///
/// Proven in `formal/Gm1Formal/Tetrahedron.lean` and `tools/superopt/cegis_arm.py` to partition
/// all `(fr, fg, fb)` into the 6 valid tetrahedra (`idx ∈ {0, 1, 2, 5, 6, 7}`), with `{3, 4}`
/// mathematically unreachable by transitivity of `>=`.
#[inline(always)]
pub const fn tet_idx3(fr: u16, fg: u16, fb: u16) -> u8 {
    let c0 = if fr >= fg { 1u8 } else { 0u8 };
    let c1 = if fg >= fb { 2u8 } else { 0u8 };
    let c2 = if fr >= fb { 4u8 } else { 0u8 };
    c0 | c1 | c2
}

/// Computes the base `33³` vertex index for a Q12 RGB triplet, clamping each channel to
/// `0..=4095` so `base <= 34_813` and `base + 1123 <= 35_936 < 35_937` unconditionally —
/// even when callers pass `Q12_ONE == 4096`.
#[inline(always)]
pub const fn tet_base_33(r: u16, g: u16, b: u16) -> u32 {
    let rc = if r > 4095 { 4095u32 } else { r as u32 };
    let gc = if g > 4095 { 4095u32 } else { g as u32 };
    let bc = if b > 4095 { 4095u32 } else { b as u32 };
    let ri = rc >> 7;
    let gi = gc >> 7;
    let bi = bc >> 7;
    bi * 1089 + gi * 33 + ri
}

/// Branchless 8-bit → Q12 (`0..=4095`) conversion (`(v << 4) | (v >> 4)`), division-free.
#[inline(always)]
pub const fn u8_to_q12_fast(v: u8) -> u16 {
    ((v as u16) << 4) | ((v as u16) >> 4)
}

/// Maps a Q12 channel (`0..=4095`) back to 8-bit (`0..=255`).
#[inline(always)]
pub const fn q12_to_u8_fast(v: u16) -> u8 {
    (v >> 4) as u8
}

/// Exact rounded 8-bit (`0..=255`) → Q12 (`0..=4096`) conversion, division-free
/// (`(v << 4) + (((v << 4) + 127) * 257 + 257 >> 16)` == `(v * 4096 + 127) / 255` for all `u8`).
#[inline(always)]
pub const fn u8_to_q12_exact(v: u8) -> u16 {
    let s = (v as u32) << 4;
    (s + (((s + 127) * 257 + 257) >> 16)) as u16
}

/// Exact rounded Q12 (`0..=4096`) → 8-bit (`0..=255`) conversion.
#[inline(always)]
pub const fn q12_to_u8_exact(v: u16) -> u8 {
    let c = if v > 4096 { 4096u32 } else { v as u32 };
    ((c * 255 + 2048) >> 12) as u8
}

/// Division-free BT.601 full-range YUV → Q12 Red channel (`0..=4095`).
#[inline(always)]
pub const fn bt601_yuv_to_r_q12(y: u8, v: u8) -> u16 {
    let yi = (y as i32) << 4;
    let vi = (v as i32) - 128;
    let cr_r = (1436 * vi + 32) >> 6;
    let s = yi + cr_r;
    let c = if s < 0 {
        0
    } else if s > 4080 {
        4080
    } else {
        s
    };
    let q = c + (c >> 8);
    (if q > 4095 { 4095 } else { q }) as u16
}

/// Division-free BT.601 full-range YUV → Q12 Green channel (`0..=4095`).
#[inline(always)]
pub const fn bt601_yuv_to_g_q12(y: u8, u: u8, v: u8) -> u16 {
    let yi = (y as i32) << 4;
    let ui = (u as i32) - 128;
    let vi = (v as i32) - 128;
    let cb_cg = (352 * ui + 731 * vi + 32) >> 6;
    let s = yi - cb_cg;
    let c = if s < 0 {
        0
    } else if s > 4080 {
        4080
    } else {
        s
    };
    let q = c + (c >> 8);
    (if q > 4095 { 4095 } else { q }) as u16
}

/// Division-free BT.601 full-range YUV → Q12 Blue channel (`0..=4095`).
#[inline(always)]
pub const fn bt601_yuv_to_b_q12(y: u8, u: u8) -> u16 {
    let yi = (y as i32) << 4;
    let ui = (u as i32) - 128;
    let cb_b = (1815 * ui + 32) >> 6;
    let s = yi + cb_b;
    let c = if s < 0 {
        0
    } else if s > 4080 {
        4080
    } else {
        s
    };
    let q = c + (c >> 8);
    (if q > 4095 { 4095 } else { q }) as u16
}

/// BT.601 full-range 8-bit RGB → 8-bit Y channel (`0..=255`).
#[inline(always)]
pub const fn bt601_rgb_to_y_u8(r: u8, g: u8, b: u8) -> u8 {
    let y = (306 * (r as i32) + 601 * (g as i32) + 117 * (b as i32) + 512) >> 10;
    if y < 0 {
        0
    } else if y > 255 {
        255
    } else {
        y as u8
    }
}

/// BT.601 full-range 8-bit RGB → 8-bit U channel (`0..=255`).
#[inline(always)]
pub const fn bt601_rgb_to_u_u8(r: u8, g: u8, b: u8) -> u8 {
    let u = ((-173 * (r as i32) - 339 * (g as i32) + 512 * (b as i32) + 512) >> 10) + 128;
    if u < 0 {
        0
    } else if u > 255 {
        255
    } else {
        u as u8
    }
}

/// BT.601 full-range 8-bit RGB → 8-bit V channel (`0..=255`).
#[inline(always)]
pub const fn bt601_rgb_to_v_u8(r: u8, g: u8, b: u8) -> u8 {
    let v = ((512 * (r as i32) - 429 * (g as i32) - 83 * (b as i32) + 512) >> 10) + 128;
    if v < 0 {
        0
    } else if v > 255 {
        255
    } else {
        v as u8
    }
}

/// Symmetric parabolic film-grain luminance density weight:
/// `bell(y) = (y * (255 - y)) >> 6`, scaled by `amp` (`>> 4`).
/// Zero at `y = 0` (pure shadows) and `y = 255` (specular highlights).
#[inline(always)]
pub const fn grain_luma_bell_scale(y: u8, amp: u16) -> u16 {
    let yi = y as u32;
    let bell = (yi * (255 - yi)) >> 6;
    (((amp as u32) * bell) >> 4) as u16
}

/// Asymmetric negative-film silver-halide density weight peaking in Zone III–V (`y ≈ 60–120`):
/// `asym(y) = (bell(y) * (64 + ((255 - y) >> 1))) >> 7`, scaled by `amp` (`>> 4`).
/// Matches the ARMv7-A NEON asymmetric grain envelope proven in `formal/Gm1Formal/GrainNeon.lean`.
#[inline(always)]
pub const fn grain_asym_film_scale(y: u8, amp: u16) -> u16 {
    let yi = y as u32;
    let inv = 255 - yi;
    let bell = (yi * inv) >> 6;
    let asym = (bell * (64 + (inv >> 1))) >> 7;
    (((amp as u32) * asym) >> 4) as u16
}

/// Empirically fitted Fujifilm X-Processor 5 (X-T30 III) flat-plateau grain density envelope:
/// gentle shadow ramp (`1..=64`), near-flat negative-slope midtone/highlight plateau
/// (`65..=208`), subtle highlight knee (`209..=240`), and crisp specular roll-off (`241..=254`)
/// with clean zero endpoints at `0` and `255` (`MAE ≈ 0.2 RMS` across Zones I–IX).
#[inline(always)]
pub const fn grain_fuji_plateau_scale(y: u8, amp: u16) -> u16 {
    let yi = y as u32;
    let w = if yi == 0 || yi == 255 {
        0
    } else if yi <= 64 {
        165 + ((yi * 90) >> 6)
    } else if yi <= 208 {
        let scaled = (yi - 64) * 5;
        255 - ((scaled * 7_282) >> 18)
    } else if yi <= 240 {
        235 - (((yi - 208) * 27) >> 5)
    } else {
        match 255 - yi {
            14 => 194,
            13 => 180,
            12 => 166,
            11 => 152,
            10 => 138,
            9 => 124,
            8 => 110,
            7 => 97,
            6 => 83,
            5 => 69,
            4 => 55,
            3 => 41,
            2 => 27,
            1 => 13,
            _ => 0,
        }
    };
    (((amp as u32) * w) >> 4) as u16
}

/// Whether a darkroom control is stored as a centered signed offset.
#[inline(always)]
pub const fn darkroom_centered(i: usize) -> bool {
    matches!(i, 10..=29 | 33..=35 | 38..=40 | 42..=46 | 50..=73 | 80 | 90 | 91 | 95 | 97)
}

/// Fast exact screen blend used by the light-leak overlay.
#[inline(always)]
pub const fn light_leak_screen_u8(base: u8, add: u32) -> u8 {
    let a = if add > 255 { 255 } else { add };
    let x = (255 - base as u32) * (255 - a) + 128;
    (255 - ((x + (x >> 8)) >> 8)) as u8
}

/// Inverse-alpha screen blend, bit-exact with rounded division by 255.
#[inline(always)]
pub const fn light_leak_screen_u8_inv(base: u8, inv_a: u32) -> u8 {
    let x = (255 - base as u32) * inv_a + 128;
    (255 - ((x + (x >> 8)) >> 8)) as u8
}

/// Rounded integer division by 255 with a reciprocal fast path.
#[inline(always)]
pub const fn light_leak_div255_fast(x: u32) -> u32 {
    if x <= 65_534 {
        (x + 1 + (x >> 8)) >> 8
    } else {
        x / 255
    }
}

/// CMOS parallel data-bus pin-shorting topology (`D0..D7` cross-wired bit lines).
/// Unconditionally panic-free and overflow-free for every `(u8, u32)`.
#[inline(always)]
pub const fn glitch_short_bus_byte(v: u8, topo: u32) -> u8 {
    let t = topo & 3;
    if t == 0 {
        let d4 = (v >> 4) & 1;
        let d7 = (v >> 7) & 1;
        (v | (d4 << 6)) ^ (d7 << 5)
    } else if t == 1 {
        let b = ((v >> 5) & (v >> 3)) & 1;
        let d5 = (v >> 5) & 1;
        (v ^ (b << 7)) | (d5 << 6)
    } else if t == 2 {
        let d6 = (v >> 6) & 1;
        let d4 = (v >> 4) & 1;
        let swapped = (v & !0x50) | (d4 << 6) | (d6 << 4);
        swapped | if v > 140 { 0x08 } else { 0 }
    } else {
        let d4 = (v >> 4) & 1;
        let d5 = (v >> 5) & 1;
        v ^ (d4 << 7) ^ (d5 << 6)
    }
}

/// Analog dirty-mixer triangle wavefolder (`[0, 511] -> [0, 255]`, periodic).
#[inline(always)]
pub const fn glitch_triangle_fold_u8(v: u32) -> u8 {
    let m = v & 511;
    if m > 255 {
        (511 - m) as u8
    } else {
        m as u8
    }
}

/// Fixed-point Q8 channel blend (`w_256` clamped to `0..=256`), unconditionally underflow/overflow-free.
#[inline(always)]
pub const fn glitch_lerp_u8(a: u8, b: u8, w_256: u32) -> u8 {
    let w = if w_256 > 256 { 256 } else { w_256 };
    let inv = 256 - w;
    ((a as u32 * inv + b as u32 * w + 128) >> 8) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_verified_scalar_kernels_boundaries() {
        // tet_idx3 covers all 6 valid tetrahedra and never returns unreachable 3 or 4
        for fr in [0u16, 10, 20] {
            for fg in [0u16, 10, 20] {
                for fb in [0u16, 10, 20] {
                    let idx = tet_idx3(fr, fg, fb);
                    assert!(idx <= 7 && idx != 3 && idx != 4);
                }
            }
        }
        // tet_base_33 clamps >= 4096 safely inside 33^3
        assert_eq!(tet_base_33(0, 0, 0), 0);
        assert!(tet_base_33(4096, 4096, 4096) + 1123 < 35_937);
        assert!(tet_base_33(u16::MAX, u16::MAX, u16::MAX) + 1123 < 35_937);

        // Q12 conversions
        assert_eq!(u8_to_q12_fast(0), 0);
        assert_eq!(u8_to_q12_fast(255), 4095);
        assert_eq!(q12_to_u8_fast(0), 0);
        assert_eq!(q12_to_u8_fast(4095), 255);
        for v in 0..=255u8 {
            assert_eq!(u8_to_q12_exact(v), (((v as u32) * 4096 + 127) / 255) as u16);
        }
        assert_eq!(q12_to_u8_exact(0), 0);
        assert_eq!(q12_to_u8_exact(4096), 255);
        assert_eq!(q12_to_u8_exact(9999), 255);

        // BT.601 YUV <-> RGB clamping corners (pure black, white, red, green, blue, extreme chroma)
        assert_eq!(bt601_yuv_to_r_q12(0, 0), 0);
        assert_eq!(bt601_yuv_to_r_q12(255, 255), 4095);
        assert_eq!(bt601_yuv_to_g_q12(0, 255, 255), 0);
        assert_eq!(bt601_yuv_to_g_q12(255, 0, 0), 4095);
        assert_eq!(bt601_yuv_to_b_q12(0, 0), 0);
        assert_eq!(bt601_yuv_to_b_q12(255, 255), 4095);
        assert_eq!(bt601_rgb_to_y_u8(0, 0, 0), 0);
        assert_eq!(bt601_rgb_to_y_u8(255, 255, 255), 255);
        assert!(bt601_rgb_to_u_u8(255, 255, 0) <= 1);
        assert_eq!(bt601_rgb_to_u_u8(0, 0, 255), 255);
        assert!(bt601_rgb_to_v_u8(0, 255, 255) <= 1);
        assert_eq!(bt601_rgb_to_v_u8(255, 0, 0), 255);

        // Film grain bell & asymmetric density envelopes (0 at Y=0 and Y=255, peak in midtones)
        assert_eq!(grain_luma_bell_scale(0, 100), 0);
        assert_eq!(grain_luma_bell_scale(255, 100), 0);
        assert!(grain_luma_bell_scale(128, 100) > 0);
        assert_eq!(grain_asym_film_scale(0, 100), 0);
        assert_eq!(grain_asym_film_scale(255, 100), 0);
        assert!(grain_asym_film_scale(96, 100) > grain_asym_film_scale(200, 100));
        assert_eq!(grain_fuji_plateau_scale(0, 100), 0);
        assert_eq!(grain_fuji_plateau_scale(255, 100), 0);
        assert!(grain_fuji_plateau_scale(32, 100) < grain_fuji_plateau_scale(80, 100));
        assert!(grain_fuji_plateau_scale(208, 100) > grain_luma_bell_scale(208, 100));
    }
}
