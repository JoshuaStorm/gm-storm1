//! Renders PR review media for Tasks 08–09:
//! - `docs/media/pr_08_09_extreme_stills.png` (Untreated | DEAD CHANNEL | BLACK HOLE | BLACK HOLE reordered)
//! - `build/pr_08_09_frames/frame_00..09.png` (10 unlocked motion frames from DEAD CHANNEL for GIF assembly)
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_08_09_media`

use gm1_lut::glitch_fx::CuratedPatch;
use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use image::{ImageBuffer, Rgb};

fn main() {
    let scene = generate_scene_rgb(PhotoScene::MixedLight, 360, 240);

    let capture_patch = |patch: Option<CuratedPatch>, reorder: bool, seed: u32| -> Vec<u8> {
        let mut sim = SimHarness::new_with_fullres_rgb(
            360,
            240,
            scene.clone(),
            VirtualSdCard::with_default_luts(),
        );
        if let Some(p) = patch {
            sim.ui.extreme_load_patch(p);
            if reorder {
                sim.ui.extreme_reorder_stages(0, 1);
            }
        }
        sim.shot_counter = seed;
        assert!(sim.trigger_shutter_capture());
        sim.last_capture.as_ref().unwrap().rgb.clone()
    };

    let clean = capture_patch(None, false, 10);
    let dead = capture_patch(Some(CuratedPatch::DeadChannel), false, 10);
    let bh = capture_patch(Some(CuratedPatch::BlackHole), false, 10);
    let bh_re = capture_patch(Some(CuratedPatch::BlackHole), true, 10);

    // 4-panel clean still comparison
    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(360 * 4 + gap * 3, 240, Rgb([16, 16, 20]));
    for (idx, panel) in [&clean, &dead, &bh, &bh_re].iter().enumerate() {
        let ox = idx as u32 * (360 + gap);
        for y in 0..240u32 {
            for x in 0..360u32 {
                let i = (y as usize * 360 + x as usize) * 3;
                sheet.put_pixel(ox + x, y, Rgb([panel[i], panel[i + 1], panel[i + 2]]));
            }
        }
    }
    sheet
        .save("docs/media/pr_08_09_extreme_stills.png")
        .unwrap();

    // 10 unlocked motion frames from DEAD CHANNEL
    let frames_dir = std::path::Path::new("build/pr_08_09_frames");
    std::fs::create_dir_all(frames_dir).unwrap();
    let mut sim =
        SimHarness::new_with_fullres_rgb(360, 240, scene, VirtualSdCard::with_default_luts());
    sim.ui.extreme_load_patch(CuratedPatch::DeadChannel);
    sim.shot_counter = 1;
    for idx in 0..10 {
        assert!(sim.trigger_shutter_capture());
        sim.last_capture
            .as_ref()
            .unwrap()
            .save_png(&frames_dir.join(format!("frame_{idx:02}.png")))
            .unwrap();
    }
    println!("Saved docs/media/pr_08_09_extreme_stills.png and 10 motion frames in build/pr_08_09_frames/");
}
