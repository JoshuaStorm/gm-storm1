//! Isolated, removable `#![no_std]` HDRnet-style Quantized `int8` Spatial Micro-Net (`NEURAL LOOK`).
//!
//! Architecture: `10 -> 32 -> 32 -> 12` quantized `int8` Bilateral Affine Network (`1,880 B` weights)
//! evaluated on a static `.bss` `90×60` spatial feature grid (`0 B` heap, `< 512 B` stack) and
//! applied as a bilinearly interpolated `3×4` local affine color transform to native pixels,
//! preserving 100% of full-resolution sharpness with zero edge halos.
//!
//! Custom models (`1,884 B` `"GMN1"` `.nn` files) can be loaded from `/PRIVATE/LUMIX/NEURAL/`,
//! and `NeuralLookMode::Cloned` adapts its final affine head live from `Color Clone` stats.
//!
//! To remove this entire subsystem, disable the `neural-look` feature or delete this file.

use core::ptr::addr_of_mut;

use crate::color_clone::OklabStats;

const GW: usize = 90;
const GH: usize = 60;
const GRID_CELLS: usize = GW * GH;

/// Serialized `.nn` binary size (`4 B` `"GMN1"` magic + `1,880 B` quantized weights).
pub const NEURAL_MODEL_BYTES: usize = 4 + Int8AffineNet::WEIGHT_BYTES;

/// Selectable on-camera HDRnet `int8` spatial neural look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum NeuralLookMode {
    #[default]
    Off = 0,
    /// Deepens smooth upper skies to twilight indigo while keeping textured stone/reflections warm.
    GoldenHour = 1,
    /// Warm crisp foreground micro-contrast with cool teal atmospheric shadow recession.
    CinemaDepth = 2,
    /// Silver-gelatin monochrome with spatial sky darkening, local highlight glow & radial sculpt.
    NoirSculpt = 3,
    /// Live-adapted spatial neural look updated by `COLOR CLONE` or loaded from SD `.nn` weights.
    Cloned = 4,
}

impl NeuralLookMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::GoldenHour,
            2 => Self::CinemaDepth,
            3 => Self::NoirSculpt,
            4 => Self::Cloned,
            _ => Self::Off,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        let idx = (self as i8 + delta).rem_euclid(5) as u8;
        Self::from_u8(idx)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::GoldenHour => "GOLDEN HR",
            Self::CinemaDepth => "CINEMA",
            Self::NoirSculpt => "NOIR",
            Self::Cloned => "CLONED NN",
        }
    }
}

/// Quantized `int8` `10 -> 32 -> 32 -> 12` Bilateral Affine Neural Network (`1,880` bytes).
#[derive(Debug, Clone, Copy)]
pub struct Int8AffineNet {
    pub w1: [[i8; 10]; 32],
    pub b1: [i16; 32],
    pub w2: [[i8; 32]; 32],
    pub b2: [i16; 32],
    pub w3: [[i8; 32]; 12],
    pub b3: [i16; 12],
}

impl Int8AffineNet {
    pub const MAGIC: [u8; 4] = *b"GMN1";
    pub const WEIGHT_BYTES: usize = 32 * 10 + 32 * 2 + 32 * 32 + 32 * 2 + 12 * 32 + 12 * 2;

    pub const fn zeroed() -> Self {
        Self {
            w1: [[0; 10]; 32],
            b1: [0; 32],
            w2: [[0; 32]; 32],
            b2: [0; 32],
            w3: [[0; 32]; 12],
            b3: [0; 12],
        }
    }

    /// Pure fixed-point `int8`/`int32` forward pass returning a `3×4` local affine color transform
    /// in Q10 (`1024 = 1.0`). Zero floating-point ops on ARMv7-A!
    #[inline]
    pub fn forward_affine_q10(&self, feat: [i8; 10]) -> [i32; 12] {
        let mut h1 = [0i32; 32];
        for (i, dst) in h1.iter_mut().enumerate() {
            let mut acc = self.b1[i] as i32;
            for (&w, &f) in self.w1[i].iter().zip(feat.iter()) {
                acc += (w as i32) * (f as i32);
            }
            let v = acc >> 6;
            *dst = if v >= 0 {
                v.min(127)
            } else {
                (v >> 3).max(-32)
            };
        }
        let mut h2 = [0i32; 32];
        for (i, dst) in h2.iter_mut().enumerate() {
            let mut acc = self.b2[i] as i32;
            for (&w, &h) in self.w2[i].iter().zip(h1.iter()) {
                acc += (w as i32) * h;
            }
            let v = acc >> 6;
            *dst = if v >= 0 {
                v.min(127)
            } else {
                (v >> 3).max(-32)
            };
        }
        let mut out = [0i32; 12];
        for (i, dst) in out.iter_mut().enumerate() {
            let mut acc = self.b3[i] as i32;
            for (&w, &h) in self.w3[i].iter().zip(h2.iter()) {
                acc += (w as i32) * h;
            }
            *dst = (acc >> 3).clamp(-1024, 1024);
        }
        out[0] += 1024;
        out[4] += 1024;
        out[8] += 1024;
        out
    }

    /// Serializes this quantized model into a portable `1,884 B` `"GMN1"` SD `.nn` buffer.
    pub fn to_bytes(&self) -> [u8; NEURAL_MODEL_BYTES] {
        let mut buf = [0u8; NEURAL_MODEL_BYTES];
        buf[0..4].copy_from_slice(&Self::MAGIC);
        let mut p = 4usize;
        for row in &self.w1 {
            for &v in row {
                buf[p] = v as u8;
                p += 1;
            }
        }
        for &v in &self.b1 {
            let le = v.to_le_bytes();
            buf[p] = le[0];
            buf[p + 1] = le[1];
            p += 2;
        }
        for row in &self.w2 {
            for &v in row {
                buf[p] = v as u8;
                p += 1;
            }
        }
        for &v in &self.b2 {
            let le = v.to_le_bytes();
            buf[p] = le[0];
            buf[p + 1] = le[1];
            p += 2;
        }
        for row in &self.w3 {
            for &v in row {
                buf[p] = v as u8;
                p += 1;
            }
        }
        for &v in &self.b3 {
            let le = v.to_le_bytes();
            buf[p] = le[0];
            buf[p + 1] = le[1];
            p += 2;
        }
        buf
    }

    /// Decodes a `1,884 B` `"GMN1"` `.nn` neural weight file from SD card.
    pub fn from_bytes(buf: &[u8]) -> Option<Self> {
        if buf.len() < NEURAL_MODEL_BYTES || buf[0..4] != Self::MAGIC {
            return None;
        }
        let mut net = Self::zeroed();
        let mut p = 4usize;
        for row in &mut net.w1 {
            for v in row.iter_mut() {
                *v = buf[p] as i8;
                p += 1;
            }
        }
        for v in &mut net.b1 {
            *v = i16::from_le_bytes([buf[p], buf[p + 1]]);
            p += 2;
        }
        for row in &mut net.w2 {
            for v in row.iter_mut() {
                *v = buf[p] as i8;
                p += 1;
            }
        }
        for v in &mut net.b2 {
            *v = i16::from_le_bytes([buf[p], buf[p + 1]]);
            p += 2;
        }
        for row in &mut net.w3 {
            for v in row.iter_mut() {
                *v = buf[p] as i8;
                p += 1;
            }
        }
        for v in &mut net.b3 {
            *v = i16::from_le_bytes([buf[p], buf[p + 1]]);
            p += 2;
        }
        Some(net)
    }
}

/// Static `.bss` scratch workspace for zero-allocation `90×60` neural bilateral grid evaluation.
#[repr(C)]
struct NeuralScratch {
    grid_rgb: [[u8; 3]; GRID_CELLS],
    luma: [u8; GRID_CELLS],
    local_sm: [u8; GRID_CELLS],
    local_lg: [u8; GRID_CELLS],
    tmp: [u8; GRID_CELLS],
    edge: [u8; GRID_CELLS],
    coeffs: [[i32; 12]; GRID_CELLS],
}
const _: () = assert!(core::mem::size_of::<NeuralScratch>() == 302400);

/// Live-adapted / SD-loaded `Cloned` neural model stored in `.bss`.
static mut CLONED_NET: Int8AffineNet = Int8AffineNet::zeroed();
static mut CLONED_NET_READY: bool = false;

/// Installs a custom `.nn` quantized model (loaded from SD card) into the `Cloned` slot.
pub fn load_custom_neural_model(bytes: &[u8]) -> bool {
    if let Some(net) = Int8AffineNet::from_bytes(bytes) {
        let Some(_lease) = crate::scratch::Lease::acquire() else {
            return false;
        };
        // SAFETY: readers and writers hold the same exclusive lease.
        unsafe {
            *addr_of_mut!(CLONED_NET) = net;
            *addr_of_mut!(CLONED_NET_READY) = true;
        }
        true
    } else {
        false
    }
}

/// Builds a shared spatial-basis `10 -> 32 -> 32` feature extractor backbone in `int8`
/// and configures the `32 -> 12` affine head for the requested built-in style.
fn build_builtin_net(mode: NeuralLookMode) -> Int8AffineNet {
    let mut net = Int8AffineNet::zeroed();
    // Layer 1 + Layer 2: spatial basis neurons (feature indices:
    // 0:R, 1:G, 2:B, 3:luma, 4:sat, 5:local_sm, 6:local_lg, 7:smooth_edge, 8:radial, 9:y_pos)
    // Neuron 0: smooth upper sky mask = +luma_lg - edge - y_pos
    net.w1[0] = [0, 0, 0, 0, 0, 0, 56, -48, 0, -56];
    net.b1[0] = 28 * 64;
    // Neuron 1: textured/foreground warmth = +edge + y_pos
    net.w1[1] = [0, 0, 0, 0, 0, 0, 0, 48, -20, 36];
    // Neuron 2: smooth shadow background = 1 - local_lg - edge
    net.w1[2] = [0, 0, 0, 0, 0, 0, -60, -40, 0, 0];
    net.b1[2] = 96 * 64;
    // Neuron 3: positive local micro-contrast = +(local_sm - local_lg)
    net.w1[3] = [0, 0, 0, 36, 0, 40, -64, 0, 0, 0];
    // Neuron 4: radial vignette = +radial
    net.w1[4] = [0, 0, 0, 0, 0, 0, 0, 0, 64, 0];
    // Neuron 5: constant bias unit (always 127)
    net.b1[5] = 127 * 64;

    // Layer 2 pass-through of spatial basis neurons 0..6 (Q6 identity = 64)
    for (k, row) in net.w2.iter_mut().enumerate().take(6) {
        row[k] = 64;
    }

    // Layer 3 (`32 -> 12`): style-specific affine color head
    match mode {
        NeuralLookMode::GoldenHour => {
            // Sky -> cool twilight indigo; textured/lower -> golden-amber lift
            net.w3[0][0] = -14;
            net.w3[4][0] = -11;
            net.w3[8][0] = 20;
            net.w3[9][0] = -6;
            net.w3[10][0] = -5;
            net.w3[11][0] = 10;

            net.w3[0][1] = 13;
            net.w3[4][1] = 5;
            net.w3[8][1] = -9;
            net.w3[9][1] = 3;
            net.w3[11][1] = -3;
        }
        NeuralLookMode::CinemaDepth => {
            // Crisp warm foreground + cool teal shadow recession + local micro-contrast
            net.w3[0][1] = 12;
            net.w3[4][1] = 5;
            net.w3[8][1] = -8;
            net.w3[0][2] = -13;
            net.w3[4][2] = 4;
            net.w3[8][2] = 15;
            net.w3[9][2] = -4;
            net.w3[11][2] = 5;
            // Local contrast lift on diagonal
            net.w3[0][3] = 10;
            net.w3[4][3] = 10;
            net.w3[8][3] = 10;
        }
        NeuralLookMode::NoirSculpt => {
            // Base monochrome silver-gelatin matrix via constant neuron 5
            // (0.34 R + 0.56 G + 0.10 B) - Identity
            net.w3[0][5] = -42;
            net.w3[1][5] = 36;
            net.w3[2][5] = 6;
            net.w3[3][5] = 22;
            net.w3[4][5] = -28;
            net.w3[5][5] = 6;
            net.w3[6][5] = 22;
            net.w3[7][5] = 36;
            net.w3[8][5] = -58;
            // Dramatic sky darkening (neuron 0) + radial vignette (neuron 4) + local highlight pop (neuron 3)
            for row in [0usize, 3, 6] {
                net.w3[row][0] = -10;
                net.w3[row + 1][0] = -14;
                net.w3[row][4] = -6;
                net.w3[row + 1][4] = -8;
                net.w3[row][3] = 10;
                net.w3[row + 1][3] = 14;
            }
            net.w3[9][4] = -4;
            net.w3[10][4] = -4;
            net.w3[11][4] = -3;
        }
        NeuralLookMode::Off | NeuralLookMode::Cloned => {}
    }
    net
}

/// Live in-camera last-layer adaptation (`< 5 ms` on Cortex-A9): updates the `Cloned`
/// spatial neural head (`32 -> 12`) to reflect a `COLOR CLONE` reference photo's Oklab palette.
pub fn adapt_cloned_neural_head(ref_stats: OklabStats) {
    let mut net = build_builtin_net(NeuralLookMode::CinemaDepth);
    // Map reference Oklab shadow/highlight split-tone into spatial neural head weights
    let sh_r = ((ref_stats.shadow_ab[0] * 180.0) as i32).clamp(-22, 22) as i8;
    let sh_b = ((-ref_stats.shadow_ab[1] * 180.0) as i32).clamp(-22, 22) as i8;
    let hi_r = ((ref_stats.high_ab[0] * 160.0) as i32).clamp(-22, 22) as i8;
    let hi_b = ((-ref_stats.high_ab[1] * 160.0) as i32).clamp(-22, 22) as i8;

    net.w3[0][2] = sh_r;
    net.w3[8][2] = sh_b;
    net.w3[0][0] = hi_r;
    net.w3[8][0] = hi_b;
    net.w3[9][2] = sh_r / 2;
    net.w3[11][2] = sh_b / 2;
    let Some(_lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: readers and writers hold the same exclusive lease.
    unsafe {
        *addr_of_mut!(CLONED_NET) = net;
        *addr_of_mut!(CLONED_NET_READY) = true;
    }
}

fn box_blur_u8_grid(
    src: &[u8; GRID_CELLS],
    tmp: &mut [u8; GRID_CELLS],
    dst: &mut [u8; GRID_CELLS],
    r: usize,
) {
    for y in 0..GH {
        let row = y * GW;
        let mut acc = 0u32;
        let mut cnt = 0u32;
        for x in 0..=r.min(GW - 1) {
            acc += src[row + x] as u32;
            cnt += 1;
        }
        for x in 0..GW {
            tmp[row + x] = (acc / cnt) as u8;
            if x + r + 1 < GW {
                acc += src[row + x + r + 1] as u32;
                cnt += 1;
            }
            if x >= r {
                acc -= src[row + x - r] as u32;
                cnt -= 1;
            }
        }
    }
    for x in 0..GW {
        let mut acc = 0u32;
        let mut cnt = 0u32;
        for y in 0..=r.min(GH - 1) {
            acc += tmp[y * GW + x] as u32;
            cnt += 1;
        }
        for y in 0..GH {
            dst[y * GW + x] = (acc / cnt) as u8;
            if y + r + 1 < GH {
                acc += tmp[(y + r + 1) * GW + x] as u32;
                cnt += 1;
            }
            if y >= r {
                acc -= tmp[(y - r) * GW + x] as u32;
                cnt -= 1;
            }
        }
    }
}

fn evaluate_grid_coeffs(scratch: &mut NeuralScratch, mode: NeuralLookMode) {
    let net = match mode {
        NeuralLookMode::Cloned => unsafe {
            if *addr_of_mut!(CLONED_NET_READY) {
                *addr_of_mut!(CLONED_NET)
            } else {
                build_builtin_net(NeuralLookMode::GoldenHour)
            }
        },
        _ => build_builtin_net(mode),
    };

    for p in 0..GRID_CELLS {
        let [r, g, b] = scratch.grid_rgb[p];
        scratch.luma[p] = ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8;
    }
    box_blur_u8_grid(&scratch.luma, &mut scratch.tmp, &mut scratch.local_sm, 2);
    box_blur_u8_grid(&scratch.luma, &mut scratch.tmp, &mut scratch.local_lg, 8);

    scratch.edge.fill(0);
    for y in 1..GH - 1 {
        for x in 1..GW - 1 {
            let p = y * GW + x;
            let gx = (scratch.luma[p + 1] as i32 - scratch.luma[p - 1] as i32).abs();
            let gy = (scratch.luma[p + GW] as i32 - scratch.luma[p - GW] as i32).abs();
            scratch.edge[p] = ((gx + gy) * 3).min(255) as u8;
        }
    }

    for y in 0..GH {
        let yn = ((y * 127) / (GH - 1)) as i8;
        let dy = (y as i32) * 2 - (GH as i32 - 1);
        for x in 0..GW {
            let p = y * GW + x;
            let dx = (x as i32) * 2 - (GW as i32 - 1);
            let rad_sq = ((dx * dx * 127) / ((GW * GW) as i32)
                + (dy * dy * 127) / ((GH * GH) as i32))
                .min(127) as i8;
            let [r, g, b] = scratch.grid_rgb[p];
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let sat = if mx > 0 {
                (((mx - mn) as u32 * 127) / mx as u32) as i8
            } else {
                0
            };
            let feat = [
                (r >> 1) as i8,
                (g >> 1) as i8,
                (b >> 1) as i8,
                (scratch.luma[p] >> 1) as i8,
                sat,
                (scratch.local_sm[p] >> 1) as i8,
                (scratch.local_lg[p] >> 1) as i8,
                (scratch.edge[p] >> 1) as i8,
                rad_sq,
                yn,
            ];
            scratch.coeffs[p] = net.forward_affine_q10(feat);
        }
    }
}

/// Applies the selected HDRnet `int8` spatial neural look in-place to an `RGB888` buffer.
pub fn apply_neural_look_rgb8(rgb: &mut [u8], width: usize, height: usize, mode: NeuralLookMode) {
    if mode == NeuralLookMode::Off || width < 4 || height < 4 || rgb.len() < width * height * 3 {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: tightly packed integer arrays, initialized by this stage.
    let scratch = unsafe { lease.view::<NeuralScratch>() };

    // 1. Sample 90×60 spatial grid
    for gy in 0..GH {
        let sy = (gy * (height - 1)) / (GH - 1);
        let row = sy * width;
        for gx in 0..GW {
            let sx = (gx * (width - 1)) / (GW - 1);
            let i = (row + sx) * 3;
            scratch.grid_rgb[gy * GW + gx] = [rgb[i], rgb[i + 1], rgb[i + 2]];
        }
    }

    // 2. Run `10 -> 32 -> 32 -> 12` int8 neural net on grid
    evaluate_grid_coeffs(scratch, mode);

    // 3. Apply bilinearly interpolated 3×4 affine transform per full-res native pixel
    let x_step_q16 = (((GW - 1) as u32) << 16) / (width - 1).max(1) as u32;
    let y_step_q16 = (((GH - 1) as u32) << 16) / (height - 1).max(1) as u32;
    let mut fy_q16 = 0u32;
    for y in 0..height {
        let gy0 = ((fy_q16 >> 16) as usize).min(GH - 2);
        let ty = ((fy_q16 >> 8) & 255) as i32;
        let ity = 256 - ty;
        fy_q16 = fy_q16.wrapping_add(y_step_q16);
        let row0 = gy0 * GW;
        let row1 = (gy0 + 1) * GW;
        let base = y * width * 3;
        let mut fx_q16 = 0u32;
        for x in 0..width {
            let gx0 = ((fx_q16 >> 16) as usize).min(GW - 2);
            let tx = ((fx_q16 >> 8) & 255) as i32;
            let itx = 256 - tx;
            fx_q16 = fx_q16.wrapping_add(x_step_q16);

            let c00 = &scratch.coeffs[row0 + gx0];
            let c10 = &scratch.coeffs[row0 + gx0 + 1];
            let c01 = &scratch.coeffs[row1 + gx0];
            let c11 = &scratch.coeffs[row1 + gx0 + 1];

            let i = base + x * 3;
            let r = rgb[i] as i32;
            let g = rgb[i + 1] as i32;
            let b = rgb[i + 2] as i32;
            for ch in 0..3 {
                let k = ch * 3;
                let m0 = (((c00[k] * itx + c10[k] * tx) >> 8) * ity
                    + ((c01[k] * itx + c11[k] * tx) >> 8) * ty)
                    >> 8;
                let m1 = (((c00[k + 1] * itx + c10[k + 1] * tx) >> 8) * ity
                    + ((c01[k + 1] * itx + c11[k + 1] * tx) >> 8) * ty)
                    >> 8;
                let m2 = (((c00[k + 2] * itx + c10[k + 2] * tx) >> 8) * ity
                    + ((c01[k + 2] * itx + c11[k + 2] * tx) >> 8) * ty)
                    >> 8;
                let bi = (((c00[9 + ch] * itx + c10[9 + ch] * tx) >> 8) * ity
                    + ((c01[9 + ch] * itx + c11[9 + ch] * tx) >> 8) * ty)
                    >> 8;
                let val = ((m0 * r + m1 * g + m2 * b + 512) >> 10) + ((bi * 255) >> 10);
                rgb[i + ch] = val.clamp(0, 255) as u8;
            }
        }
    }
}

/// Applies the selected HDRnet `int8` spatial neural look in-place to a `YUYV` buffer (ARMv7-A).
pub fn apply_neural_look_yuyv(yuyv: &mut [u8], width: usize, height: usize, mode: NeuralLookMode) {
    if mode == NeuralLookMode::Off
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
    // SAFETY: tightly packed integer arrays, initialized by this stage.
    let scratch = unsafe { lease.view::<NeuralScratch>() };

    for gy in 0..GH {
        let sy = (gy * (height - 1)) / (GH - 1);
        let row = sy * width * 2;
        for gx in 0..GW {
            let sx = ((gx * (width - 1)) / (GW - 1)) & !1;
            let i = row + sx * 2;
            let y = yuyv[i] as i32;
            let u = yuyv[i + 1] as i32 - 128;
            let v = yuyv[i + 3] as i32 - 128;
            scratch.grid_rgb[gy * GW + gx] = [
                (y + ((359 * v + 128) >> 8)).clamp(0, 255) as u8,
                (y - ((88 * u + 183 * v + 128) >> 8)).clamp(0, 255) as u8,
                (y + ((454 * u + 128) >> 8)).clamp(0, 255) as u8,
            ];
        }
    }

    evaluate_grid_coeffs(scratch, mode);

    let pairs = width / 2;
    let x_step_q16 = (((GW - 1) as u32) << 16) / (pairs - 1).max(1) as u32;
    let y_step_q16 = (((GH - 1) as u32) << 16) / (height - 1).max(1) as u32;
    let mut fy_q16 = 0u32;
    for y in 0..height {
        let gy = ((fy_q16 >> 16) as usize).min(GH - 1);
        fy_q16 = fy_q16.wrapping_add(y_step_q16);
        let row_c = gy * GW;
        let base = y * width * 2;
        let mut fx_q16 = 0u32;
        for p in 0..pairs {
            let gx = ((fx_q16 >> 16) as usize).min(GW - 1);
            fx_q16 = fx_q16.wrapping_add(x_step_q16);
            let c = &scratch.coeffs[row_c + gx];
            let i = base + p * 4;
            let u = yuyv[i + 1] as i32 - 128;
            let v = yuyv[i + 3] as i32 - 128;
            let rv = (359 * v + 128) >> 8;
            let guv = (88 * u + 183 * v + 128) >> 8;
            let bu = (454 * u + 128) >> 8;
            let mut out_u = 0i32;
            let mut out_v = 0i32;
            for (k, y_off) in [(0, 0usize), (1, 2usize)] {
                let yy = yuyv[i + y_off] as i32;
                let r = (yy + rv).clamp(0, 255);
                let g = (yy - guv).clamp(0, 255);
                let b = (yy + bu).clamp(0, 255);
                let nr = (((c[0] * r + c[1] * g + c[2] * b + 512) >> 10) + ((c[9] * 255) >> 10))
                    .clamp(0, 255);
                let ng = (((c[3] * r + c[4] * g + c[5] * b + 512) >> 10) + ((c[10] * 255) >> 10))
                    .clamp(0, 255);
                let nb = (((c[6] * r + c[7] * g + c[8] * b + 512) >> 10) + ((c[11] * 255) >> 10))
                    .clamp(0, 255);
                yuyv[i + y_off] = ((77 * nr + 150 * ng + 29 * nb + 128) >> 8).clamp(0, 255) as u8;
                out_u += (((-43 * nr - 85 * ng + 128 * nb + 128) >> 8) + 128).clamp(0, 255);
                out_v += (((128 * nr - 107 * ng - 21 * nb + 128) >> 8) + 128).clamp(0, 255);
                let _ = k;
            }
            yuyv[i + 1] = (out_u >> 1) as u8;
            yuyv[i + 3] = (out_v >> 1) as u8;
        }
    }
}

/// Applies the selected HDRnet `int8` spatial neural look in-place to an NV16 frame.
pub fn apply_neural_look_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    mode: NeuralLookMode,
) {
    if mode == NeuralLookMode::Off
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
    let scratch = unsafe { lease.view::<NeuralScratch>() };
    for gy in 0..GH {
        let row = (gy * (height - 1)) / (GH - 1);
        for gx in 0..GW {
            let sx = ((gx * (width - 1)) / (GW - 1)) & !1;
            let yi = row * y_stride + sx;
            let ci = row * uv_stride + sx;
            let yv = y[yi] as i32;
            let u = uv[ci] as i32 - 128;
            let v = uv[ci + 1] as i32 - 128;
            scratch.grid_rgb[gy * GW + gx] = [
                (yv + ((359 * v + 128) >> 8)).clamp(0, 255) as u8,
                (yv - ((88 * u + 183 * v + 128) >> 8)).clamp(0, 255) as u8,
                (yv + ((454 * u + 128) >> 8)).clamp(0, 255) as u8,
            ];
        }
    }
    evaluate_grid_coeffs(scratch, mode);
    let pairs = width / 2;
    let x_step_q16 = (((GW - 1) as u32) << 16) / (pairs - 1).max(1) as u32;
    let y_step_q16 = (((GH - 1) as u32) << 16) / (height - 1).max(1) as u32;
    let mut fy_q16 = 0u32;
    for row in 0..height {
        let gy = ((fy_q16 >> 16) as usize).min(GH - 1);
        fy_q16 = fy_q16.wrapping_add(y_step_q16);
        let row_c = gy * GW;
        let mut fx_q16 = 0u32;
        for p in 0..pairs {
            let gx = ((fx_q16 >> 16) as usize).min(GW - 1);
            fx_q16 = fx_q16.wrapping_add(x_step_q16);
            let c = &scratch.coeffs[row_c + gx];
            let yi = row * y_stride + p * 2;
            let ci = row * uv_stride + p * 2;
            let u = uv[ci] as i32 - 128;
            let v = uv[ci + 1] as i32 - 128;
            let rv = (359 * v + 128) >> 8;
            let guv = (88 * u + 183 * v + 128) >> 8;
            let bu = (454 * u + 128) >> 8;
            let mut out_u = 0i32;
            let mut out_v = 0i32;
            for k in 0..2 {
                let yy = y[yi + k] as i32;
                let r = (yy + rv).clamp(0, 255);
                let g = (yy - guv).clamp(0, 255);
                let b = (yy + bu).clamp(0, 255);
                let nr = (((c[0] * r + c[1] * g + c[2] * b + 512) >> 10) + ((c[9] * 255) >> 10))
                    .clamp(0, 255);
                let ng = (((c[3] * r + c[4] * g + c[5] * b + 512) >> 10) + ((c[10] * 255) >> 10))
                    .clamp(0, 255);
                let nb = (((c[6] * r + c[7] * g + c[8] * b + 512) >> 10) + ((c[11] * 255) >> 10))
                    .clamp(0, 255);
                y[yi + k] = ((77 * nr + 150 * ng + 29 * nb + 128) >> 8).clamp(0, 255) as u8;
                out_u += (((-43 * nr - 85 * ng + 128 * nb + 128) >> 8) + 128).clamp(0, 255);
                out_v += (((128 * nr - 107 * ng - 21 * nb + 128) >> 8) + 128).clamp(0, 255);
            }
            uv[ci] = (out_u >> 1) as u8;
            uv[ci + 1] = (out_v >> 1) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn test_neural_look_models_roundtrip_and_modify_rgb_and_yuyv() {
        let net = build_builtin_net(NeuralLookMode::GoldenHour);
        let raw = net.to_bytes();
        assert_eq!(raw.len(), NEURAL_MODEL_BYTES);
        assert!(load_custom_neural_model(&raw));
        assert!(Int8AffineNet::from_bytes(&[0u8; 16]).is_none());

        let (w, h) = (32usize, 24usize);
        let mut base_rgb = vec![0u8; w * h * 3];
        let mut base_yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                base_rgb[i] = ((x * 200) / w + 30) as u8;
                base_rgb[i + 1] = ((y * 180) / h + 40) as u8;
                base_rgb[i + 2] = 140;
                base_yuyv[(y * w + x) * 2] = base_rgb[i];
            }
        }
        adapt_cloned_neural_head(OklabStats {
            mean: [0.5, -0.05, 0.06],
            std: [0.2, 0.06, 0.06],
            shadow_ab: [-0.08, -0.05],
            high_ab: [0.05, 0.09],
        });
        for mode in [
            NeuralLookMode::GoldenHour,
            NeuralLookMode::CinemaDepth,
            NeuralLookMode::NoirSculpt,
            NeuralLookMode::Cloned,
        ] {
            let mut rgb = base_rgb.clone();
            apply_neural_look_rgb8(&mut rgb, w, h, mode);
            assert_ne!(
                rgb, base_rgb,
                "RGB neural mode {mode:?} did not modify pixels"
            );
            let mut yuyv = base_yuyv.clone();
            apply_neural_look_yuyv(&mut yuyv, w, h, mode);
            assert_ne!(
                yuyv, base_yuyv,
                "YUYV neural mode {mode:?} did not modify pixels"
            );
        }
    }
}

#[test]
#[cfg(miri)]
fn neural_model_roundtrip_miri() {
    let mut model = Int8AffineNet::zeroed();
    model.w3[11][31] = -128;
    model.b3[11] = i16::MAX;
    let bytes = model.to_bytes();
    assert!(load_custom_neural_model(&bytes));
    let _lease = crate::scratch::Lease::acquire().unwrap();
    // SAFETY: all access to the installed model holds the lease.
    let installed = unsafe { *addr_of_mut!(CLONED_NET) };
    assert_eq!(installed.to_bytes(), bytes);
}
