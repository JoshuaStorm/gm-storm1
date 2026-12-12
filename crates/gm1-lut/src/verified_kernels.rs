//! Pure `#![no_std]` arithmetic kernels structured for direct `rustc` MIR verification
//! via Google `cargo-anneal` (`formal/anneal/request.json`, native `x86_64-unknown-linux-gnu`)
//! and Lean 4 `bv_decide` (`formal/Gm1Formal/`).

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
