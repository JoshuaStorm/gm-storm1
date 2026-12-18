//! `#![no_std]` zero-allocation highlight-priority metering and bounded adaptive
//! recipes (Phase 22, Package 08).
//!
//! - **Highlight-priority metering** computes per-channel clipping and estimated
//!   headroom through the selected look, distinguishes grade-introduced clipping
//!   from sensor clipping, and recommends bounded exposure compensation with
//!   adjustable specular tolerance and skin/shadow protection.
//! - **Adaptive recipes** modulate WB warmth, contrast, and shadow lift from scene
//!   contrast, lighting color, luma, and ISO with hysteresis deadband so stable
//!   scenes never flicker, plus a compact serializable snapshot to reproduce any exposure.

/// Tolerance policy for highlight-priority exposure recommendations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeteringTolerance {
    /// Allowed fraction of specular clipped pixels in permille (`0..=1000`, e.g. `15` = 1.5%).
    pub max_specular_clip_permille: u16,
    /// Protect skin-tone midtones from being pulled too dark by specular highlights.
    pub skin_protect: bool,
    /// Maximum allowed shadow crush fraction in permille (`0..=1000`, e.g. `80` = 8%).
    pub max_shadow_crush_permille: u16,
}

impl Default for MeteringTolerance {
    fn default() -> Self {
        Self {
            max_specular_clip_permille: 15,
            skin_protect: true,
            max_shadow_crush_permille: 80,
        }
    }
}

/// Per-channel clipping counts expressed in permille (`0..=1000`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChannelClipping {
    pub r_permille: u16,
    pub g_permille: u16,
    pub b_permille: u16,
    pub any_permille: u16,
    pub shadow_permille: u16,
}

/// Highlight-priority metering result comparing sensor input against graded output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightMeterReport {
    pub sensor_clip: ChannelClipping,
    pub graded_clip: ChannelClipping,
    /// Clipped pixels present in `graded_rgb` that were NOT clipped in `source_rgb` (permille).
    pub grade_introduced_clip_permille: u16,
    /// Estimated remaining highlight headroom in 1/3 EV steps (`0..=+9`).
    pub estimated_headroom_thirds: i8,
    /// Recommended exposure adjustment in 1/3 EV steps (`-9..=+6`).
    pub recommended_ev_thirds: i8,
    /// True when skin/shadow protection capped a negative EV pull.
    pub protection_clamped: bool,
}

fn measure_channel_clip(rgb: &[u8]) -> (ChannelClipping, u8) {
    let mut r_clip = 0u32;
    let mut g_clip = 0u32;
    let mut b_clip = 0u32;
    let mut any_clip = 0u32;
    let mut sh_crush = 0u32;
    let mut max_ch = 0u8;
    let mut n = 0u32;

    for px in rgb.as_chunks::<3>().0 {
        let (r, g, b) = (px[0], px[1], px[2]);
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        max_ch = max_ch.max(hi);
        if r >= 253 {
            r_clip += 1;
        }
        if g >= 253 {
            g_clip += 1;
        }
        if b >= 253 {
            b_clip += 1;
        }
        if hi >= 253 {
            any_clip += 1;
        }
        if lo <= 4 && hi <= 12 {
            sh_crush += 1;
        }
        n += 1;
    }

    let d = n.max(1);
    let pm = |c: u32| ((u64::from(c) * 1000) / u64::from(d)).min(1000) as u16;
    (
        ChannelClipping {
            r_permille: pm(r_clip),
            g_permille: pm(g_clip),
            b_permille: pm(b_clip),
            any_permille: pm(any_clip),
            shadow_permille: pm(sh_crush),
        },
        max_ch,
    )
}

/// Evaluates highlight-priority metering across a matched `(source_rgb, graded_rgb)` pair.
pub fn measure_highlight_metering(
    source_rgb: &[u8],
    graded_rgb: &[u8],
    tol: MeteringTolerance,
) -> HighlightMeterReport {
    let (sensor_clip, _) = measure_channel_clip(source_rgb);
    let (graded_clip, graded_max) = measure_channel_clip(graded_rgb);

    // Count pixels that clipped only after grading
    let mut grade_only = 0u32;
    let mut skin_pixels = 0u32;
    let mut skin_luma_sum = 0u64;
    let mut total = 0u32;

    for (src, grd) in source_rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(graded_rgb.as_chunks::<3>().0.iter())
    {
        let src_hi = src[0].max(src[1]).max(src[2]);
        let grd_hi = grd[0].max(grd[1]).max(grd[2]);
        if grd_hi >= 253 && src_hi < 253 {
            grade_only += 1;
        }
        // Simple skin-tone locus check in graded RGB
        if grd[0] > 95 && grd[1] > 45 && grd[2] > 25 && grd[0] > grd[1] && grd[1] > grd[2] {
            let luma =
                (77 * u32::from(grd[0]) + 150 * u32::from(grd[1]) + 29 * u32::from(grd[2])) >> 8;
            skin_pixels += 1;
            skin_luma_sum += u64::from(luma);
        }
        total += 1;
    }

    let d = total.max(1);
    let grade_introduced_clip_permille =
        ((u64::from(grade_only) * 1000) / u64::from(d)).min(1000) as u16;

    // Estimate remaining highlight headroom in 1/3 EV steps
    let estimated_headroom_thirds =
        if graded_clip.any_permille > tol.max_specular_clip_permille || graded_max >= 245 {
            0
        } else if graded_max >= 218 {
            1
        } else if graded_max >= 192 {
            2
        } else if graded_max >= 164 {
            3
        } else if graded_max >= 132 {
            4
        } else {
            6
        };

    let peak_clip = graded_clip.any_permille.max(sensor_clip.any_permille);
    let mut rec: i8 = if peak_clip > tol.max_specular_clip_permille {
        let excess = peak_clip - tol.max_specular_clip_permille;
        if excess > 150 {
            -6
        } else if excess > 60 {
            -4
        } else if excess > 20 {
            -2
        } else {
            -1
        }
    } else if estimated_headroom_thirds >= 2
        && graded_clip.shadow_permille > tol.max_shadow_crush_permille
    {
        estimated_headroom_thirds.min(3)
    } else {
        0
    };

    let mut protection_clamped = false;
    if rec < 0 {
        if graded_clip.shadow_permille > tol.max_shadow_crush_permille && rec < -2 {
            rec = -2;
            protection_clamped = true;
        }
        if tol.skin_protect && skin_pixels > total / 50 {
            let mean_skin = (skin_luma_sum / u64::from(skin_pixels)) as u8;
            if mean_skin < 115 && rec < -1 {
                rec = -1;
                protection_clamped = true;
            }
        }
    }

    HighlightMeterReport {
        sensor_clip,
        graded_clip,
        grade_introduced_clip_permille,
        estimated_headroom_thirds,
        recommended_ev_thirds: rec.clamp(-9, 6),
        protection_clamped,
    }
}

/// Compact scene telemetry driving bounded adaptive recipe modulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneContext {
    /// Scene luminance contrast (p95 - p05, `0..=255`).
    pub contrast: u8,
    /// Mean scene luminance (`0..=255`).
    pub mean_luma: u8,
    /// Red-minus-Blue warmth bias (`-128..=+127`; positive = tungsten/warm, negative = cool).
    pub warmth_rb: i8,
    /// Shooting ISO (`50..=25600`).
    pub iso: u16,
}

impl SceneContext {
    /// Extracts deterministic `SceneContext` from an RGB888 buffer + ISO.
    pub fn from_rgb8(rgb: &[u8], iso: u16) -> Self {
        let mut hist = [0u32; 256];
        let mut luma_sum = 0u64;
        let mut rb_sum = 0i64;
        let mut n = 0u64;

        for px in rgb.as_chunks::<3>().0.iter().step_by(4) {
            let (r, g, b) = (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
            let luma = ((77 * r + 150 * g + 29 * b) >> 8).clamp(0, 255) as u8;
            hist[luma as usize] += 1;
            luma_sum += u64::from(luma);
            rb_sum += i64::from(r - b);
            n += 1;
        }

        let total = n.max(1) as u32;
        let p05_t = total / 20;
        let p95_t = (total * 19) / 20;
        let (mut acc, mut p05, mut p95) = (0u32, 0u8, 255u8);
        let mut got05 = false;
        for (bin, &c) in hist.iter().enumerate() {
            acc += c;
            if !got05 && acc >= p05_t {
                p05 = bin as u8;
                got05 = true;
            }
            if acc >= p95_t {
                p95 = bin as u8;
                break;
            }
        }

        Self {
            contrast: p95.saturating_sub(p05),
            mean_luma: (luma_sum / n.max(1)) as u8,
            warmth_rb: ((rb_sum / n.max(1) as i64) / 2).clamp(-128, 127) as i8,
            iso: iso.clamp(50, 25600),
        }
    }
}

/// Bounded adaptive recipe configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptiveRecipeConfig {
    pub enabled: bool,
    /// Maximum WB warmth compensation (`0..=20`).
    pub max_wb_shift: i8,
    /// Maximum contrast delta (`0..=20`).
    pub max_contrast_shift: i8,
    /// Maximum shadow lift in low light (`0..=20`).
    pub max_shadow_lift: i8,
    /// Hysteresis deadband in raw target units (`0..=16`) to prevent flicker on stable scenes.
    pub deadband: i8,
}

impl Default for AdaptiveRecipeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_wb_shift: 12,
            max_contrast_shift: 10,
            max_shadow_lift: 12,
            deadband: 3,
        }
    }
}

/// Bounded per-frame adaptive adjustment + reproducible snapshot state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AdaptiveState {
    pub wb_shift: i8,
    pub contrast_shift: i8,
    pub shadow_lift: i8,
    pub initialized: bool,
}

impl AdaptiveState {
    /// Encodes adaptive state into 4 deterministic bytes for exposure sidecars.
    pub const fn to_bytes(self) -> [u8; 4] {
        [
            self.wb_shift as u8,
            self.contrast_shift as u8,
            self.shadow_lift as u8,
            self.initialized as u8,
        ]
    }

    /// Restores exact adaptive state from 4 sidecar bytes.
    pub const fn from_bytes(b: [u8; 4]) -> Self {
        Self {
            wb_shift: b[0] as i8,
            contrast_shift: b[1] as i8,
            shadow_lift: b[2] as i8,
            initialized: b[3] != 0,
        }
    }
}

/// Evaluates bounded adaptive recipe deltas from `scene` with hysteresis deadband so
/// small sensor noise on a stable scene produces zero flicker.
pub fn evaluate_adaptive_recipe(
    scene: SceneContext,
    cfg: AdaptiveRecipeConfig,
    state: &mut AdaptiveState,
) -> AdaptiveState {
    if !cfg.enabled {
        *state = AdaptiveState::default();
        return *state;
    }

    let max_wb = cfg.max_wb_shift.clamp(0, 20);
    let max_c = cfg.max_contrast_shift.clamp(0, 20);
    let max_sh = cfg.max_shadow_lift.clamp(0, 20);
    let deadband = cfg.deadband.clamp(0, 16);

    // Gentle partial tungsten/daylight counterbalance
    let target_wb =
        (-i32::from(scene.warmth_rb) / 4).clamp(-i32::from(max_wb), i32::from(max_wb)) as i8;
    // Soften contrast slightly in harsh high-contrast light, add punch in flat overcast light
    let target_c =
        ((140 - i32::from(scene.contrast)) / 8).clamp(-i32::from(max_c), i32::from(max_c)) as i8;
    // Lift shadows gently in low-light / high-ISO scenes
    let iso_boost = if scene.iso >= 1600 {
        4
    } else if scene.iso >= 800 {
        2
    } else {
        0
    };
    let luma_lift = ((96 - i32::from(scene.mean_luma)).max(0) / 8) + iso_boost;
    let target_sh = luma_lift.clamp(0, i32::from(max_sh)) as i8;

    if !state.initialized {
        *state = AdaptiveState {
            wb_shift: target_wb,
            contrast_shift: target_c,
            shadow_lift: target_sh,
            initialized: true,
        };
        return *state;
    }

    let step = |cur: i8, tgt: i8| -> i8 {
        let diff = i32::from(tgt) - i32::from(cur);
        if diff.abs() <= i32::from(deadband) {
            cur
        } else {
            (i32::from(cur) + diff / 2 + diff.signum()).clamp(-20, 20) as i8
        }
    };

    state.wb_shift = step(state.wb_shift, target_wb).clamp(-max_wb, max_wb);
    state.contrast_shift = step(state.contrast_shift, target_c).clamp(-max_c, max_c);
    state.shadow_lift = step(state.shadow_lift, target_sh).clamp(0, max_sh);
    *state
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    #[test]
    fn highlight_metering_distinguishes_grade_vs_sensor_clipping() {
        // Sensor image has NO clipping (peak 210), but aggressive grade pushes highlights to 255
        let mut src = vec![0u8; 64 * 32 * 3];
        let mut grd = vec![0u8; 64 * 32 * 3];
        for i in 0..(64 * 32) {
            let bright = i < 200; // ~9.7% highlights
            let s = if bright {
                [210, 205, 198]
            } else {
                [90, 82, 74]
            };
            let g = if bright {
                [255, 255, 254]
            } else {
                [92, 84, 76]
            };
            src[i * 3..i * 3 + 3].copy_from_slice(&s);
            grd[i * 3..i * 3 + 3].copy_from_slice(&g);
        }

        let rep = measure_highlight_metering(&src, &grd, MeteringTolerance::default());
        assert_eq!(rep.sensor_clip.any_permille, 0);
        assert!(rep.graded_clip.any_permille > 80);
        assert_eq!(
            rep.grade_introduced_clip_permille,
            rep.graded_clip.any_permille
        );
        assert!(rep.recommended_ev_thirds < 0);
    }

    #[test]
    fn adaptive_recipe_is_bounded_flicker_free_and_reproducible() {
        let cfg = AdaptiveRecipeConfig {
            enabled: true,
            ..Default::default()
        };
        let mut st = AdaptiveState::default();
        let daylight = SceneContext {
            contrast: 185,
            mean_luma: 140,
            warmth_rb: -24,
            iso: 200,
        };
        let first = evaluate_adaptive_recipe(daylight, cfg, &mut st);
        // Slight ±2 LSB sensor noise must NOT flicker
        for jitter in [-2i8, -1, 0, 1, 2] {
            let noisy = SceneContext {
                contrast: (daylight.contrast as i16 + jitter as i16) as u8,
                mean_luma: (daylight.mean_luma as i16 + jitter as i16) as u8,
                warmth_rb: daylight.warmth_rb + jitter,
                iso: 200,
            };
            let next = evaluate_adaptive_recipe(noisy, cfg, &mut st);
            assert_eq!(next, first);
        }
        // Snapshot round-trip
        assert_eq!(AdaptiveState::from_bytes(first.to_bytes()), first);

        // Switching to tungsten low light adapts cleanly within bounds
        let tungsten_low = SceneContext {
            contrast: 80,
            mean_luma: 40,
            warmth_rb: 64,
            iso: 3200,
        };
        let adapted = evaluate_adaptive_recipe(tungsten_low, cfg, &mut st);
        assert!(adapted.wb_shift < first.wb_shift);
        assert!(adapted.shadow_lift > first.shadow_lift);
        assert!(adapted.wb_shift.abs() <= cfg.max_wb_shift);
        assert!(adapted.contrast_shift.abs() <= cfg.max_contrast_shift);
        assert!(adapted.shadow_lift <= cfg.max_shadow_lift);
    }
}
