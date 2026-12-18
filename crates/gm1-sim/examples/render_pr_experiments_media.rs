//! Renders full-color PR review media for the post-integration experiments:
//! - `docs/media/pr_experiments_summary.png`
//!   Left pair: Preview Loupe (upscaled 720×480) vs 1:1 Print Proof (1440×960 capture resolution)
//!   Right pair: Frozen DEAD CHANNEL Accident (original) vs Clean-Card Reboot Replay (bit-exact)
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_experiments_media`

use gm1_lut::glitch_fx::{CuratedPatch, ExtremeRack};
use gm1_lut::grain_textures::GrainTexture;
use gm1_lut::GrainStrength;
use gm1_sim::experiments::{
    evaluate_roll_clone_holdout, freeze_accident_recipe, render_print_proof_crop,
};
use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use gm1_ui_core::FixedName;
use image::{ImageBuffer, Rgb};

fn main() {
    // Experiment A: 1:1 Print Proof vs upscaled Preview Loupe on full-color 1440x960 Skin + Silk Fine
    let full_w = 1440usize;
    let full_h = 960usize;
    let skin = generate_scene_rgb(PhotoScene::Skin, full_w, full_h);
    let mut sim_a =
        SimHarness::new_with_fullres_rgb(full_w, full_h, skin, VirtualSdCard::with_default_luts());
    sim_a.ui.active_slot_mut().lut_name = FixedName::new("NEUTRAL");
    sim_a.ui.active_slot_mut().params.opacity_pct = 0;
    sim_a.ui.ext_mut().grain_texture = GrainTexture::Silk;
    sim_a.ui.ext_mut().grain_texture_strength = GrainStrength::Fine;
    sim_a.rebake_lut();
    sim_a.shot_counter = 11;
    let proof = render_print_proof_crop(&mut sim_a, 0.5, 0.5, 320, 240).expect("proof");

    // Experiment B: Frozen DEAD CHANNEL accident vs clean-card reboot replay
    let low = generate_scene_rgb(PhotoScene::MixedLight, 320, 240);
    let mut sim_b =
        SimHarness::new_with_fullres_rgb(320, 240, low.clone(), VirtualSdCard::with_default_luts());
    sim_b.ui.active_slot_mut().lut_name = FixedName::new("PORTRA_400");
    sim_b.ui.active_slot_mut().params.opacity_pct = 0;
    sim_b.rebake_lut();
    let mut rack = ExtremeRack::default();
    rack.load_patch(CuratedPatch::DeadChannel);
    rack.seed_locked = false;
    sim_b.ui.ext_mut().set_extreme_rack(&rack);
    sim_b.shot_counter = 17;
    let (frozen, report) = freeze_accident_recipe(&mut sim_b, "ACCIDENT_01").expect("freeze");
    assert!(sim_b.trigger_shutter_capture());
    let orig_rgb = sim_b.last_capture.as_ref().unwrap().rgb.clone();

    let mut fresh_sd = VirtualSdCard::with_default_luts();
    frozen.install_onto_sd(&mut fresh_sd).expect("install");
    let mut fresh = SimHarness::new_with_fullres_rgb(320, 240, low, fresh_sd);
    frozen.apply_to_harness(&mut fresh).expect("apply");
    fresh.shot_counter = 999;
    assert!(fresh.trigger_shutter_capture());
    let replay_rgb = fresh.last_capture.as_ref().unwrap().rgb.clone();
    assert_eq!(orig_rgb, replay_rgb);

    // Experiment C: One look across a roll holdout evaluation
    let holdout = evaluate_roll_clone_holdout();

    // Compose 4-panel horizontal sheet (320x240 each)
    let pw = 320u32;
    let ph = 240u32;
    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(pw * 4 + gap * 3, ph, Rgb([16, 16, 20]));
    let panels = [
        &proof.preview_loupe_rgb,
        &proof.capture_proof_rgb,
        &orig_rgb,
        &replay_rgb,
    ];
    for (idx, rgb) in panels.iter().enumerate() {
        let ox = idx as u32 * (pw + gap);
        for y in 0..ph {
            for x in 0..pw {
                let i = (y as usize * pw as usize + x as usize) * 3;
                sheet.put_pixel(ox + x, y, Rgb([rgb[i], rgb[i + 1], rgb[i + 2]]));
            }
        }
    }
    sheet
        .save("docs/media/pr_experiments_summary.png")
        .expect("save sheet");
    println!(
        "Saved docs/media/pr_experiments_summary.png | accident seed=0x{:04x} history={} | holdout single={:.4} multi={:.4} (skin {:.4}->{:.4}, neutral {:.4}->{:.4}, hi {:.4}->{:.4})",
        report.locked_seed,
        report.has_history_dependence,
        holdout.single_ref_overall_delta,
        holdout.multi_ref_overall_delta,
        holdout.single_ref_skin_delta,
        holdout.multi_ref_skin_delta,
        holdout.single_ref_neutral_delta,
        holdout.multi_ref_neutral_delta,
        holdout.single_ref_highlight_delta,
        holdout.multi_ref_highlight_delta,
    );
}
