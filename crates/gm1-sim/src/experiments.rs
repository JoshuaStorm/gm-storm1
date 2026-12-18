//! Post-integration experiments from `notes/20261217.md`:
//! - Experiment A: **Print proof at capture size** (true 1:1 output-resolution crop matching saved primary vs. upscaled preview loupe)
//! - Experiment B: **Keep this accident** (freeze a glitch/extreme/reactive frame as an editable portable v2 recipe with locked seed, stage order, modulation inputs, and explicit history-dependence report)
//! - Experiment C: **One look across a roll** (fit a multi-reference `CLONE LOOK` across a roll and evaluate holdout OKLab error across skin, neutrals, and highlights vs. single-reference fit)

use gm1_lut::color_clone::{
    extract_oklab_stats_rgb8, srgb_to_oklab, synthesize_color_clone_refined_into, CloneRefinement,
    OklabStats,
};
use gm1_lut::glitch_fx::reactive::ReactivePatch;
use gm1_lut::glitch_fx::RackEffect;
use gm1_lut::pipeline::apply_mode_b_rgb8;
use gm1_lut::WORKING_LUT_ENTRIES;

use crate::harness::{SimHarness, VirtualSdCard};
use crate::recipe_bundle::{PortableRecipe, RecipeBundleError};
use crate::scenes::{generate_scene_rgb, PhotoScene};

/// Side-by-side output of Experiment A ("Print proof at capture size").
#[derive(Debug, Clone)]
pub struct PrintProofCrop {
    pub width: usize,
    pub height: usize,
    /// True 1:1 crop extracted from the full-resolution shutter grade.
    pub capture_proof_rgb: Vec<u8>,
    /// Upscaled crop from the 720×480 live preview buffer for the same normalized region.
    pub preview_loupe_rgb: Vec<u8>,
    /// Full saved primary dimensions `(width, height)`.
    pub full_dimensions: (usize, usize),
}

/// Renders a true 1:1 capture-resolution proof crop centered at normalized `(norm_x, norm_y)`
/// alongside the matching upscaled preview-loupe crop from the 720×480 preview framebuffer.
pub fn render_print_proof_crop(
    sim: &mut SimHarness,
    norm_x: f32,
    norm_y: f32,
    crop_w: usize,
    crop_h: usize,
) -> Option<PrintProofCrop> {
    if crop_w == 0 || crop_h == 0 {
        return None;
    }
    sim.render_frame();
    let preview_rgb = sim.framebuffer().rgb.clone();

    let saved_counter = sim.shot_counter;
    if !sim.trigger_shutter_capture() {
        return None;
    }
    let cap = sim.last_capture.as_ref()?.clone();
    // Restore shot_counter so proofing does not advance the photographer's roll counter.
    sim.shot_counter = saved_counter;

    let cw = crop_w.min(cap.width);
    let ch = crop_h.min(cap.height);
    let cx = ((norm_x.clamp(0.0, 1.0) * cap.width as f32) as usize)
        .saturating_sub(cw / 2)
        .min(cap.width - cw);
    let cy = ((norm_y.clamp(0.0, 1.0) * cap.height as f32) as usize)
        .saturating_sub(ch / 2)
        .min(cap.height - ch);

    let mut capture_proof_rgb = vec![0u8; cw * ch * 3];
    let mut preview_loupe_rgb = vec![0u8; cw * ch * 3];
    for y in 0..ch {
        for x in 0..cw {
            let src_x = cx + x;
            let src_y = cy + y;
            let dst = (y * cw + x) * 3;
            let cap_i = (src_y * cap.width + src_x) * 3;
            capture_proof_rgb[dst..dst + 3].copy_from_slice(&cap.rgb[cap_i..cap_i + 3]);

            // Sample nearest preview pixel (simulating the existing preview-pixel loupe).
            let px = (src_x * 720 / cap.width).min(719);
            let py = (src_y * 480 / cap.height).min(479);
            let pre_i = (py * 720 + px) * 3;
            preview_loupe_rgb[dst..dst + 3].copy_from_slice(&preview_rgb[pre_i..pre_i + 3]);
        }
    }

    Some(PrintProofCrop {
        width: cw,
        height: ch,
        capture_proof_rgb,
        preview_loupe_rgb,
        full_dimensions: (cap.width, cap.height),
    })
}

/// Replayability audit produced by Experiment B ("Keep this accident").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccidentReplayReport {
    pub locked_seed: u16,
    pub active_extreme_stages: usize,
    pub has_history_dependence: bool,
    pub non_reconstructible_reasons: Vec<String>,
}

/// Freezes the current glitch/extreme/reactive frame as an editable portable v2 recipe
/// with exact stage order, modulation inputs, and locked seed, plus an explicit report
/// listing any history-dependent stages that cannot be reconstructed from a seed alone.
pub fn freeze_accident_recipe(
    sim: &mut SimHarness,
    name: &str,
) -> Result<(PortableRecipe, AccidentReplayReport), RecipeBundleError> {
    let mut rack = sim.ui.ext().extreme_rack();
    let locked_seed = if rack.seed_locked {
        rack.seed
    } else {
        (sim.shot_counter as u16).wrapping_mul(0x9E37) ^ 0xA55A
    };
    rack.seed = locked_seed;
    rack.seed_locked = true;
    sim.ui.ext_mut().set_extreme_rack(&rack);

    let mut reasons = Vec::new();
    let active_extreme_stages = rack
        .stages
        .iter()
        .filter(|s| s.enabled && s.effect != RackEffect::None && s.amount > 0)
        .count();

    if rack.stages.iter().any(|s| {
        s.enabled
            && s.amount > 0
            && matches!(
                s.effect,
                RackEffect::CrtFeedback | RackEffect::RecursiveEdgeFeedback
            )
    }) {
        reasons.push("ExtremeRack feedback stage accumulates spatial/temporal state".to_string());
    }

    let reactive = sim.ui.ext().reactive;
    if reactive.patch != ReactivePatch::Off && reactive.intensity > 0 {
        reasons.push(format!(
            "Scene-reactive patch {:?} depends on live prior-frame motion/field history",
            reactive.patch
        ));
    }

    if sim.ui.active_slot().lab.get(50) != 0 {
        reasons
            .push("Analog Lab temporal/tape delay depends on previous frame history".to_string());
    }

    let report = AccidentReplayReport {
        locked_seed,
        active_extreme_stages,
        has_history_dependence: !reasons.is_empty(),
        non_reconstructible_reasons: reasons,
    };

    let notes = if report.has_history_dependence {
        format!(
            "Frozen accident (seed=0x{:04x}); partial history dependence: {}",
            locked_seed,
            report.non_reconstructible_reasons.join("; ")
        )
    } else {
        format!(
            "Frozen accident (seed=0x{:04x}); 100% deterministic from locked seed and stage order",
            locked_seed
        )
    };

    let mut recipe = PortableRecipe::from_harness(sim, name, &notes, "Accidents", true)?;
    recipe.locked_seed = Some(locked_seed as u32);
    Ok((recipe, report))
}

/// Holdout evaluation metrics for Experiment C ("One look across a roll").
#[derive(Debug, Clone)]
pub struct RollCloneHoldoutMetrics {
    pub single_ref_overall_delta: f32,
    pub multi_ref_overall_delta: f32,
    pub single_ref_skin_delta: f32,
    pub multi_ref_skin_delta: f32,
    pub single_ref_neutral_delta: f32,
    pub multi_ref_neutral_delta: f32,
    pub single_ref_highlight_delta: f32,
    pub multi_ref_highlight_delta: f32,
}

fn mean_oklab_distance_region(
    a: &[u8],
    b: &[u8],
    w: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
) -> f32 {
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * w + x) * 3;
            let la = srgb_to_oklab(
                a[i] as f32 / 255.0,
                a[i + 1] as f32 / 255.0,
                a[i + 2] as f32 / 255.0,
            );
            let lb = srgb_to_oklab(
                b[i] as f32 / 255.0,
                b[i + 1] as f32 / 255.0,
                b[i + 2] as f32 / 255.0,
            );
            let dl = (la[0] - lb[0]) as f64;
            let da = (la[1] - lb[1]) as f64;
            let db = (la[2] - lb[2]) as f64;
            sum += (dl * dl + da * da + db * db).sqrt();
            n += 1;
        }
    }
    if n == 0 {
        0.0
    } else {
        (sum / n as f64) as f32
    }
}

/// Evaluates a 3-reference roll `CLONE LOOK` fit (`Daylight`, `Backlit`, `Neon`) against
/// a single-reference fit (`Neon` only) on a held-out 4th photograph (`Skin`) graded with
/// a target film look (`PORTRA_400`).
pub fn evaluate_roll_clone_holdout() -> RollCloneHoldoutMetrics {
    let w = 180usize;
    let h = 120usize;
    let target_grade = |scene: PhotoScene| -> Vec<u8> {
        let src = generate_scene_rgb(scene, w, h);
        let mut sim =
            SimHarness::new_with_fullres_rgb(w, h, src, VirtualSdCard::with_default_luts());
        // Select PORTRA_400 via SD load
        let idx = sim
            .sd
            .list_cube_names()
            .iter()
            .position(|n| n == "PORTRA_400")
            .unwrap_or(0);
        sim.ui.active_slot_mut().lut_index = idx as u8;
        sim.ui.active_slot_mut().lut_name = gm1_ui_core::FixedName::new("PORTRA_400");
        sim.ui.active_slot_mut().params.opacity_pct = 85;
        sim.rebake_lut();
        assert!(sim.trigger_shutter_capture());
        sim.last_capture.as_ref().unwrap().rgb.clone()
    };

    let ref_low_src = generate_scene_rgb(PhotoScene::LowLight, w, h);
    let ref_day_src = generate_scene_rgb(PhotoScene::Daylight, w, h);
    let ref_mix_src = generate_scene_rgb(PhotoScene::MixedLight, w, h);

    let ref_low_grd = target_grade(PhotoScene::LowLight);
    let ref_day_grd = target_grade(PhotoScene::Daylight);
    let ref_mix_grd = target_grade(PhotoScene::MixedLight);

    let holdout_src = generate_scene_rgb(PhotoScene::Skin, w, h);
    let holdout_target = target_grade(PhotoScene::Skin);

    let refine = CloneRefinement {
        strength: 0.90,
        split_tone_weight: 0.50,
        highlight_rolloff: 0.25,
    };

    // Single-reference fit (LowLight only -> dark-biased distribution)
    let mut single_lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    synthesize_color_clone_refined_into(
        extract_oklab_stats_rgb8(&ref_low_src),
        extract_oklab_stats_rgb8(&ref_low_grd),
        refine,
        &mut single_lut,
    );

    // Multi-reference roll fit (Daylight + MixedLight + LowLight merged)
    let roll_src_stats = OklabStats::merge(&[
        extract_oklab_stats_rgb8(&ref_day_src),
        extract_oklab_stats_rgb8(&ref_mix_src),
        extract_oklab_stats_rgb8(&ref_low_src),
    ]);
    let roll_grd_stats = OklabStats::merge(&[
        extract_oklab_stats_rgb8(&ref_day_grd),
        extract_oklab_stats_rgb8(&ref_mix_grd),
        extract_oklab_stats_rgb8(&ref_low_grd),
    ]);
    let mut multi_lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    synthesize_color_clone_refined_into(roll_src_stats, roll_grd_stats, refine, &mut multi_lut);

    let mut single_out = holdout_src.clone();
    let mut multi_out = holdout_src;
    apply_mode_b_rgb8(&single_lut, &mut single_out);
    apply_mode_b_rgb8(&multi_lut, &mut multi_out);

    // Regions in PhotoScene::Skin (180x120):
    // - Skin face center: (55..125, 25..85)
    // - Neutral & ramp strip at bottom: (0..180, 102..120)
    // - Bright highlight patch on right of ramp: (150..180, 102..120)
    RollCloneHoldoutMetrics {
        single_ref_overall_delta: mean_oklab_distance_region(
            &single_out,
            &holdout_target,
            w,
            0,
            0,
            w,
            h,
        ),
        multi_ref_overall_delta: mean_oklab_distance_region(
            &multi_out,
            &holdout_target,
            w,
            0,
            0,
            w,
            h,
        ),
        single_ref_skin_delta: mean_oklab_distance_region(
            &single_out,
            &holdout_target,
            w,
            55,
            25,
            125,
            85,
        ),
        multi_ref_skin_delta: mean_oklab_distance_region(
            &multi_out,
            &holdout_target,
            w,
            55,
            25,
            125,
            85,
        ),
        single_ref_neutral_delta: mean_oklab_distance_region(
            &single_out,
            &holdout_target,
            w,
            120,
            102,
            150,
            120,
        ),
        multi_ref_neutral_delta: mean_oklab_distance_region(
            &multi_out,
            &holdout_target,
            w,
            120,
            102,
            150,
            120,
        ),
        single_ref_highlight_delta: mean_oklab_distance_region(
            &single_out,
            &holdout_target,
            w,
            150,
            102,
            180,
            120,
        ),
        multi_ref_highlight_delta: mean_oklab_distance_region(
            &multi_out,
            &holdout_target,
            w,
            150,
            102,
            180,
            120,
        ),
    }
}

/// Fits a single 33³ `.cube` LUT from 1..N reference RGB888 frames (merged via `OklabStats::merge`)
/// against a neutral baseline, returning valid `.cube` ASCII bytes ready for `/PRIVATE/LUMIX/LUTS/CUSTOM/`.
pub fn synthesize_roll_clone_cube_from_rgb(
    title: &str,
    ref_frames_rgb: &[&[u8]],
    refine: CloneRefinement,
) -> Result<Vec<u8>, String> {
    if ref_frames_rgb.is_empty() {
        return Err("at least one reference frame is required".to_string());
    }
    let stats_list: Vec<OklabStats> = ref_frames_rgb
        .iter()
        .map(|rgb| extract_oklab_stats_rgb8(rgb))
        .collect();
    let merged = OklabStats::merge(&stats_list);
    let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    synthesize_color_clone_refined_into(OklabStats::neutral_baseline(), merged, refine, &mut lut);
    let view = gm1_lut::Lut3DQ12 {
        size: 33,
        domain_min: [0.0; 3],
        domain_max: [1.0; 3],
        data: &mut lut,
    };
    let mut out = String::with_capacity(768 * 1024);
    gm1_lut::cube::serialize_cube_33(&view, title, &mut out)
        .map_err(|e| format!("cube serialize failed: {e:?}"))?;
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gm1_lut::glitch_fx::reactive::ReactiveConfig;
    use gm1_lut::glitch_fx::{CuratedPatch, ExtremeRack};
    use gm1_lut::grain_textures::GrainTexture;
    use gm1_lut::GrainStrength;

    #[test]
    fn experiment_a_print_proof_matches_saved_primary_pixel_for_pixel() {
        let full_w = 1440usize;
        let full_h = 960usize;
        let src = generate_scene_rgb(PhotoScene::Skin, full_w, full_h);
        let mut sim = SimHarness::new_with_fullres_rgb(
            full_w,
            full_h,
            src,
            VirtualSdCard::with_default_luts(),
        );
        sim.ui.active_slot_mut().params.opacity_pct = 0;
        sim.ui.ext_mut().grain_texture = GrainTexture::Silk;
        sim.ui.ext_mut().grain_texture_strength = GrainStrength::Fine;
        sim.rebake_lut();
        sim.shot_counter = 11;

        let proof = render_print_proof_crop(&mut sim, 0.5, 0.5, 240, 160).expect("proof crop");
        assert_eq!(proof.full_dimensions, (full_w, full_h));
        assert_eq!(sim.shot_counter, 11, "proof must not advance shot counter");

        // Now take the real shutter capture at the exact same shot counter and verify 1:1 parity.
        assert!(sim.trigger_shutter_capture());
        let cap = sim.last_capture.as_ref().unwrap();
        let cx = full_w / 2 - 120;
        let cy = full_h / 2 - 80;
        for y in 0..160 {
            for x in 0..240 {
                let p_i = (y * 240 + x) * 3;
                let c_i = ((cy + y) * full_w + (cx + x)) * 3;
                assert_eq!(
                    &proof.capture_proof_rgb[p_i..p_i + 3],
                    &cap.rgb[c_i..c_i + 3],
                    "print proof must match saved primary pixel-for-pixel at ({x},{y})"
                );
            }
        }
        assert_ne!(
            proof.capture_proof_rgb, proof.preview_loupe_rgb,
            "1:1 capture proof should differ from upscaled 720x480 preview loupe"
        );
    }

    #[test]
    fn experiment_b_keep_this_accident_freezes_static_seed_and_flags_history() {
        let src = generate_scene_rgb(PhotoScene::LowLight, 360, 240);
        let mut sim = SimHarness::new_with_fullres_rgb(
            360,
            240,
            src.clone(),
            VirtualSdCard::with_default_luts(),
        );
        sim.ui.active_slot_mut().params.opacity_pct = 0;
        sim.rebake_lut();
        let mut rack = ExtremeRack::default();
        rack.load_patch(CuratedPatch::DeadChannel);
        rack.seed_locked = false;
        sim.ui.ext_mut().set_extreme_rack(&rack);
        sim.shot_counter = 17;

        let (frozen, report) = freeze_accident_recipe(&mut sim, "ACCIDENT_01").expect("freeze");
        assert!(!report.has_history_dependence);
        assert!(report.active_extreme_stages >= 2);
        assert_eq!(frozen.locked_seed, Some(report.locked_seed as u32));

        // Capture on original camera, then restore frozen recipe on a clean card & verify bit-exact replay.
        assert!(sim.trigger_shutter_capture());
        let first_rgb = sim.last_capture.as_ref().unwrap().rgb.clone();

        let mut fresh_sd = VirtualSdCard::with_default_luts();
        frozen.install_onto_sd(&mut fresh_sd).expect("install");
        let mut fresh = SimHarness::new_with_fullres_rgb(360, 240, src, fresh_sd);
        frozen.apply_to_harness(&mut fresh).expect("apply");
        fresh.shot_counter = 999; // different counter; locked seed must still reproduce!
        assert!(fresh.trigger_shutter_capture());
        assert_eq!(fresh.last_capture.as_ref().unwrap().rgb, first_rgb);

        // Now enable a history-dependent reactive patch and confirm the report flags it explicitly.
        sim.ui.ext_mut().reactive = ReactiveConfig {
            patch: ReactivePatch::Seismic,
            intensity: 80,
            decay: 6,
        };
        let (_, hist_report) = freeze_accident_recipe(&mut sim, "ACCIDENT_HIST").expect("freeze");
        assert!(hist_report.has_history_dependence);
        assert!(hist_report
            .non_reconstructible_reasons
            .iter()
            .any(|r| r.contains("Seismic")));
    }

    #[test]
    fn experiment_c_one_look_across_a_roll_beats_single_ref_on_holdout() {
        let m = evaluate_roll_clone_holdout();
        assert!(
            m.multi_ref_overall_delta < m.single_ref_overall_delta,
            "multi-ref roll look ({:.4}) should beat single-ref ({:.4}) on held-out Skin scene",
            m.multi_ref_overall_delta,
            m.single_ref_overall_delta
        );
        assert!(
            m.multi_ref_skin_delta < m.single_ref_skin_delta,
            "multi-ref skin delta ({:.4}) should beat single-ref ({:.4})",
            m.multi_ref_skin_delta,
            m.single_ref_skin_delta
        );
    }

    #[test]
    fn roll_clone_cube_serializer_roundtrips_through_strict_cube_parser() {
        let a = generate_scene_rgb(PhotoScene::Daylight, 96, 64);
        let b = generate_scene_rgb(PhotoScene::MixedLight, 96, 64);
        let bytes = synthesize_roll_clone_cube_from_rgb(
            "ROLL_CLONE",
            &[&a, &b],
            CloneRefinement {
                strength: 0.90,
                split_tone_weight: 0.50,
                highlight_rolloff: 0.25,
            },
        )
        .expect("serialize roll clone");
        let mut parsed = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let text = std::str::from_utf8(&bytes).expect("valid utf8 .cube");
        let info = gm1_lut::cube::parse_cube_into_33(text, &mut parsed)
            .expect("strict parse roll clone .cube");
        assert_eq!(info.size, 33);
    }
}
