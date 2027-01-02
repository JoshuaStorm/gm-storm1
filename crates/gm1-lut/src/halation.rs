//! `#![no_std]` zero-allocation analog film halation simulation (CineStill 800T / remjet-free
//! Vision3 red-orange specular scatter).
//!
//! Implements two complementary pipelines:
//! - **Option 2 (`apply_halation_yuyv` / `apply_halation_rgb8`):** Dual-scale 2D forward+backward
//!   exponential IIR scatter (tight fiery-orange inner core + wide deep-red outer skirt) computed
//!   on a fixed low-frequency optical scatter field (`180×120`, zero heap allocation, < 512 B
//!   stack on ARMv7-A) and screen-blended into YUYV or RGB888 so bright centers stay white.
//! - **Option 3 (`apply_halation_linear_rgb`):** Linear-light RAW halation applied before OETF
//!   tone-mapping in `gm1-sim`, where true specular highlights (`> 1.0` linear) naturally drive
//!   authentic red-orange emulsion scatter while diffuse white surfaces remain clean.

use crate::verified_kernels::{
    halation_highlight_energy as highlight_energy, halation_screen_blend_u8 as screen_blend_u8,
};
/// Per-slot halation tuning stored in Studio bytes `174..179`.
/// Neutral is `8` for every control so legacy/zero sectors and existing presets remain silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HalationTuning {
    pub gain: u8,
    pub spread: u8,
    pub threshold: u8,
    pub tint: u8,
    pub streak: u8,
}

impl Default for HalationTuning {
    fn default() -> Self {
        Self {
            gain: 8,
            spread: 8,
            threshold: 8,
            tint: 8,
            streak: 8,
        }
    }
}

impl HalationTuning {
    pub fn from_studio(settings: &[u8; 180]) -> Self {
        Self {
            gain: settings[174].min(15),
            spread: settings[175].min(15),
            threshold: settings[176].min(15),
            tint: settings[177].min(15),
            streak: settings[178].min(15),
        }
    }

    fn gain_q8(self) -> u32 {
        u32::from(self.gain.min(15)) * 32
    }

    fn threshold_offset(self) -> i32 {
        (i32::from(self.threshold.min(15)) - 8) * 4
    }

    fn linear_threshold_offset(self) -> f32 {
        (self.threshold.min(15) as f32 - 8.0) * 0.015
    }

    fn spread_offset(self) -> i32 {
        i32::from(self.spread.min(15)) - 8
    }

    fn streak_offset(self) -> i32 {
        i32::from(self.streak.min(15)) - 8
    }

    fn tint_offset(self) -> i32 {
        i32::from(self.tint.min(15)) - 8
    }

    fn tint_q8(self, mode: HalationMode) -> ([u32; 3], [u32; 3]) {
        let (mut inner, mut outer) = mode.rgb_tint_q8();
        let off = self.tint_offset();
        for tint in [&mut inner, &mut outer] {
            tint[1] = (tint[1] as i32 + off * 8).clamp(0, 256) as u32;
            tint[2] = (tint[2] as i32 + off * 10).clamp(0, 256) as u32;
        }
        (inner, outer)
    }

    fn tint_linear(self, mode: HalationMode) -> ([f32; 3], [f32; 3]) {
        let (mut inner, mut outer) = mode.rgb_tint_lin();
        let off = self.tint_offset() as f32;
        for tint in [&mut inner, &mut outer] {
            tint[1] = (tint[1] + off * 0.025).clamp(0.0, 1.15);
            tint[2] = (tint[2] + off * 0.035).clamp(0.0, 1.15);
        }
        (inner, outer)
    }

    fn gains_u8(self, mode: HalationMode) -> (u8, u16, u16) {
        let (threshold, inner, outer) = mode.params_u8();
        let threshold = (i32::from(threshold) + self.threshold_offset()).clamp(120, 248) as u8;
        let q8 = self.gain_q8();
        let inner = ((u32::from(inner) * q8) >> 8).min(u32::from(u16::MAX)) as u16;
        let outer = ((u32::from(outer) * q8) >> 8).min(u32::from(u16::MAX)) as u16;
        (threshold, inner, outer)
    }

    fn gains_linear(self, mode: HalationMode) -> (f32, f32, f32) {
        let (threshold, inner, outer) = mode.params_linear();
        let gain = self.gain_q8() as f32 / 256.0;
        (
            (threshold + self.linear_threshold_offset()).clamp(0.12, 0.95),
            inner * gain,
            outer * gain,
        )
    }
}

/// Selectable analog highlight-optics preset (remjet-free halation, Black Pro-Mist, Anamorphic flares).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum HalationMode {
    #[default]
    Off = 0,
    /// Gentle Portra / Vision3 red-edge warmth around high-contrast speculars.
    Subtle = 1,
    /// Classic CineStill 800T remjet-removed red-orange neon/tungsten halation.
    Cine800T = 2,
    /// Strong experimental remjet-removed glow for dramatic night & backlit scenes.
    Strong = 3,
    /// Tiffen Black Pro-Mist 1/2 style neutral-warm highlight diffusion bloom.
    ProMist = 4,
    /// Cinema anamorphic horizontal electric blue-cyan streak flares off speculars.
    AnamBlue = 5,
    /// Vintage Kowa / Panavision warm golden-amber horizontal anamorphic streak flares.
    AnamGold = 6,
    /// Cool cyan-blue fine halation for slide/Ektachrome-inspired anti-halation looks.
    EktachromeBlue = 7,
    /// Vertical silver-blue cinema anamorphic streak flare.
    AnamVertical = 8,
    /// Deep red-pink infrared-style bloom around highlights.
    Infrared = 9,
}

impl HalationMode {
    pub const ALL: [Self; 10] = [
        Self::Off,
        Self::Subtle,
        Self::Cine800T,
        Self::Strong,
        Self::ProMist,
        Self::AnamBlue,
        Self::AnamGold,
        Self::EktachromeBlue,
        Self::AnamVertical,
        Self::Infrared,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Subtle,
            2 => Self::Cine800T,
            3 => Self::Strong,
            4 => Self::ProMist,
            5 => Self::AnamBlue,
            6 => Self::AnamGold,
            7 => Self::EktachromeBlue,
            8 => Self::AnamVertical,
            9 => Self::Infrared,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Subtle => "SUBTLE",
            Self::Cine800T => "CINE800T",
            Self::Strong => "STRONG",
            Self::ProMist => "PRO-MIST",
            Self::AnamBlue => "ANAM BLUE",
            Self::AnamGold => "ANAM GOLD",
            Self::EktachromeBlue => "EKTACHROME",
            Self::AnamVertical => "ANAM VERT",
            Self::Infrared => "INFRARED",
        }
    }

    #[inline(always)]
    const fn is_anamorphic_h(self) -> bool {
        matches!(self, Self::AnamBlue | Self::AnamGold)
    }

    #[inline(always)]
    const fn is_anamorphic_v(self) -> bool {
        matches!(self, Self::AnamVertical)
    }

    /// True for emulsion-backscatter modes driven primarily by red-channel penetration
    /// (`Subtle`, `Cine800T`, `Strong`, `Infrared`); false for glass lens filters (`ProMist`,
    /// anamorphic flares, `EktachromeBlue`) which scatter achromatic luma.
    #[inline(always)]
    const fn is_red_backscatter(self) -> bool {
        matches!(
            self,
            Self::Subtle | Self::Cine800T | Self::Strong | Self::Infrared
        )
    }

    /// `(threshold_u8, inner_gain_q8, outer_gain_q8)` for 8-bit YUYV / RGB888 highlight optics.
    const fn params_u8(self) -> (u8, u16, u16) {
        match self {
            Self::Off => (255, 0, 0),
            Self::Subtle => (218, 96, 56),
            Self::Cine800T => (200, 176, 118),
            Self::Strong => (182, 240, 176),
            Self::ProMist => (176, 150, 148),
            Self::AnamBlue => (212, 250, 210),
            Self::AnamGold => (212, 250, 210),
            Self::EktachromeBlue => (204, 178, 146),
            Self::AnamVertical => (212, 250, 210),
            Self::Infrared => (192, 222, 184),
        }
    }

    /// `(threshold_lin, inner_gain, outer_gain)` for linear-light RAW highlight optics.
    const fn params_linear(self) -> (f32, f32, f32) {
        match self {
            Self::Off => (10.0, 0.0, 0.0),
            Self::Subtle => (0.58, 0.45, 0.28),
            Self::Cine800T => (0.44, 0.95, 0.62),
            Self::Strong => (0.34, 1.55, 1.05),
            Self::ProMist => (0.32, 0.72, 0.68),
            Self::AnamBlue => (0.55, 1.65, 1.45),
            Self::AnamGold => (0.55, 1.65, 1.45),
            Self::EktachromeBlue => (0.46, 0.75, 0.60),
            Self::AnamVertical => (0.55, 1.65, 1.45),
            Self::Infrared => (0.38, 1.30, 0.95),
        }
    }

    /// `(inner_rgb_q8, outer_rgb_q8)` spectral tint multipliers (`0..=256`).
    #[inline(always)]
    const fn rgb_tint_q8(self) -> ([u32; 3], [u32; 3]) {
        match self {
            Self::ProMist => ([252, 246, 236], [240, 230, 214]),
            Self::AnamBlue => ([88, 196, 256], [24, 118, 256]),
            Self::AnamGold => ([256, 206, 98], [248, 134, 28]),
            Self::EktachromeBlue => ([176, 220, 256], [72, 154, 256]),
            Self::AnamVertical => ([190, 224, 256], [108, 172, 256]),
            Self::Infrared => ([256, 176, 154], [256, 76, 88]),
            _ => ([256, 78, 10], [256, 20, 0]),
        }
    }

    /// `(inner_rgb_f32, outer_rgb_f32)` spectral tint multipliers for linear RAW.
    #[inline(always)]
    const fn rgb_tint_lin(self) -> ([f32; 3], [f32; 3]) {
        match self {
            Self::ProMist => ([0.98, 0.94, 0.88], [0.92, 0.86, 0.78]),
            Self::AnamBlue => ([0.26, 0.74, 1.05], [0.06, 0.42, 1.00]),
            Self::AnamGold => ([1.05, 0.72, 0.22], [1.00, 0.46, 0.06]),
            Self::EktachromeBlue => ([0.68, 0.86, 1.05], [0.28, 0.60, 1.00]),
            Self::AnamVertical => ([0.74, 0.88, 1.05], [0.42, 0.68, 1.00]),
            Self::Infrared => ([1.05, 0.68, 0.58], [1.00, 0.30, 0.34]),
            _ => ([1.00, 0.24, 0.02], [1.00, 0.06, 0.00]),
        }
    }
}

/// Fixed scatter-field dimensions (`180×120` = 21,600 cells).
/// Halation is a smooth low-frequency optical scatter (~1–4% of frame width), so computing the
/// dual-scale exponential IIR on `180×120` and bilinearly upsampling yields identical optical
/// smoothness across both `720×480` live view and 16 MP stills with zero heap allocation.
const FIELD_W: usize = 180;
const FIELD_H: usize = 120;
const FIELD_LEN: usize = FIELD_W * FIELD_H;

/// Reusable scratch planes for dual-scale exponential IIR halation (`86 KiB` total).
/// Lives in `.bss` on bare-metal ARMv7-A (0 B stack, 0 B flash).
#[repr(C)]
struct HalationField {
    inner: [u16; FIELD_LEN],
    outer: [u16; FIELD_LEN],
}
const _: () = assert!(core::mem::size_of::<HalationField>() == 86400);

impl HalationField {
    const fn zeroed() -> Self {
        Self {
            inner: [0; FIELD_LEN],
            outer: [0; FIELD_LEN],
        }
    }
}

/// Map source pixel centers to field cell centers. Keep the increment at Q16
/// until sampling so even an 8192-pixel row accumulates < 0.063 cell error.
#[derive(Clone, Copy)]
struct FieldAxis(usize);

impl FieldAxis {
    fn new(cells: usize, pixels: usize) -> Self {
        Self((cells * 65536 + pixels / 2) / pixels)
    }

    fn q8(self, first: usize, count: usize) -> usize {
        ((first * self.0 + count * self.0 / 2 + 128) / 256).saturating_sub(128)
    }
}

/// Integrate every source pixel without per-pixel `/ width` or `% width` software divisions.
/// A modest peak contribution preserves small lights without letting a single hot pixel light up
/// a whole field cell.
fn extract_field_xy(
    field: &mut HalationField,
    width: usize,
    height: usize,
    energy_xy: impl Fn(usize, usize) -> u16,
) {
    if (width, height) == (FIELD_W, FIELD_H) {
        for y in 0..FIELD_H {
            let row_out = &mut field.inner[y * FIELD_W..(y + 1) * FIELD_W];
            for (x, dst) in row_out.iter_mut().enumerate() {
                *dst = energy_xy(y, x);
            }
        }
        return;
    }
    let mut x_bounds = [0usize; FIELD_W + 1];
    for (fx, slot) in x_bounds.iter_mut().enumerate() {
        *slot = fx * width / FIELD_W;
    }
    for fy in 0..FIELD_H {
        let y0 = fy * height / FIELD_H;
        let y1 = ((fy + 1) * height / FIELD_H).max(y0 + 1);
        let dy = y1 - y0;
        let row_out = &mut field.inner[fy * FIELD_W..(fy + 1) * FIELD_W];
        for (fx, dst) in row_out.iter_mut().enumerate() {
            let x0 = x_bounds[fx];
            let x1 = x_bounds[fx + 1].max(x0 + 1);
            let count = (x1 - x0) * dy;
            if count == 1 {
                *dst = energy_xy(y0, x0);
                continue;
            }
            let step = if width >= 2048 && height >= 1024 && (x1 - x0) >= 8 && dy >= 8 {
                4usize
            } else {
                1usize
            };
            let mut sum = 0u32;
            let mut peak = 0u16;
            let mut sampled = 0u32;
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let v = energy_xy(y, x);
                    sum += u32::from(v);
                    if v > peak {
                        peak = v;
                    }
                    sampled += 1;
                    x += step;
                }
                y += step;
            }
            let mean = if sampled.is_power_of_two() {
                sum >> sampled.trailing_zeros()
            } else {
                sum / sampled.max(1)
            };
            *dst = ((3 * mean + u32::from(peak)) >> 2) as u16;
        }
    }
}

fn extract_field(
    field: &mut HalationField,
    width: usize,
    height: usize,
    energy: impl Fn(usize) -> u16,
) {
    extract_field_xy(field, width, height, |y, x| energy(y * width + x));
}

/// Const-shift horizontal forward + backward exponential IIR pass over `FIELD_W × FIELD_H`.
/// Processes 4 independent rows in lockstep (`FIELD_H = 120 = 30 × 4`) so LLVM auto-vectorizes
/// the `i32` recurrence into 4-lane ARMv7-A NEON (`vsub.i32`/`vshr.s32`/`vadd.i32`).
/// Invariant: inputs in `0..=65280` stay strictly in `0..=65280` without clamping.
#[cfg(not(all(target_arch = "arm", target_os = "none")))]
#[inline(never)]
fn iir_exp_horiz_const<const SHIFT: u32>(buf: &mut [u16; FIELD_LEN]) {
    const _: () = assert!(FIELD_H.is_multiple_of(4));
    for quad in buf.as_chunks_mut::<{ 4 * FIELD_W }>().0 {
        if quad.iter().all(|&v| v == 0) {
            continue;
        }
        let (r01, r23) = quad.split_at_mut(2 * FIELD_W);
        let (r0, r1) = r01.split_at_mut(FIELD_W);
        let (r2, r3) = r23.split_at_mut(FIELD_W);
        let mut acc = [r0[0] as i32, r1[0] as i32, r2[0] as i32, r3[0] as i32];
        for x in 1..FIELD_W {
            let v = [r0[x] as i32, r1[x] as i32, r2[x] as i32, r3[x] as i32];
            for k in 0..4 {
                acc[k] += (v[k] - acc[k]) >> SHIFT;
            }
            r0[x] = acc[0] as u16;
            r1[x] = acc[1] as u16;
            r2[x] = acc[2] as u16;
            r3[x] = acc[3] as u16;
        }
        let last = FIELD_W - 1;
        let mut acc = [
            r0[last] as i32,
            r1[last] as i32,
            r2[last] as i32,
            r3[last] as i32,
        ];
        for x in (0..last).rev() {
            let v = [r0[x] as i32, r1[x] as i32, r2[x] as i32, r3[x] as i32];
            for k in 0..4 {
                acc[k] += (v[k] - acc[k]) >> SHIFT;
            }
            r0[x] = acc[0] as u16;
            r1[x] = acc[1] as u16;
            r2[x] = acc[2] as u16;
            r3[x] = acc[3] as u16;
        }
    }
}

/// Const-shift row-major vertical forward + backward exponential IIR pass over `FIELD_W × FIELD_H`.
/// Row-major traversal is bit-for-bit identical to column-major while keeping L1 access contiguous
/// and enabling ARMv7-A NEON auto-vectorization (`vshr.s16` requires a compile-time shift).
#[cfg(not(all(target_arch = "arm", target_os = "none")))]
#[inline(never)]
fn iir_exp_vert_const<const SHIFT: u32>(buf: &mut [u16; FIELD_LEN]) {
    for y in 1..FIELD_H {
        let (prev, curr) = buf.split_at_mut(y * FIELD_W);
        let p_row = &prev[(y - 1) * FIELD_W..];
        let c_row = &mut curr[..FIELD_W];
        for ci in (0..FIELD_W).step_by(4) {
            let q0 = p_row[ci] as i32;
            let q1 = p_row[ci + 1] as i32;
            let q2 = p_row[ci + 2] as i32;
            let q3 = p_row[ci + 3] as i32;
            let mut v0 = c_row[ci] as i32;
            let mut v1 = c_row[ci + 1] as i32;
            let mut v2 = c_row[ci + 2] as i32;
            let mut v3 = c_row[ci + 3] as i32;
            v0 = q0 + ((v0 - q0) >> SHIFT);
            v1 = q1 + ((v1 - q1) >> SHIFT);
            v2 = q2 + ((v2 - q2) >> SHIFT);
            v3 = q3 + ((v3 - q3) >> SHIFT);
            c_row[ci] = v0 as u16;
            c_row[ci + 1] = v1 as u16;
            c_row[ci + 2] = v2 as u16;
            c_row[ci + 3] = v3 as u16;
        }
    }
    for y in (0..FIELD_H - 1).rev() {
        let (head, tail) = buf.split_at_mut((y + 1) * FIELD_W);
        let c_row = &mut head[y * FIELD_W..];
        let n_row = &tail[..FIELD_W];
        for ci in (0..FIELD_W).step_by(4) {
            let n0 = n_row[ci] as i32;
            let n1 = n_row[ci + 1] as i32;
            let n2 = n_row[ci + 2] as i32;
            let n3 = n_row[ci + 3] as i32;
            let mut v0 = c_row[ci] as i32;
            let mut v1 = c_row[ci + 1] as i32;
            let mut v2 = c_row[ci + 2] as i32;
            let mut v3 = c_row[ci + 3] as i32;
            v0 = n0 + ((v0 - n0) >> SHIFT);
            v1 = n1 + ((v1 - n1) >> SHIFT);
            v2 = n2 + ((v2 - n2) >> SHIFT);
            v3 = n3 + ((v3 - n3) >> SHIFT);
            c_row[ci] = v0 as u16;
            c_row[ci + 1] = v1 as u16;
            c_row[ci + 2] = v2 as u16;
            c_row[ci + 3] = v3 as u16;
        }
    }
}

/// 2D forward + backward exponential IIR filter in-place over a `FIELD_W × FIELD_H` Q8 field.
/// `shift` controls decay radius (`shift = 1` -> tight core, `shift = 3` -> wide skirt).
/// Strictly O(1) per pixel, overflow-free (`u16` in `0..=65280`), zero divisions.
fn iir_exp_2d_q8(buf: &mut [u16; FIELD_LEN], shift: u32) {
    iir_exp_horiz_q8(buf, shift);
    iir_exp_vert_q8(buf, shift);
}

/// Bilinearly samples a `FIELD_W × FIELD_H` Q8 scatter field at `(fx_q8, fy_q8)`.
#[inline(always)]
fn sample_field_q8(buf: &[u16; FIELD_LEN], fx_q8: usize, fy_q8: usize) -> u16 {
    let x0 = (fx_q8 >> 8).min(FIELD_W - 1);
    let y0 = (fy_q8 >> 8).min(FIELD_H - 1);
    let x1 = (x0 + 1).min(FIELD_W - 1);
    let y1 = (y0 + 1).min(FIELD_H - 1);
    let wx = (fx_q8 & 0xFF) as u32;
    let wy = (fy_q8 & 0xFF) as u32;
    let iwx = 256 - wx;
    let iwy = 256 - wy;

    let r0 = y0 * FIELD_W;
    let r1 = y1 * FIELD_W;
    let v00 = buf[r0 + x0] as u32;
    let v10 = buf[r0 + x1] as u32;
    let v01 = buf[r1 + x0] as u32;
    let v11 = buf[r1 + x1] as u32;

    let top = (v00 * iwx + v10 * wx) >> 8;
    let bot = (v01 * iwx + v11 * wx) >> 8;
    ((top * iwy + bot * wy) >> 8) as u16
}

/// 1D horizontal forward + backward exponential IIR filter for long cinema anamorphic streak flares.
fn iir_exp_horiz_q8(buf: &mut [u16; FIELD_LEN], shift: u32) {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        if crate::halation_neon::iir_exp_horiz_q8_arm(buf, shift) {
            return;
        }
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    match shift {
        1 => iir_exp_horiz_const::<1>(buf),
        2 => iir_exp_horiz_const::<2>(buf),
        3 => iir_exp_horiz_const::<3>(buf),
        4 => iir_exp_horiz_const::<4>(buf),
        _ => {
            for row in buf.as_chunks_mut::<FIELD_W>().0 {
                let mut acc = row[0] as i32;
                for c in &mut row[1..] {
                    let v = *c as i32;
                    acc += (v - acc) >> shift;
                    *c = acc as u16;
                }
                let mut acc = row[FIELD_W - 1] as i32;
                for c in row[..FIELD_W - 1].iter_mut().rev() {
                    let v = *c as i32;
                    acc += (v - acc) >> shift;
                    *c = acc as u16;
                }
            }
        }
    }
}

/// 1D vertical forward + backward exponential IIR filter for vertical anamorphic streaks.
fn iir_exp_vert_q8(buf: &mut [u16; FIELD_LEN], shift: u32) {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        if crate::halation_neon::iir_exp_vert_q8_arm(buf, shift) {
            return;
        }
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    match shift {
        1 => iir_exp_vert_const::<1>(buf),
        2 => iir_exp_vert_const::<2>(buf),
        3 => iir_exp_vert_const::<3>(buf),
        4 => iir_exp_vert_const::<4>(buf),
        _ => {
            for y in 1..FIELD_H {
                let (prev, curr) = buf.split_at_mut(y * FIELD_W);
                let p_row = &prev[(y - 1) * FIELD_W..];
                let c_row = &mut curr[..FIELD_W];
                for (c, &p) in c_row.iter_mut().zip(p_row.iter()) {
                    let acc = p as i32;
                    let v = *c as i32;
                    *c = (acc + ((v - acc) >> shift)) as u16;
                }
            }
            for y in (0..FIELD_H - 1).rev() {
                let (head, tail) = buf.split_at_mut((y + 1) * FIELD_W);
                let c_row = &mut head[y * FIELD_W..];
                let n_row = &tail[..FIELD_W];
                for (c, &n) in c_row.iter_mut().zip(n_row.iter()) {
                    let acc = n as i32;
                    let v = *c as i32;
                    *c = (acc + ((v - acc) >> shift)) as u16;
                }
            }
        }
    }
}

/// Runs the dual-scale exponential IIR scatter on `field` (assumes `field.inner` holds raw Q8 mask).
fn solve_dual_scale_field(field: &mut HalationField, mode: HalationMode, tuning: HalationTuning) {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    unsafe {
        crate::halation_neon::copy_field_arm(field.outer.as_mut_ptr(), field.inner.as_ptr());
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    field.outer.copy_from_slice(&field.inner);
    let spread = tuning.spread_offset();
    let streak = tuning.streak_offset();
    if mode.is_anamorphic_v() {
        let inner_runs = (2 + spread / 4 + streak / 4).clamp(1, 4);
        let outer_runs = (3 + spread / 4 + streak / 4).clamp(1, 6);
        iir_exp_horiz_q8(&mut field.inner, 1);
        for _ in 0..inner_runs {
            iir_exp_vert_q8(&mut field.inner, 3);
        }
        for _ in 0..outer_runs {
            iir_exp_vert_q8(&mut field.outer, 4);
        }
    } else if mode.is_anamorphic_h() {
        // Subtle 1-pass vertical feather on the inner plane prevents 1-cell razor laser bars.
        iir_exp_vert_q8(&mut field.inner, 1);
        if spread == 0 && streak == 0 {
            // Default streaks preserve the established two/three-pass profile.
            iir_exp_horiz_q8(&mut field.inner, 3);
            iir_exp_horiz_q8(&mut field.inner, 3);
            iir_exp_horiz_q8(&mut field.outer, 4);
            iir_exp_horiz_q8(&mut field.outer, 4);
            iir_exp_horiz_q8(&mut field.outer, 4);
        } else {
            let inner_runs = (2 + spread / 4 + streak / 4).clamp(1, 4);
            let outer_runs = (3 + spread / 4 + streak / 4).clamp(1, 6);
            for _ in 0..inner_runs {
                iir_exp_horiz_q8(&mut field.inner, 3);
            }
            for _ in 0..outer_runs {
                iir_exp_horiz_q8(&mut field.outer, 4);
            }
        }
    } else if mode == HalationMode::ProMist {
        if spread == 0 {
            iir_exp_2d_q8(&mut field.inner, 1);
            iir_exp_2d_q8(&mut field.outer, 3);
            iir_exp_2d_q8(&mut field.outer, 3);
        } else {
            let outer_runs = if spread < -4 {
                1
            } else if spread > 4 {
                4
            } else {
                2
            };
            iir_exp_2d_q8(&mut field.inner, 1);
            for _ in 0..outer_runs {
                iir_exp_2d_q8(&mut field.outer, 3);
            }
        }
    } else if spread == 0 {
        // Tight fiery-orange inner scatter (1 pass, shift=1 -> sharp exponential peak)
        iir_exp_2d_q8(&mut field.inner, 1);
        // Wide deep-red outer skirt (2 passes, shift=2 -> smooth long-tail remjet scatter)
        iir_exp_2d_q8(&mut field.outer, 2);
        iir_exp_2d_q8(&mut field.outer, 2);
    } else {
        let inner_runs = if spread >= 5 { 2 } else { 1 };
        let outer_runs = if spread <= -5 {
            1
        } else if spread <= 0 {
            2
        } else if spread <= 4 {
            3
        } else {
            4
        };
        for _ in 0..inner_runs {
            iir_exp_2d_q8(&mut field.inner, 1);
        }
        for _ in 0..outer_runs {
            iir_exp_2d_q8(&mut field.outer, if spread >= 5 { 3 } else { 2 });
        }
    }
}

// Reuse the effect lease. Two expanded rows suffice even for a full-size still.
// Pairs wider than the camera limit use the uncached reference path.
const MAX_PAIRS: usize = 4096;
const BLEND_LUT_ENTRIES: usize = 45_552;
#[repr(C)]
struct ScatterScratch {
    field: HalationField,
    rows: [[[u16; 2]; MAX_PAIRS]; 2],
    energy: [u16; 256],
    blend_lut: [u32; BLEND_LUT_ENTRIES],
}
const _: () = assert!(core::mem::size_of::<ScatterScratch>() <= crate::scratch::BYTES);

fn expand_row(field: &HalationField, row: usize, horizontal: FieldAxis, dst: &mut [[u16; 2]]) {
    let base = row * FIELD_W;
    let in_row = &field.inner[base..base + FIELD_W];
    let out_row = &field.outer[base..base + FIELD_W];
    if dst.len() == FIELD_W * 2 && horizontal.0 == 16384 {
        // Exact 720-wide fast path: FieldAxis::new(180, 720) == 16384, so pair centers fall
        // identically at f=0 (pair 0), alternating f=64 / f=192 across interior cells, and f=64 at last.
        let ip = in_row.as_ptr();
        let op = out_row.as_ptr();
        let dp = dst.as_mut_ptr();
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        unsafe {
            crate::halation_neon::expand_row_720_neon(ip, op, dp as *mut u16);
        }
        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        unsafe {
            *dp = [*ip, *op];
            let mut ia = u32::from(*ip);
            let mut oa = u32::from(*op);
            for k in 0..FIELD_W - 1 {
                let ib = u32::from(*ip.add(k + 1));
                let ob = u32::from(*op.add(k + 1));
                *dp.add(k * 2 + 1) = [((3 * ia + ib) >> 2) as u16, ((3 * oa + ob) >> 2) as u16];
                *dp.add(k * 2 + 2) = [((ia + 3 * ib) >> 2) as u16, ((oa + 3 * ob) >> 2) as u16];
                ia = ib;
                oa = ob;
            }
            *dp.add(FIELD_W * 2 - 1) = [*ip.add(FIELD_W - 1), *op.add(FIELD_W - 1)];
        }
        return;
    }
    for (x, pair) in dst.iter_mut().enumerate() {
        let fx = horizontal.q8(x * 2, 2);
        let left = (fx >> 8).min(FIELD_W - 1);
        let right = (left + 1).min(FIELD_W - 1);
        let f = (fx & 0xFF) as u32;
        let inv_f = 256 - f;
        let ia = u32::from(in_row[left]);
        let ib = u32::from(in_row[right]);
        let oa = u32::from(out_row[left]);
        let ob = u32::from(out_row[right]);
        *pair = [
            ((ia * inv_f + ib * f) >> 8) as u16,
            ((oa * inv_f + ob * f) >> 8) as u16,
        ];
    }
}

/// Exact 4x4 YUYV downsample for 720x480 live view (`FIELD_W * 4` x `FIELD_H * 4`),
/// bit-for-bit identical to `extract_field`. Skips dark rows using the exact upper bound
/// `max(v_bias) = ((255 - 128) * 3) >> 3 = 47`.
#[cfg(test)]
fn build_energy2d(dst: *mut u8, v_bias: &[i8; 256], energy8: &[u8; 256]) {
    unsafe {
        for (v, &bias) in v_bias.iter().enumerate() {
            let vb = i32::from(bias);
            let row = dst.add(v << 8);
            for y in 0..256usize {
                let idx = (y as i32 + vb).clamp(0, 255) as usize;
                *row.add(y) = energy8[idx];
            }
        }
    }
}

#[cfg(test)]
#[inline(never)]
fn extract_field_yuyv_4x4(
    field: &mut HalationField,
    yuyv: &[u8],
    energy8: &[u8; 256],
    energy2d: *const u8,
    thresh: u8,
    red_trigger: bool,
) -> bool {
    const ROW_BYTES: usize = FIELD_W * 4 * 2;
    debug_assert!(yuyv.len() >= FIELD_W * 4 * FIELD_H * 4 * 2);
    let y_floor = if red_trigger {
        thresh.saturating_sub(47)
    } else {
        thresh
    };
    let mut any_nonzero = 0u16;
    let src = yuyv.as_ptr();
    let ep = energy8.as_ptr();
    let e2 = energy2d;
    let dst = field.inner.as_mut_ptr();
    unsafe {
        if red_trigger {
            for fy in 0..FIELD_H {
                let row_start = src.add(fy * 4 * ROW_BYTES);
                let drow = dst.add(fy * FIELD_W);
                for fx in 0..FIELD_W {
                    let mut rp = row_start.add(fx * 8);
                    let mut sum = 0u32;
                    let mut peak = 0u8;
                    for _ in 0..4 {
                        let y0 = *rp;
                        let y1 = *rp.add(2);
                        let y2 = *rp.add(4);
                        let y3 = *rp.add(6);
                        if (y0 | y1 | y2 | y3) > y_floor {
                            let t0 = e2.add((*rp.add(3) as usize) << 8);
                            let t1 = e2.add((*rp.add(7) as usize) << 8);
                            let e0 = *t0.add(y0 as usize);
                            let e1 = *t0.add(y1 as usize);
                            let e2v = *t1.add(y2 as usize);
                            let e3 = *t1.add(y3 as usize);
                            sum += u32::from(e0) + u32::from(e1) + u32::from(e2v) + u32::from(e3);
                            peak = peak.max(e0).max(e1).max(e2v).max(e3);
                        }
                        rp = rp.add(ROW_BYTES);
                    }
                    let val = if peak == 0 {
                        0
                    } else {
                        (12 * sum + 64 * u32::from(peak)) as u16
                    };
                    *drow.add(fx) = val;
                    any_nonzero |= val;
                }
            }
        } else {
            for fy in 0..FIELD_H {
                let row_start = src.add(fy * 4 * ROW_BYTES);
                let drow = dst.add(fy * FIELD_W);
                for fx in 0..FIELD_W {
                    let mut rp = row_start.add(fx * 8);
                    let mut sum = 0u32;
                    let mut peak = 0u8;
                    for _ in 0..4 {
                        let y0 = *rp;
                        let y1 = *rp.add(2);
                        let y2 = *rp.add(4);
                        let y3 = *rp.add(6);
                        if (y0 | y1 | y2 | y3) > y_floor {
                            let e0 = *ep.add(y0 as usize);
                            let e1 = *ep.add(y1 as usize);
                            let e2v = *ep.add(y2 as usize);
                            let e3 = *ep.add(y3 as usize);
                            sum += u32::from(e0) + u32::from(e1) + u32::from(e2v) + u32::from(e3);
                            peak = peak.max(e0).max(e1).max(e2v).max(e3);
                        }
                        rp = rp.add(ROW_BYTES);
                    }
                    let val = if peak == 0 {
                        0
                    } else {
                        (12 * sum + 64 * u32::from(peak)) as u16
                    };
                    *drow.add(fx) = val;
                    any_nonzero |= val;
                }
            }
        }
    }
    any_nonzero != 0
}

/// Fast exact 720x480 cached-row blend using a per-frame 2D `(h_in, h_out)` tint LUT.
/// Returns `false` when the mode's max h range exceeds the scratch LUT budget.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn try_blend_yuyv_720x480(
    yuyv: &mut [u8],
    field: &HalationField,
    rows: &mut [[[u16; 2]; MAX_PAIRS]; 2],
    blend_lut: &mut [u32; BLEND_LUT_ENTRIES],
    in_gain: u32,
    out_gain: u32,
    tin: [u32; 3],
    tout: [u32; 3],
    in_min: u16,
    out_min: u16,
) -> bool {
    const ROW_BYTES: usize = FIELD_W * 4 * 2;
    let mut row_bounds = [(FIELD_W as u16, 0u16); FIELD_H];
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    let (max_in, max_out) = {
        let packed = unsafe {
            crate::halation_neon::scan_bounds_720_neon(
                field.inner.as_ptr(),
                field.outer.as_ptr(),
                row_bounds.as_mut_ptr() as *mut u16,
                in_min,
                out_min,
            )
        };
        ((packed & 0xFFFF) as u16, (packed >> 16) as u16)
    };
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    let (max_in, max_out) = {
        let mut max_in = 0u16;
        let mut max_out = 0u16;
        for (fy, bounds) in row_bounds.iter_mut().enumerate() {
            let base = fy * FIELD_W;
            let in_r = &field.inner[base..base + FIELD_W];
            let out_r = &field.outer[base..base + FIELD_W];
            let mut lo = FIELD_W;
            let mut hi = 0usize;
            for fx in 0..FIELD_W {
                let iv = in_r[fx];
                let ov = out_r[fx];
                if iv > max_in {
                    max_in = iv;
                }
                if ov > max_out {
                    max_out = ov;
                }
                if iv >= in_min || ov >= out_min {
                    if lo == FIELD_W {
                        lo = fx;
                    }
                    hi = fx;
                }
            }
            *bounds = (lo as u16, hi as u16);
        }
        (max_in, max_out)
    };
    let max_h_in = (u32::from(max_in) * in_gain) >> 16;
    let max_h_out = (u32::from(max_out) * out_gain) >> 16;
    let stride = (max_h_out + 1) as usize;
    let entries = (max_h_in as usize + 1).saturating_mul(stride);
    if entries > BLEND_LUT_ENTRIES {
        return false;
    }
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    let direct = max_h_in + max_h_out <= 255;
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    let direct = false;
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    let direct_consts: [u16; 24] = [
        tin[0] as u16,
        tin[1] as u16,
        tin[2] as u16,
        tout[0] as u16,
        tout[1] as u16,
        tout[2] as u16,
        77,
        150,
        29,
        (-43i16) as u16,
        (-85i16) as u16,
        128,
        128,
        (-107i16) as u16,
        (-21i16) as u16,
        0,
        in_gain as u16,
        in_gain as u16,
        in_gain as u16,
        in_gain as u16,
        out_gain as u16,
        out_gain as u16,
        out_gain as u16,
        out_gain as u16,
    ];
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    let fast_lut =
        !direct && max_h_in <= 255 && max_h_out <= 255 && entries + 7 <= BLEND_LUT_ENTRIES;
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    let fast_lut = false;
    if direct {
    } else if fast_lut {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        for hi in 0..=max_h_in {
            let base = hi as usize * stride;
            let params: [u16; 6] = [
                (hi * tin[0]) as u16,
                (hi * tin[1]) as u16,
                (hi * tin[2]) as u16,
                tout[0] as u16,
                tout[1] as u16,
                tout[2] as u16,
            ];
            let mut ho = 0usize;
            while ho <= max_h_out as usize {
                unsafe {
                    crate::halation_neon::build_blend8_neon(
                        blend_lut.as_mut_ptr().add(base + ho),
                        ho as u32,
                        params.as_ptr(),
                    );
                }
                ho += 8;
            }
        }
    } else {
        for hi in 0..=max_h_in {
            let base = hi as usize * stride;
            if hi == 0 {
                for ho in 0..=max_h_out {
                    let heff = ho.min(255);
                    let hr = ((heff * tout[0]) >> 8).min(255) as i32;
                    let hg = ((heff * tout[1]) >> 8).min(255) as i32;
                    let hb = ((heff * tout[2]) >> 8).min(255) as i32;
                    let dy = ((77 * hr + 150 * hg + 29 * hb) >> 8) as u8;
                    let du = ((-43 * hr - 85 * hg + 128 * hb) >> 8) as u8;
                    let dv = ((128 * hr - 107 * hg - 21 * hb) >> 8) as u8;
                    blend_lut[base + ho as usize] =
                        u32::from(dy) | (u32::from(du) << 8) | (u32::from(dv) << 16);
                }
            } else {
                let ir = hi * tin[0];
                let ig = hi * tin[1];
                let ib = hi * tin[2];
                let mut ho = 0usize;
                #[cfg(all(target_arch = "arm", target_os = "none"))]
                unsafe {
                    let end = max_h_out as usize + 1;
                    let params: [u16; 6] = [
                        ir as u16,
                        ig as u16,
                        ib as u16,
                        tout[0] as u16,
                        tout[1] as u16,
                        tout[2] as u16,
                    ];
                    while ho + 8 <= end {
                        crate::halation_neon::build_blend8_neon(
                            blend_lut.as_mut_ptr().add(base + ho),
                            ho as u32,
                            params.as_ptr(),
                        );
                        ho += 8;
                    }
                }
                while ho <= max_h_out as usize {
                    let hr = ((ir + ho as u32 * tout[0]) >> 8).min(255) as i32;
                    let hg = ((ig + ho as u32 * tout[1]) >> 8).min(255) as i32;
                    let hb = ((ib + ho as u32 * tout[2]) >> 8).min(255) as i32;
                    let dy = ((77 * hr + 150 * hg + 29 * hb) >> 8) as u8;
                    let du = ((-43 * hr - 85 * hg + 128 * hb) >> 8) as u8;
                    let dv = ((128 * hr - 107 * hg - 21 * hb) >> 8) as u8;
                    blend_lut[base + ho] =
                        u32::from(dy) | (u32::from(du) << 8) | (u32::from(dv) << 16);
                    ho += 1;
                }
            }
        }
    }
    let horizontal = FieldAxis::new(FIELD_W, FIELD_W * 4);
    let pairs = FIELD_W * 2;
    let mut cached = [usize::MAX; 2];
    let lut_ptr = blend_lut.as_ptr();
    let mut sy = 0usize;
    for group in 0..FIELD_H {
        let (top, bottom, n_rows) = if group == 0 {
            (0usize, 1usize, 6usize)
        } else if group == FIELD_H - 1 {
            (FIELD_H - 1, FIELD_H - 1, 2usize)
        } else {
            (group, group + 1, 4usize)
        };
        let (t_lo, t_hi) = row_bounds[top];
        let (b_lo, b_hi) = row_bounds[bottom];
        if t_lo > t_hi && b_lo > b_hi {
            sy += n_rows;
            continue;
        }
        for y in [top, bottom] {
            let slot = y & 1;
            if cached[slot] != y {
                expand_row(field, y, horizontal, &mut rows[slot][..pairs]);
                cached[slot] = y;
            }
        }
        let fx_lo = t_lo.min(b_lo) as usize;
        let fx_hi = t_hi.max(b_hi) as usize;
        let p_lo = (fx_lo * 2).saturating_sub(1);
        let p_hi = (fx_hi * 2 + 3).min(pairs);
        let row_a = &rows[top & 1];
        let row_b = &rows[bottom & 1];
        for k in 0..n_rows {
            let f = if group == 0 {
                if k < 2 {
                    0u32
                } else {
                    32 + ((k - 2) as u32) * 64
                }
            } else {
                32 + (k as u32) * 64
            };
            let inv_f = 256 - f;
            let row = &mut yuyv[sy * ROW_BYTES..sy * ROW_BYTES + ROW_BYTES];
            let mut idx = p_lo;
            #[cfg(all(target_arch = "arm", target_os = "none"))]
            {
                let blocks = (p_hi - p_lo) / 8;
                if blocks > 0 {
                    unsafe {
                        if direct {
                            crate::halation_neon::halation_blend_row_direct_neon(
                                row_a.as_ptr().add(p_lo) as *const u32,
                                row_b.as_ptr().add(p_lo) as *const u32,
                                row.as_mut_ptr().add(p_lo * 4),
                                blocks,
                                direct_consts.as_ptr(),
                                inv_f | (f << 16),
                            );
                        } else {
                            crate::halation_neon::halation_blend_row_neon(
                                row_a.as_ptr().add(p_lo) as *const u32,
                                row_b.as_ptr().add(p_lo) as *const u32,
                                row.as_mut_ptr().add(p_lo * 4),
                                blocks,
                                lut_ptr,
                                stride as u32,
                                inv_f,
                                f,
                                in_gain,
                                out_gain,
                            );
                        }
                    }
                    idx += blocks * 8;
                }
            }
            let mut yp = unsafe { row.as_mut_ptr().add(idx * 4) };
            while idx < p_hi {
                unsafe {
                    let wa = *(row_a.as_ptr().add(idx) as *const u32);
                    let wb = *(row_b.as_ptr().add(idx) as *const u32);
                    let a0 = wa & 0xFFFF;
                    let b0 = wb & 0xFFFF;
                    let a1 = wa >> 16;
                    let b1 = wb >> 16;
                    let inner = (a0 * inv_f + b0 * f) >> 8;
                    let outer = (a1 * inv_f + b1 * f) >> 8;
                    let h_in = (inner * in_gain) >> 16;
                    let h_out = (outer * out_gain) >> 16;
                    let packed = if direct {
                        let hr = ((h_in * tin[0] + h_out * tout[0]) >> 8) as i32;
                        let hg = ((h_in * tin[1] + h_out * tout[1]) >> 8) as i32;
                        let hb = ((h_in * tin[2] + h_out * tout[2]) >> 8) as i32;
                        let dy = ((77 * hr + 150 * hg + 29 * hb) >> 8) as u8;
                        let du = ((-43 * hr - 85 * hg + 128 * hb) >> 8) as u8;
                        let dv = ((128 * hr - 107 * hg - 21 * hb) >> 8) as u8;
                        u32::from(dy) | (u32::from(du) << 8) | (u32::from(dv) << 16)
                    } else {
                        *lut_ptr.add(h_in as usize * stride + h_out as usize)
                    };
                    let dy = packed & 0xFF;
                    let du_raw = ((packed as i32) << 16) >> 24;
                    let dv_raw = ((packed as i32) << 8) >> 24;
                    let y0 = *yp;
                    let y1 = *yp.add(2);
                    *yp = (y0 as u32 + (((255 - y0 as u32) * dy + 128) >> 8)) as u8;
                    *yp.add(2) = (y1 as u32 + (((255 - y1 as u32) * dy + 128) >> 8)) as u8;
                    let y_avg = (y0 as u32 + y1 as u32) >> 1;
                    let atten = (255 - ((y_avg * 245) >> 8)) as i32;
                    if du_raw != 0 {
                        let du = ((du_raw * atten) >> 8).clamp(-127, 127);
                        *yp.add(1) = ((*yp.add(1) as i32 + du).clamp(0, 255)) as u8;
                    }
                    if dv_raw != 0 {
                        let dv = ((dv_raw * atten) >> 8).clamp(-127, 127);
                        *yp.add(3) = ((*yp.add(3) as i32 + dv).clamp(0, 255)) as u8;
                    }
                    yp = yp.add(4);
                }
                idx += 1;
            }
            sy += 1;
        }
    }
    true
}

fn apply_halation_yuyv_with_field(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    mode: HalationMode,
    tuning: HalationTuning,
    scratch: &mut ScatterScratch,
) {
    let ScatterScratch {
        field,
        rows,
        energy,
        blend_lut,
    } = scratch;
    let (thresh, inner_gain, outer_gain) = tuning.gains_u8(mode);
    if width < 2 || height < 2 || yuyv.len() < width * height * 2 {
        return;
    }

    let row_bytes = width * 2;
    let red_trigger = mode.is_red_backscatter();
    for (i, e) in energy.iter_mut().enumerate() {
        *e = highlight_energy(i as u8, thresh);
    }

    if (width, height) == (FIELD_W, FIELD_H) {
        let mut any = 0u16;
        if red_trigger {
            for (dst_pair, pair) in field
                .inner
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(yuyv.as_chunks::<4>().0.iter())
            {
                let v_bias = ((pair[3] as i32 - 128) * 3) >> 3;
                let e0 = energy[(pair[0] as i32 + v_bias).clamp(0, 255) as usize];
                let e1 = energy[(pair[2] as i32 + v_bias).clamp(0, 255) as usize];
                dst_pair[0] = e0;
                dst_pair[1] = e1;
                any |= e0 | e1;
            }
        } else {
            for (dst, px) in field.inner.iter_mut().zip(yuyv.as_chunks::<2>().0.iter()) {
                let e = energy[px[0] as usize];
                *dst = e;
                any |= e;
            }
        }
        if any == 0 {
            return;
        }
    } else if (width, height) == (FIELD_W * 4, FIELD_H * 4) && {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        {
            red_trigger && thresh == 200
        }
        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        {
            false
        }
    } {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        {
            let nonzero = unsafe {
                crate::halation_neon::extract_yuyv_4x4_cine_neon(
                    yuyv.as_ptr(),
                    field.inner.as_mut_ptr(),
                )
            };
            if !nonzero {
                return;
            }
        }
    } else if red_trigger {
        extract_field(field, width, height, |i| {
            let yv = yuyv[i * 2] as i32;
            let v = yuyv[(i & !1) * 2 + 3] as i32;
            let eff = (yv + (((v - 128) * 3) >> 3)).clamp(0, 255) as usize;
            energy[eff]
        });
        if field.inner.iter().all(|&v| v == 0) {
            return;
        }
    } else {
        extract_field(field, width, height, |i| energy[yuyv[i * 2] as usize]);
        if field.inner.iter().all(|&v| v == 0) {
            return;
        }
    }

    // 2. Solve dual-scale exponential IIR scatter
    solve_dual_scale_field(field, mode, tuning);

    // 3. Bilinearly upsample and screen-blend optical bloom/flare into YUYV macropixels
    let (tin, tout) = tuning.tint_q8(mode);
    let in_gain = u32::from(inner_gain);
    let out_gain = u32::from(outer_gain);
    let in_min: u16 = if in_gain == 0 {
        u16::MAX
    } else {
        65536_u32.div_ceil(in_gain).min(u16::MAX as u32) as u16
    };
    let out_min: u16 = if out_gain == 0 {
        u16::MAX
    } else {
        65536_u32.div_ceil(out_gain).min(u16::MAX as u32) as u16
    };
    if (width, height) == (FIELD_W * 4, FIELD_H * 4)
        && try_blend_yuyv_720x480(
            yuyv, field, rows, blend_lut, in_gain, out_gain, tin, tout, in_min, out_min,
        )
    {
        return;
    }
    // Precompute exact (dy, du_raw, dv_raw) for outer-only skirt pixels (h_in == 0, ~75% of halo area).
    let mut outer_lut = [(0u8, 0i8, 0i8); 256];
    for (h, slot) in outer_lut.iter_mut().enumerate().skip(1) {
        let h_out = h as u32;
        let hr = ((h_out * tout[0]) >> 8).min(255) as i32;
        let hg = ((h_out * tout[1]) >> 8).min(255) as i32;
        let hb = ((h_out * tout[2]) >> 8).min(255) as i32;
        let dy = ((77 * hr + 150 * hg + 29 * hb) >> 8) as u8;
        let du_raw = ((-43 * hr - 85 * hg + 128 * hb) >> 8) as i8;
        let dv_raw = ((128 * hr - 107 * hg - 21 * hb) >> 8) as i8;
        *slot = (dy, du_raw, dv_raw);
    }
    let blend_pair = |pair: &mut [u8; 4], inner: u32, outer: u32| {
        let h_in = (inner * in_gain) >> 16;
        let h_out = (outer * out_gain) >> 16;
        let (dy, du_raw, dv_raw) = if h_in == 0 {
            if h_out == 0 {
                return;
            }
            let (d, u, v) = outer_lut[h_out.min(255) as usize];
            (d as u32, u as i32, v as i32)
        } else {
            let hr = ((h_in * tin[0] + h_out * tout[0]) >> 8).min(255) as i32;
            let hg = ((h_in * tin[1] + h_out * tout[1]) >> 8).min(255) as i32;
            let hb = ((h_in * tin[2] + h_out * tout[2]) >> 8).min(255) as i32;
            (
                ((77 * hr + 150 * hg + 29 * hb) >> 8) as u32,
                (-43 * hr - 85 * hg + 128 * hb) >> 8,
                (128 * hr - 107 * hg - 21 * hb) >> 8,
            )
        };
        let y0 = pair[0];
        let y1 = pair[2];
        pair[0] = (y0 as u32 + (((255 - y0 as u32) * dy + 128) >> 8)) as u8;
        pair[2] = (y1 as u32 + (((255 - y1 as u32) * dy + 128) >> 8)) as u8;
        let y_avg = (y0 as u32 + y1 as u32) >> 1;
        let atten = (255 - ((y_avg * 245) >> 8)) as i32;
        if du_raw != 0 {
            let du = ((du_raw * atten) >> 8).clamp(-127, 127);
            pair[1] = (pair[1] as i32 + du).clamp(0, 255) as u8;
        }
        if dv_raw != 0 {
            let dv = ((dv_raw * atten) >> 8).clamp(-127, 127);
            pair[3] = (pair[3] as i32 + dv).clamp(0, 255) as u8;
        }
    };

    if (width, height) == (FIELD_W, FIELD_H) {
        // Exact 1:1 field-to-frame path: pair x centers sit halfway between 2x and 2x+1.
        for sy in 0..FIELD_H {
            let row = &mut yuyv[sy * row_bytes..sy * row_bytes + row_bytes];
            let in_row = &field.inner[sy * FIELD_W..(sy + 1) * FIELD_W];
            let out_row = &field.outer[sy * FIELD_W..(sy + 1) * FIELD_W];
            for ((pair, in_pair), out_pair) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(in_row.as_chunks::<2>().0.iter())
                .zip(out_row.as_chunks::<2>().0.iter())
            {
                let inner = (u32::from(in_pair[0]) + u32::from(in_pair[1])) >> 1;
                let outer = (u32::from(out_pair[0]) + u32::from(out_pair[1])) >> 1;
                blend_pair(pair, inner, outer);
            }
        }
        return;
    }

    let horizontal = FieldAxis::new(FIELD_W, width);
    let vertical = FieldAxis::new(FIELD_H, height);
    let pairs = width / 2;
    let use_cache = height > FIELD_H && pairs <= MAX_PAIRS;
    let exact_2x = pairs == FIELD_W * 2 && horizontal.0 == 16384;
    // Per field row, store exact active horizontal column span (lo, hi) inclusive; lo > hi = inactive.
    let mut row_bounds = [(FIELD_W as u16, 0u16); FIELD_H];
    if use_cache {
        for (fy, bounds) in row_bounds.iter_mut().enumerate() {
            let base = fy * FIELD_W;
            let in_r = &field.inner[base..base + FIELD_W];
            let out_r = &field.outer[base..base + FIELD_W];
            let mut lo = FIELD_W;
            let mut hi = 0usize;
            for (fx, (&iv, &ov)) in in_r.iter().zip(out_r.iter()).enumerate() {
                if iv >= in_min || ov >= out_min {
                    if lo == FIELD_W {
                        lo = fx;
                    }
                    hi = fx;
                }
            }
            *bounds = (lo as u16, hi as u16);
        }
    }
    let mut cached = [usize::MAX; 2];
    for sy in 0..height {
        let fy_q8 = vertical.q8(sy, 1);
        let row = &mut yuyv[sy * row_bytes..sy * row_bytes + row_bytes];
        if use_cache {
            let top = (fy_q8 >> 8).min(FIELD_H - 1);
            let bottom = (top + 1).min(FIELD_H - 1);
            let (t_lo, t_hi) = row_bounds[top];
            let (b_lo, b_hi) = row_bounds[bottom];
            if t_lo > t_hi && b_lo > b_hi {
                continue;
            }
            for y in [top, bottom] {
                let slot = y & 1;
                if cached[slot] != y {
                    expand_row(field, y, horizontal, &mut rows[slot][..pairs]);
                    cached[slot] = y;
                }
            }
            let (p_lo, p_hi) = if exact_2x {
                let fx_lo = t_lo.min(b_lo) as usize;
                let fx_hi = t_hi.max(b_hi) as usize;
                ((fx_lo * 2).saturating_sub(1), (fx_hi * 2 + 3).min(pairs))
            } else {
                (0, pairs)
            };
            let f = (fy_q8 & 0xFF) as u32;
            let inv_f = 256 - f;
            let row_a = &rows[top & 1][p_lo..p_hi];
            let row_b = &rows[bottom & 1][p_lo..p_hi];
            for ((pair, a), b) in row.as_chunks_mut::<4>().0[p_lo..p_hi]
                .iter_mut()
                .zip(row_a.iter())
                .zip(row_b.iter())
            {
                if a[0] < in_min && b[0] < in_min && a[1] < out_min && b[1] < out_min {
                    continue;
                }
                let inner = (u32::from(a[0]) * inv_f + u32::from(b[0]) * f) >> 8;
                let outer = (u32::from(a[1]) * inv_f + u32::from(b[1]) * f) >> 8;
                blend_pair(pair, inner, outer);
            }
        } else {
            for (x, pair) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let fx = horizontal.q8(x * 2, 2);
                let inner = u32::from(sample_field_q8(&field.inner, fx, fy_q8));
                let outer = u32::from(sample_field_q8(&field.outer, fx, fy_q8));
                blend_pair(pair, inner, outer);
            }
        }
    }
}

/// Applies dual-scale exponential IIR halation in-place to a YUYV buffer (`ModeB` / `ModeC` still
/// capture and ARMv7-A live view). Zero heap allocation; uses `.bss` scratch on ARMv7-A.
pub fn apply_halation_yuyv(yuyv: &mut [u8], width: usize, height: usize, mode: HalationMode) {
    apply_halation_yuyv_tuned(yuyv, width, height, mode, HalationTuning::default());
}

/// Tuned YUYV halation entry point using the five Studio halation controls.
pub fn apply_halation_yuyv_tuned(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    mode: HalationMode,
    tuning: HalationTuning,
) {
    if mode == HalationMode::Off || tuning.gain == 0 {
        return;
    }
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        // SAFETY: tightly packed integer arrays, initialized by this stage.
        let field = unsafe { lease.view::<ScatterScratch>() };
        apply_halation_yuyv_with_field(yuyv, width, height, mode, tuning, field);
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let mut field = ScatterScratch {
            field: HalationField::zeroed(),
            rows: [[[0; 2]; MAX_PAIRS]; 2],
            energy: [0; 256],
            blend_lut: [0; BLEND_LUT_ENTRIES],
        };
        apply_halation_yuyv_with_field(yuyv, width, height, mode, tuning, &mut field);
    }
}

/// Applies tuned dual-scale exponential IIR halation in-place to an NV16 still frame.
#[allow(clippy::too_many_arguments)]
pub fn apply_halation_nv16_tuned(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    mode: HalationMode,
    tuning: HalationTuning,
) {
    if mode == HalationMode::Off
        || tuning.gain == 0
        || width < 2
        || height < 2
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
    let field = unsafe { lease.view::<ScatterScratch>() };
    let ScatterScratch {
        field: hal_field,
        rows,
        energy,
        blend_lut,
    } = field;
    let (thresh, inner_gain, outer_gain) = tuning.gains_u8(mode);
    let red_trigger = mode.is_red_backscatter();
    for (i, e) in energy.iter_mut().enumerate() {
        *e = highlight_energy(i as u8, thresh);
    }
    if red_trigger {
        extract_field_xy(hal_field, width, height, |row, x| {
            let yv = y[row * y_stride + x] as i32;
            let v = uv[row * uv_stride + (x & !1) + 1] as i32;
            let eff = (yv + (((v - 128) * 3) >> 3)).clamp(0, 255) as usize;
            energy[eff]
        });
    } else {
        extract_field_xy(hal_field, width, height, |row, x| {
            energy[y[row * y_stride + x] as usize]
        });
    }
    if hal_field.inner.iter().all(|&v| v == 0) {
        return;
    }
    solve_dual_scale_field(hal_field, mode, tuning);
    let (tin, tout) = tuning.tint_q8(mode);
    let in_gain = u32::from(inner_gain);
    let out_gain = u32::from(outer_gain);
    // Pre-fold `in_gain`/`out_gain` and BT.601 YCbCr tint weights into Q12 scalars once per frame
    // (eliminates per-pair `h_in`/`h_out` multiplies and 1 KiB stack `outer_lut`).
    let in_y = ((((77 * tin[0] + 150 * tin[1] + 29 * tin[2]) >> 8) * in_gain) >> 8) as i32;
    let out_y = ((((77 * tout[0] + 150 * tout[1] + 29 * tout[2]) >> 8) * out_gain) >> 8) as i32;
    let in_u = (((-43 * tin[0] as i32 - 85 * tin[1] as i32 + 128 * tin[2] as i32) >> 8)
        * in_gain as i32)
        >> 8;
    let out_u = (((-43 * tout[0] as i32 - 85 * tout[1] as i32 + 128 * tout[2] as i32) >> 8)
        * out_gain as i32)
        >> 8;
    let in_v = (((128 * tin[0] as i32 - 107 * tin[1] as i32 - 21 * tin[2] as i32) >> 8)
        * in_gain as i32)
        >> 8;
    let out_v = (((128 * tout[0] as i32 - 107 * tout[1] as i32 - 21 * tout[2] as i32) >> 8)
        * out_gain as i32)
        >> 8;
    let blend_pair = |y0: u8, y1: u8, u: u8, v: u8, inner: u32, outer: u32| -> (u8, u8, u8, u8) {
        let inn = inner as i32;
        let out_i = outer as i32;
        let dy = ((inn * in_y + out_i * out_y) >> 16).clamp(0, 255) as u32;
        if dy == 0 {
            return (y0, y1, u, v);
        }
        let du_raw = ((inn * in_u + out_i * out_u) >> 16).clamp(-127, 127);
        let dv_raw = ((inn * in_v + out_i * out_v) >> 16).clamp(-127, 127);
        let ny0 = (y0 as u32 + (((255 - y0 as u32) * dy + 128) >> 8)) as u8;
        let ny1 = (y1 as u32 + (((255 - y1 as u32) * dy + 128) >> 8)) as u8;
        let y_avg = (y0 as u32 + y1 as u32) >> 1;
        let atten = (255 - ((y_avg * 245) >> 8)) as i32;
        let nu = (u as i32 + ((du_raw * atten) >> 8)).clamp(0, 255) as u8;
        let nv = (v as i32 + ((dv_raw * atten) >> 8)).clamp(0, 255) as u8;
        (ny0, ny1, nu, nv)
    };
    let horizontal = FieldAxis::new(FIELD_W, width);
    let vertical = FieldAxis::new(FIELD_H, height);
    let pairs = width / 2;
    let use_cache = height > FIELD_H && pairs <= MAX_PAIRS;
    let exact_2x = pairs == FIELD_W * 2 && horizontal.0 == 16384;
    let mut row_bounds = [(FIELD_W as u16, 0u16); FIELD_H];
    let in_min: u16 = if in_gain == 0 {
        u16::MAX
    } else {
        65536_u32.div_ceil(in_gain).min(u16::MAX as u32) as u16
    };
    let out_min: u16 = if out_gain == 0 {
        u16::MAX
    } else {
        65536_u32.div_ceil(out_gain).min(u16::MAX as u32) as u16
    };
    if use_cache {
        for (fy, bounds) in row_bounds.iter_mut().enumerate() {
            let base = fy * FIELD_W;
            let in_r = &hal_field.inner[base..base + FIELD_W];
            let out_r = &hal_field.outer[base..base + FIELD_W];
            let mut lo = FIELD_W;
            let mut hi = 0usize;
            for (fx, (&iv, &ov)) in in_r.iter().zip(out_r.iter()).enumerate() {
                if iv >= in_min || ov >= out_min {
                    if lo == FIELD_W {
                        lo = fx;
                    }
                    hi = fx;
                }
            }
            *bounds = (lo as u16, hi as u16);
        }
    }
    let mut cached = [usize::MAX; 2];
    for row in 0..height {
        let fy_q8 = vertical.q8(row, 1);
        if use_cache {
            let top = (fy_q8 >> 8).min(FIELD_H - 1);
            let bottom = (top + 1).min(FIELD_H - 1);
            let (t_lo, t_hi) = row_bounds[top];
            let (b_lo, b_hi) = row_bounds[bottom];
            if t_lo > t_hi && b_lo > b_hi {
                continue;
            }
            for fy in [top, bottom] {
                let slot = fy & 1;
                if cached[slot] != fy {
                    expand_row(hal_field, fy, horizontal, &mut rows[slot][..pairs]);
                    cached[slot] = fy;
                }
            }
            let (p_lo, p_hi) = if exact_2x {
                let fx_lo = t_lo.min(b_lo) as usize;
                let fx_hi = t_hi.max(b_hi) as usize;
                ((fx_lo * 2).saturating_sub(1), (fx_hi * 2 + 3).min(pairs))
            } else {
                let fx_lo = t_lo.min(b_lo) as usize;
                let fx_hi = t_hi.max(b_hi) as usize;
                let lo = (fx_lo.saturating_sub(1) * pairs) / FIELD_W;
                let hi = (((fx_hi + 2) * pairs).div_ceil(FIELD_W)).min(pairs);
                (lo, hi)
            };
            let f = (fy_q8 & 0xFF) as u32;
            let inv_f = 256 - f;
            let row_a_ptr = rows[top & 1].as_ptr();
            let row_b_ptr = rows[bottom & 1].as_ptr();
            let y_row_ptr = unsafe { y.as_mut_ptr().add(row * y_stride) };
            let uv_row_ptr = unsafe { uv.as_mut_ptr().add(row * uv_stride) };
            let mut p = p_lo;
            while p < p_hi {
                unsafe {
                    let a = *row_a_ptr.add(p);
                    let b = *row_b_ptr.add(p);
                    if a[0] >= in_min || b[0] >= in_min || a[1] >= out_min || b[1] >= out_min {
                        let inner = (u32::from(a[0]) * inv_f + u32::from(b[0]) * f) >> 8;
                        let outer = (u32::from(a[1]) * inv_f + u32::from(b[1]) * f) >> 8;
                        let x = p * 2;
                        let yp = y_row_ptr.add(x);
                        let cp = uv_row_ptr.add(x);
                        let (ny0, ny1, nu, nv) =
                            blend_pair(*yp, *yp.add(1), *cp, *cp.add(1), inner, outer);
                        *yp = ny0;
                        *yp.add(1) = ny1;
                        *cp = nu;
                        *cp.add(1) = nv;
                    }
                }
                p += 1;
            }
        } else {
            for p in 0..pairs {
                let fx = horizontal.q8(p * 2, 2);
                let inner = u32::from(sample_field_q8(&hal_field.inner, fx, fy_q8));
                let outer = u32::from(sample_field_q8(&hal_field.outer, fx, fy_q8));
                let yi = row * y_stride + p * 2;
                let ci = row * uv_stride + p * 2;
                let (ny0, ny1, nu, nv) =
                    blend_pair(y[yi], y[yi + 1], uv[ci], uv[ci + 1], inner, outer);
                y[yi] = ny0;
                y[yi + 1] = ny1;
                uv[ci] = nu;
                uv[ci + 1] = nv;
            }
        }
    }
    let _ = blend_lut;
}

/// Applies dual-scale exponential IIR halation in-place to an RGB888 buffer (for `gm1-sim`
/// JPEG/PNG live preview and export).
pub fn apply_halation_rgb8(rgb: &mut [u8], width: usize, height: usize, mode: HalationMode) {
    apply_halation_rgb8_tuned(rgb, width, height, mode, HalationTuning::default());
}

/// Tuned RGB888 halation entry point using the five Studio halation controls.
pub fn apply_halation_rgb8_tuned(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: HalationMode,
    tuning: HalationTuning,
) {
    if mode == HalationMode::Off
        || tuning.gain == 0
        || width < 2
        || height < 2
        || rgb.len() < width * height * 3
    {
        return;
    }
    let (thresh, inner_gain, outer_gain) = tuning.gains_u8(mode);
    let red_trigger = mode.is_red_backscatter();
    let mut field = HalationField::zeroed();
    let row_bytes = width * 3;
    extract_field(&mut field, width, height, |i| {
        let p = i * 3;
        let luma = if red_trigger {
            (rgb[p] as u32 * 150 + rgb[p + 1] as u32 * 86 + rgb[p + 2] as u32 * 20) >> 8
        } else {
            (rgb[p] as u32 * 90 + rgb[p + 1] as u32 * 136 + rgb[p + 2] as u32 * 30) >> 8
        };
        highlight_energy(luma as u8, thresh)
    });

    solve_dual_scale_field(&mut field, mode, tuning);

    let (tin, tout) = tuning.tint_q8(mode);
    let horizontal = FieldAxis::new(FIELD_W, width);
    let vertical = FieldAxis::new(FIELD_H, height);
    for sy in 0..height {
        let fy_q8 = vertical.q8(sy, 1);
        let row = &mut rgb[sy * row_bytes..sy * row_bytes + row_bytes];
        for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let fx_q8 = horizontal.q8(x, 1);
            let h_in =
                (sample_field_q8(&field.inner, fx_q8, fy_q8) as u32 * inner_gain as u32) >> 16;
            let h_out =
                (sample_field_q8(&field.outer, fx_q8, fy_q8) as u32 * outer_gain as u32) >> 16;
            if h_in > 0 || h_out > 0 {
                let halo_r = ((h_in * tin[0] + h_out * tout[0]) >> 8).min(255);
                let halo_g = ((h_in * tin[1] + h_out * tout[1]) >> 8).min(255);
                let halo_b = ((h_in * tin[2] + h_out * tout[2]) >> 8).min(255);
                px[0] = screen_blend_u8(px[0], halo_r);
                px[1] = screen_blend_u8(px[1], halo_g);
                px[2] = screen_blend_u8(px[2], halo_b);
            }
        }
    }
}

/// Option 3 — Linear-light RAW halation applied to scene-referred linear `f32` RGB (`0.0..4.0+`)
/// **before** the OETF tone curve and 3D LUT. True bright speculars (`> 1.0`) naturally drive
/// authentic remjet-removed red-orange scatter while diffuse bright surfaces stay clean.
pub fn apply_halation_linear_rgb(
    lin_rgb: &mut [f32],
    width: usize,
    height: usize,
    mode: HalationMode,
) {
    apply_halation_linear_rgb_tuned(lin_rgb, width, height, mode, HalationTuning::default());
}

/// Tuned linear-light RAW halation entry point using the five Studio halation controls.
pub fn apply_halation_linear_rgb_tuned(
    lin_rgb: &mut [f32],
    width: usize,
    height: usize,
    mode: HalationMode,
    tuning: HalationTuning,
) {
    if mode == HalationMode::Off
        || tuning.gain == 0
        || width < 2
        || height < 2
        || lin_rgb.len() < width * height * 3
    {
        return;
    }
    let (thresh, inner_gain, outer_gain) = tuning.gains_linear(mode);
    let mut field = HalationField::zeroed();
    let row_len = width * 3;

    extract_field(&mut field, width, height, |i| {
        let p = i * 3;
        let luma = 0.35 * lin_rgb[p] + 0.55 * lin_rgb[p + 1] + 0.10 * lin_rgb[p + 2];
        ((luma - thresh).clamp(0.0, 3.0) * 21_000.0) as u16
    });

    solve_dual_scale_field(&mut field, mode, tuning);

    let (tin, tout) = tuning.tint_linear(mode);
    let horizontal = FieldAxis::new(FIELD_W, width);
    let vertical = FieldAxis::new(FIELD_H, height);
    let inv_scale = 1.0 / 21_000.0;
    for sy in 0..height {
        let fy_q8 = vertical.q8(sy, 1);
        let row = &mut lin_rgb[sy * row_len..sy * row_len + row_len];
        for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let fx_q8 = horizontal.q8(x, 1);
            let h_in = sample_field_q8(&field.inner, fx_q8, fy_q8) as f32 * inv_scale * inner_gain;
            let h_out = sample_field_q8(&field.outer, fx_q8, fy_q8) as f32 * inv_scale * outer_gain;
            if h_in + h_out > 1e-4 {
                px[0] += h_in * tin[0] + h_out * tout[0];
                px[1] += h_in * tin[1] + h_out * tout[1];
                px[2] += h_in * tin[2] + h_out * tout[2];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn expanded_rows_match_reference_at_irregular_widths() {
        let mut field = HalationField::zeroed();
        for i in 0..FIELD_LEN {
            field.inner[i] = (i * 739) as u16;
            field.outer[i] = (i * 33 + 125) as u16;
        }
        for width in [182, 720, 4592, 8192] {
            let axis = FieldAxis::new(FIELD_W, width);
            let mut expanded = vec![[0; 2]; width / 2];
            for y in [0, 59, 119] {
                expand_row(&field, y, axis, &mut expanded);
                for (i, pair) in expanded.iter().enumerate() {
                    let fx = axis.q8(i * 2, 2);
                    assert_eq!(
                        *pair,
                        [
                            sample_field_q8(&field.inner, fx, 256 * y),
                            sample_field_q8(&field.outer, fx, 256 * y)
                        ]
                    );
                }
            }
        }
    }

    #[test]
    fn moving_pinlight_retains_energy_and_tracks_within_one_cell() {
        // Move across adjacent 4px cell boundaries. Exclude the white core.
        let (w, h) = (720, 480);
        let mut totals = std::vec::Vec::new();
        for x in 355..=365 {
            let i = 242 * w + x;
            let mut packed = vec![0u8; w * h * 2];
            for pair in packed.as_chunks_mut::<4>().0 {
                pair[1] = 128;
                pair[3] = 128;
            }
            packed[i * 2] = 255;
            apply_halation_yuyv(&mut packed, w, h, HalationMode::Strong);
            packed[i * 2] = 0;
            let (mut sum, mut moment) = (0usize, 0usize);
            for (p, &v) in packed.iter().step_by(2).enumerate() {
                sum += usize::from(v);
                moment += (p % w) * usize::from(v);
            }
            assert!(sum > 0 && moment.abs_diff(sum * x) <= 4 * sum);
            totals.push(sum);
        }
        assert!(totals.iter().max().unwrap() * 10 <= totals.iter().min().unwrap() * 11);
    }

    #[test]
    fn field_centers_track_pixel_and_yuyv_pair_centers() {
        for (cells, pixels) in [
            (180, 720),
            (120, 480),
            (180, 4592),
            (120, 3448),
            (180, 8192),
            (120, 61),
        ] {
            let axis = FieldAxis::new(cells, pixels);
            for count in 1..=2 {
                for first in 0..=pixels - count {
                    let expected = (((2 * first + count) * cells * 128 + pixels / 2) / pixels)
                        .saturating_sub(128);
                    assert!(axis.q8(first, count).abs_diff(expected) <= 17);
                }
            }
        }
    }

    #[test]
    fn sparse_lights_survive_cell_boundaries_without_swamping_flat_areas() {
        let mut field = HalationField::zeroed();
        let (w, h) = (721, 481);
        for (x, y) in [(0, 0), (359, 239), (360, 240), (361, 241), (720, 480)] {
            extract_field(&mut field, w, h, |i| if i == y * w + x { 64000 } else { 0 });
            let total: u32 = field.inner.iter().copied().map(u32::from).sum();
            assert!((16_000..=20_000).contains(&total));
        }
        extract_field(&mut field, w, h, |_| 1000);
        assert!(field.inner.iter().all(|&v| v == 1000));
    }

    #[test]
    fn off_grid_specular_scatter_reaches_all_render_paths() {
        let (w, h) = (720, 480);
        let mut rgb = vec![0; w * h * 3];
        let mut linear = vec![0.0; w * h * 3];
        let mut packed = vec![0; w * h * 2];
        for pair in packed.as_chunks_mut::<4>().0 {
            pair[1] = 128;
            pair[3] = 128;
        }
        let i = 243 * w + 363;
        rgb[i * 3..i * 3 + 3].fill(255);
        linear[i * 3..i * 3 + 3].fill(4.0);
        packed[i * 2] = 255;
        let mode = HalationMode::Strong;
        apply_halation_rgb8(&mut rgb, w, h, mode);
        apply_halation_linear_rgb(&mut linear, w, h, mode);
        apply_halation_yuyv(&mut packed, w, h, mode);
        assert!(rgb[(i - 1) * 3] > 0);
        assert!(linear[(i - 1) * 3] > 0.0);
        assert!(packed[(i - 1) * 2] > 0);
    }

    #[test]
    fn test_halation_modes_bloom_red_orange_around_specular_and_preserve_off() {
        // Dark 64×48 scene with a bright white specular lamp in the center
        let (w, h) = (64usize, 48usize);
        let mut rgb = vec![16u8; w * h * 3];
        for y in 20..28 {
            for x in 28..36 {
                let p = (y * w + x) * 3;
                rgb[p] = 255;
                rgb[p + 1] = 255;
                rgb[p + 2] = 255;
            }
        }

        // Off mode leaves buffer untouched
        let mut off_buf = rgb.clone();
        apply_halation_rgb8(&mut off_buf, w, h, HalationMode::Off);
        assert_eq!(off_buf, rgb);

        // Cine800T creates a warm red-dominant halo around the specular (R > G > B)
        let mut cine_buf = rgb.clone();
        apply_halation_rgb8(&mut cine_buf, w, h, HalationMode::Cine800T);
        let ring = (24 * w + 38) * 3; // 2 px right of specular edge
        assert!(
            cine_buf[ring] > rgb[ring] + 10,
            "Expected red halation bloom at ring pixel, got {:?}",
            &cine_buf[ring..ring + 3]
        );
        assert!(cine_buf[ring] > cine_buf[ring + 1]);
        assert!(cine_buf[ring + 1] >= cine_buf[ring + 2]);

        // YUYV halation increases V (red chroma) around specular
        let mut yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                yuyv[(y * w + x) * 2] = if (20..28).contains(&y) && (28..36).contains(&x) {
                    255
                } else {
                    20
                };
            }
        }
        apply_halation_yuyv(&mut yuyv, w, h, HalationMode::Strong);
        // In YUYV [Y0, U, Y1, V], even x holds U and odd x holds V
        let u_ring = yuyv[(24 * w + 38) * 2 + 1];
        let v_ring = yuyv[(24 * w + 39) * 2 + 1];
        assert!(
            u_ring < 126,
            "Expected warm -U shift in YUYV, got U={u_ring}"
        );
        assert!(
            v_ring > 132,
            "Expected red +V shift in YUYV, got V={v_ring}"
        );

        // Option 3 linear-light RAW halation adds red-dominant linear scatter
        let mut lin = vec![0.05f32; w * h * 3];
        for y in 20..28 {
            for x in 28..36 {
                let p = (y * w + x) * 3;
                lin[p] = 2.5;
                lin[p + 1] = 2.5;
                lin[p + 2] = 2.5;
            }
        }
        apply_halation_linear_rgb(&mut lin, w, h, HalationMode::Cine800T);
        assert!(lin[ring] > 0.15);
        assert!(lin[ring] > lin[ring + 1]);
        assert!(lin[ring + 1] > lin[ring + 2]);
    }

    #[test]
    fn halation_tuning_and_new_modes_are_bounded_and_distinct() {
        let (w, h) = (64usize, 48usize);
        let mut base_rgb = vec![18u8; w * h * 3];
        for y in 18..30 {
            for x in 26..38 {
                let p = (y * w + x) * 3;
                base_rgb[p..p + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let mut yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                yuyv[(y * w + x) * 2] = if (18..30).contains(&y) && (26..38).contains(&x) {
                    255
                } else {
                    18
                };
            }
        }
        let mut signatures = vec![];
        for mode in HalationMode::ALL {
            let mut rgb = base_rgb.clone();
            apply_halation_rgb8_tuned(&mut rgb, w, h, mode, HalationTuning::default());
            let mut yb = yuyv.clone();
            apply_halation_yuyv_tuned(&mut yb, w, h, mode, HalationTuning::default());
            let mut lin = vec![0.04f32; w * h * 3];
            for y in 18..30 {
                for x in 26..38 {
                    let p = (y * w + x) * 3;
                    lin[p..p + 3].copy_from_slice(&[2.4, 2.4, 2.4]);
                }
            }
            apply_halation_linear_rgb_tuned(&mut lin, w, h, mode, HalationTuning::default());
            assert!(lin.iter().all(|v| v.is_finite()));
            if mode != HalationMode::Off {
                signatures.push((mode, rgb, yb));
            }
        }
        assert_eq!(signatures.len(), 9);
        for i in 0..signatures.len() {
            for j in i + 1..signatures.len() {
                assert!(
                    signatures[i].1 != signatures[j].1 || signatures[i].2 != signatures[j].2,
                    "{:?} and {:?} should differ",
                    signatures[i].0,
                    signatures[j].0
                );
            }
        }
        let mut strong = base_rgb.clone();
        let mut wide = base_rgb.clone();
        let mut cool = base_rgb.clone();
        apply_halation_rgb8_tuned(
            &mut strong,
            w,
            h,
            HalationMode::Cine800T,
            HalationTuning {
                gain: 15,
                spread: 15,
                threshold: 4,
                tint: 10,
                streak: 8,
            },
        );
        apply_halation_rgb8_tuned(
            &mut wide,
            w,
            h,
            HalationMode::Cine800T,
            HalationTuning {
                gain: 15,
                spread: 15,
                threshold: 4,
                tint: 10,
                streak: 8,
            },
        );
        apply_halation_rgb8_tuned(
            &mut cool,
            w,
            h,
            HalationMode::Cine800T,
            HalationTuning {
                gain: 15,
                spread: 2,
                threshold: 11,
                tint: 2,
                streak: 8,
            },
        );
        assert_eq!(strong, wide);
        assert_ne!(strong, cool);
        let mut tight = base_rgb.clone();
        apply_halation_rgb8_tuned(
            &mut tight,
            w,
            h,
            HalationMode::Cine800T,
            HalationTuning {
                spread: 1,
                ..HalationTuning::default()
            },
        );
        let mut broad = base_rgb.clone();
        apply_halation_rgb8_tuned(
            &mut broad,
            w,
            h,
            HalationMode::Cine800T,
            HalationTuning {
                spread: 15,
                ..HalationTuning::default()
            },
        );
        assert_ne!(tight, broad);
        let mut off_gain = base_rgb.clone();
        apply_halation_rgb8_tuned(
            &mut off_gain,
            w,
            h,
            HalationMode::Cine800T,
            HalationTuning {
                gain: 0,
                ..HalationTuning::default()
            },
        );
        assert_eq!(off_gain, base_rgb);
    }

    #[test]
    fn optimized_iir_exp_2d_matches_naive_column_major_bit_for_bit() {
        let mut seed: u32 = 0x51A7_E01D;
        let mut init = [0u16; FIELD_LEN];
        for slot in &mut init {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *slot = ((seed >> 16) % 65281) as u16;
        }
        for shift in 1..=4 {
            let mut fast = init;
            iir_exp_2d_q8(&mut fast, shift);

            let mut naive = init;
            for y in 0..FIELD_H {
                let row = y * FIELD_W;
                let mut acc = naive[row] as i32;
                for x in 0..FIELD_W {
                    let v = naive[row + x] as i32;
                    acc += (v - acc) >> shift;
                    naive[row + x] = acc.clamp(0, 65280) as u16;
                }
                acc = naive[row + FIELD_W - 1] as i32;
                for x in (0..FIELD_W).rev() {
                    let v = naive[row + x] as i32;
                    acc += (v - acc) >> shift;
                    naive[row + x] = acc.clamp(0, 65280) as u16;
                }
            }
            for x in 0..FIELD_W {
                let mut acc = naive[x] as i32;
                for y in 0..FIELD_H {
                    let idx = y * FIELD_W + x;
                    let v = naive[idx] as i32;
                    acc += (v - acc) >> shift;
                    naive[idx] = acc.clamp(0, 65280) as u16;
                }
                acc = naive[(FIELD_H - 1) * FIELD_W + x] as i32;
                for y in (0..FIELD_H).rev() {
                    let idx = y * FIELD_W + x;
                    let v = naive[idx] as i32;
                    acc += (v - acc) >> shift;
                    naive[idx] = acc.clamp(0, 65280) as u16;
                }
            }
            assert_eq!(fast, naive, "bit-exact mismatch for shift={shift}");
        }
    }

    fn fnv1a64(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    #[test]
    fn golden_hashes_all_halation_modes_rgb_and_yuyv_and_irregular_sizes() {
        let make_scenes = |w: usize, h: usize| -> (std::vec::Vec<u8>, std::vec::Vec<u8>) {
            let mut rgb = vec![0u8; w * h * 3];
            let mut yuyv = vec![128u8; w * h * 2];
            for y in 0..h {
                for x in 0..w {
                    let bright = (y < h / 5)
                        || ((x.abs_diff(w / 3) < 4) && (y.abs_diff(h / 2) < 4))
                        || ((x.abs_diff(w * 2 / 3) < 3) && (y.abs_diff(h * 3 / 4) < 3));
                    let r = if bright { 252 } else { ((x * 180) / w) as u8 };
                    let g = if bright { 248 } else { ((y * 160) / h) as u8 };
                    let b = if bright {
                        242
                    } else {
                        (((x + y) * 90) / (w + h)) as u8
                    };
                    let p = (y * w + x) * 3;
                    rgb[p] = r;
                    rgb[p + 1] = g;
                    rgb[p + 2] = b;
                    let yp = (y * w + x) * 2;
                    yuyv[yp] = ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8;
                    yuyv[yp + 1] = if x % 2 == 0 {
                        (128 + ((b as i32 - g as i32) >> 2)).clamp(0, 255) as u8
                    } else {
                        (128 + ((r as i32 - g as i32) >> 2)).clamp(0, 255) as u8
                    };
                }
            }
            (rgb, yuyv)
        };

        // 1. All 9 active modes at exact 180x120 field size (RGB888 + YUYV)
        let (base_rgb, base_yuyv) = make_scenes(180, 120);
        let mut h_rgb = 0xcbf2_9ce4_8422_2325u64;
        let mut h_yuyv = 0xcbf2_9ce4_8422_2325u64;
        for mode in HalationMode::ALL {
            if mode == HalationMode::Off {
                continue;
            }
            let mut r = base_rgb.clone();
            apply_halation_rgb8(&mut r, 180, 120, mode);
            h_rgb ^= fnv1a64(&r);
            h_rgb = h_rgb.wrapping_mul(0x0000_0100_0000_01b3);

            let mut y = base_yuyv.clone();
            apply_halation_yuyv(&mut y, 180, 120, mode);
            h_yuyv ^= fnv1a64(&y);
            h_yuyv = h_yuyv.wrapping_mul(0x0000_0100_0000_01b3);
        }

        // 2. Irregular size (196x132, exercises cached row expansion) + custom tuning
        let (irr_rgb, irr_yuyv) = make_scenes(196, 132);
        let custom = HalationTuning {
            gain: 14,
            spread: 12,
            threshold: 5,
            tint: 11,
            streak: 12,
        };
        let mut r_irr = irr_rgb;
        apply_halation_rgb8_tuned(&mut r_irr, 196, 132, HalationMode::Cine800T, custom);
        let mut y_irr = irr_yuyv;
        apply_halation_yuyv_tuned(&mut y_irr, 196, 132, HalationMode::Cine800T, custom);
        let h_irr_rgb = fnv1a64(&r_irr);
        let h_irr_yuyv = fnv1a64(&y_irr);

        // Bit-exact golden FNV-1a hashes locking all 9 modes + irregular-width tuned path.
        // Any performance optimization MUST preserve these exact hashes.
        assert_eq!(
            h_rgb, 0x85a5_2144_6178_68b4,
            "halation 180x120 RGB golden hash mismatch"
        );
        assert_eq!(
            h_yuyv, 0xdb61_5e5a_0288_aee4,
            "halation 180x120 YUYV golden hash mismatch"
        );
        assert_eq!(
            h_irr_rgb, 0xc31b_d508_1c60_1104,
            "halation 196x132 tuned RGB golden hash mismatch"
        );
        assert_eq!(
            h_irr_yuyv, 0xf1c6_22e1_54b6_3839,
            "halation 196x132 tuned YUYV golden hash mismatch"
        );
    }

    #[test]
    fn red_backscatter_blooms_warm_and_white_but_suppresses_cyan_neon() {
        let (w, h) = (180usize, 120usize);
        let mut rgb = vec![12u8; w * h * 3];
        // Left: bright warm tungsten lamp (255, 225, 130); Right: cyan neon (35, 235, 255)
        for y in 52..68 {
            for x in 36..52 {
                let p = (y * w + x) * 3;
                rgb[p..p + 3].copy_from_slice(&[255, 225, 130]);
            }
            for x in 128..144 {
                let p = (y * w + x) * 3;
                rgb[p..p + 3].copy_from_slice(&[35, 235, 255]);
            }
        }
        apply_halation_rgb8(&mut rgb, w, h, HalationMode::Cine800T);
        // 3px outside the warm lamp should have a clear crimson halo; 3px outside cyan stays dark
        let warm_rim_r = rgb[(60 * w + 55) * 3];
        let cyan_rim_r = rgb[(60 * w + 147) * 3];
        assert!(
            warm_rim_r >= cyan_rim_r + 8,
            "warm lamp rim R ({warm_rim_r}) should strongly exceed cyan neon rim R ({cyan_rim_r})"
        );
        assert_eq!(
            cyan_rim_r, 12,
            "pure cyan neon should not trigger red halation"
        );
    }

    #[test]
    fn fast_720x480_extract_and_expand_match_generic_bit_for_bit() {
        let (w, h) = (FIELD_W * 4, FIELD_H * 4);
        let mut yuyv = vec![0u8; w * h * 2];
        for y in 0..h {
            for x in (0..w).step_by(2) {
                let idx = (y * w + x) * 2;
                let spot = (x == 0 && y == 0)
                    || (196..264).contains(&x) && (116..184).contains(&y)
                    || (712..720).contains(&x) && (472..480).contains(&y);
                let (y0, u, y1, v) = if spot {
                    (248, 108, 232, 196)
                } else {
                    (
                        ((x.wrapping_mul(7) ^ y.wrapping_mul(13)) & 0xFF) as u8,
                        128,
                        ((x.wrapping_mul(11) + y.wrapping_mul(5)) & 0xFF) as u8,
                        ((x + y * 3) & 0xFF) as u8,
                    )
                };
                yuyv[idx..idx + 4].copy_from_slice(&[y0, u, y1, v]);
            }
        }
        for &red_trigger in &[false, true] {
            for &thresh in &[140u8, 170, 200, 225] {
                let mut energy = [0u16; 256];
                for (i, e) in energy.iter_mut().enumerate() {
                    *e = highlight_energy(i as u8, thresh);
                }
                let mut fast = HalationField::zeroed();
                let mut generic = HalationField::zeroed();
                let mut energy8 = [0u8; 256];
                let mut vbias = [0i8; 256];
                for i in 0..256 {
                    energy8[i] = (energy[i] >> 8) as u8;
                    vbias[i] = (((i as i32 - 128) * 3) >> 3) as i8;
                }
                let mut energy2d = std::vec![0u8; 65536];
                build_energy2d(energy2d.as_mut_ptr(), &vbias, &energy8);
                let any = extract_field_yuyv_4x4(
                    &mut fast,
                    &yuyv,
                    &energy8,
                    energy2d.as_ptr(),
                    thresh,
                    red_trigger,
                );
                if red_trigger {
                    extract_field(&mut generic, w, h, |i| {
                        let yv = yuyv[i * 2] as i32;
                        let v = yuyv[(i & !1) * 2 + 3] as i32;
                        let eff = (yv + (((v - 128) * 3) >> 3)).clamp(0, 255) as usize;
                        energy[eff]
                    });
                } else {
                    extract_field(&mut generic, w, h, |i| energy[yuyv[i * 2] as usize]);
                }
                assert_eq!(fast.inner, generic.inner);
                assert_eq!(any, generic.inner.iter().any(|&v| v != 0));
            }
        }
        // Verify expand_row 720-wide fast path matches generic FieldAxis interpolation bit-for-bit.
        let mut field = HalationField::zeroed();
        for (i, slot) in field.inner.iter_mut().enumerate() {
            *slot = if i % 7 == 0 {
                ((i * 97) & 0x7FFF) as u16
            } else {
                0
            };
        }
        for (i, slot) in field.outer.iter_mut().enumerate() {
            *slot = if i % 5 == 0 {
                ((i * 131) & 0x7FFF) as u16
            } else {
                0
            };
        }
        let horiz = FieldAxis::new(FIELD_W, w);
        let mut fast_row = vec![[0u16; 2]; w / 2];
        for fy in [0usize, 1, 59, FIELD_H - 1] {
            expand_row(&field, fy, horiz, &mut fast_row);
            for (x, got) in fast_row.iter().enumerate() {
                let fx = horiz.q8(x * 2, 2);
                let left = (fx >> 8).min(FIELD_W - 1);
                let right = (left + 1).min(FIELD_W - 1);
                let f = (fx & 0xFF) as u32;
                let ref_in = ((u32::from(field.inner[fy * FIELD_W + left]) * (256 - f)
                    + u32::from(field.inner[fy * FIELD_W + right]) * f)
                    >> 8) as u16;
                let ref_out = ((u32::from(field.outer[fy * FIELD_W + left]) * (256 - f)
                    + u32::from(field.outer[fy * FIELD_W + right]) * f)
                    >> 8) as u16;
                assert_eq!(*got, [ref_in, ref_out], "row {fy} pair {x}");
            }
        }
    }
}
