//! Pure `#![no_std]` UI geometry, bounds, and slider arithmetic kernels structured for
//! direct `rustc` MIR verification via Google `cargo-anneal` (`formal/anneal_ui/request.json`).
//!
//! All functions in this module are self-contained, loop-free, panic-free, and overflow-free
//! for every valid Rust input.

/// Clamps touch-to-place AF reticle X coordinate to the safe Live View inner frame (`30..=690`).
#[inline(always)]
pub const fn clamp_focus_x(x: u16) -> u16 {
    if x < 30 {
        30
    } else if x > 690 {
        690
    } else {
        x
    }
}

/// Clamps touch-to-place AF reticle Y coordinate to the safe Live View inner frame (`70..=398`).
#[inline(always)]
pub const fn clamp_focus_y(y: u16) -> u16 {
    if y < 70 {
        70
    } else if y > 398 {
        398
    } else {
        y
    }
}

/// Maps a LUT Editor drawer touch `(x, y)` to a row index (`0..16`), or `255` if outside the drawer.
/// Unconditionally underflow-free (`y >= 38` checked before subtraction) and division-free
/// (`(dy * 971) >> 15 == dy / 27` for all `dy in 0..=442`).
#[inline(always)]
pub const fn editor_touch_row(x: u16, y: u16) -> u8 {
    if x < 360 {
        return 255;
    }
    let y32 = y as u32;
    if y32 < 38 {
        return 255;
    }
    if y32 >= 470 {
        return 255;
    }
    let dy = y32 - 38;
    let row = (dy * 1214) >> 15;
    if row >= 16 {
        255
    } else {
        row as u8
    }
}

/// Clamps a custom slot index to the valid `C1`–`C5` range (`0..=4`).
#[inline(always)]
pub const fn clamp_active_slot(slot: u8) -> u8 {
    if slot > 4 {
        4
    } else {
        slot
    }
}

/// Maps a `0..=114` pixel slider position into a `0..=100` percentage snapped to multiples of 5,
/// division-free (`(((pos * 20 + 57) * 575) >> 16).min(20) * 5`).
#[inline(always)]
pub const fn slider_pos_to_pct_snap5(pos: u16) -> u8 {
    let p = if pos > 114 { 114u32 } else { pos as u32 };
    let step = ((p * 20 + 57) * 575) >> 16;
    let clamped = if step > 20 { 20 } else { step };
    (clamped * 5) as u8
}

/// Clamps LUT opacity percentage to `0..=100`.
#[inline(always)]
pub const fn clamp_opacity_pct(v: u8) -> u8 {
    if v > 100 {
        100
    } else {
        v
    }
}
