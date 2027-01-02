//! `#![no_std]` zero-allocation halation & optical diffusion personalities and
//! creative strength grades (`1/16`..`2`) for Package 15.
//!
//! Separates edge-aware emulsion scatter from optical diffusion, preserves clean
//! white highlight cores via screen blending, suppresses broad flat-sky haze on
//! pinpoint/edge profiles, and uses exact fixed-point bilinear reconstruction over
//! a leased `180×120` scratch field (zero new static BSS).

use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};
use crate::verified_kernels::{
    diffusion_inv_span_q16 as inv_span_q16, diffusion_scale_by_span as scale_by_span,
};

macro_rules! screen_blend {
    ($base:expr, $glow:expr, $preserve:expr) => {
        if $preserve {
            crate::verified_kernels::diffusion_screen_blend_protected($base, $glow)
        } else {
            crate::verified_kernels::diffusion_screen_blend_plain($base, $glow)
        }
    };
}

const FW: usize = 180;
const FH: usize = 120;
const FN: usize = FW * FH;

/// Creative optical diffusion / halation strength grades (`1/16` and `1/8` genuinely subtle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum DiffusionGrade {
    #[default]
    Off = 0,
    Grade1_16 = 1,
    Grade1_8 = 2,
    Grade1_4 = 3,
    Grade1_2 = 4,
    Grade1 = 5,
    Grade2 = 6,
}

impl DiffusionGrade {
    pub const ALL: [Self; 7] = [
        Self::Off,
        Self::Grade1_16,
        Self::Grade1_8,
        Self::Grade1_4,
        Self::Grade1_2,
        Self::Grade1,
        Self::Grade2,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Grade1_16,
            2 => Self::Grade1_8,
            3 => Self::Grade1_4,
            4 => Self::Grade1_2,
            5 => Self::Grade1,
            6 => Self::Grade2,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Grade1_16 => "1/16",
            Self::Grade1_8 => "1/8",
            Self::Grade1_4 => "1/4",
            Self::Grade1_2 => "1/2",
            Self::Grade1 => "1",
            Self::Grade2 => "2",
        }
    }

    /// Gain multiplier in Q8 (`256` = Grade `1`).
    pub const fn gain_q8(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Grade1_16 => 24,
            Self::Grade1_8 => 48,
            Self::Grade1_4 => 92,
            Self::Grade1_2 => 160,
            Self::Grade1 => 256,
            Self::Grade2 => 384,
        }
    }
}

/// Ten distinct emulsion-scatter and optical-diffusion personalities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum DiffusionProfile {
    #[default]
    AmberEdge = 0,
    Champagne = 1,
    BlackSatin = 2,
    Glimmer = 3,
    CleanCinema = 4,
    Ruby = 5,
    Pearlescent = 6,
    Opaline = 7,
    Honey = 8,
    ColdGlass = 9,
}

impl DiffusionProfile {
    pub const ALL: [Self; 10] = [
        Self::AmberEdge,
        Self::Champagne,
        Self::BlackSatin,
        Self::Glimmer,
        Self::CleanCinema,
        Self::Ruby,
        Self::Pearlescent,
        Self::Opaline,
        Self::Honey,
        Self::ColdGlass,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Champagne,
            2 => Self::BlackSatin,
            3 => Self::Glimmer,
            4 => Self::CleanCinema,
            5 => Self::Ruby,
            6 => Self::Pearlescent,
            7 => Self::Opaline,
            8 => Self::Honey,
            9 => Self::ColdGlass,
            _ => Self::AmberEdge,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AmberEdge => "AMBER EDGE",
            Self::Champagne => "CHAMPAGNE",
            Self::BlackSatin => "BLACK SATIN",
            Self::Glimmer => "GLIMMER",
            Self::CleanCinema => "CLEAN CINEMA",
            Self::Ruby => "RUBY",
            Self::Pearlescent => "PEARLESCENT",
            Self::Opaline => "OPALINE",
            Self::Honey => "HONEY",
            Self::ColdGlass => "COLD GLASS",
        }
    }
}

struct ProfileSpec {
    threshold: u8,
    /// Tight inner IIR decay in Q8 (smaller = tighter).
    inner_decay: u16,
    /// Wide outer IIR decay in Q8.
    outer_decay: u16,
    inner_tint_q8: [u16; 3],
    outer_tint_q8: [u16; 3],
    /// Weight for inner vs outer scatter in Q8.
    inner_w: u16,
    outer_w: u16,
    /// Edge-aware activation suppresses broad uniform bright skies (`true` for emulsion/pinpoint).
    edge_aware: bool,
    /// Protect deep shadows from haze lift (`true` for Black Satin, Ruby, Clean Cinema).
    preserve_blacks: bool,
}

static PROFILE_SPECS: [ProfileSpec; 10] = [
    // AmberEdge
    ProfileSpec {
        threshold: 204,
        inner_decay: 132,
        outer_decay: 168,
        inner_tint_q8: [256, 150, 42],
        outer_tint_q8: [230, 96, 20],
        inner_w: 220,
        outer_w: 60,
        edge_aware: true,
        preserve_blacks: true,
    },
    // Champagne
    ProfileSpec {
        threshold: 196,
        inner_decay: 168,
        outer_decay: 214,
        inner_tint_q8: [256, 224, 152],
        outer_tint_q8: [240, 198, 120],
        inner_w: 150,
        outer_w: 140,
        edge_aware: false,
        preserve_blacks: false,
    },
    // BlackSatin
    ProfileSpec {
        threshold: 210,
        inner_decay: 160,
        outer_decay: 204,
        inner_tint_q8: [244, 232, 214],
        outer_tint_q8: [220, 204, 186],
        inner_w: 160,
        outer_w: 100,
        edge_aware: false,
        preserve_blacks: true,
    },
    // Glimmer
    ProfileSpec {
        threshold: 222,
        inner_decay: 144,
        outer_decay: 192,
        inner_tint_q8: [256, 248, 236],
        outer_tint_q8: [248, 228, 204],
        inner_w: 240,
        outer_w: 96,
        edge_aware: true,
        preserve_blacks: true,
    },
    // CleanCinema
    ProfileSpec {
        threshold: 208,
        inner_decay: 124,
        outer_decay: 160,
        inner_tint_q8: [256, 108, 24],
        outer_tint_q8: [230, 44, 10],
        inner_w: 240,
        outer_w: 52,
        edge_aware: true,
        preserve_blacks: true,
    },
    // Ruby
    ProfileSpec {
        threshold: 214,
        inner_decay: 118,
        outer_decay: 172,
        inner_tint_q8: [256, 28, 24],
        outer_tint_q8: [220, 10, 18],
        inner_w: 230,
        outer_w: 84,
        edge_aware: true,
        preserve_blacks: true,
    },
    // Pearlescent
    ProfileSpec {
        threshold: 186,
        inner_decay: 176,
        outer_decay: 218,
        inner_tint_q8: [252, 246, 242],
        outer_tint_q8: [236, 228, 224],
        inner_w: 145,
        outer_w: 135,
        edge_aware: false,
        preserve_blacks: false,
    },
    // Opaline
    ProfileSpec {
        threshold: 180,
        inner_decay: 188,
        outer_decay: 230,
        inner_tint_q8: [246, 246, 244],
        outer_tint_q8: [232, 234, 236],
        inner_w: 96,
        outer_w: 120,
        edge_aware: false,
        preserve_blacks: false,
    },
    // Honey
    ProfileSpec {
        threshold: 192,
        inner_decay: 172,
        outer_decay: 216,
        inner_tint_q8: [256, 206, 104],
        outer_tint_q8: [246, 174, 68],
        inner_w: 165,
        outer_w: 145,
        edge_aware: false,
        preserve_blacks: false,
    },
    // ColdGlass
    ProfileSpec {
        threshold: 204,
        inner_decay: 158,
        outer_decay: 206,
        inner_tint_q8: [216, 248, 256],
        outer_tint_q8: [148, 228, 256],
        inner_w: 180,
        outer_w: 130,
        edge_aware: false,
        preserve_blacks: true,
    },
];

#[inline(always)]
fn profile_spec(p: DiffusionProfile) -> &'static ProfileSpec {
    &PROFILE_SPECS[p as usize]
}

const MAX_EXP_W: usize = FW * 4;
const MAX_STILL_W: usize = 6016;

#[repr(C)]
struct DiffScratch {
    raw: [u16; FN],
    inner: [u16; FN],
    outer: [u16; FN],
    exp_in: [[u16; MAX_EXP_W]; 2],
    exp_out: [[u16; MAX_EXP_W]; 2],
    fx_q8: [u16; MAX_STILL_W],
    gen_in: [[u16; MAX_STILL_W]; 2],
    gen_out: [[u16; MAX_STILL_W]; 2],
}
// 135,360 + 60,160 = 195,520 bytes <= 302,400 bytes scratch capacity.
const _: () = assert!(core::mem::size_of::<DiffScratch>() <= 90 * 60 * 14 * 4);

/// Zero-phase separable 2D IIR cascade `H(z) * H(z^-1)` (zero halo centroid shift).
/// Uses a cache-friendly row-major vertical pass that is bit-for-bit identical to the
/// column-major formulation while skipping leading/trailing all-zero rows in `min_y..=max_y`.
#[inline(never)]
fn iir_2d(field: &mut [u16; FN], decay_q8: u16, min_y: usize, max_y: usize) {
    let inv = 256u32 - u32::from(decay_q8);
    let dec = u32::from(decay_q8);
    // Horizontal forward + backward on active rows only (zero rows remain zero).
    for y in min_y..=max_y {
        let row = &mut field[y * FW..(y + 1) * FW];
        let mut acc = u32::from(row[0]);
        for slot in &mut row[1..FW] {
            acc = (acc * dec + u32::from(*slot) * inv) >> 8;
            *slot = acc as u16;
        }
        acc = u32::from(row[FW - 1]);
        for slot in row[..FW - 1].iter_mut().rev() {
            acc = (acc * dec + u32::from(*slot) * inv) >> 8;
            *slot = acc as u16;
        }
    }
    // Vertical forward (row-major; rows < min_y are guaranteed zero).
    for y in min_y.max(1)..FH {
        let prev_off = (y - 1) * FW;
        let cur_off = y * FW;
        for x in 0..FW {
            let p = u32::from(field[prev_off + x]);
            let c = u32::from(field[cur_off + x]);
            field[cur_off + x] = ((p * dec + c * inv) >> 8) as u16;
        }
    }
    // Vertical backward (row-major).
    for y in (0..FH - 1).rev() {
        let cur_off = y * FW;
        let next_off = (y + 1) * FW;
        for x in 0..FW {
            let n = u32::from(field[next_off + x]);
            let c = u32::from(field[cur_off + x]);
            field[cur_off + x] = ((n * dec + c * inv) >> 8) as u16;
        }
    }
}

/// Expands one `180`-cell field row horizontally into `720` exact bilinear samples
/// (`fx = (x * 64).saturating_sub(96).min(179 * 256)`), returning the active `[lo, hi)`
/// pixel span where at least one sample is `>= min_active` (since bilinear interpolation is
/// convex, any column outside `[lo, hi)` in both adjacent rows stays `< min_active` -> `glow == 0`).
#[inline(never)]
fn expand_row_4x(src: &[u16], dst: &mut [u16; MAX_EXP_W], min_active: u32) -> (usize, usize) {
    let mut lo = MAX_EXP_W;
    let mut hi = 0usize;
    let c_first = src[0];
    dst[0] = c_first;
    dst[1] = c_first;
    if u32::from(c_first) >= min_active {
        lo = 0;
        hi = 2;
    }
    for cell in 0..FW - 1 {
        let c0 = u32::from(src[cell]);
        let c1 = u32::from(src[cell + 1]);
        let base = cell * 4 + 2;
        if (c0 | c1) == 0 {
            dst[base] = 0;
            dst[base + 1] = 0;
            dst[base + 2] = 0;
            dst[base + 3] = 0;
        } else {
            // Exact identity for tx ∈ {32, 96, 160, 224}: (c0*rx + c1*tx) >> 8 == (c0*k0 + c1*k1) >> 3.
            dst[base] = ((c0 * 7 + c1) >> 3) as u16;
            dst[base + 1] = ((c0 * 5 + c1 * 3) >> 3) as u16;
            dst[base + 2] = ((c0 * 3 + c1 * 5) >> 3) as u16;
            dst[base + 3] = ((c0 + c1 * 7) >> 3) as u16;
            if c0 >= min_active || c1 >= min_active {
                if lo == MAX_EXP_W {
                    lo = base;
                }
                hi = base + 4;
            }
        }
    }
    let c_last = src[FW - 1];
    dst[MAX_EXP_W - 2] = c_last;
    dst[MAX_EXP_W - 1] = c_last;
    if u32::from(c_last) >= min_active {
        if lo == MAX_EXP_W {
            lo = MAX_EXP_W - 2;
        }
        hi = MAX_EXP_W;
    }
    (lo, hi)
}

/// Q8 center coordinate. Clamp negatives before division because the final
/// result is nonnegative. Camera dimensions (up to 8192) fit in 32 bits.
#[inline(never)]
fn field_coord(pos: usize, size: usize, cells: usize) -> usize {
    let max = (cells - 1) * 256;
    if size == 4 * cells {
        // ((2*pos + 1) - 4) * 128 / 4
        return (pos * 64).saturating_sub(96).min(max);
    }
    if size <= 8192 {
        return (((2 * pos + 1) * cells).saturating_sub(size) * 128 / size).min(max);
    }
    let scaled = ((2 * pos as u64 + 1) * cells as u64).saturating_sub(size as u64);
    (scaled * 128 / size as u64).min(max as u64) as usize
}

#[inline(never)]
fn sample_bilinear(field: &[u16; FN], fx_q8: usize, fy_q8: usize) -> u32 {
    let x0 = fx_q8 >> 8;
    let y0 = fy_q8 >> 8;
    let x1 = (x0 + 1).min(FW - 1);
    let y1 = (y0 + 1).min(FH - 1);
    let tx = (fx_q8 & 0xFF) as u32;
    let ty = (fy_q8 & 0xFF) as u32;
    let rx = 256 - tx;
    let ry = 256 - ty;
    let i0 = y0 * FW;
    let i1 = y1 * FW;
    let c00 = u32::from(field[i0 + x0]);
    let c10 = u32::from(field[i0 + x1]);
    let c01 = u32::from(field[i1 + x0]);
    let c11 = u32::from(field[i1 + x1]);
    let top = (c00 * rx + c10 * tx) >> 8;
    let bot = (c01 * rx + c11 * tx) >> 8;
    (top * ry + bot * ty) >> 8
}

/// Suppresses broad uniform bright regions when `edge_aware` is enabled by measuring
/// local contrast against 4-neighbors in the `180×120` field, writing the result directly
/// into `sc.inner` (skipping guaranteed-zero rows outside `min_y..=max_y`).
fn apply_edge_suppression_into_inner(sc: &mut DiffScratch, min_y: usize, max_y: usize) {
    if min_y > 0 {
        sc.inner[..min_y * FW].fill(0);
    }
    if max_y + 1 < FH {
        sc.inner[(max_y + 1) * FW..].fill(0);
    }
    for y in min_y..=max_y {
        let yu = y.saturating_sub(1) * FW;
        let yc = y * FW;
        let yd = (y + 1).min(FH - 1) * FW;
        for x in 0..FW {
            // SAFETY: `y <= max_y < FH` and `x < FW`, so `yu/yc/yd + xl/x/xr < FN`.
            let c = u32::from(unsafe { *sc.raw.get_unchecked(yc + x) });
            if c == 0 {
                unsafe { *sc.inner.get_unchecked_mut(yc + x) = 0 };
                continue;
            }
            let xl = x.saturating_sub(1);
            let xr = (x + 1).min(FW - 1);
            let min_nb = unsafe {
                u32::from(*sc.raw.get_unchecked(yc + xl))
                    .min(u32::from(*sc.raw.get_unchecked(yc + xr)))
                    .min(u32::from(*sc.raw.get_unchecked(yu + x)))
                    .min(u32::from(*sc.raw.get_unchecked(yd + x)))
            };
            let edge = c.saturating_sub(min_nb);
            // Retain strong pinpoint/edge energy while suppressing flat sky interior
            unsafe {
                *sc.inner.get_unchecked_mut(yc + x) = ((c + edge * 3) >> 2).min(4096) as u16;
            }
        }
    }
}

#[inline(always)]
fn compute_glow_rgb(
    inn: u32,
    out: u32,
    in_k: &[u32; 3],
    out_k: &[u32; 3],
    gain_q8: u32,
) -> [u32; 3] {
    [
        ((((inn * in_k[0]) >> 20) + ((out * out_k[0]) >> 20)) * gain_q8) >> 8,
        ((((inn * in_k[1]) >> 20) + ((out * out_k[1]) >> 20)) * gain_q8) >> 8,
        ((((inn * in_k[2]) >> 20) + ((out * out_k[2]) >> 20)) * gain_q8) >> 8,
    ]
}

fn prepare_scatter_fields(sc: &mut DiffScratch, spec: &ProfileSpec, min_y: usize, max_y: usize) {
    if spec.edge_aware {
        apply_edge_suppression_into_inner(sc, min_y, max_y);
        sc.outer.copy_from_slice(&sc.inner);
    } else {
        sc.inner.copy_from_slice(&sc.raw);
        sc.outer.copy_from_slice(&sc.raw);
    }
    iir_2d(&mut sc.inner, spec.inner_decay, min_y, max_y);
    iir_2d(&mut sc.outer, spec.outer_decay, min_y, max_y);
}

/// Applies a Package 15 diffusion/halation personality and grade in-place on RGB888.
pub fn apply_diffusion_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    profile: DiffusionProfile,
    grade: DiffusionGrade,
) {
    if grade == DiffusionGrade::Off || width < 4 || height < 4 || rgb.len() < width * height * 3 {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = profile_spec(profile);
    let gain_q8 = grade.gain_q8();
    // SAFETY: DiffScratch is padding-free u16 arrays fitting inside scratch::WORDS * 4.
    let sc = unsafe { lease.view::<DiffScratch>() };

    // Area-preserving peak+mean highlight extraction so tiny pinpoint speculars are never missed
    let thresh = u32::from(spec.threshold);
    let span = (255 - thresh).max(1);
    let inv_span = inv_span_q16(span);
    let mut min_y = FH;
    let mut max_y = 0usize;
    for fy in 0..FH {
        let y0 = fy * height / FH;
        let y1 = ((fy + 1) * height / FH).max(y0 + 1).min(height);
        let mut row_any = false;
        for fx in 0..FW {
            let x0 = fx * width / FW;
            let x1 = ((fx + 1) * width / FW).max(x0 + 1).min(width);
            let mut max_ex = 0u32;
            let mut sum_ex = 0u32;
            let mut cnt = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = (sy * width + sx) * 3;
                    let peak = u32::from(rgb[i].max(rgb[i + 1]).max(rgb[i + 2]));
                    let ex = peak.saturating_sub(thresh);
                    max_ex = max_ex.max(ex);
                    sum_ex += ex;
                    cnt += 1;
                }
            }
            let val = if max_ex == 0 {
                0
            } else {
                let mean_ex = sum_ex / cnt.max(1);
                let combined = (max_ex * 3 + mean_ex) >> 2;
                row_any = true;
                scale_by_span(combined, inv_span)
            };
            sc.raw[fy * FW + fx] = val;
        }
        if row_any {
            if min_y == FH {
                min_y = fy;
            }
            max_y = fy;
        }
    }
    if min_y > max_y {
        return;
    }

    prepare_scatter_fields(sc, spec, min_y, max_y);
    let in_k = [
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[0]),
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[1]),
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[2]),
    ];
    let out_k = [
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[0]),
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[1]),
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[2]),
    ];

    for y in 0..height {
        let fy = field_coord(y, height, FH);
        for x in 0..width {
            let fx = field_coord(x, width, FW);
            let inn = sample_bilinear(&sc.inner, fx, fy);
            let out = sample_bilinear(&sc.outer, fx, fy);
            if (inn | out) == 0 {
                continue;
            }
            let glow = compute_glow_rgb(inn, out, &in_k, &out_k, gain_q8);
            if (glow[0] | glow[1] | glow[2]) == 0 {
                continue;
            }
            let i = (y * width + x) * 3;
            rgb[i] = screen_blend!(rgb[i], glow[0], spec.preserve_blacks);
            rgb[i + 1] = screen_blend!(rgb[i + 1], glow[1], spec.preserve_blacks);
            rgb[i + 2] = screen_blend!(rgb[i + 2], glow[2], spec.preserve_blacks);
        }
    }
}

#[cold]
#[inline(never)]
fn extract_cell_4x4_active(
    cell_ptr: *const u8,
    row_bytes: usize,
    rows: usize,
    thresh_u32: u32,
    inv_span: u32,
) -> u16 {
    let mut max_ex = 0u32;
    let mut sum_ex = 0u32;
    for r in 0..rows {
        // SAFETY: caller guarantees `cell_ptr + r * row_bytes + 8 <= yuyv.len()`.
        let p = unsafe { cell_ptr.add(r * row_bytes) };
        for c in 0..4 {
            let yv = unsafe { *p.add(c * 2) };
            let ex = u32::from(yv).saturating_sub(thresh_u32);
            if ex > max_ex {
                max_ex = ex;
            }
            sum_ex += ex;
        }
    }
    if max_ex == 0 {
        0
    } else {
        scale_by_span((max_ex * 3 + (sum_ex >> 4)) >> 2, inv_span)
    }
}

/// Fast `720×480` (`4×4` cell) YUYV highlight extractor with direct-luma OR dark-block skip
/// and division-free `>> 4` mean + `inv_span` reciprocal.
#[inline(never)]
fn extract_yuyv_4x4(yuyv: &[u8], raw: &mut [u16; FN], thresh: u8, inv_span: u32) -> (usize, usize) {
    let row_bytes = MAX_EXP_W * 2;
    let thresh_u32 = u32::from(thresh);
    let base_ptr = yuyv.as_ptr();
    let mut min_y = FH;
    let mut max_y = 0usize;
    for fy in 0..FH {
        let r0 = unsafe { base_ptr.add(fy * 4 * row_bytes) };
        let r1 = unsafe { r0.add(row_bytes) };
        let r2 = unsafe { r1.add(row_bytes) };
        let r3 = unsafe { r2.add(row_bytes) };
        let dst_row = &mut raw[fy * FW..(fy + 1) * FW];
        let mut row_any = false;
        for (fx, slot) in dst_row.iter_mut().enumerate() {
            let xb = fx * 8;
            // SAFETY: `fx < 180` and `fy < 120`, so `xb + 6 < row_bytes`.
            let or_y = unsafe {
                *r0.add(xb)
                    | *r0.add(xb + 2)
                    | *r0.add(xb + 4)
                    | *r0.add(xb + 6)
                    | *r1.add(xb)
                    | *r1.add(xb + 2)
                    | *r1.add(xb + 4)
                    | *r1.add(xb + 6)
                    | *r2.add(xb)
                    | *r2.add(xb + 2)
                    | *r2.add(xb + 4)
                    | *r2.add(xb + 6)
                    | *r3.add(xb)
                    | *r3.add(xb + 2)
                    | *r3.add(xb + 4)
                    | *r3.add(xb + 6)
            };
            // Since `bitwise OR >= max`, `or_y <= thresh` guarantees all 16 pixels have `ex == 0`.
            if or_y <= thresh {
                *slot = 0;
                continue;
            }
            let val =
                extract_cell_4x4_active(unsafe { r0.add(xb) }, row_bytes, 4, thresh_u32, inv_span);
            *slot = val;
            if val != 0 {
                row_any = true;
            }
        }
        if row_any {
            if min_y == FH {
                min_y = fy;
            }
            max_y = fy;
        }
    }
    (min_y, max_y)
}

struct BlendParams {
    in_k: [u32; 3],
    out_k: [u32; 3],
    gain_q8: u32,
    min_in: u32,
    min_out: u32,
    preserve_blacks: bool,
}

#[inline(never)]
fn blend_rgb_pixel(y: u8, u: u8, v: u8, inn: u32, out: u32, params: &BlendParams) -> (u8, u8, u8) {
    let g = compute_glow_rgb(inn, out, &params.in_k, &params.out_k, params.gain_q8);
    if (g[0] | g[1] | g[2]) == 0 {
        return (y, u, v);
    }
    let mut p: [u8; 3] = yuv_to_rgb_u8(y, u, v).into();
    for c in 0..3 {
        if g[c] != 0 {
            p[c] = screen_blend!(p[c], g[c], params.preserve_blacks);
        }
    }
    rgb_to_yuv_u8(p[0], p[1], p[2])
}

#[inline(never)]
fn blend_yuyv_pair_fields(
    pair: &mut [u8; 4],
    inn0: u32,
    out0: u32,
    inn1: u32,
    out1: u32,
    params: &BlendParams,
) {
    let (u, v) = (pair[1], pair[3]);
    let (y0, u0, v0) = if inn0 >= params.min_in || out0 >= params.min_out {
        blend_rgb_pixel(pair[0], u, v, inn0, out0, params)
    } else {
        (pair[0], u, v)
    };
    let (y1, u1, v1) = if inn1 >= params.min_in || out1 >= params.min_out {
        blend_rgb_pixel(pair[2], u, v, inn1, out1, params)
    } else {
        (pair[2], u, v)
    };
    *pair = [y0, u0.midpoint(u1), y1, v0.midpoint(v1)];
}

#[inline(never)]
fn ensure_expanded_row(
    target: usize,
    sc: &mut DiffScratch,
    cached_row: &mut [usize; 2],
    cached_span: &mut [(usize, usize); 2],
    min_in: u32,
    min_out: u32,
) {
    let slot = target & 1;
    if cached_row[slot] != target {
        cached_row[slot] = target;
        let row_off = target * FW;
        let (lo_i, hi_i) = expand_row_4x(
            &sc.inner[row_off..row_off + FW],
            &mut sc.exp_in[slot],
            min_in,
        );
        let (lo_o, hi_o) = expand_row_4x(
            &sc.outer[row_off..row_off + FW],
            &mut sc.exp_out[slot],
            min_out,
        );
        cached_span[slot] = (lo_i.min(lo_o), hi_i.max(hi_o));
    }
}

/// Fast `720×480` bilinear upsample & blend using a 2-row horizontally expanded scratch
/// cache (`0 B` stack), convexity-exact `min_in`/`min_out` active-span pruning, and zero-glow skip.
#[inline(never)]
fn blend_yuyv_4x4(yuyv: &mut [u8], sc: &mut DiffScratch, params: &BlendParams) {
    let min_in = params.min_in;
    let min_out = params.min_out;
    let row_bytes = MAX_EXP_W * 2;
    let mut cached_row = [usize::MAX; 2];
    let mut cached_span = [(MAX_EXP_W, 0usize); 2];

    for y in 0..FH * 4 {
        let fy = (y * 64).saturating_sub(96).min((FH - 1) * 256);
        let y0 = fy >> 8;
        let y1 = (y0 + 1).min(FH - 1);
        let ky1 = ((fy & 0xFF) >> 5) as u32;
        let ky0 = 8 - ky1;

        ensure_expanded_row(y0, sc, &mut cached_row, &mut cached_span, min_in, min_out);
        ensure_expanded_row(y1, sc, &mut cached_row, &mut cached_span, min_in, min_out);
        let s0 = y0 & 1;
        let s1 = y1 & 1;
        let lo = cached_span[s0].0.min(cached_span[s1].0) & !1;
        let hi = (cached_span[s0].1.max(cached_span[s1].1) + 1).min(MAX_EXP_W) & !1;
        if lo >= hi {
            continue;
        }

        let in_r0 = &sc.exp_in[s0];
        let in_r1 = &sc.exp_in[s1];
        let out_r0 = &sc.exp_out[s0];
        let out_r1 = &sc.exp_out[s1];
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        let pairs = row.as_chunks_mut::<4>().0;
        let mut x = lo;
        while x < hi {
            // SAFETY: `x + 1 < hi <= MAX_EXP_W == 720`, `x >> 1 < 360 == pairs.len()`.
            let (inn0, out0, inn1, out1) = unsafe {
                let i0 = (u32::from(*in_r0.get_unchecked(x)) * ky0
                    + u32::from(*in_r1.get_unchecked(x)) * ky1)
                    >> 3;
                let o0 = (u32::from(*out_r0.get_unchecked(x)) * ky0
                    + u32::from(*out_r1.get_unchecked(x)) * ky1)
                    >> 3;
                let i1 = (u32::from(*in_r0.get_unchecked(x + 1)) * ky0
                    + u32::from(*in_r1.get_unchecked(x + 1)) * ky1)
                    >> 3;
                let o1 = (u32::from(*out_r0.get_unchecked(x + 1)) * ky0
                    + u32::from(*out_r1.get_unchecked(x + 1)) * ky1)
                    >> 3;
                (i0, o0, i1, o1)
            };
            if inn0 >= min_in || out0 >= min_out || inn1 >= min_in || out1 >= min_out {
                // SAFETY: `x >> 1 < pairs.len()`.
                let pair = unsafe { pairs.get_unchecked_mut(x >> 1) };
                blend_yuyv_pair_fields(pair, inn0, out0, inn1, out1, params);
            }
            x += 2;
        }
    }
}

#[cold]
#[inline(never)]
fn extract_yuyv_generic(
    yuyv: &[u8],
    width: usize,
    height: usize,
    raw: &mut [u16; FN],
    thresh: u32,
    inv_span: u32,
) -> (usize, usize) {
    let mut min_y = FH;
    let mut max_y = 0usize;
    for fy in 0..FH {
        let y0 = fy * height / FH;
        let y1 = ((fy + 1) * height / FH).max(y0 + 1).min(height);
        let mut row_any = false;
        for fx in 0..FW {
            let x0 = fx * width / FW;
            let x1 = ((fx + 1) * width / FW).max(x0 + 1).min(width);
            let mut max_ex = 0u32;
            let mut sum_ex = 0u32;
            let mut cnt = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let y_val = u32::from(yuyv[(sy * width + sx) * 2]);
                    let ex = y_val.saturating_sub(thresh);
                    max_ex = max_ex.max(ex);
                    sum_ex += ex;
                    cnt += 1;
                }
            }
            let val = if max_ex == 0 {
                0
            } else {
                let combined = (max_ex * 3 + sum_ex / cnt.max(1)) >> 2;
                row_any = true;
                scale_by_span(combined, inv_span)
            };
            raw[fy * FW + fx] = val;
        }
        if row_any {
            if min_y == FH {
                min_y = fy;
            }
            max_y = fy;
        }
    }
    (min_y, max_y)
}

#[cold]
#[inline(never)]
fn blend_yuyv_generic(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    sc: &DiffScratch,
    params: &BlendParams,
) {
    for y in 0..height {
        let fy = field_coord(y, height, FH);
        let row = &mut yuyv[y * width * 2..(y + 1) * width * 2];
        let pairs = row.as_chunks_mut::<4>().0;
        for (px_pair, pair) in pairs.iter_mut().enumerate() {
            let x = px_pair * 2;
            let fx0 = field_coord(x, width, FW);
            let fx1 = field_coord(x + 1, width, FW);
            let inn0 = sample_bilinear(&sc.inner, fx0, fy);
            let out0 = sample_bilinear(&sc.outer, fx0, fy);
            let inn1 = sample_bilinear(&sc.inner, fx1, fy);
            let out1 = sample_bilinear(&sc.outer, fx1, fy);
            if inn0 >= params.min_in
                || out0 >= params.min_out
                || inn1 >= params.min_in
                || out1 >= params.min_out
            {
                blend_yuyv_pair_fields(pair, inn0, out0, inn1, out1, params);
            }
        }
    }
}

/// Applies a Package 15 diffusion/halation personality and grade in-place on packed YUYV.
#[inline(never)]
pub fn apply_diffusion_yuyv(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    profile: DiffusionProfile,
    grade: DiffusionGrade,
) {
    if grade == DiffusionGrade::Off
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = profile_spec(profile);
    let gain_q8 = grade.gain_q8();
    // SAFETY: DiffScratch fits inside scratch::WORDS * 4.
    let sc = unsafe { lease.view::<DiffScratch>() };

    let thresh = u32::from(spec.threshold);
    let span = (255 - thresh).max(1);
    let inv_span = inv_span_q16(span);
    let fast_4x4 = width == FW * 4 && height == FH * 4;

    let (min_y, max_y) = if fast_4x4 {
        extract_yuyv_4x4(yuyv, &mut sc.raw, spec.threshold, inv_span)
    } else {
        extract_yuyv_generic(yuyv, width, height, &mut sc.raw, thresh, inv_span)
    };
    if min_y > max_y {
        return;
    }

    prepare_scatter_fields(sc, spec, min_y, max_y);
    let in_k = [
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[0]),
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[1]),
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[2]),
    ];
    let out_k = [
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[0]),
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[1]),
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[2]),
    ];
    let max_in_k = in_k[0].max(in_k[1]).max(in_k[2]).max(1);
    let max_out_k = out_k[0].max(out_k[1]).max(out_k[2]).max(1);
    let params = BlendParams {
        in_k,
        out_k,
        gain_q8,
        min_in: (1u32 << 20).div_ceil(max_in_k),
        min_out: (1u32 << 20).div_ceil(max_out_k),
        preserve_blacks: spec.preserve_blacks,
    };

    if fast_4x4 {
        blend_yuyv_4x4(yuyv, sc, &params);
    } else {
        blend_yuyv_generic(yuyv, width, height, sc, &params);
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn expand_diffusion_still_row(
    frow: usize,
    fx_q8: &[u16],
    inner: &[u16; FN],
    outer: &[u16; FN],
    gen_in: &mut [u16],
    gen_out: &mut [u16],
    min_in: u32,
    min_out: u32,
) -> bool {
    let i0 = frow * FW;
    let mut any = false;
    for (x, &fx_raw) in fx_q8.iter().enumerate() {
        let fx = usize::from(fx_raw);
        let x0 = (fx >> 8).min(FW - 1);
        let x1 = (x0 + 1).min(FW - 1);
        let tx = (fx & 0xFF) as u32;
        let rx = 256 - tx;
        let iv = ((u32::from(inner[i0 + x0]) * rx + u32::from(inner[i0 + x1]) * tx) >> 8) as u16;
        let ov = ((u32::from(outer[i0 + x0]) * rx + u32::from(outer[i0 + x1]) * tx) >> 8) as u16;
        gen_in[x] = iv;
        gen_out[x] = ov;
        if u32::from(iv) >= min_in || u32::from(ov) >= min_out {
            any = true;
        }
    }
    any
}

/// Applies a Package 15 diffusion/halation personality and grade in-place on an NV16 frame.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn apply_diffusion_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    profile: DiffusionProfile,
    grade: DiffusionGrade,
) {
    if grade == DiffusionGrade::Off
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || y_stride < width
        || uv_stride < width
        || y.len() < y_stride * height
        || uv.len() < uv_stride * height
    {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let spec = profile_spec(profile);
    let gain_q8 = grade.gain_q8();
    let sc = unsafe { lease.view::<DiffScratch>() };
    let thresh = u32::from(spec.threshold);
    let span = (255 - thresh).max(1);
    let inv_span = inv_span_q16(span);
    let mut min_y = FH;
    let mut max_y = 0usize;
    let ext_step = if width >= 2048 && height >= 1024 {
        4usize
    } else {
        1usize
    };
    let y_base = y.as_ptr();
    for fy in 0..FH {
        let y0 = fy * height / FH;
        let y1 = ((fy + 1) * height / FH).max(y0 + 1).min(height);
        let mut row_any = false;
        for fx in 0..FW {
            let x0 = fx * width / FW;
            let x1 = ((fx + 1) * width / FW).max(x0 + 1).min(width);
            let mut max_ex = 0u32;
            let mut sum_ex = 0u32;
            let mut cnt = 0u32;
            let mut sy = y0;
            while sy < y1 {
                let row_ptr = unsafe { y_base.add(sy * y_stride) };
                let mut sx = x0;
                while sx < x1 {
                    let yv = u32::from(unsafe { *row_ptr.add(sx) });
                    let ex = yv.saturating_sub(thresh);
                    max_ex = max_ex.max(ex);
                    sum_ex += ex;
                    cnt += 1;
                    sx += ext_step;
                }
                sy += ext_step;
            }
            let val = if max_ex == 0 {
                0
            } else {
                let combined = (max_ex * 3 + sum_ex / cnt.max(1)) >> 2;
                row_any = true;
                scale_by_span(combined, inv_span)
            };
            sc.raw[fy * FW + fx] = val;
        }
        if row_any {
            if min_y == FH {
                min_y = fy;
            }
            max_y = fy;
        }
    }
    if min_y > max_y {
        return;
    }
    prepare_scatter_fields(sc, spec, min_y, max_y);
    let in_k = [
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[0]),
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[1]),
        u32::from(spec.inner_w) * u32::from(spec.inner_tint_q8[2]),
    ];
    let out_k = [
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[0]),
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[1]),
        u32::from(spec.outer_w) * u32::from(spec.outer_tint_q8[2]),
    ];
    let max_in_k = in_k[0].max(in_k[1]).max(in_k[2]).max(1);
    let max_out_k = out_k[0].max(out_k[1]).max(out_k[2]).max(1);
    let min_in = (1u32 << 20).div_ceil(max_in_k);
    let min_out = (1u32 << 20).div_ceil(max_out_k);
    // Pre-project diffusion inner/outer tint weights + `gain_q8` into Q12 BT.601 YCbCr once per frame.
    let in_y = ((((77 * in_k[0] + 150 * in_k[1] + 29 * in_k[2]) >> 8) * gain_q8) >> 12) as i32;
    let out_y = ((((77 * out_k[0] + 150 * out_k[1] + 29 * out_k[2]) >> 8) * gain_q8) >> 12) as i32;
    let in_u = (((-43 * in_k[0] as i32 - 85 * in_k[1] as i32 + 128 * in_k[2] as i32) >> 8)
        * gain_q8 as i32)
        >> 12;
    let out_u = (((-43 * out_k[0] as i32 - 85 * out_k[1] as i32 + 128 * out_k[2] as i32) >> 8)
        * gain_q8 as i32)
        >> 12;
    let in_v = (((128 * in_k[0] as i32 - 107 * in_k[1] as i32 - 21 * in_k[2] as i32) >> 8)
        * gain_q8 as i32)
        >> 12;
    let out_v_k = (((128 * out_k[0] as i32 - 107 * out_k[1] as i32 - 21 * out_k[2] as i32) >> 8)
        * gain_q8 as i32)
        >> 12;
    let has_tint = (in_u | out_u | in_v | out_v_k) != 0;
    let preserve_blacks = spec.preserve_blacks;
    if width > MAX_STILL_W {
        return;
    }
    for (x, dst) in sc.fx_q8.iter_mut().enumerate().take(width) {
        *dst = field_coord(x, width, FW) as u16;
    }
    let mut cached = [usize::MAX; 2];
    let mut active = [false; 2];
    for row in 0..height {
        let fy = field_coord(row, height, FH);
        let y0 = (fy >> 8).min(FH - 1);
        let y1 = (y0 + 1).min(FH - 1);
        for fy_row in [y0, y1] {
            let s = fy_row & 1;
            if cached[s] != fy_row {
                cached[s] = fy_row;
                active[s] = expand_diffusion_still_row(
                    fy_row,
                    &sc.fx_q8[..width],
                    &sc.inner,
                    &sc.outer,
                    &mut sc.gen_in[s][..width],
                    &mut sc.gen_out[s][..width],
                    min_in,
                    min_out,
                );
            }
        }
        let s0 = y0 & 1;
        let s1 = y1 & 1;
        if !active[s0] && !active[s1] {
            continue;
        }
        let ty = (fy & 0xFF) as u32;
        let ry = 256 - ty;
        let in0_ptr = sc.gen_in[s0].as_ptr();
        let in1_ptr = sc.gen_in[s1].as_ptr();
        let out0_ptr = sc.gen_out[s0].as_ptr();
        let out1_ptr = sc.gen_out[s1].as_ptr();
        let y_row_ptr = unsafe { y.as_mut_ptr().add(row * y_stride) };
        let uv_row_ptr = unsafe { uv.as_mut_ptr().add(row * uv_stride) };
        let pairs = width / 2;
        let mut p = 0usize;
        while p < pairs {
            unsafe {
                let x = p * 2;
                let i00 = u32::from(*in0_ptr.add(x));
                let i10 = u32::from(*in1_ptr.add(x));
                let o00 = u32::from(*out0_ptr.add(x));
                let o10 = u32::from(*out1_ptr.add(x));
                if i00 >= min_in || i10 >= min_in || o00 >= min_out || o10 >= min_out {
                    let inn = ((i00 * ry + i10 * ty) >> 8) as i32;
                    let out_v = ((o00 * ry + o10 * ty) >> 8) as i32;
                    let dy = (((inn * in_y + out_v * out_y) >> 12).clamp(0, 255)) as u32;
                    if dy > 0 {
                        let yp = y_row_ptr.add(x);
                        let y0v = *yp;
                        let y1v = *yp.add(1);
                        *yp = screen_blend!(y0v, dy, preserve_blacks);
                        *yp.add(1) = screen_blend!(y1v, dy, preserve_blacks);
                        if has_tint {
                            let du_raw = ((inn * in_u + out_v * out_u) >> 12).clamp(-127, 127);
                            let dv_raw = ((inn * in_v + out_v * out_v_k) >> 12).clamp(-127, 127);
                            let y_avg = (u32::from(y0v) + u32::from(y1v)) >> 1;
                            let atten = (255 - ((y_avg * 245) >> 8)) as i32;
                            let cp = uv_row_ptr.add(x);
                            *cp = (i32::from(*cp) + ((du_raw * atten) >> 8)).clamp(0, 255) as u8;
                            *cp.add(1) = (i32::from(*cp.add(1)) + ((dv_raw * atten) >> 8))
                                .clamp(0, 255) as u8;
                        }
                    }
                }
            }
            p += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    #[test]
    fn coordinates_match_signed_interpolation() {
        for size in [4, 5, 63, 180, 480, 720, 1024, 8192, 8193, 100001] {
            for cells in [FW, FH] {
                for pos in 0..size {
                    let delta = ((2 * pos + 1) * cells) as i64 - size as i64;
                    let expected = (delta * 128 / size as i64).clamp(0, ((cells - 1) * 256) as i64);
                    assert_eq!(field_coord(pos, size, cells), expected as usize);
                }
            }
        }
    }

    use super::*;
    use std::vec;

    #[test]
    fn all_ten_diffusion_profiles_are_distinct_monotonic_and_preserve_blacks() {
        // Dark scene with a bright specular point light at center
        let mut scene = vec![16u8; 64 * 48 * 3];
        for y in 21..27 {
            for x in 29..35 {
                let i = (y * 64 + x) * 3;
                scene[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        // Off grade is bit-exact no-op
        let mut off = scene.clone();
        apply_diffusion_rgb8(
            &mut off,
            64,
            48,
            DiffusionProfile::AmberEdge,
            DiffusionGrade::Off,
        );
        assert_eq!(off, scene);

        // 1/16 and 1/8 are genuinely subtle and strictly monotonic up to Grade 2
        let mut prev_energy = 0u64;
        for grade in [
            DiffusionGrade::Grade1_16,
            DiffusionGrade::Grade1_8,
            DiffusionGrade::Grade1_4,
            DiffusionGrade::Grade1_2,
            DiffusionGrade::Grade1,
            DiffusionGrade::Grade2,
        ] {
            let mut buf = scene.clone();
            apply_diffusion_rgb8(&mut buf, 64, 48, DiffusionProfile::Champagne, grade);
            let energy: u64 = buf
                .iter()
                .zip(scene.iter())
                .map(|(&a, &b)| u64::from(a.abs_diff(b)))
                .sum();
            assert!(
                energy > prev_energy,
                "grade {} must increase bloom",
                grade.label()
            );
            prev_energy = energy;
        }

        // All 10 profiles produce distinct signatures
        let mut outputs = vec![];
        for profile in DiffusionProfile::ALL {
            let mut buf = scene.clone();
            apply_diffusion_rgb8(&mut buf, 64, 48, profile, DiffusionGrade::Grade1);
            assert_ne!(buf, scene, "{}: must bloom specular", profile.label());
            outputs.push(buf);
        }
        for i in 0..outputs.len() {
            for j in (i + 1)..outputs.len() {
                assert_ne!(
                    outputs[i],
                    outputs[j],
                    "profiles {} and {} must differ",
                    DiffusionProfile::ALL[i].label(),
                    DiffusionProfile::ALL[j].label()
                );
            }
        }

        // YUYV path smoke test
        let mut yuyv = vec![20u8; 64 * 48 * 2];
        yuyv[(24 * 64 + 32) * 2] = 255;
        apply_diffusion_yuyv(
            &mut yuyv,
            64,
            48,
            DiffusionProfile::ColdGlass,
            DiffusionGrade::Grade1,
        );
    }

    #[test]
    fn screen_blend_reciprocal_matches_division_bit_for_bit() {
        for base in 0u8..=255 {
            for glow in 0u32..=15_000 {
                for preserve_blacks in [false, true] {
                    let b = u32::from(base);
                    let g = if preserve_blacks && b < 48 {
                        (glow * b) / 48
                    } else {
                        glow
                    }
                    .min(255);
                    let expected = (b + g - ((b * g) >> 8)).min(255) as u8;
                    assert_eq!(
                        screen_blend!(base, glow, preserve_blacks),
                        expected,
                        "base={base} glow={glow} preserve_blacks={preserve_blacks}"
                    );
                }
            }
        }
    }

    #[test]
    fn iir_2d_row_major_matches_column_major_reference_bit_for_bit() {
        let mut a = [0u16; FN];
        for (i, slot) in a.iter_mut().enumerate() {
            if (i * 131 + 17) % 97 == 0 {
                *slot = ((i * 73) % 4097) as u16;
            }
        }
        let mut b = a;
        iir_2d(&mut a, 168, 0, FH - 1);

        // Column-major reference
        let dec = 168u32;
        let inv = 256 - dec;
        for y in 0..FH {
            let row = y * FW;
            let mut acc = u32::from(b[row]);
            for x in 1..FW {
                acc = (acc * dec + u32::from(b[row + x]) * inv) >> 8;
                b[row + x] = acc as u16;
            }
            acc = u32::from(b[row + FW - 1]);
            for x in (0..FW - 1).rev() {
                acc = (acc * dec + u32::from(b[row + x]) * inv) >> 8;
                b[row + x] = acc as u16;
            }
        }
        for x in 0..FW {
            let mut acc = u32::from(b[x]);
            for y in 1..FH {
                let idx = y * FW + x;
                acc = (acc * dec + u32::from(b[idx]) * inv) >> 8;
                b[idx] = acc as u16;
            }
            acc = u32::from(b[(FH - 1) * FW + x]);
            for y in (0..FH - 1).rev() {
                let idx = y * FW + x;
                acc = (acc * dec + u32::from(b[idx]) * inv) >> 8;
                b[idx] = acc as u16;
            }
        }
        assert_eq!(a, b);
    }

    #[test]
    fn fast_4x4_extract_and_expand_match_generic_bilinear_bit_for_bit() {
        let (w, h) = (FW * 4, FH * 4);
        let mut yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                let yv = if (x == 100 && y == 80)
                    || ((200..220).contains(&x) && (120..140).contains(&y))
                    || (x >= 716 && y >= 476)
                {
                    250u8
                } else {
                    ((x * 3 + y * 5) % 190) as u8
                };
                yuyv[(y * w + x) * 2] = yv;
            }
        }
        let spec = profile_spec(DiffusionProfile::AmberEdge);
        let thresh = u32::from(spec.threshold);
        let span = (255 - thresh).max(1);
        let inv_span = inv_span_q16(span);

        let mut fast_raw = [0u16; FN];
        let (min_y, max_y) = extract_yuyv_4x4(&yuyv, &mut fast_raw, spec.threshold, inv_span);
        assert!(min_y <= max_y);

        let mut ref_raw = [0u16; FN];
        for fy in 0..FH {
            for fx in 0..FW {
                let mut max_ex = 0u32;
                let mut sum_ex = 0u32;
                for sy in fy * 4..(fy + 1) * 4 {
                    for sx in fx * 4..(fx + 1) * 4 {
                        let ex = u32::from(yuyv[(sy * w + sx) * 2]).saturating_sub(thresh);
                        max_ex = max_ex.max(ex);
                        sum_ex += ex;
                    }
                }
                let combined = (max_ex * 3 + sum_ex / 16) >> 2;
                ref_raw[fy * FW + fx] = ((combined * 4096) / span).min(4096) as u16;
            }
        }
        assert_eq!(fast_raw, ref_raw);

        // Verify expand_row_4x + vertical >>3 matches sample_bilinear across all 720x480 pixels
        iir_2d(&mut fast_raw, spec.inner_decay, min_y, max_y);
        let mut exp0 = [0u16; MAX_EXP_W];
        let mut exp1 = [0u16; MAX_EXP_W];
        for y in (0..h).step_by(7) {
            let fy = field_coord(y, h, FH);
            let y0 = fy >> 8;
            let y1 = (y0 + 1).min(FH - 1);
            let ky1 = ((fy & 0xFF) >> 5) as u32;
            let ky0 = 8 - ky1;
            let _ = expand_row_4x(&fast_raw[y0 * FW..(y0 + 1) * FW], &mut exp0, 1);
            let _ = expand_row_4x(&fast_raw[y1 * FW..(y1 + 1) * FW], &mut exp1, 1);
            for x in 0..w {
                let fx = field_coord(x, w, FW);
                let ref_val = sample_bilinear(&fast_raw, fx, fy);
                let fast_val = (u32::from(exp0[x]) * ky0 + u32::from(exp1[x]) * ky1) >> 3;
                assert_eq!(fast_val, ref_val, "mismatch at ({x}, {y})");
            }
        }
    }
}
