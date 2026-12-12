//! `#![no_std]` `unsafe` raw-pointer kernels verified under Google `cargo-anneal`
//! MIR Profile v2 (`formal/anneal_v2/request.json`, `SpecsV2`).
//!
//! Every `unsafe` function in this module has a machine-checked Profile v2 `SpecsV2`
//! specification and `BehaviorV2` proof establishing pointer validity, alignment,
//! bounds, initialization, exact return value, and caller-memory preservation.

/// Reads a single 32-bit word from a verified aligned memory address (e.g., LUT binary
/// header / SDRAM metadata word).
///
/// # Safety
/// `p` must point to a live, 4-byte aligned, initialized `u32` allocation.
#[inline(always)]
pub unsafe fn load_lut_word_u32(p: *const u32) -> u32 {
    unsafe { *p }
}
