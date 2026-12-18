//! Package 20: Image-driven synthesis family (`#![no_std]`, zero heap, zero static BSS).
//!
//! 4 image-driven transformations with explicit scratch-memory accounting:
//! Luma Topography, Advection, Recursive Edge Feedback, Spectral Reassembly.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SynthesisMode {
    LumaTopography = 0,
    Advection = 1,
    RecursiveEdgeFeedback = 2,
    SpectralReassembly = 3,
}

impl SynthesisMode {
    pub const ALL: [Self; 4] = [
        Self::LumaTopography,
        Self::Advection,
        Self::RecursiveEdgeFeedback,
        Self::SpectralReassembly,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::LumaTopography => "LUMA TOPOGRAPHY",
            Self::Advection => "ADVECTION",
            Self::RecursiveEdgeFeedback => "EDGE FEEDBACK",
            Self::SpectralReassembly => "SPECTRAL REASM",
        }
    }

    /// Exact leased scratch bytes required by each synthesis transformation (all fit in 295 KiB shared workspace).
    pub const fn scratch_bytes(self) -> usize {
        core::mem::size_of::<SynthScratch>()
    }
}

const SW: usize = 180;
const SH: usize = 120;
const SN: usize = SW * SH;

#[repr(C)]
struct SynthScratch {
    /// Primary 180×120 RGB field (64,800 B).
    a: [[u8; 3]; SN],
    /// Secondary 180×120 RGB ping-pong / coarse field (64,800 B).
    b: [[u8; 3]; SN],
    /// Luminance / edge field (21,600 B).
    luma: [u8; SN],
}
// Total: 151,200 bytes <= 302,400 bytes shared scratch capacity (zero new static BSS!).
const _: () = assert!(core::mem::size_of::<SynthScratch>() <= 90 * 60 * 14 * 4);

#[inline(always)]
fn lum(p: [u8; 3]) -> i32 {
    (77 * i32::from(p[0]) + 150 * i32::from(p[1]) + 29 * i32::from(p[2])) >> 8
}

fn capture_field(rgb: &[u8], w: usize, h: usize, dst: &mut [[u8; 3]; SN], luma: &mut [u8; SN]) {
    for gy in 0..SH {
        let sy = gy * h / SH;
        for gx in 0..SW {
            let sx = gx * w / SW;
            let si = (sy * w + sx) * 3;
            let p = [rgb[si], rgb[si + 1], rgb[si + 2]];
            dst[gy * SW + gx] = p;
            luma[gy * SW + gx] = lum(p) as u8;
        }
    }
}

/// Applies a Package 20 image-driven synthesis mode in-place on RGB888 (`amount` in `0..=100`).
pub fn apply_synthesis_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: SynthesisMode,
    amount: u8,
    seed: u32,
) {
    let amt = amount.min(100);
    if amt == 0 || width == 0 || height == 0 || rgb.len() < width * height * 3 {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire_lower() else {
        return;
    };
    // SAFETY: SynthScratch is padding-free byte arrays fitting inside scratch::HALF_BYTES.
    let sc = unsafe { lease.view_lower::<SynthScratch>() };
    capture_field(rgb, width, height, &mut sc.a, &mut sc.luma);
    let mix = i32::from(amt);

    match mode {
        SynthesisMode::LumaTopography => {
            // Extrudes brightness into shaded 3D terrain relief with viewpoint tilt
            let extrude = (amt as i32 * 14) / 100 + 2;
            let tilt = ((seed & 7) as i32 - 3) * 2;
            sc.b.fill([8, 10, 14]);
            for gy in 0..SH {
                for gx in 0..SW {
                    let idx = gy * SW + gx;
                    let h_val = i32::from(sc.luma[idx]);
                    let h_r = i32::from(sc.luma[gy * SW + (gx + 1).min(SW - 1)]);
                    let h_d = i32::from(sc.luma[(gy + 1).min(SH - 1) * SW + gx]);
                    let shade = (180 + (h_r - h_val) * 2 - (h_d - h_val) * 2).clamp(48, 255);
                    let dy = (h_val * extrude) >> 8;
                    let ty = (gy as i32 - dy).clamp(0, SH as i32 - 1) as usize;
                    let tx = (gx as i32 + (dy * tilt) / 16).clamp(0, SW as i32 - 1) as usize;
                    let p = sc.a[idx];
                    sc.b[ty * SW + tx] = [
                        ((i32::from(p[0]) * shade) >> 8) as u8,
                        ((i32::from(p[1]) * shade) >> 8) as u8,
                        ((i32::from(p[2]) * shade) >> 8) as u8,
                    ];
                }
            }
        }
        SynthesisMode::Advection => {
            // Transports color along local luminance gradients (curl flow)
            let steps = 1 + (amt as usize) / 25;
            for _ in 0..steps {
                for gy in 0..SH {
                    let yu = gy.saturating_sub(1);
                    let yd = (gy + 1).min(SH - 1);
                    for gx in 0..SW {
                        let xl = gx.saturating_sub(1);
                        let xr = (gx + 1).min(SW - 1);
                        let gx_d =
                            i32::from(sc.luma[gy * SW + xr]) - i32::from(sc.luma[gy * SW + xl]);
                        let gy_d =
                            i32::from(sc.luma[yd * SW + gx]) - i32::from(sc.luma[yu * SW + gx]);
                        // Orthogonal curl vector (-gy_d, gx_d) flows cleanly along edges/hair/neon
                        let sx = (gx as i32 - (gy_d * 3) / 64).clamp(0, SW as i32 - 1) as usize;
                        let sy = (gy as i32 + (gx_d * 3) / 64).clamp(0, SH as i32 - 1) as usize;
                        sc.b[gy * SW + gx] = sc.a[sy * SW + sx];
                    }
                }
                sc.a.copy_from_slice(&sc.b);
                for i in 0..SN {
                    sc.luma[i] = lum(sc.a[i]) as u8;
                }
            }
        }
        SynthesisMode::RecursiveEdgeFeedback => {
            // Repeatedly extracts, zooms, and reinserts edges into the photograph
            let iters = 1 + (amt as usize) / 30;
            sc.b.copy_from_slice(&sc.a);
            for iter in 0..iters {
                let zoom = 94 - (iter as i32 * 4);
                for gy in 0..SH {
                    let yd = (gy + 1).min(SH - 1);
                    for gx in 0..SW {
                        let xr = (gx + 1).min(SW - 1);
                        let e = (i32::from(sc.luma[gy * SW + gx])
                            - i32::from(sc.luma[gy * SW + xr]))
                        .abs()
                            + (i32::from(sc.luma[gy * SW + gx]) - i32::from(sc.luma[yd * SW + gx]))
                                .abs();
                        let zx = (SW as i32 / 2 + ((gx as i32 - SW as i32 / 2) * zoom) / 100)
                            .clamp(0, SW as i32 - 1) as usize;
                        let zy = (SH as i32 / 2 + ((gy as i32 - SH as i32 / 2) * zoom) / 100)
                            .clamp(0, SH as i32 - 1) as usize;
                        let echo = sc.b[zy * SW + zx];
                        let base = sc.a[gy * SW + gx];
                        let boost = (e * 2).min(180);
                        sc.a[gy * SW + gx] = [
                            ((i32::from(base[0]) * 3 + i32::from(echo[0]) + boost) / 4)
                                .clamp(0, 255) as u8,
                            ((i32::from(base[1]) * 3 + i32::from(echo[1]) + boost / 2) / 4)
                                .clamp(0, 255) as u8,
                            ((i32::from(base[2]) * 3 + i32::from(echo[2]) + boost) / 4)
                                .clamp(0, 255) as u8,
                        ];
                    }
                }
                sc.b.copy_from_slice(&sc.a);
                for i in 0..SN {
                    sc.luma[i] = lum(sc.a[i]) as u8;
                }
            }
        }
        SynthesisMode::SpectralReassembly => {
            // Separates coarse shapes (3×3 box), fine texture (residual), and swaps/transforms chroma
            for gy in 0..SH {
                let yu = gy.saturating_sub(1);
                let yd = (gy + 1).min(SH - 1);
                for gx in 0..SW {
                    let xl = gx.saturating_sub(1);
                    let xr = (gx + 1).min(SW - 1);
                    let mut coarse = [0i32; 3];
                    for sy in [yu, gy, yd] {
                        for sx in [xl, gx, xr] {
                            let p = sc.a[sy * SW + sx];
                            coarse[0] += i32::from(p[0]);
                            coarse[1] += i32::from(p[1]);
                            coarse[2] += i32::from(p[2]);
                        }
                    }
                    for c in &mut coarse {
                        *c /= 9;
                    }
                    let orig = sc.a[gy * SW + gx];
                    // Fine detail residual amplified + chroma rotated from displaced sample
                    let cx = (gx + 6 + (seed as usize & 7)) % SW;
                    let chroma_src = sc.a[gy * SW + cx];
                    let cm = lum(chroma_src);
                    let mut out = [0u8; 3];
                    for c in 0..3 {
                        let fine = i32::from(orig[c]) - coarse[c];
                        let chroma = i32::from(chroma_src[(c + 1) % 3]) - cm;
                        out[c] = (coarse[c] + fine * 2 + chroma).clamp(0, 255) as u8;
                    }
                    sc.b[gy * SW + gx] = out;
                }
            }
        }
    }

    // Reconstruct back into full-res RGB blended by `amount`
    for y in 0..height {
        let gy = (y * SH / height).min(SH - 1);
        for x in 0..width {
            let gx = (x * SW / width).min(SW - 1);
            let si = (y * width + x) * 3;
            let s = sc.b[gy * SW + gx];
            for c in 0..3 {
                let o = i32::from(rgb[si + c]);
                rgb[si + c] = (o + ((i32::from(s[c]) - o) * mix) / 100).clamp(0, 255) as u8;
            }
        }
    }
}
