//! Real-photo `ModeA_HybridIsp` color-replication benchmarks and quantitative
//! Fujifilm-reference film-grain spectral/zone validation (`#![allow(clippy::too_many_arguments)]`).

use gm1_lut::film_stock::{apply_film_stock_lut33, DevProcess, FilmDevConfig, FilmStock};
use gm1_lut::grain_textures::{apply_grain_texture_rgb8, GrainTexture, GrainTextureConfig};
use gm1_lut::pipeline::{apply_mode_b_rgb8, HybridIspLut};
use gm1_lut::{
    apply_grain_rgb8, GrainAlgorithm, GrainConfig, GrainSize, GrainStrength, WORKING_LUT_ENTRIES,
};

/// Real-photo hardware ISP (`ModeA_HybridIsp` 10³ + 1D shapers), software `ModeB` (`33³` Q12 vs `f64`),
/// and `ModeC` (live `ModeA` vs saved `ModeB` parity) color-replication metrics.
#[derive(Debug, Clone)]
pub struct RealPhotoIspReport {
    pub label: String,
    pub mean_de00: f64,
    pub p95_de00: f64,
    pub max_de00: f64,
    pub psnr_db: f64,
    /// `ModeB` (`33³` Q12 tetrahedral) vs exact `f64` tetrahedral reference.
    pub mode_b_mean_de00: f64,
    pub mode_b_max_de00: f64,
    pub mode_b_psnr_db: f64,
    /// `ModeC` live-view (`ModeA`) vs saved-still (`ModeB`) mean perceptual gap.
    pub mode_c_live_vs_still_de00: f64,
    /// Recommended `AutoHybrid` engine (`ModeA_HybridIsp` if `mean_de00 < 1.5`, else `ModeC_DualPipeline`).
    pub recommended_mode: &'static str,
}

/// Quantitative spectral & statistical signature of a film-grain patch.
#[derive(Debug, Clone, Copy)]
pub struct GrainSignature {
    pub mean_luma: f64,
    pub sigma_y: f64,
    pub sigma_c: f64,
    pub chroma_ratio: f64,
    pub lag1_h: f64,
    pub lag1_v: f64,
    pub lag2_h: f64,
    pub psd_low: f64,
    pub psd_mid: f64,
    pub psd_high: f64,
    pub peak_to_mean_fft: f64,
}

/// Ranked GM-STORM1 grain match (core algorithm or physical texture) against a real reference patch.
#[derive(Debug, Clone)]
pub struct GrainMatchCandidate {
    pub label: String,
    pub strength: GrainStrength,
    pub size: GrainSize,
    pub signature: GrainSignature,
    pub distance: f64,
}

/// Complete Zone I–IX RMS granularity & spectral profile for one GM-STORM1 grain preset.
#[derive(Debug, Clone)]
pub struct GrainZoneBenchmark {
    pub label: String,
    /// Luma RMS `sigma_y` across 9 tonal zones: `Y = [16, 48, 80, 112, 144, 176, 208, 240, 252]`.
    pub zone_sigma_y: [f64; 9],
    /// Spectral & autocorrelation signature at midtone `Y = 128`.
    pub midtone_sig: GrainSignature,
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_u8_to_lab(rgb: [u8; 3]) -> [f64; 3] {
    let r = srgb_to_linear(rgb[0] as f64 / 255.0);
    let g = srgb_to_linear(rgb[1] as f64 / 255.0);
    let b = srgb_to_linear(rgb[2] as f64 / 255.0);
    let x = (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = (0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883;
    let f = |t: f64| {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let fx = f(x);
    let fy = f(y);
    let fz = f(z);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Standard CIEDE2000 perceptual color difference.
pub fn ciede2000(lab1: [f64; 3], lab2: [f64; 3]) -> f64 {
    let (l1, a1, b1) = (lab1[0], lab1[1], lab1[2]);
    let (l2, a2, b2) = (lab2[0], lab2[1], lab2[2]);
    let c1 = (a1 * a1 + b1 * b1).sqrt();
    let c2 = (a2 * a2 + b2 * b2).sqrt();
    let c_bar = 0.5 * (c1 + c2);
    let c_bar7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + 25.0_f64.powi(7))).sqrt());
    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let c1p = (a1p * a1p + b1 * b1).sqrt();
    let c2p = (a2p * a2p + b2 * b2).sqrt();
    let h_deg = |b: f64, a: f64| {
        if b == 0.0 && a == 0.0 {
            0.0
        } else {
            let mut h = b.atan2(a).to_degrees();
            if h < 0.0 {
                h += 360.0;
            }
            h
        }
    };
    let h1p = h_deg(b1, a1p);
    let h2p = h_deg(b2, a2p);
    let dlp = l2 - l1;
    let dcp = c2p - c1p;
    let dhp = if c1p * c2p == 0.0 {
        0.0
    } else if (h2p - h1p).abs() <= 180.0 {
        h2p - h1p
    } else if h2p - h1p > 180.0 {
        h2p - h1p - 360.0
    } else {
        h2p - h1p + 360.0
    };
    let d_hp = 2.0 * (c1p * c2p).sqrt() * (dhp * 0.5).to_radians().sin();
    let lp_bar = 0.5 * (l1 + l2);
    let cp_bar = 0.5 * (c1p + c2p);
    let hp_bar = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        0.5 * (h1p + h2p)
    } else if h1p + h2p < 360.0 {
        0.5 * (h1p + h2p + 360.0)
    } else {
        0.5 * (h1p + h2p - 360.0)
    };
    let t = 1.0 - 0.17 * (hp_bar - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hp_bar).to_radians().cos()
        + 0.32 * (3.0 * hp_bar + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hp_bar - 63.0).to_radians().cos();
    let d_theta = 30.0 * (-((hp_bar - 275.0) / 25.0).powi(2)).exp();
    let cp_bar7 = cp_bar.powi(7);
    let r_c = 2.0 * (cp_bar7 / (cp_bar7 + 25.0_f64.powi(7))).sqrt();
    let sl = 1.0 + (0.015 * (lp_bar - 50.0).powi(2)) / (20.0 + (lp_bar - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cp_bar;
    let sh = 1.0 + 0.015 * cp_bar * t;
    let r_t = -(2.0 * d_theta).to_radians().sin() * r_c;
    ((dlp / sl).powi(2) + (dcp / sc).powi(2) + (d_hp / sh).powi(2) + r_t * (dcp / sc) * (d_hp / sh))
        .max(0.0)
        .sqrt()
}

pub fn identity_lut_33() -> Vec<[u16; 3]> {
    let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    let mut idx = 0usize;
    for b in 0..33u16 {
        for g in 0..33u16 {
            for r in 0..33u16 {
                lut[idx] = [
                    ((r as u32 * 4095 + 16) / 32) as u16,
                    ((g as u32 * 4095 + 16) / 32) as u16,
                    ((b as u32 * 4095 + 16) / 32) as u16,
                ];
                idx += 1;
            }
        }
    }
    lut
}

/// Evaluates `HybridIspLut` (10³ residual + 3×256 1D shapers) on an RGB888 buffer.
pub fn apply_hybrid_isp_rgb8(hybrid: &HybridIspLut, rgb: &mut [u8]) {
    for px in rgb.as_chunks_mut::<3>().0 {
        let q_in = [
            ((px[0] as u32 * 4095 + 127) / 255) as u16,
            ((px[1] as u32 * 4095 + 127) / 255) as u16,
            ((px[2] as u32 * 4095 + 127) / 255) as u16,
        ];
        let q_out = hybrid.eval_q12(q_in);
        px[0] = ((q_out[0] as u32 * 255 + 2047) / 4095).min(255) as u8;
        px[1] = ((q_out[1] as u32 * 255 + 2047) / 4095).min(255) as u8;
        px[2] = ((q_out[2] as u32 * 255 + 2047) / 4095).min(255) as u8;
    }
}

/// Evaluates exact `f64` tetrahedral interpolation on a `33³` Q12 LUT for an `RGB888` buffer.
pub fn apply_f64_ref_rgb8(lut_33: &[[u16; 3]], rgb: &mut [u8]) {
    let lut_at = |r: usize, g: usize, b: usize| -> [f64; 3] {
        let p = lut_33[(b * 33 + g) * 33 + r];
        [
            p[0] as f64 / 4095.0,
            p[1] as f64 / 4095.0,
            p[2] as f64 / 4095.0,
        ]
    };
    for px in rgb.as_chunks_mut::<3>().0 {
        let rf = (px[0] as f64 / 255.0) * 32.0;
        let gf = (px[1] as f64 / 255.0) * 32.0;
        let bf = (px[2] as f64 / 255.0) * 32.0;
        let r0 = (rf.floor() as usize).min(31);
        let g0 = (gf.floor() as usize).min(31);
        let b0 = (bf.floor() as usize).min(31);
        let dr = rf - r0 as f64;
        let dg = gf - g0 as f64;
        let db = bf - b0 as f64;
        let c000 = lut_at(r0, g0, b0);
        let c111 = lut_at(r0 + 1, g0 + 1, b0 + 1);
        let (a, b, w1, w2, w3) = if dr >= dg {
            if dg >= db {
                (
                    lut_at(r0 + 1, g0, b0),
                    lut_at(r0 + 1, g0 + 1, b0),
                    dr - dg,
                    dg - db,
                    db,
                )
            } else if dr >= db {
                (
                    lut_at(r0 + 1, g0, b0),
                    lut_at(r0 + 1, g0, b0 + 1),
                    dr - db,
                    db - dg,
                    dg,
                )
            } else {
                (
                    lut_at(r0, g0, b0 + 1),
                    lut_at(r0 + 1, g0, b0 + 1),
                    db - dr,
                    dr - dg,
                    dg,
                )
            }
        } else if db > dg {
            (
                lut_at(r0, g0, b0 + 1),
                lut_at(r0, g0 + 1, b0 + 1),
                db - dg,
                dg - dr,
                dr,
            )
        } else if db > dr {
            (
                lut_at(r0, g0 + 1, b0),
                lut_at(r0, g0 + 1, b0 + 1),
                dg - db,
                db - dr,
                dr,
            )
        } else {
            (
                lut_at(r0, g0 + 1, b0),
                lut_at(r0 + 1, g0 + 1, b0),
                dg - dr,
                dr - db,
                db,
            )
        };
        let w0 = 1.0 - w1 - w2 - w3;
        for c in 0..3 {
            let v = (w0 * c000[c] + w1 * a[c] + w2 * b[c] + w3 * c111[c]).clamp(0.0, 1.0);
            px[c] = (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

/// Benchmarks `ModeA_HybridIsp`, `ModeB_SoftwareNeon` (`33³` Q12 vs `f64`), and `ModeC_DualPipeline`
/// across all built-in `FilmStock` + `DevProcess` presets on a real continuous-tone RGB888 photograph.
pub fn benchmark_isp_on_photo(rgb: &[u8]) -> Vec<RealPhotoIspReport> {
    let presets = [
        (
            "Portra400 / C-41",
            FilmStock::Portra400,
            DevProcess::StandardC41,
            0,
        ),
        (
            "Gold200 / C-41",
            FilmStock::Gold200,
            DevProcess::StandardC41,
            0,
        ),
        (
            "Cinestill800T / C-41",
            FilmStock::Cinestill800T,
            DevProcess::StandardC41,
            0,
        ),
        (
            "Velvia50 / C-41",
            FilmStock::Velvia50,
            DevProcess::StandardC41,
            0,
        ),
        (
            "TriX400 / C-41",
            FilmStock::TriX400,
            DevProcess::StandardC41,
            0,
        ),
        (
            "Portra400 / BleachBypass",
            FilmStock::Portra400,
            DevProcess::BleachBypass,
            0,
        ),
        (
            "Portra400 / CrossE6",
            FilmStock::Portra400,
            DevProcess::CrossProcessE6,
            0,
        ),
        (
            "Portra400 / HighTempPush+2",
            FilmStock::Portra400,
            DevProcess::HighTempPush,
            2,
        ),
    ];

    // Subsample uniformly to <= 12,000 pixels for fast CIEDE2000 evaluation on arbitrary photo sizes.
    let total_px = rgb.len() / 3;
    let stride = (total_px / 12_000).max(1);
    let mut sample = Vec::with_capacity((total_px / stride + 1) * 3);
    for (idx, px) in rgb.as_chunks::<3>().0.iter().enumerate() {
        if idx % stride == 0 {
            sample.extend_from_slice(px);
        }
    }

    let mut reports = Vec::with_capacity(presets.len());
    for (label, stock, process, push) in presets {
        let mut lut = identity_lut_33();
        let cfg = FilmDevConfig {
            stock,
            process,
            push_pull_stops: push,
            ..FilmDevConfig::default()
        };
        apply_film_stock_lut33(cfg, &mut lut);
        let hybrid = HybridIspLut::solve_from_33(&lut);

        let mut f64_rgb = sample.clone();
        let mut mode_b_rgb = sample.clone();
        let mut mode_a_rgb = sample.clone();
        apply_f64_ref_rgb8(&lut, &mut f64_rgb);
        apply_mode_b_rgb8(&lut, &mut mode_b_rgb);
        apply_hybrid_isp_rgb8(&hybrid, &mut mode_a_rgb);

        let mut deltas_a = Vec::with_capacity(sample.len() / 3);
        let mut deltas_b = Vec::with_capacity(sample.len() / 3);
        let mut mse_a = 0.0f64;
        let mut mse_b = 0.0f64;
        for ((f_px, b_px), a_px) in f64_rgb
            .as_chunks::<3>()
            .0
            .iter()
            .zip(mode_b_rgb.as_chunks::<3>().0)
            .zip(mode_a_rgb.as_chunks::<3>().0)
        {
            let lab_f = srgb_u8_to_lab(*f_px);
            let lab_b = srgb_u8_to_lab(*b_px);
            let lab_a = srgb_u8_to_lab(*a_px);
            deltas_a.push(ciede2000(lab_b, lab_a));
            deltas_b.push(ciede2000(lab_f, lab_b));
            for c in 0..3 {
                let da = b_px[c] as f64 - a_px[c] as f64;
                let db = f_px[c] as f64 - b_px[c] as f64;
                mse_a += da * da;
                mse_b += db * db;
            }
        }
        deltas_a.sort_by(|x, y| x.total_cmp(y));
        deltas_b.sort_by(|x, y| x.total_cmp(y));
        let mean_de00 = deltas_a.iter().sum::<f64>() / deltas_a.len().max(1) as f64;
        let p95_de00 = deltas_a[(deltas_a.len() * 95 / 100).min(deltas_a.len().saturating_sub(1))];
        let max_de00 = *deltas_a.last().unwrap_or(&0.0);
        let mode_b_mean_de00 = deltas_b.iter().sum::<f64>() / deltas_b.len().max(1) as f64;
        let mode_b_max_de00 = *deltas_b.last().unwrap_or(&0.0);
        let to_psnr = |sum_sq: f64| {
            let mse = sum_sq / (sample.len().max(1) as f64);
            if mse <= 1e-12 {
                99.0
            } else {
                10.0 * (255.0 * 255.0 / mse).log10()
            }
        };
        let psnr_db = to_psnr(mse_a);
        let mode_b_psnr_db = to_psnr(mse_b);
        let recommended_mode = if mean_de00 < 1.5 {
            "ModeA_HybridIsp"
        } else {
            "ModeC_DualPipeline"
        };
        reports.push(RealPhotoIspReport {
            label: label.to_string(),
            mean_de00,
            p95_de00,
            max_de00,
            psnr_db,
            mode_b_mean_de00,
            mode_b_max_de00,
            mode_b_psnr_db,
            mode_c_live_vs_still_de00: mean_de00,
            recommended_mode,
        });
    }
    reports
}

/// Computes high-pass residual grain signature (subtracting a 5×5 local box mean to remove
/// smooth illumination gradients on real photos) for an `RGB888` patch of size `w × h`.
pub fn analyze_grain_patch(rgb: &[u8], w: usize, h: usize) -> GrainSignature {
    let n = w * h;
    let mut y_buf = vec![0.0f64; n];
    let mut cb_buf = vec![0.0f64; n];
    let mut cr_buf = vec![0.0f64; n];
    let mut y_sum = 0.0f64;
    for (i, px) in rgb.as_chunks::<3>().0.iter().take(n).enumerate() {
        let r = px[0] as f64;
        let g = px[1] as f64;
        let b = px[2] as f64;
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let cb = -0.168736 * r - 0.331264 * g + 0.5 * b;
        let cr = 0.5 * r - 0.418688 * g - 0.081312 * b;
        y_buf[i] = y;
        cb_buf[i] = cb;
        cr_buf[i] = cr;
        y_sum += y;
    }
    let mean_luma = y_sum / n.max(1) as f64;

    // Subtract 5x5 local mean on interior pixels so real-photo gradients don't bias RMS/PSD.
    let mut ry = vec![0.0f64; n];
    let mut rcb = vec![0.0f64; n];
    let mut rcr = vec![0.0f64; n];
    let mut var_y = 0.0f64;
    let mut var_c = 0.0f64;
    let mut cnt = 0usize;
    for py in 2..h.saturating_sub(2) {
        for px in 2..w.saturating_sub(2) {
            let mut sy = 0.0;
            let mut scb = 0.0;
            let mut scr = 0.0;
            for dy in 0..5 {
                for dx in 0..5 {
                    let k = (py + dy - 2) * w + (px + dx - 2);
                    sy += y_buf[k];
                    scb += cb_buf[k];
                    scr += cr_buf[k];
                }
            }
            let idx = py * w + px;
            // Scale by sqrt(25/24) to undo mean-subtraction degrees-of-freedom bias.
            let scale = (25.0_f64 / 24.0).sqrt();
            let dy_val = (y_buf[idx] - sy / 25.0) * scale;
            let dcb_val = (cb_buf[idx] - scb / 25.0) * scale;
            let dcr_val = (cr_buf[idx] - scr / 25.0) * scale;
            ry[idx] = dy_val;
            rcb[idx] = dcb_val;
            rcr[idx] = dcr_val;
            var_y += dy_val * dy_val;
            var_c += 0.5 * (dcb_val * dcb_val + dcr_val * dcr_val);
            cnt += 1;
        }
    }
    let sigma_y = (var_y / cnt.max(1) as f64).sqrt();
    let sigma_c = (var_c / cnt.max(1) as f64).sqrt();
    let chroma_ratio = if sigma_y > 1e-6 {
        sigma_c / sigma_y
    } else {
        0.0
    };

    // Horizontal/vertical lag-1 and lag-2 autocorrelation on interior residuals.
    let (mut cov_h1, mut cov_v1, mut cov_h2, mut den) = (0.0, 0.0, 0.0, 0.0);
    for py in 2..h.saturating_sub(4) {
        for px in 2..w.saturating_sub(4) {
            let v = ry[py * w + px];
            cov_h1 += v * ry[py * w + px + 1];
            cov_v1 += v * ry[(py + 1) * w + px];
            cov_h2 += v * ry[py * w + px + 2];
            den += v * v;
        }
    }
    let lag1_h = if den > 1e-9 { cov_h1 / den } else { 0.0 };
    let lag1_v = if den > 1e-9 { cov_v1 / den } else { 0.0 };
    let lag2_h = if den > 1e-9 { cov_h2 / den } else { 0.0 };

    // 1D row-averaged DFT across frequencies 1..=w/2 split into low/mid/high thirds.
    let half = (w / 2).max(3);
    let mut spec = vec![0.0f64; half];
    let rows = (h.saturating_sub(4)).min(64);
    for r in 0..rows {
        let py = 2 + r;
        let row = &ry[py * w..(py + 1) * w];
        for (ki, s_slot) in spec.iter_mut().enumerate() {
            let k = ki + 1;
            let (mut re, mut im) = (0.0, 0.0);
            for (x, &v) in row.iter().enumerate() {
                let ph = core::f64::consts::TAU * (k * x) as f64 / w as f64;
                re += v * ph.cos();
                im += v * ph.sin();
            }
            *s_slot += re * re + im * im;
        }
    }
    let total_p: f64 = spec.iter().sum::<f64>().max(1e-12);
    let b1 = half / 3;
    let b2 = (2 * half) / 3;
    let psd_low = spec[..b1].iter().sum::<f64>() / total_p;
    let psd_mid = spec[b1..b2].iter().sum::<f64>() / total_p;
    let psd_high = spec[b2..].iter().sum::<f64>() / total_p;
    let mean_bin = total_p / half as f64;
    let peak_to_mean_fft = spec.iter().copied().fold(0.0f64, f64::max) / mean_bin.max(1e-12);

    GrainSignature {
        mean_luma,
        sigma_y,
        sigma_c,
        chroma_ratio,
        lag1_h,
        lag1_v,
        lag2_h,
        psd_low,
        psd_mid,
        psd_high,
        peak_to_mean_fft,
    }
}

/// Automatically locates the smoothest midtone `patch_size × patch_size` window inside a
/// full-resolution real photograph (avoiding edges and clipped highlights/shadows).
pub fn extract_smoothest_midtone_patch(
    rgb: &[u8],
    w: usize,
    h: usize,
    patch_size: usize,
) -> (usize, usize, Vec<u8>) {
    let ps = patch_size.min(w).min(h);
    let step = (ps / 2).max(16);
    let mut best_score = f64::INFINITY;
    let mut best_xy = (0usize, 0usize);

    let mut y0 = 0usize;
    while y0 + ps <= h {
        let mut x0 = 0usize;
        while x0 + ps <= w {
            let mut sum_y = 0.0;
            let mut sum_y2 = 0.0;
            let mut grad = 0.0;
            let mut n = 0usize;
            for dy in (0..ps).step_by(4) {
                for dx in (0..ps.saturating_sub(4)).step_by(4) {
                    let i = ((y0 + dy) * w + (x0 + dx)) * 3;
                    let j = ((y0 + dy) * w + (x0 + dx + 4)) * 3;
                    let ya = 0.299 * rgb[i] as f64
                        + 0.587 * rgb[i + 1] as f64
                        + 0.114 * rgb[i + 2] as f64;
                    let yb = 0.299 * rgb[j] as f64
                        + 0.587 * rgb[j + 1] as f64
                        + 0.114 * rgb[j + 2] as f64;
                    sum_y += ya;
                    sum_y2 += ya * ya;
                    grad += (ya - yb).abs();
                    n += 1;
                }
            }
            let mean = sum_y / n.max(1) as f64;
            if (55.0..=205.0).contains(&mean) {
                let var = (sum_y2 / n.max(1) as f64 - mean * mean).max(0.0);
                let score = var + 2.0 * (grad / n.max(1) as f64);
                if score < best_score {
                    best_score = score;
                    best_xy = (x0, y0);
                }
            }
            x0 += step;
        }
        y0 += step;
    }

    let (bx, by) = best_xy;
    let mut patch = vec![0u8; ps * ps * 3];
    for dy in 0..ps {
        let src = ((by + dy) * w + bx) * 3;
        let dst = dy * ps * 3;
        patch[dst..dst + ps * 3].copy_from_slice(&rgb[src..src + ps * 3]);
    }
    (bx, by, patch)
}

fn grain_distance(sig: GrainSignature, ref_sig: GrainSignature) -> f64 {
    let d_rms = ((sig.sigma_y - ref_sig.sigma_y) / ref_sig.sigma_y.max(0.5)).abs();
    let d_chroma = (sig.chroma_ratio - ref_sig.chroma_ratio).abs();
    let d_r1 = (sig.lag1_h - ref_sig.lag1_h).abs();
    let d_psd = (sig.psd_low - ref_sig.psd_low).abs()
        + (sig.psd_mid - ref_sig.psd_mid).abs()
        + (sig.psd_high - ref_sig.psd_high).abs();
    1.5 * d_rms + 1.0 * d_chroma + 1.2 * d_r1 + 1.0 * d_psd
}

/// Benchmarks Zone I–IX RMS granularity and midtone spectral/clump signatures across all
/// 5 core `GrainAlgorithm`s and all 8 `GrainTexture`s (at `Strong` × `Small`/`Large`).
pub fn benchmark_all_grain_profiles() -> Vec<GrainZoneBenchmark> {
    const ZONES: [u8; 9] = [16, 48, 80, 112, 144, 176, 208, 240, 252];
    let algos = [
        ("Algo:FastHash", GrainAlgorithm::FastHashLuma),
        ("Algo:OrganicHalide", GrainAlgorithm::OrganicHalide),
        ("Algo:BlueNoise", GrainAlgorithm::BlueNoiseDither),
        ("Algo:HalideCoprime", GrainAlgorithm::HalideCoprime),
        ("Algo:ColorDyeCloud", GrainAlgorithm::ColorDyeCloud),
        ("Algo:FujiXTrans", GrainAlgorithm::FujiXTrans),
        ("Algo:PoissonBoolean", GrainAlgorithm::PoissonBoolean),
        ("Algo:AnisoGabor", GrainAlgorithm::AnisoGabor),
        ("Algo:TripackCmy", GrainAlgorithm::TripackCmy),
    ];
    let mut rows = Vec::new();
    for (name, algo) in algos {
        for size in [GrainSize::Small, GrainSize::Large] {
            let mut z = [0.0f64; 9];
            for (zi, &luma) in ZONES.iter().enumerate() {
                let mut p = vec![luma; 96 * 96 * 3];
                apply_grain_rgb8(
                    &mut p,
                    96,
                    96,
                    GrainConfig {
                        algo,
                        strength: GrainStrength::Strong,
                        size,
                        seed: 42,
                    },
                );
                z[zi] = analyze_grain_patch(&p, 96, 96).sigma_y;
            }
            let mut mid = vec![128u8; 96 * 96 * 3];
            apply_grain_rgb8(
                &mut mid,
                96,
                96,
                GrainConfig {
                    algo,
                    strength: GrainStrength::Strong,
                    size,
                    seed: 42,
                },
            );
            rows.push(GrainZoneBenchmark {
                label: format!("{name}/{size:?}"),
                zone_sigma_y: z,
                midtone_sig: analyze_grain_patch(&mid, 96, 96),
            });
        }
    }
    for &tex in &GrainTexture::ALL {
        for size in [GrainSize::Small, GrainSize::Large] {
            let mut z = [0.0f64; 9];
            for (zi, &luma) in ZONES.iter().enumerate() {
                let mut p = vec![luma; 96 * 96 * 3];
                apply_grain_texture_rgb8(
                    &mut p,
                    96,
                    96,
                    GrainTextureConfig {
                        texture: tex,
                        strength: GrainStrength::Strong,
                        size,
                        seed: 42,
                        ..GrainTextureConfig::default()
                    },
                );
                z[zi] = analyze_grain_patch(&p, 96, 96).sigma_y;
            }
            let mut mid = vec![128u8; 96 * 96 * 3];
            apply_grain_texture_rgb8(
                &mut mid,
                96,
                96,
                GrainTextureConfig {
                    texture: tex,
                    strength: GrainStrength::Strong,
                    size,
                    seed: 42,
                    ..GrainTextureConfig::default()
                },
            );
            rows.push(GrainZoneBenchmark {
                label: format!("Tex:{}/{size:?}", tex.label()),
                zone_sigma_y: z,
                midtone_sig: analyze_grain_patch(&mid, 96, 96),
            });
        }
    }
    rows
}

/// Scores every GM-STORM1 `(GrainAlgorithm | GrainTexture, GrainStrength, GrainSize)` setting
/// against a measured reference `GrainSignature` at the same mean luma, returning sorted matches.
pub fn match_grain_reference(ref_sig: GrainSignature) -> Vec<GrainMatchCandidate> {
    let luma = ref_sig.mean_luma.round().clamp(32.0, 224.0) as u8;
    let algos = [
        GrainAlgorithm::FastHashLuma,
        GrainAlgorithm::OrganicHalide,
        GrainAlgorithm::BlueNoiseDither,
        GrainAlgorithm::HalideCoprime,
        GrainAlgorithm::ColorDyeCloud,
        GrainAlgorithm::FujiXTrans,
        GrainAlgorithm::PoissonBoolean,
        GrainAlgorithm::AnisoGabor,
        GrainAlgorithm::TripackCmy,
    ];
    let strengths = [
        GrainStrength::Trace,
        GrainStrength::Fine,
        GrainStrength::Weak,
        GrainStrength::Strong,
        GrainStrength::Extra,
    ];
    let sizes = [GrainSize::Small, GrainSize::Large];

    let mut matches = Vec::new();
    for algo in algos {
        for strength in strengths {
            for size in sizes {
                let mut patch = vec![luma; 96 * 96 * 3];
                apply_grain_rgb8(
                    &mut patch,
                    96,
                    96,
                    GrainConfig {
                        algo,
                        strength,
                        size,
                        seed: 42,
                    },
                );
                let sig = analyze_grain_patch(&patch, 96, 96);
                matches.push(GrainMatchCandidate {
                    label: format!("Algo:{algo:?}"),
                    strength,
                    size,
                    signature: sig,
                    distance: grain_distance(sig, ref_sig),
                });
            }
        }
    }
    for &tex in &GrainTexture::ALL {
        for strength in strengths {
            for size in sizes {
                let mut patch = vec![luma; 96 * 96 * 3];
                apply_grain_texture_rgb8(
                    &mut patch,
                    96,
                    96,
                    GrainTextureConfig {
                        texture: tex,
                        strength,
                        size,
                        seed: 42,
                        ..GrainTextureConfig::default()
                    },
                );
                let sig = analyze_grain_patch(&patch, 96, 96);
                matches.push(GrainMatchCandidate {
                    label: format!("Tex:{}", tex.label()),
                    strength,
                    size,
                    signature: sig,
                    distance: grain_distance(sig, ref_sig),
                });
            }
        }
    }
    matches.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_photo_test_image_mode_a_hybrid_isp_under_1_5_de00() {
        let img = image::open(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/testImage.jpeg"
        ))
        .expect("open tracked tests/testImage.jpeg")
        .to_rgb8();
        let reports = benchmark_isp_on_photo(img.as_raw());
        assert_eq!(reports.len(), 8);
        for r in &reports {
            assert!(
                r.mean_de00 < 1.5,
                "Real-photo ISP {} mean dE00={:.3} exceeds 1.5",
                r.label,
                r.mean_de00
            );
            assert!(
                r.psnr_db > 40.0,
                "Real-photo ISP {} PSNR={:.2} dB too low",
                r.label,
                r.psnr_db
            );
        }
    }

    #[test]
    fn fuji_grain_physics_and_spectral_validation_suite() {
        // 1. Zone-by-zone RMS curve: peaks in Zone III–V midtones and tapers cleanly in speculars.
        let measure_luma =
            |luma: u8, algo: GrainAlgorithm, strength: GrainStrength, size: GrainSize| {
                let mut patch = vec![luma; 96 * 96 * 3];
                apply_grain_rgb8(
                    &mut patch,
                    96,
                    96,
                    GrainConfig {
                        algo,
                        strength,
                        size,
                        seed: 7,
                    },
                );
                analyze_grain_patch(&patch, 96, 96)
            };

        let mid = measure_luma(
            110,
            GrainAlgorithm::HalideCoprime,
            GrainStrength::Strong,
            GrainSize::Small,
        );
        let spec = measure_luma(
            252,
            GrainAlgorithm::HalideCoprime,
            GrainStrength::Strong,
            GrainSize::Small,
        );
        assert!(
            spec.sigma_y < mid.sigma_y * 0.25,
            "Fuji highlight taper failed: spec={:.3} vs mid={:.3}",
            spec.sigma_y,
            mid.sigma_y
        );

        // 2. Small vs Large spatial frequency shift + isotropy + zero periodic tiling harmonics.
        let small = measure_luma(
            128,
            GrainAlgorithm::HalideCoprime,
            GrainStrength::Strong,
            GrainSize::Small,
        );
        let large = measure_luma(
            128,
            GrainAlgorithm::HalideCoprime,
            GrainStrength::Strong,
            GrainSize::Large,
        );
        assert!(
            large.lag1_h > small.lag1_h,
            "Large grain must exhibit stronger clump correlation than Small ({:.3} vs {:.3})",
            large.lag1_h,
            small.lag1_h
        );
        assert!(
            (small.lag1_h - small.lag1_v).abs() < 0.15,
            "Small grain must be isotropic (h={:.3}, v={:.3})",
            small.lag1_h,
            small.lag1_v
        );
        assert!(
            small.peak_to_mean_fft < 6.0 && large.peak_to_mean_fft < 6.0,
            "4-coprime tile grain must suppress periodic FFT spikes (small={:.2}, large={:.2})",
            small.peak_to_mean_fft,
            large.peak_to_mean_fft
        );

        // 3. Achromatic luma-only (Acros/X-Trans) vs ColorDyeCloud chroma ratio.
        assert!(
            small.chroma_ratio < 0.01,
            "HalideCoprime must stay strictly achromatic"
        );
        let dye = measure_luma(
            128,
            GrainAlgorithm::ColorDyeCloud,
            GrainStrength::Strong,
            GrainSize::Large,
        );
        assert!(
            (0.10..=0.80).contains(&dye.chroma_ratio),
            "ColorDyeCloud chroma ratio {:.3} out of realistic dye-cloud range",
            dye.chroma_ratio
        );

        // 4. Strength monotonicity: Trace < Fine < Weak < Strong < Extra.
        let sigmas: Vec<f64> = [
            GrainStrength::Trace,
            GrainStrength::Fine,
            GrainStrength::Weak,
            GrainStrength::Strong,
            GrainStrength::Extra,
        ]
        .iter()
        .map(|&s| measure_luma(128, GrainAlgorithm::OrganicHalide, s, GrainSize::Small).sigma_y)
        .collect();
        for w in sigmas.windows(2) {
            assert!(
                w[0] < w[1],
                "grain RMS must increase monotonically: {sigmas:?}"
            );
        }
    }

    #[test]
    fn grain_zone_benchmark_covers_all_34_profiles_with_clean_highlights() {
        let rows = benchmark_all_grain_profiles();
        assert_eq!(rows.len(), 34, "expected 18 core algos + 16 grain textures");
        for row in &rows {
            assert!(
                row.midtone_sig.sigma_y > 1.0,
                "{} midtone sigma_y too small: {:.3}",
                row.label,
                row.midtone_sig.sigma_y
            );
            let max_z9_ratio = if row.label.starts_with("Tex:PAPER") {
                0.55
            } else {
                0.35
            };
            assert!(
                row.zone_sigma_y[8] <= row.zone_sigma_y[4] * max_z9_ratio + 0.5,
                "{} Zone IX specular highlight ({:.2}) not tapered vs Zone V ({:.2})",
                row.label,
                row.zone_sigma_y[8],
                row.zone_sigma_y[4]
            );
            assert!(
                row.midtone_sig.peak_to_mean_fft < 7.0,
                "{} periodic FFT artifact detected: peak_to_mean={:.2}",
                row.label,
                row.midtone_sig.peak_to_mean_fft
            );
        }
    }

    #[test]
    fn fuji_xtrans_replica_matches_xt30_iii_differential_targets() {
        let measure = |luma: u8, strength: GrainStrength, size: GrainSize| {
            let mut patch = vec![luma; 128 * 128 * 3];
            apply_grain_rgb8(
                &mut patch,
                128,
                128,
                GrainConfig {
                    algo: GrainAlgorithm::FujiXTrans,
                    strength,
                    size,
                    seed: 42,
                },
            );
            analyze_grain_patch(&patch, 128, 128)
        };

        let weak_s = measure(128, GrainStrength::Weak, GrainSize::Small);
        let strong_s = measure(128, GrainStrength::Strong, GrainSize::Small);
        let strong_l = measure(128, GrainStrength::Strong, GrainSize::Large);
        let shadow_s = measure(32, GrainStrength::Strong, GrainSize::Small);
        let hilite_s = measure(208, GrainStrength::Strong, GrainSize::Small);
        let spec_s = measure(252, GrainStrength::Strong, GrainSize::Small);

        // Exact 2:1 Strong/Weak amplitude scaling matching X-T30 III differential pairs.
        assert!(
            (strong_s.sigma_y / weak_s.sigma_y - 2.0).abs() < 0.15,
            "FujiXTrans Strong/Weak ratio {:.2} drifted from 2.0",
            strong_s.sigma_y / weak_s.sigma_y
        );
        // Midtone RMS calibrated to X-T30 III (~8.7 Weak+Small, ~17.7 Strong+Small).
        assert!(
            (7.5..=11.0).contains(&weak_s.sigma_y) && (15.5..=21.0).contains(&strong_s.sigma_y),
            "FujiXTrans Small RMS out of X-T30 III range: weak={:.2}, strong={:.2}",
            weak_s.sigma_y,
            strong_s.sigma_y
        );
        // Dedicated Fuji flat-plateau envelope holds >=75% midtone RMS into deep shadows (Y=32)
        // and deep highlights (Y=208), rolling off cleanly only near specular white (Y=252).
        assert!(
            shadow_s.sigma_y >= strong_s.sigma_y * 0.75
                && hilite_s.sigma_y >= strong_s.sigma_y * 0.75,
            "FujiXTrans plateau must hold into deep shadows/highlights: sh={:.2}, mid={:.2}, hi={:.2}",
            shadow_s.sigma_y,
            strong_s.sigma_y,
            hilite_s.sigma_y
        );
        // Strictly achromatic luma grain + clean band-pass clump correlation Small < Large.
        assert!(strong_s.chroma_ratio < 0.01 && strong_l.chroma_ratio < 0.01);
        assert!(
            (0.08..=0.28).contains(&strong_s.lag1_h),
            "FujiXTrans Small R1_h={:.3} out of band-pass target",
            strong_s.lag1_h
        );
        assert!(
            (0.50..=0.76).contains(&strong_l.lag1_h),
            "FujiXTrans Large R1_h={:.3} out of 2x clump target",
            strong_l.lag1_h
        );
        assert!(
            spec_s.sigma_y < strong_s.sigma_y * 0.20,
            "FujiXTrans specular highlight taper failed: spec={:.2} vs mid={:.2}",
            spec_s.sigma_y,
            strong_s.sigma_y
        );
    }

    #[test]
    fn novel_grain_algorithms_have_distinct_physical_signatures() {
        let measure = |algo: GrainAlgorithm, size: GrainSize| {
            let mut patch = vec![128u8; 128 * 128 * 3];
            apply_grain_rgb8(
                &mut patch,
                128,
                128,
                GrainConfig {
                    algo,
                    strength: GrainStrength::Strong,
                    size,
                    seed: 42,
                },
            );
            analyze_grain_patch(&patch, 128, 128)
        };

        // 1. PoissonBoolean: overlapping micro-crystal disks, Small < Large clump correlation.
        let p_s = measure(GrainAlgorithm::PoissonBoolean, GrainSize::Small);
        let p_l = measure(GrainAlgorithm::PoissonBoolean, GrainSize::Large);
        assert!(p_s.sigma_y > 3.0 && p_l.sigma_y > 3.0);
        assert!(
            p_l.lag1_h > p_s.lag1_h + 0.10,
            "PoissonBoolean Large must clump more than Small ({:.3} vs {:.3})",
            p_l.lag1_h,
            p_s.lag1_h
        );
        assert!(p_s.chroma_ratio < 0.01);

        // 2. AnisoGabor: genuine directional horizontal anisotropy (lag1_h > lag1_v).
        let g_s = measure(GrainAlgorithm::AnisoGabor, GrainSize::Small);
        let g_l = measure(GrainAlgorithm::AnisoGabor, GrainSize::Large);
        assert!(
            g_s.lag1_h > g_s.lag1_v + 0.15,
            "AnisoGabor Small must be directionally anisotropic (h={:.3}, v={:.3})",
            g_s.lag1_h,
            g_s.lag1_v
        );
        assert!(g_l.sigma_y > 2.0 && g_l.chroma_ratio < 0.01);

        // 3. TripackCmy: multi-layer color-negative chroma dye clouds.
        let t_l = measure(GrainAlgorithm::TripackCmy, GrainSize::Large);
        assert!(
            t_l.chroma_ratio >= 0.08,
            "TripackCmy must emit realistic CMY chroma dye clouds (ratio={:.3})",
            t_l.chroma_ratio
        );
    }
}
