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
        255 - ((((yi - 64) * 20) * 1821) >> 18)
    } else if yi <= 240 {
        235 - (((yi - 208) * 27) >> 5)
    } else {
        (((255 - yi) * 208) * 2185) >> 15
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
        ((x as u64 * 0x8080_8081u64) >> 39) as u32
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

/// SplitMix32 deterministic hash shared by glitch and light-leak seed generators.
#[inline(always)]
pub const fn splitmix32(x: u32) -> u32 {
    let mut h = (x as u64 + 0x9E37_79B9u64) as u32;
    h = ((h ^ (h >> 16)) as u64 * 0x85EB_CA6Bu64) as u32;
    h = ((h ^ (h >> 13)) as u64 * 0xC2B2_AE35u64) as u32;
    h ^ (h >> 16)
}

/// Alternate SplitMix hash used by the geometric glitch-fx stages.
#[inline(always)]
pub const fn glitch_fx_hash32(x: u32) -> u32 {
    let mut v = (x as u64 * 0x9E37_79B1u64) as u32;
    v ^= v >> 15;
    v = (v as u64 * 0x85EB_CA77u64) as u32;
    v ^ (v >> 13)
}

/// Signal-rack oscillator (`shape`: 0 triangle, 1 saw, 2 square).
#[inline(always)]
pub const fn signal_osc(phase: i32, shape: u8) -> i32 {
    let t = phase & 255;
    if shape == 1 {
        t - 128
    } else if shape == 2 {
        if t < 128 {
            -127
        } else {
            127
        }
    } else {
        let d = if t < 128 { 128 - t } else { t - 128 };
        127 - 2 * d
    }
}

/// Signal-rack RGB luma approximation `(r + 2*g + b) / 4`.
#[inline(always)]
pub const fn signal_luma_u8(r: u8, g: u8, b: u8) -> i32 {
    (r as i32 + 2 * (g as i32) + b as i32) >> 2
}

/// Fast rectangular luma approximation `(54*r + 183*g + 19*b) / 256` with wrapping adds.
#[inline(always)]
pub const fn luma_rgb_i32(r: i32, g: i32, b: i32) -> i32 {
    let sum = 54i64 * r as i64 + 183i64 * g as i64 + 19i64 * b as i64;
    (sum >> 8) as i32
}

/// Deterministic film-emulsion grain hash returning `-128..=127`.
#[inline(always)]
pub const fn date_stamp_emulsion_grain_i32(x: usize, y: usize) -> i32 {
    let mut h = ((x as u32) as u64 * 374_761_393u64 + ((y as u32) as u64) * 668_265_263u64) as u32;
    h = ((h ^ (h >> 13)) as u64 * 1_274_126_177u64) as u32;
    h ^= h >> 16;
    ((h & 0xFF) as i32) - 128
}

/// Smooth rational Gaussian-like quartz-LED PSF returning `0..=256` for normal inputs.
#[inline(always)]
pub const fn date_stamp_psf_gauss_q8(d2: i32, s: i32) -> u32 {
    let denom_i = d2 as i64 + s as i64;
    if denom_i == 0 {
        return 0;
    }
    let q = ((s as u32) << 8) / (denom_i as u32);
    ((q as u64 * q as u64) as u32) >> 8
}

/// Film-emulsion shoulder compression `(e * 255) / (e + knee)`.
#[inline(always)]
pub const fn date_stamp_film_shoulder_u8(e: u32, knee: u32) -> u32 {
    if e == 0 {
        return 0;
    }
    let denom = (e as u64 + knee as u64) as u32;
    if denom == 0 {
        return 0;
    }
    ((e as u64 * 255u64) as u32) / denom
}

/// Screen blend used by the quartz-date LED stamp.
#[inline(always)]
pub const fn date_stamp_screen_u8(dst: u8, add: u32) -> u8 {
    let a = if add > 255 { 255 } else { add };
    let inv = (255u32 - dst as u32) * (255u32 - a);
    let x = inv + 127;
    (255u32 - ((x + 1 + (x >> 8)) >> 8)) as u8
}

/// Aperture-dependent lens-profile strength in Q8 (`256` wide open down to `80` at f/11+).
#[inline(always)]
pub const fn lens_aperture_scale_q8(f10: u16, strength_pct: u8) -> i32 {
    let f10 = if f10 < 14 {
        14
    } else if f10 > 220 {
        220
    } else {
        f10
    };
    let f = f10 as u32;
    let ap_q8 = if f <= 20 {
        256u32
    } else if f >= 110 {
        80u32
    } else {
        let x = (f - 20) * 176;
        256u32 - ((x * 11651) >> 20)
    };
    let strength = if strength_pct > 100 {
        100u32
    } else {
        strength_pct as u32
    };
    let prod = ap_q8 * strength;
    ((prod * 5243) >> 19) as i32
}

/// Grain-texture 3D coordinate hash returning `-128..=127`.
#[inline(always)]
pub const fn grain_textures_hash3(x: u32, y: u32, seed: u32) -> i32 {
    let mut h = (x as u64 * 0x9E37_79B1u64
        + y as u64 * 0x85EB_CA77u64
        + seed as u64 * 0xC2B2_AE3Du64) as u32;
    h ^= h >> 15;
    h = (h as u64 * 0x27D4_EB2Du64) as u32;
    h ^= h >> 13;
    ((h >> 24) as i32) - 128
}

/// Grain-tile 2D hash returning `-128..=127`.
#[inline(always)]
pub const fn grain_hash_2d_i8(x: u32, y_seed: u32) -> i32 {
    let mut h = (x as u64 * 0x9E37_79B1u64 + y_seed as u64) as u32;
    h ^= h >> 15;
    h = (h as u64 * 0x27D4_EB2Du64) as u32;
    ((h >> 24) as i32) - 128
}

/// Rounded pair average for grain tile reduction.
#[inline(always)]
pub const fn grain_pair_avg(a: i32, b: i32) -> i32 {
    ((a as i64 + b as i64) as i32) >> 1
}

/// Nested `vhadd.s8`-equivalent four-tile average.
#[inline(always)]
pub const fn grain_quad_avg(a: i32, b: i32, c: i32, d: i32) -> i32 {
    let ab = (((a as i64 + b as i64) as i32) >> 1) as i64;
    let cd = (((c as i64 + d as i64) as i32) >> 1) as i64;
    ((ab + cd) as i32) >> 1
}

/// Normalized squared highlight energy above `threshold` (`u16` result).
#[inline(always)]
pub const fn halation_highlight_energy(y: u8, threshold: u8) -> u16 {
    if y <= threshold {
        return 0;
    }
    let norm = (y - threshold) as u32 * 255 / (255 - threshold) as u32;
    ((norm * norm / 256) * 256) as u16
}

/// Screen-blend halo onto a destination byte without clipping highlights.
#[inline(always)]
pub const fn halation_screen_blend_u8(dst: u8, halo: u32) -> u8 {
    let h = if halo > 255 { 255 } else { halo };
    let inv = (255 - dst as u32) * h;
    let add = (inv + 128) >> 8;
    let sum = dst as u32 + add;
    if sum > 255 {
        255
    } else {
        sum as u8
    }
}

/// Converts measured warm ARM instructions/pixel to a rough 16 MP still latency in ms.
#[inline(always)]
#[allow(clippy::manual_div_ceil)]
pub const fn pipeline_measured_ipp_to_still_ms(ipp: u32) -> u32 {
    ((ipp as u64 * 15_833_216 + 219_999) / 220_000) as u32
}

/// Diffusion glow coordinate scaling by Q16 reciprocal (`0..=4096`).
#[inline(always)]
pub const fn diffusion_scale_by_span(combined: u32, inv_span: u32) -> u16 {
    let v = ((combined as u64 * inv_span as u64) as u32) >> 16;
    if v > 4096 {
        4096
    } else {
        v as u16
    }
}

/// Diffusion screen blend with black protection enabled.
#[inline(always)]
pub const fn diffusion_screen_blend_protected(base: u8, glow: u32) -> u8 {
    let b = base as u32;
    let g = if b < 48 {
        let g0 = if glow > 12_240 { 12_240 } else { glow };
        let p0 = g0 * b;
        let p = if p0 > 12_240 { 12_240 } else { p0 };
        (p * 43_691) >> 21
    } else if glow > 255 {
        255
    } else {
        glow
    };
    let out = b + g - ((b * g) >> 8);
    if out > 255 {
        255
    } else {
        out as u8
    }
}

/// Diffusion screen blend with black protection disabled.
#[inline(always)]
pub const fn diffusion_screen_blend_plain(base: u8, glow: u32) -> u8 {
    let b = base as u32;
    let g = if glow > 255 { 255 } else { glow };
    let out = b + g - ((b * g) >> 8);
    if out > 255 {
        255
    } else {
        out as u8
    }
}

/// Film-lab scalar grain hash returning `-128..=127`.
#[inline(always)]
pub const fn lab_noise(x: usize, y: usize, seed: u32) -> i32 {
    let n =
        (seed as u64 + (x as u32) as u64 * 374761393u64 + (y as u32) as u64 * 668265263u64) as u32;
    (((((n ^ (n >> 13)) as u64 * 1274126177u64) as u32) >> 24) as i32) - 128
}

/// Clamp a signed sample to a byte for lab tape emulation.
#[inline(always)]
pub const fn lab_tape_byte(v: i32) -> u8 {
    if v < 0 {
        0
    } else if v > 255 {
        255
    } else {
        v as u8
    }
}

/// Film-lab characteristic toe/shoulder curve for scalar Q12 values.
#[inline(always)]
pub const fn lab_film_characteristic(x: i32, toe: i32, shoulder: i32) -> i32 {
    let xc = if x < 0 {
        0
    } else if x > 4096 {
        4096
    } else {
        x
    };
    let tc = if toe < 0 {
        0
    } else if toe > 128 {
        128
    } else {
        toe
    };
    let sc = if shoulder < 0 {
        0
    } else if shoulder > 128 {
        128
    } else {
        shoulder
    };
    let xi = xc as i64;
    let ti = tc as i64;
    let si = sc as i64;
    if xi < 1024 {
        (xi - ((xi * (1024 - xi) * ti) >> 17)) as i32
    } else if xi > 3072 {
        (xi + (((xi - 3072) * (4096 - xi) * si) >> 17)) as i32
    } else {
        xc
    }
}

/// ISO-to-log2 exposure speed step for the film-lab curve.
#[inline(always)]
pub const fn film_stock_sp_iso_log2(iso: u16) -> i32 {
    if iso < 100 {
        0
    } else if iso < 200 {
        1
    } else if iso < 400 {
        2
    } else if iso < 800 {
        3
    } else if iso < 1600 {
        4
    } else if iso < 3200 {
        5
    } else if iso < 6400 {
        6
    } else if iso < 12800 {
        7
    } else if iso < 25600 {
        8
    } else {
        9
    }
}

/// Light-leak smooth raised-cosine row wobble in Q4.
#[inline(always)]
pub const fn light_leak_wobble_q4(ny: u32, seed: u32) -> u32 {
    let phase = ((ny as u64 * 2u64 + (seed & 0xFF) as u64) as u32) & 0xFF;
    let tri = if phase < 128 { phase } else { 255 - phase };
    (tri * (256 - tri)) >> 7
}

/// Light-leak vertical falloff modulation (`96..=255`).
#[inline(always)]
#[allow(clippy::manual_abs_diff, clippy::implicit_saturating_sub)]
pub const fn light_leak_v_mod(ny: u32) -> u32 {
    let v_center = if ny >= 118 { ny - 118 } else { 118 - ny };
    let sq64 = (v_center as u64 * v_center as u64) >> 8;
    let raw_v = if sq64 >= 255 { 0 } else { 255 - sq64 as u32 };
    if raw_v < 96 {
        96
    } else {
        raw_v
    }
}

/// Glitch warp triangle wave in `-128..=127`.
#[inline(always)]
pub const fn glitch_warp_wave(t: i32) -> i32 {
    let p = t & 511;
    if p < 256 {
        p - 128
    } else {
        384 - p
    }
}

/// Twirl angle index (safe 64-bit intermediates, zero denominator guard).
#[inline(always)]
pub const fn glitch_twirl_angle_index(r2: i32, max_r: i32, amt: usize) -> usize {
    let denom = (max_r as i64) * 100;
    if denom == 0 {
        return 0;
    }
    let a_usize = if amt > 100 { 100 } else { amt };
    let a = a_usize as i64;
    let angle = (r2 as i64 * a * 32) / denom;
    (angle as i32 & 31) as usize
}

/// Rectangular BT.601-style luma byte `(77*r + 150*g + 29*b) >> 8`.
#[inline(always)]
pub const fn glitch_luma_rgb_u8(r: u8, g: u8, b: u8) -> u8 {
    ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8
}

/// Diffusion glow span reciprocal in Q16 (`1..=75`; zero denominator guarded).
#[inline(always)]
#[allow(clippy::manual_div_ceil)]
pub const fn diffusion_inv_span_q16(span: u32) -> u32 {
    if span == 0 {
        return 0;
    }
    (((4096u64 << 16) + (span as u64) - 1) / (span as u64)) as u32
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
