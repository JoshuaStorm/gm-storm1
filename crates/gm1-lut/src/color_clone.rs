//! Zero-allocation `#![no_std]` In-Camera **"Steal This Look" (`COLOR CLONE`)** engine.
//!
//! Extracts compact 3D Oklab color statistics (mean, spread, shadow/highlight split-tone
//! centroids) from either a live `YUYV` viewfinder frame or an `RGB888` reference image,
//! and synthesizes a full `33³` Q12 `.cube` LUT directly in-place (`~40 ms` on Cortex-A9),
//! which then runs at `0 ms` post-shot / 60 fps in the hardware ISP (`ModeA_HybridIsp`).

use crate::WORKING_LUT_ENTRIES;

/// Compact Oklab color-distribution fingerprint extracted from a scene or reference photo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OklabStats {
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub shadow_ab: [f32; 2],
    pub high_ab: [f32; 2],
}

impl OklabStats {
    /// Neutral photographic sRGB baseline used when cloning a standalone look without a paired source.
    pub const fn neutral_baseline() -> Self {
        Self {
            mean: [0.52, 0.0, 0.0],
            std: [0.22, 0.055, 0.065],
            shadow_ab: [0.0, 0.0],
            high_ab: [0.0, 0.0],
        }
    }

    /// Merges multiple reference `OklabStats` snapshots into a single multi-photo
    /// palette fingerprint within the same `CLONE LOOK` workflow (zero heap).
    pub fn merge(refs: &[Self]) -> Self {
        if refs.is_empty() {
            return Self::neutral_baseline();
        }
        let inv = 1.0 / refs.len() as f32;
        let mut mean = [0.0f32; 3];
        let mut std = [0.0f32; 3];
        let mut shadow_ab = [0.0f32; 2];
        let mut high_ab = [0.0f32; 2];
        for r in refs {
            for c in 0..3 {
                mean[c] += r.mean[c] * inv;
                std[c] += r.std[c] * inv;
            }
            for c in 0..2 {
                shadow_ab[c] += r.shadow_ab[c] * inv;
                high_ab[c] += r.high_ab[c] * inv;
            }
        }
        Self {
            mean,
            std,
            shadow_ab,
            high_ab,
        }
    }

    /// Perceptual Oklab distance between two color fingerprints (used to evaluate match quality).
    pub fn distance(self, other: Self) -> f32 {
        let dl = self.mean[0] - other.mean[0];
        let da = self.mean[1] - other.mean[1];
        let db = self.mean[2] - other.mean[2];
        let ds0 = self.shadow_ab[0] - other.shadow_ab[0];
        let ds1 = self.shadow_ab[1] - other.shadow_ab[1];
        let dh0 = self.high_ab[0] - other.high_ab[0];
        let dh1 = self.high_ab[1] - other.high_ab[1];
        libm::sqrtf(
            dl * dl
                + (da * da + db * db) * 2.0
                + (ds0 * ds0 + ds1 * ds1 + dh0 * dh0 + dh1 * dh1) * 0.5,
        )
    }
}

/// Optional tonal and split-tone refinement weights for `CLONE LOOK`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloneRefinement {
    /// Overall transfer blend (`0.0..=1.0`, default `0.92`).
    pub strength: f32,
    /// Split-tone shadow/highlight separation weight (`0.0..=1.0`, default `0.55`).
    pub split_tone_weight: f32,
    /// Soft highlight shoulder protection (`0.0..=1.0`, default `0.25`).
    pub highlight_rolloff: f32,
}

impl Default for CloneRefinement {
    fn default() -> Self {
        Self {
            strength: 0.92,
            split_tone_weight: 0.55,
            highlight_rolloff: 0.25,
        }
    }
}

#[inline]
pub fn srgb_to_oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let lr = r * r;
    let lg = g * g;
    let lb = b * b;
    let l = libm::cbrtf((0.41222147 * lr + 0.53633255 * lg + 0.05144599 * lb).max(0.0));
    let m = libm::cbrtf((0.2119035 * lr + 0.6806995 * lg + 0.10739696 * lb).max(0.0));
    let s = libm::cbrtf((0.08830246 * lr + 0.28171884 * lg + 0.6299787 * lb).max(0.0));
    [
        0.21045426 * l + 0.7936178 * m - 0.00407205 * s,
        1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
        0.02590404 * l + 0.78277177 * m - 0.80867577 * s,
    ]
}

#[inline]
pub fn oklab_to_srgb(l_in: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = l_in + 0.39633778 * a + 0.21580376 * b;
    let m_ = l_in - 0.10556135 * a - 0.06385417 * b;
    let s_ = l_in - 0.08948418 * a - 1.2914855 * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    let r = (4.0767417 * l - 3.3077116 * m + 0.23096994 * s).clamp(0.0, 1.0);
    let g = (-1.268438 * l + 2.6097574 * m - 0.34131938 * s).clamp(0.0, 1.0);
    let bb = (-0.00419609 * l - 0.7034186 * m + 1.7076147 * s).clamp(0.0, 1.0);
    [libm::sqrtf(r), libm::sqrtf(g), libm::sqrtf(bb)]
}

struct StatsAccum {
    sum: [f64; 3],
    sum2: [f64; 3],
    sh_ab: [f64; 2],
    hi_ab: [f64; 2],
    sh_n: f64,
    hi_n: f64,
    n: f64,
}

impl StatsAccum {
    const fn new() -> Self {
        Self {
            sum: [0.0; 3],
            sum2: [0.0; 3],
            sh_ab: [0.0; 2],
            hi_ab: [0.0; 2],
            sh_n: 0.0,
            hi_n: 0.0,
            n: 0.0,
        }
    }

    #[inline]
    fn push_rgb8(&mut self, r: u8, g: u8, b: u8) {
        let lab = srgb_to_oklab(
            r as f32 * (1.0 / 255.0),
            g as f32 * (1.0 / 255.0),
            b as f32 * (1.0 / 255.0),
        );
        for (c, &val) in lab.iter().enumerate() {
            self.sum[c] += val as f64;
            self.sum2[c] += (val as f64) * (val as f64);
        }
        if lab[0] < 0.38 {
            self.sh_ab[0] += lab[1] as f64;
            self.sh_ab[1] += lab[2] as f64;
            self.sh_n += 1.0;
        } else if lab[0] > 0.65 {
            self.hi_ab[0] += lab[1] as f64;
            self.hi_ab[1] += lab[2] as f64;
            self.hi_n += 1.0;
        }
        self.n += 1.0;
    }

    fn finish(self) -> OklabStats {
        if self.n < 1.0 {
            return OklabStats::neutral_baseline();
        }
        let mut mean = [0.0f32; 3];
        let mut std = [0.1f32; 3];
        for c in 0..3 {
            let m = self.sum[c] / self.n;
            mean[c] = m as f32;
            let var = (self.sum2[c] / self.n - m * m).max(1e-5);
            std[c] = libm::sqrtf(var as f32);
        }
        OklabStats {
            mean,
            std,
            shadow_ab: [
                (self.sh_ab[0] / self.sh_n.max(1.0)) as f32,
                (self.sh_ab[1] / self.sh_n.max(1.0)) as f32,
            ],
            high_ab: [
                (self.hi_ab[0] / self.hi_n.max(1.0)) as f32,
                (self.hi_ab[1] / self.hi_n.max(1.0)) as f32,
            ],
        }
    }
}

/// Extracts Oklab statistics from an `RGB888` image (subsampled every 4th pixel).
pub fn extract_oklab_stats_rgb8(rgb: &[u8]) -> OklabStats {
    let mut acc = StatsAccum::new();
    for px in rgb.as_chunks::<12>().0 {
        acc.push_rgb8(px[0], px[1], px[2]);
    }
    acc.finish()
}

/// Extracts Oklab statistics from a live `YUYV` viewfinder buffer (subsampled every 4th pixel).
pub fn extract_oklab_stats_yuyv(yuyv: &[u8]) -> OklabStats {
    let mut acc = StatsAccum::new();
    for pair in yuyv.as_chunks::<8>().0 {
        let y = pair[0] as i32;
        let u = pair[1] as i32 - 128;
        let v = pair[3] as i32 - 128;
        let r = (y + ((359 * v + 128) >> 8)).clamp(0, 255) as u8;
        let g = (y - ((88 * u + 183 * v + 128) >> 8)).clamp(0, 255) as u8;
        let b = (y + ((454 * u + 128) >> 8)).clamp(0, 255) as u8;
        acc.push_rgb8(r, g, b);
    }
    acc.finish()
}

/// Synthesizes a `33³` Q12 LUT in-place that transfers the color palette of `ref_stats`
/// onto scenes matching `src_stats` (zero heap allocation).
pub fn synthesize_color_clone_lut33_into(
    src_stats: OklabStats,
    ref_stats: OklabStats,
    out_lut_33: &mut [[u16; 3]],
) {
    if out_lut_33.len() < WORKING_LUT_ENTRIES {
        return;
    }
    let scale_l = (ref_stats.std[0] / src_stats.std[0].max(0.02)).clamp(0.65, 1.55);
    let scale_a = (ref_stats.std[1] / src_stats.std[1].max(0.01)).clamp(0.55, 1.85);
    let scale_b = (ref_stats.std[2] / src_stats.std[2].max(0.01)).clamp(0.55, 1.85);

    let mut idx = 0usize;
    for bi in 0..33 {
        let bf = bi as f32 * (1.0 / 32.0);
        for gi in 0..33 {
            let gf = gi as f32 * (1.0 / 32.0);
            for ri in 0..33 {
                let rf = ri as f32 * (1.0 / 32.0);
                let lab = srgb_to_oklab(rf, gf, bf);
                let nl =
                    ((lab[0] - src_stats.mean[0]) * scale_l + ref_stats.mean[0]).clamp(0.0, 1.0);
                let hi_w = ((nl - 0.30) * (1.0 / 0.45)).clamp(0.0, 1.0);
                let sh_w = 1.0 - hi_w;
                let split_a = sh_w * (ref_stats.shadow_ab[0] - src_stats.shadow_ab[0])
                    + hi_w * (ref_stats.high_ab[0] - src_stats.high_ab[0]);
                let split_b = sh_w * (ref_stats.shadow_ab[1] - src_stats.shadow_ab[1])
                    + hi_w * (ref_stats.high_ab[1] - src_stats.high_ab[1]);
                let na =
                    (lab[1] - src_stats.mean[1]) * scale_a + ref_stats.mean[1] + 0.55 * split_a;
                let nb =
                    (lab[2] - src_stats.mean[2]) * scale_b + ref_stats.mean[2] + 0.55 * split_b;
                let out = oklab_to_srgb(nl, na, nb);
                let mr = (0.92 * out[0] + 0.08 * rf).clamp(0.0, 1.0);
                let mg = (0.92 * out[1] + 0.08 * gf).clamp(0.0, 1.0);
                let mb = (0.92 * out[2] + 0.08 * bf).clamp(0.0, 1.0);
                out_lut_33[idx] = [
                    (mr * 4095.0 + 0.5) as u16,
                    (mg * 4095.0 + 0.5) as u16,
                    (mb * 4095.0 + 0.5) as u16,
                ];
                idx += 1;
            }
        }
    }
}

/// Synthesizes a `33³` Q12 LUT in-place with configurable tonal/split-tone refinement
/// and highlight shoulder protection (zero heap allocation).
pub fn synthesize_color_clone_refined_into(
    src_stats: OklabStats,
    ref_stats: OklabStats,
    refine: CloneRefinement,
    out_lut_33: &mut [[u16; 3]],
) {
    if out_lut_33.len() < WORKING_LUT_ENTRIES {
        return;
    }
    let scale_l = (ref_stats.std[0] / src_stats.std[0].max(0.02)).clamp(0.65, 1.55);
    let scale_a = (ref_stats.std[1] / src_stats.std[1].max(0.01)).clamp(0.55, 1.85);
    let scale_b = (ref_stats.std[2] / src_stats.std[2].max(0.01)).clamp(0.55, 1.85);
    let mix = refine.strength.clamp(0.0, 1.0);
    let split_w = refine.split_tone_weight.clamp(0.0, 1.0);
    let rolloff = refine.highlight_rolloff.clamp(0.0, 1.0);

    let mut idx = 0usize;
    for bi in 0..33 {
        let bf = bi as f32 * (1.0 / 32.0);
        for gi in 0..33 {
            let gf = gi as f32 * (1.0 / 32.0);
            for ri in 0..33 {
                let rf = ri as f32 * (1.0 / 32.0);
                let lab = srgb_to_oklab(rf, gf, bf);
                let mut nl =
                    ((lab[0] - src_stats.mean[0]) * scale_l + ref_stats.mean[0]).clamp(0.0, 1.0);
                if nl > 0.80 && rolloff > 0.0 {
                    let excess = nl - 0.80;
                    let compressed = 0.80 + 0.20 * (excess / (excess + 0.20 * (1.0 + rolloff)));
                    nl = nl * (1.0 - rolloff) + compressed * rolloff;
                }
                let hi_w = ((nl - 0.30) * (1.0 / 0.45)).clamp(0.0, 1.0);
                let sh_w = 1.0 - hi_w;
                let split_a = sh_w * (ref_stats.shadow_ab[0] - src_stats.shadow_ab[0])
                    + hi_w * (ref_stats.high_ab[0] - src_stats.high_ab[0]);
                let split_b = sh_w * (ref_stats.shadow_ab[1] - src_stats.shadow_ab[1])
                    + hi_w * (ref_stats.high_ab[1] - src_stats.high_ab[1]);
                let na =
                    (lab[1] - src_stats.mean[1]) * scale_a + ref_stats.mean[1] + split_w * split_a;
                let nb =
                    (lab[2] - src_stats.mean[2]) * scale_b + ref_stats.mean[2] + split_w * split_b;
                let out = oklab_to_srgb(nl, na, nb);
                let mr = (mix * out[0] + (1.0 - mix) * rf).clamp(0.0, 1.0);
                let mg = (mix * out[1] + (1.0 - mix) * gf).clamp(0.0, 1.0);
                let mb = (mix * out[2] + (1.0 - mix) * bf).clamp(0.0, 1.0);
                out_lut_33[idx] = [
                    (mr * 4095.0 + 0.5) as u16,
                    (mg * 4095.0 + 0.5) as u16,
                    (mb * 4095.0 + 0.5) as u16,
                ];
                idx += 1;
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
    fn test_color_clone_synthesizes_valid_q12_lut_and_shifts_palette() {
        // Warm golden-teal reference vs neutral gray/midtone source
        let mut ref_rgb = vec![0u8; 64 * 48 * 3];
        for (i, px) in ref_rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            if i % 2 == 0 {
                px.copy_from_slice(&[18, 128, 136]); // teal shadows
            } else {
                px.copy_from_slice(&[240, 185, 40]); // electric gold highlights
            }
        }
        let stats = extract_oklab_stats_rgb8(&ref_rgb);
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        synthesize_color_clone_lut33_into(OklabStats::neutral_baseline(), stats, &mut lut);
        assert!(lut
            .iter()
            .all(|p| p[0] <= 4095 && p[1] <= 4095 && p[2] <= 4095));
        // Mid-gray (index 16,16,16) should no longer be pure neutral
        let mid = lut[(16 * 33 + 16) * 33 + 16];
        assert!(mid[0] != mid[1] || mid[1] != mid[2]);
    }

    #[test]
    fn refined_clone_and_multi_photo_merge_reduce_oklab_distance() {
        let mut src_rgb = vec![0u8; 64 * 32 * 3];
        let mut ref_a = vec![0u8; 64 * 32 * 3];
        let mut ref_b = vec![0u8; 64 * 32 * 3];
        for (i, ((sp, ap), bp)) in src_rgb
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(ref_a.as_chunks_mut::<3>().0.iter_mut())
            .zip(ref_b.as_chunks_mut::<3>().0.iter_mut())
            .enumerate()
        {
            let v = ((i * 7) % 220 + 20) as u8;
            *sp = [v, v, v];
            *ap = [
                v.saturating_add(30),
                v.saturating_add(10),
                v.saturating_sub(25),
            ];
            *bp = [
                v.saturating_add(20),
                v.saturating_add(5),
                v.saturating_sub(15),
            ];
        }
        let src_s = extract_oklab_stats_rgb8(&src_rgb);
        let ref_s = OklabStats::merge(&[
            extract_oklab_stats_rgb8(&ref_a),
            extract_oklab_stats_rgb8(&ref_b),
        ]);
        let dist_before = src_s.distance(ref_s);

        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        synthesize_color_clone_refined_into(src_s, ref_s, CloneRefinement::default(), &mut lut);
        let mut graded = src_rgb.clone();
        for px in graded.as_chunks_mut::<3>().0 {
            let q = [
                ((px[0] as u16) << 4) | ((px[0] as u16) >> 4),
                ((px[1] as u16) << 4) | ((px[1] as u16) >> 4),
                ((px[2] as u16) << 4) | ((px[2] as u16) >> 4),
            ];
            let o = crate::pipeline::tetrahedral_sample_q12(&lut, crate::WORKING_LUT_SIZE, q);
            px[0] = ((o[0] as u32 * 255 + 2048) >> 12).min(255) as u8;
            px[1] = ((o[1] as u32 * 255 + 2048) >> 12).min(255) as u8;
            px[2] = ((o[2] as u32 * 255 + 2048) >> 12).min(255) as u8;
        }
        let dist_after = extract_oklab_stats_rgb8(&graded).distance(ref_s);
        assert!(
            dist_after < dist_before,
            "cloned look must converge toward reference ({dist_after:.4} vs {dist_before:.4})"
        );
    }
}
