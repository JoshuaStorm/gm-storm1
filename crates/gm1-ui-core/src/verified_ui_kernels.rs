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

/// Maps a two-tab LUT Editor drawer touch `(x, y)` to a row index (`0..13`), or `255` if outside.
/// Unconditionally overflow-free and division-free (`(dy * 1093) >> 15 == dy / 30` for `dy in 0..390`).
#[inline(always)]
pub const fn editor_touch_row(x: u16, y: u16) -> u8 {
    let dy = (y as i32) - 68;
    let row = (dy * 1093) >> 15;
    let ok_x = if x >= 360 { 1u8 } else { 0u8 };
    let ok_lo = if dy >= 0 { 1u8 } else { 0u8 };
    let ok_hi = if dy < 390 { 1u8 } else { 0u8 };
    let ok_row = if row < 13 { 1u8 } else { 0u8 };
    if (ok_x & ok_lo & ok_hi & ok_row) != 0 {
        row as u8
    } else {
        255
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

/// Identifies the mutable Studio roll-state bytes excluded from saved look digests.
#[inline(always)]
pub const fn studio_is_roll_state(i: usize) -> bool {
    i >= 170 && i < 174
}

/// Maps a Studio drawer cursor to its stored setting byte.
#[inline(always)]
pub const fn studio_setting_index(cursor: usize) -> Option<usize> {
    if cursor < 170 {
        Some(cursor)
    } else if cursor < 176 {
        Some(174 + (cursor - 170))
    } else {
        None
    }
}

/// Identifies stored Studio bytes and the two extended rows pages.
#[inline(always)]
pub const fn studio_is_selectable(cursor: usize) -> bool {
    cursor <= 189
}

/// Central default for a Studio setting byte.
#[inline(always)]
pub const fn studio_default_value(i: usize, centered: bool) -> u8 {
    match i {
        4 | 5 | 82 | 83 => 8,
        84 => 5,
        153 => 1,
        154 => 3,
        155 => 4,
        157 => 3,
        174..=178 => 8,
        _ if centered => 8,
        _ => 0,
    }
}

/// Nibble encoding for a Studio control.
#[inline(always)]
pub const fn studio_encode_value(value: u8, centered: bool) -> u8 {
    let v = if value > 15 { 15 } else { value };
    if centered {
        (v + 8) % 16
    } else {
        v
    }
}

/// Nibble decoding after caller-provided choice clamping.
#[inline(always)]
pub const fn studio_decode_value(raw: u8, max_value: u8, centered: bool) -> u8 {
    let raw = if raw > 15 { 15 } else { raw };
    let mut value = if raw > max_value { max_value } else { raw };
    if centered {
        value = (value + 8) % 16;
    }
    value
}

/// Signed centered-control offset, including the fixed halation tuning range.
#[inline(always)]
pub const fn studio_signed_value(value: u8, centered: bool, halation: bool) -> i16 {
    let value = value as i16;
    if centered || halation {
        value - 8
    } else {
        value
    }
}

/// Maximum choice value, with the persisted variation field's special range.
#[inline(always)]
pub const fn studio_max_value(i: usize, choice_count: usize) -> u8 {
    if i == 157 {
        7
    } else if choice_count == 0 {
        15
    } else {
        (choice_count - 1) as u8
    }
}
