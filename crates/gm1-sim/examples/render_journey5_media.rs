//! Renders PR review media for Task 01 / Journey 5 directly from the real simulator
//! dial sequence and `save_shot` disk export path.
//!
//! Usage: `cargo run -p gm1-sim --release --example render_journey5_media`

use gm1_lut::GrainStrength;
use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use gm1_ui_core::PhysicalButton;
use image::{ImageBuffer, Rgb};
use std::path::PathBuf;

fn main() {
    let scene = generate_scene_rgb(PhotoScene::Skin, 720, 480);
    let mut sim = SimHarness::new(scene, VirtualSdCard::with_default_luts());
    let tmp = std::env::temp_dir().join(format!("gm1_j5_media_{}", std::process::id()));

    // 1. Grain-off control shot
    sim.shot_counter = 42;
    let saved_off = sim.save_shot(&tmp, 1).expect("save Off");
    let img_off = image::open(saved_off.directory.join("primary.png"))
        .unwrap()
        .to_rgb8();

    // 2. Drive the real dial sequence: Off -> Trace -> Fine -> Weak -> Strong
    sim.press_button(PhysicalButton::DpadLeft);
    sim.tap(620, 50); // FX & HUD tab
    sim.rotate_dial(2); // OrganicHalide (defaults to Weak)
    sim.press_button(PhysicalButton::DpadDown); // GrainStrength
    sim.rotate_dial(-3); // Weak -> Fine -> Trace -> Off
    assert_eq!(
        sim.view_model().lut_params.grain_strength,
        GrainStrength::Off
    );

    sim.rotate_dial(1); // Trace
    assert_eq!(
        sim.view_model().lut_params.grain_strength,
        GrainStrength::Trace
    );
    sim.shot_counter = 42;
    let saved_trace = sim.save_shot(&tmp, 2).expect("save Trace");
    let img_trace = image::open(saved_trace.directory.join("primary.png"))
        .unwrap()
        .to_rgb8();

    sim.rotate_dial(1); // Fine
    assert_eq!(
        sim.view_model().lut_params.grain_strength,
        GrainStrength::Fine
    );
    let ui_path = PathBuf::from("docs/media/pr_01_03_grain_dial_ui.png");
    sim.framebuffer()
        .save_png(&ui_path)
        .expect("save UI screenshot");

    sim.shot_counter = 42;
    let saved_fine = sim.save_shot(&tmp, 3).expect("save Fine");
    let img_fine = image::open(saved_fine.directory.join("primary.png"))
        .unwrap()
        .to_rgb8();

    sim.rotate_dial(2); // Fine -> Weak -> Strong
    assert_eq!(
        sim.view_model().lut_params.grain_strength,
        GrainStrength::Strong
    );
    sim.shot_counter = 42;
    let saved_strong = sim.save_shot(&tmp, 4).expect("save Strong");
    let img_strong = image::open(saved_strong.directory.join("primary.png"))
        .unwrap()
        .to_rgb8();

    // Compose 4 matched 100% crops (240x240 from x=240..480, y=120..360) side by side with 8px dividers.
    let cw = 240u32;
    let ch = 240u32;
    let gap = 8u32;
    let total_w = cw * 4 + gap * 3;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(total_w, ch, Rgb([20, 20, 24]));

    let panels = [&img_off, &img_trace, &img_fine, &img_strong];
    for (idx, panel) in panels.iter().enumerate() {
        let ox = idx as u32 * (cw + gap);
        for y in 0..ch {
            for x in 0..cw {
                let px = *panel.get_pixel(240 + x, 120 + y);
                sheet.put_pixel(ox + x, y, px);
            }
        }
    }

    let crop_path = PathBuf::from("docs/media/pr_01_03_grain_dial_crops.png");
    sheet.save(&crop_path).expect("save crop sheet");
    println!("Saved {} and {}", crop_path.display(), ui_path.display());
    let _ = std::fs::remove_dir_all(&tmp);
}
