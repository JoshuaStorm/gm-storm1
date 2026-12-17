//! Repeatable photographic reference scenes, RGB/YUYV parity helpers, and
//! preview-vs-capture comparison reports for Phase 20 (Package 03).

use crate::raw::LinearRawFrame;

/// Five repeatable photographic scenes covering daylight, skin tones, mixed
/// lighting, high contrast, and low light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoScene {
    Daylight,
    Skin,
    MixedLight,
    HighContrast,
    LowLight,
}

impl PhotoScene {
    pub const ALL: [Self; 5] = [
        Self::Daylight,
        Self::Skin,
        Self::MixedLight,
        Self::HighContrast,
        Self::LowLight,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Daylight => "daylight",
            Self::Skin => "skin",
            Self::MixedLight => "mixed_light",
            Self::HighContrast => "high_contrast",
            Self::LowLight => "low_light",
        }
    }
}

/// Evaluates a single normalized coordinate `(u, v)` in `[0, 1]²` for `scene`
/// as display-referred sRGB888.
fn eval_scene_pixel(scene: PhotoScene, u: f32, v: f32) -> [u8; 3] {
    let to_u8 = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    match scene {
        PhotoScene::Daylight => {
            // Clear blue sky gradient over sunlit foliage and a neutral ramp strip
            let (r, g, b) = if v < 0.48 {
                let t = v / 0.48;
                (0.22 + 0.35 * t, 0.48 + 0.30 * t, 0.88 - 0.10 * t)
            } else if v < 0.82 {
                let t = (v - 0.48) / 0.34;
                let wave = ((u * 12.0).sin() * 0.5 + 0.5) * 0.14;
                (
                    0.24 + 0.28 * u + wave,
                    0.42 + 0.22 * (1.0 - t),
                    0.18 + 0.14 * t,
                )
            } else {
                // Bottom neutral luminance ramp
                (u, u, u)
            };
            [to_u8(r), to_u8(g), to_u8(b)]
        }
        PhotoScene::Skin => {
            // Soft warm backdrop with three skin-tone portrait ellipses and neutral reference
            let dx = u - 0.5;
            let dy = v - 0.46;
            let d2 = dx * dx * 2.4 + dy * dy * 1.8;
            let (r, g, b) = if v > 0.86 {
                let patch = (u * 6.0).floor() as i32;
                match patch {
                    0 => (0.85, 0.67, 0.56), // fair warm skin
                    1 => (0.74, 0.54, 0.42), // medium warm skin
                    2 => (0.58, 0.39, 0.29), // tan skin
                    3 => (0.39, 0.25, 0.18), // deep skin
                    4 => (0.50, 0.50, 0.50), // 18% grey card
                    _ => (0.92, 0.92, 0.90), // diffuse white
                }
            } else if d2 < 0.18 {
                let shade = (1.0 - d2 / 0.18).sqrt();
                let key = (0.72 + 0.28 * (0.6 - dx)).clamp(0.45, 1.05);
                (
                    (0.76 * key * (0.75 + 0.25 * shade)),
                    (0.56 * key * (0.72 + 0.28 * shade)),
                    (0.44 * key * (0.70 + 0.30 * shade)),
                )
            } else {
                (0.26 + 0.12 * v, 0.28 + 0.10 * (1.0 - u), 0.32 + 0.10 * u)
            };
            [to_u8(r), to_u8(g), to_u8(b)]
        }
        PhotoScene::MixedLight => {
            // Tungsten 3200K left half colliding with cool cyan/daylight 6500K right half
            let warm = (1.0 - u).clamp(0.0, 1.0);
            let cool = u.clamp(0.0, 1.0);
            let lamp_l = ((-((u - 0.22).powi(2) + (v - 0.32).powi(2)) * 28.0).exp()) * 0.85;
            let window_r = if u > 0.68 && (0.15..0.65).contains(&v) {
                0.55
            } else {
                0.0
            };
            let r = 0.16 + 0.58 * warm * (1.0 - 0.3 * v) + lamp_l + 0.18 * window_r;
            let g = 0.18 + 0.34 * warm + 0.30 * cool + 0.68 * lamp_l + 0.36 * window_r;
            let b = 0.14 + 0.12 * warm + 0.62 * cool + 0.28 * lamp_l + 0.52 * window_r;
            [to_u8(r), to_u8(g), to_u8(b)]
        }
        PhotoScene::HighContrast => {
            // Deep shadows + bright specular window + crisp step wedge
            let (r, g, b) = if (0.12..0.42).contains(&u) && (0.12..0.52).contains(&v) {
                // Bright backlit highlight window
                let edge = ((u - 0.27).abs() * 4.0).max((v - 0.32).abs() * 3.0);
                let val = (1.04 - 0.14 * edge).clamp(0.85, 1.0);
                (val, val * 0.99, val * 0.96)
            } else if v > 0.78 {
                // 10-step contrast wedge from near-black to near-white
                let step = (u * 10.0).floor().min(9.0) / 9.0;
                (step, step, step)
            } else {
                // Deep interior shadow with faint warm bounce
                let bounce = 0.04 + 0.14 * (1.0 - u) * (1.0 - v);
                (bounce * 1.15, bounce, bounce * 0.92)
            };
            [to_u8(r), to_u8(g), to_u8(b)]
        }
        PhotoScene::LowLight => {
            // Night street scene with deep navy shadow floor and small sodium/neon pools
            let sodium = (-((u - 0.28).powi(2) + (v - 0.36).powi(2)) * 42.0).exp();
            let neon = (-((u - 0.72).powi(2) + (v - 0.44).powi(2)) * 36.0).exp();
            let road = if v > 0.62 {
                0.03 + 0.04 * (1.0 - (u - 0.5).abs() * 2.0)
            } else {
                0.0
            };
            let r = 0.03 + road + 0.72 * sodium + 0.16 * neon;
            let g = 0.04 + road + 0.44 * sodium + 0.56 * neon;
            let b = 0.07 + road * 1.2 + 0.12 * sodium + 0.68 * neon;
            [to_u8(r), to_u8(g), to_u8(b)]
        }
    }
}

/// Generates a deterministic RGB888 reference scene at any `(width, height)`.
pub fn generate_scene_rgb(scene: PhotoScene, width: usize, height: usize) -> Vec<u8> {
    let mut rgb = vec![0u8; width * height * 3];
    let wm = (width.saturating_sub(1)).max(1) as f32;
    let hm = (height.saturating_sub(1)).max(1) as f32;
    for y in 0..height {
        let v = y as f32 / hm;
        for x in 0..width {
            let u = x as f32 / wm;
            let px = eval_scene_pixel(scene, u, v);
            let idx = (y * width + x) * 3;
            rgb[idx..idx + 3].copy_from_slice(&px);
        }
    }
    rgb
}

/// Generates a deterministic scene-referred `LinearRawFrame` with highlight
/// headroom above `1.0` for high-contrast/mixed-light scenes.
pub fn generate_scene_linear_raw(scene: PhotoScene, width: usize, height: usize) -> LinearRawFrame {
    let srgb = generate_scene_rgb(scene, width, height);
    let mut linear = Vec::with_capacity(width * height);
    for px in srgb.as_chunks::<3>().0 {
        let mut lin = [0.0f32; 3];
        for c in 0..3 {
            let s = px[c] as f32 / 255.0;
            let mut l = if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
            // Preserve realistic specular headroom above 1.0 in bright highlights
            if matches!(scene, PhotoScene::HighContrast | PhotoScene::MixedLight) && s > 0.92 {
                l += (s - 0.92) * 18.0;
            }
            lin[c] = l;
        }
        linear.push(lin);
    }
    LinearRawFrame::new(width as u32, height as u32, linear)
}

/// Packs an even-width RGB888 image into BT.601 YUYV (4:2:2) matching `gm1-lut`.
pub fn rgb8_to_yuyv(rgb: &[u8], width: usize, height: usize) -> Vec<u8> {
    assert!(width.is_multiple_of(2));
    assert_eq!(rgb.len(), width * height * 3);
    let mut yuyv = vec![0u8; width * height * 2];
    for y in 0..height {
        for x in (0..width).step_by(2) {
            let si0 = (y * width + x) * 3;
            let si1 = si0 + 3;
            let di = (y * width + x) * 2;
            let (r0, g0, b0) = (rgb[si0] as i32, rgb[si0 + 1] as i32, rgb[si0 + 2] as i32);
            let (r1, g1, b1) = (rgb[si1] as i32, rgb[si1 + 1] as i32, rgb[si1 + 2] as i32);
            let y0 = ((306 * r0 + 601 * g0 + 117 * b0 + 512) >> 10).clamp(0, 255) as u8;
            let y1 = ((306 * r1 + 601 * g1 + 117 * b1 + 512) >> 10).clamp(0, 255) as u8;
            let ra = r0 + r1;
            let ga = g0 + g1;
            let ba = b0 + b1;
            let u = (((-173 * ra - 339 * ga + 512 * ba + 1024) >> 11) + 128).clamp(0, 255) as u8;
            let v = (((512 * ra - 429 * ga - 83 * ba + 1024) >> 11) + 128).clamp(0, 255) as u8;
            yuyv[di..di + 4].copy_from_slice(&[y0, u, y1, v]);
        }
    }
    yuyv
}

/// Unpacks a BT.601 YUYV (4:2:2) image into RGB888 matching `gm1-lut`.
pub fn yuyv_to_rgb8(yuyv: &[u8], width: usize, height: usize) -> Vec<u8> {
    assert!(width.is_multiple_of(2));
    assert_eq!(yuyv.len(), width * height * 2);
    let mut rgb = vec![0u8; width * height * 3];
    for y in 0..height {
        for x in (0..width).step_by(2) {
            let si = (y * width + x) * 2;
            let di0 = (y * width + x) * 3;
            let di1 = di0 + 3;
            let y0 = (yuyv[si] as i32) << 4;
            let ui = (yuyv[si + 1] as i32) - 128;
            let y1 = (yuyv[si + 2] as i32) << 4;
            let vi = (yuyv[si + 3] as i32) - 128;
            let cr_r = (1436 * vi + 32) >> 6;
            let cb_cg = (352 * ui + 731 * vi + 32) >> 6;
            let cb_b = (1815 * ui + 32) >> 6;
            let to_u8 = |v: i32| ((v.clamp(0, 4080) + 8) >> 4).clamp(0, 255) as u8;
            rgb[di0] = to_u8(y0 + cr_r);
            rgb[di0 + 1] = to_u8(y0 - cb_cg);
            rgb[di0 + 2] = to_u8(y0 + cb_b);
            rgb[di1] = to_u8(y1 + cr_r);
            rgb[di1 + 1] = to_u8(y1 - cb_cg);
            rgb[di1 + 2] = to_u8(y1 + cb_b);
        }
    }
    rgb
}

/// Quantitative comparison between two same-sized RGB888 images (e.g. preview vs
/// downsampled primary capture, or RGB vs YUYV-roundtripped output).
#[derive(Debug, Clone)]
pub struct ImageComparisonReport {
    pub width: usize,
    pub height: usize,
    pub mean_abs_diff: f64,
    pub max_channel_diff: u8,
    pub psnr_db: f64,
    pub luma_mean_abs_diff: f64,
    pub chroma_mean_abs_diff: f64,
    pub notes: Vec<String>,
}

/// Computes per-channel, luma, and chroma error metrics between two same-sized RGB888 buffers.
pub fn compare_rgb8(
    a: &[u8],
    b: &[u8],
    width: usize,
    height: usize,
    notes: Vec<String>,
) -> ImageComparisonReport {
    assert_eq!(a.len(), width * height * 3);
    assert_eq!(b.len(), width * height * 3);
    let mut abs_sum = 0u64;
    let mut sq_sum = 0u64;
    let mut max_diff = 0u8;
    let mut luma_sum = 0f64;
    let mut chroma_sum = 0f64;

    for (pa, pb) in a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0.iter()) {
        for c in 0..3 {
            let d = pa[c].abs_diff(pb[c]);
            abs_sum += d as u64;
            sq_sum += (d as u64) * (d as u64);
            max_diff = max_diff.max(d);
        }
        let ya = 0.299 * pa[0] as f64 + 0.587 * pa[1] as f64 + 0.114 * pa[2] as f64;
        let yb = 0.299 * pb[0] as f64 + 0.587 * pb[1] as f64 + 0.114 * pb[2] as f64;
        luma_sum += (ya - yb).abs();
        let cba = (pa[2] as f64 - ya) * 0.564;
        let cra = (pa[0] as f64 - ya) * 0.713;
        let cbb = (pb[2] as f64 - yb) * 0.564;
        let crb = (pb[0] as f64 - yb) * 0.713;
        chroma_sum += ((cba - cbb).hypot(cra - crb)) * 0.5;
    }

    let n_samples = (width * height * 3).max(1) as f64;
    let n_pixels = (width * height).max(1) as f64;
    let mse = sq_sum as f64 / n_samples;
    let psnr_db = if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * ((255.0 * 255.0) / mse).log10()
    };
    ImageComparisonReport {
        width,
        height,
        mean_abs_diff: abs_sum as f64 / n_samples,
        max_channel_diff: max_diff,
        psnr_db,
        luma_mean_abs_diff: luma_sum / n_pixels,
        chroma_mean_abs_diff: chroma_sum / n_pixels,
        notes,
    }
}

/// Box-downsamples an RGB888 image `(src_w × src_h)` to `(dst_w × dst_h)` for
/// preview-vs-fullres comparison.
pub fn downsample_rgb8(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src.to_vec();
    }
    let mut dst = vec![0u8; dst_w * dst_h * 3];
    for dy in 0..dst_h {
        let y0 = dy * src_h / dst_h;
        let y1 = ((dy + 1) * src_h / dst_h).max(y0 + 1).min(src_h);
        for dx in 0..dst_w {
            let x0 = dx * src_w / dst_w;
            let x1 = ((dx + 1) * src_w / dst_w).max(x0 + 1).min(src_w);
            let mut sum = [0u64; 3];
            let mut count = 0u64;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let si = (sy * src_w + sx) * 3;
                    sum[0] += src[si] as u64;
                    sum[1] += src[si + 1] as u64;
                    sum[2] += src[si + 2] as u64;
                    count += 1;
                }
            }
            let di = (dy * dst_w + dx) * 3;
            let half = count / 2;
            dst[di] = ((sum[0] + half) / count) as u8;
            dst[di + 1] = ((sum[1] + half) / count) as u8;
            dst[di + 2] = ((sum[2] + half) / count) as u8;
        }
    }
    dst
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::{SimHarness, VirtualSdCard};
    use gm1_lut::{
        GrainAlgorithm, GrainSize, GrainStrength, HalationMode, LightLeakMode, LutEngineMode,
    };
    use gm1_ui_core::FocusPeakingMode;

    #[test]
    fn clean_fullres_primary_capture_excludes_all_overlays_and_scopes() {
        let full = generate_scene_rgb(PhotoScene::HighContrast, 1440, 960);

        // Run A: clean minimal HUD, no overlays
        let mut clean = SimHarness::new_with_fullres_rgb(
            1440,
            960,
            full.clone(),
            VirtualSdCard::with_default_luts(),
        );
        clean.ui.active_slot_mut().params.halation = HalationMode::Cine800T;
        clean.ui.active_slot_mut().params.grain_algo = GrainAlgorithm::OrganicHalide;
        clean.ui.active_slot_mut().params.grain_strength = GrainStrength::Weak;
        clean.rebake_lut();
        assert!(clean.trigger_shutter_capture());
        let cap_clean = clean.last_capture.clone().expect("primary capture");
        assert_eq!((cap_clean.width, cap_clean.height), (1440, 960));

        // Run B: turn on every single overlay, scope, peaking, zebra, loupe, split compare
        let mut busy =
            SimHarness::new_with_fullres_rgb(1440, 960, full, VirtualSdCard::with_default_luts());
        busy.ui.active_slot_mut().params.halation = HalationMode::Cine800T;
        busy.ui.active_slot_mut().params.grain_algo = GrainAlgorithm::OrganicHalide;
        busy.ui.active_slot_mut().params.grain_strength = GrainStrength::Weak;
        busy.rebake_lut();
        busy.ui.focus_peaking = FocusPeakingMode::Red;
        busy.ui.studio_mut().0[0] = 2; // RGB parade scope
        busy.ui.studio_mut().0[1] = 1; // skin zebra
        busy.toggle_zebra();
        busy.toggle_split_compare();
        busy.toggle_loupe_zoom();
        busy.toggle_perf_overlay();
        busy.render_frame();
        assert!(busy.trigger_shutter_capture());
        let cap_busy = busy.last_capture.clone().expect("primary capture");

        assert_eq!(cap_clean.pixel_hash(), cap_busy.pixel_hash());
        assert_eq!(cap_clean.rgb, cap_busy.rgb);
        assert_eq!(cap_clean.shot_seed, 0);
        assert_eq!(cap_busy.shot_seed, 0);

        // Primary export works independently of brackets and metadata
        assert!(clean.last_brackets.is_empty());
        let out_path = std::env::temp_dir().join("gm1_p03_primary_clean.png");
        clean.export_primary_photo(&out_path).unwrap();
        let decoded = image::open(&out_path).unwrap().to_rgb8();
        assert_eq!((decoded.width(), decoded.height()), (1440, 960));
        assert_eq!(decoded.as_raw(), &cap_clean.rgb);
        let _ = std::fs::remove_file(&out_path);
    }

    #[test]
    fn static_look_identical_after_1_and_500_preview_redraws() {
        let full = generate_scene_rgb(PhotoScene::Skin, 720, 480);

        let setup = |redraws: usize| {
            let mut sim = SimHarness::new_with_fullres_rgb(
                720,
                480,
                full.clone(),
                VirtualSdCard::with_default_luts(),
            );
            sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::SIDECAR] = 1;
            sim.ui.active_slot_mut().params.halation = HalationMode::Cine800T;
            sim.ui.active_slot_mut().params.grain_algo = GrainAlgorithm::OrganicHalide;
            sim.ui.active_slot_mut().params.grain_strength = GrainStrength::Weak;
            sim.ui.active_slot_mut().params.grain_size = GrainSize::Small;
            sim.ui.active_slot_mut().params.light_leak = LightLeakMode::LeftWarm;
            // Plate mode (static grain) + static look
            sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAIN_PLATE] = 1;
            sim.rebake_lut();
            sim.wait_frames(redraws);
            assert!(sim.trigger_shutter_capture());
            sim.last_capture.expect("capture")
        };

        let after_1 = setup(1);
        let after_500 = setup(500);
        assert_eq!(after_1.shot_seed, 0);
        assert_eq!(after_500.shot_seed, 0);
        assert_eq!(after_1.pixel_hash(), after_500.pixel_hash());
        assert_eq!(after_1.metadata, after_500.metadata);
    }

    #[test]
    fn temporal_effects_have_deterministic_shutter_replay_sequence() {
        let scene = generate_scene_rgb(PhotoScene::LowLight, 160, 120);

        let run_seq = || {
            let mut sim = SimHarness::new_with_fullres_rgb(
                160,
                120,
                scene.clone(),
                VirtualSdCard::with_default_luts(),
            );
            // Enable Boil grain + Analog Lab echo + Signal feedback
            sim.ui.active_slot_mut().params.grain_algo = GrainAlgorithm::OrganicHalide;
            sim.ui.active_slot_mut().params.grain_strength = GrainStrength::Strong;
            sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAIN_PLATE] = 0; // Boil
            sim.ui.active_slot_mut().lab.set(50, 1);
            sim.ui.active_slot_mut().lab.set(51, 8);
            sim.ui.studio_mut().0[120] = 6; // Feedback mix
            sim.rebake_lut();

            // Preview redraws must not perturb the shutter replay sequence
            sim.wait_frames(15);
            let mut hashes = Vec::new();
            for _ in 0..3 {
                assert!(sim.trigger_shutter_capture());
                hashes.push(sim.last_capture.as_ref().unwrap().pixel_hash());
                sim.wait_frames(7);
            }
            hashes
        };

        let seq_a = run_seq();
        let seq_b = run_seq();
        assert_eq!(seq_a, seq_b);
        assert_ne!(seq_a[0], seq_a[1]);
        assert_ne!(seq_a[1], seq_a[2]);
    }

    #[test]
    fn repeatable_five_scene_set_preview_vs_capture_and_yuyv_parity() {
        for scene in PhotoScene::ALL {
            let full = generate_scene_rgb(scene, 720, 480);
            let mut sim = SimHarness::new_with_fullres_rgb(
                720,
                480,
                full.clone(),
                VirtualSdCard::with_default_luts(),
            );
            sim.ui.active_slot_mut().engine_mode = LutEngineMode::ModeB_SoftwareNeon;
            sim.ui.active_slot_mut().params.halation = HalationMode::Cine800T;
            sim.rebake_lut();
            assert!(sim.trigger_shutter_capture());
            let report = sim.compare_preview_and_last_capture().unwrap();
            // Same resolution + exact 33^3 LUT -> preview and capture must match tightly
            assert!(
                report.mean_abs_diff < 2.0,
                "{}: preview vs capture mean_abs_diff={:.2}",
                scene.name(),
                report.mean_abs_diff
            );

            // Compare equivalent RGB vs packed YUYV at 64×32 matched ARM parity size
            let small_rgb = generate_scene_rgb(scene, 64, 32);
            let mut sim_small = SimHarness::new_with_fullres_rgb(
                64,
                32,
                small_rgb.clone(),
                VirtualSdCard::with_default_luts(),
            );
            sim_small.ui.active_slot_mut().engine_mode = LutEngineMode::ModeB_SoftwareNeon;
            sim_small.ui.active_slot_mut().params.halation = HalationMode::Cine800T;
            sim_small.rebake_lut();
            assert!(sim_small.trigger_shutter_capture());
            let rgb_out = sim_small.last_capture.as_ref().unwrap().rgb.clone();

            let mut yuyv = rgb8_to_yuyv(&small_rgb, 64, 32);
            sim_small.process_yuyv_reference(&mut yuyv, 64, 32, 0, true);
            let yuyv_rgb = yuyv_to_rgb8(&yuyv, 64, 32);

            let yuyv_report = compare_rgb8(
                &rgb_out,
                &yuyv_rgb,
                64,
                32,
                vec!["BT.601 4:2:2 chroma subsampling expected on sharp color edges".into()],
            );
            assert!(
                yuyv_report.luma_mean_abs_diff < 3.5,
                "{}: RGB vs YUYV luma diff={:.2}",
                scene.name(),
                yuyv_report.luma_mean_abs_diff
            );
        }
    }

    #[test]
    fn phase22_and_23_film_sweep_metering_adaptive_and_aspect_crops() {
        // Package 07: Exposure sweep on Skin scene with Portra 400
        let skin = generate_scene_rgb(PhotoScene::Skin, 160, 120);
        let mut lut = vec![[0u16; 3]; gm1_lut::WORKING_LUT_ENTRIES];
        let cfg = gm1_lut::film_stock::FilmDevConfig {
            stock: gm1_lut::film_stock::FilmStock::Portra400,
            iso_speed: 400,
            ..Default::default()
        };
        let p_lo = gm1_lut::film_stock::evaluate_exposure_point(cfg, -3, &skin, &mut lut);
        let p_mid = gm1_lut::film_stock::evaluate_exposure_point(cfg, 0, &skin, &mut lut);
        let p_hi = gm1_lut::film_stock::evaluate_exposure_point(cfg, 3, &skin, &mut lut);
        assert!(p_lo.mean_luma < p_mid.mean_luma && p_mid.mean_luma < p_hi.mean_luma);

        // Package 08: Adaptive recipe across Daylight, MixedLight, LowLight
        let adapt_cfg = gm1_lut::metering::AdaptiveRecipeConfig {
            enabled: true,
            ..Default::default()
        };
        let mut st = gm1_lut::metering::AdaptiveState::default();
        let day_ctx = gm1_lut::metering::SceneContext::from_rgb8(
            &generate_scene_rgb(PhotoScene::Daylight, 160, 120),
            200,
        );
        let low_ctx = gm1_lut::metering::SceneContext::from_rgb8(
            &generate_scene_rgb(PhotoScene::LowLight, 160, 120),
            3200,
        );
        let d_st = gm1_lut::metering::evaluate_adaptive_recipe(day_ctx, adapt_cfg, &mut st);
        let l_st = gm1_lut::metering::evaluate_adaptive_recipe(low_ctx, adapt_cfg, &mut st);
        assert!(l_st.shadow_lift >= d_st.shadow_lift);

        // Package 09: Aspect ratio exports (4:3, 3:2, 1:1) preserve full-res source
        let raw_full = generate_scene_linear_raw(PhotoScene::Daylight, 640, 480);
        let raw_preview = generate_scene_linear_raw(PhotoScene::Daylight, 720, 480);
        let mut sim = SimHarness::new_with_fullres_raw(
            raw_preview,
            raw_full,
            VirtualSdCard::with_default_luts(),
        );
        assert!(sim.trigger_shutter_capture());
        let orig_hash = sim.last_capture.as_ref().unwrap().pixel_hash();
        for ratio in gm1_lut::lens::AspectRatio::ALL {
            let path = std::env::temp_dir()
                .join(format!("gm1_p09_{}.png", ratio.label().replace(':', "x")));
            let rect = sim.export_primary_photo_cropped(&path, ratio).unwrap();
            let img = image::open(&path).unwrap().to_rgb8();
            assert_eq!(
                (img.width() as usize, img.height() as usize),
                (rect.width, rect.height)
            );
            let _ = std::fs::remove_file(&path);
        }
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), orig_hash);
    }
}
