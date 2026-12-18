//! Renders full-color PR review media for Track 1 (Studio Page 19 "FILM + OPTICS + FX"):
//! - `docs/media/pr_track1_studio_page19.png`
//!   Left: Live 720×480 Studio Page 19 UI with Portra 400 + +2 EV Push + Bleach Bypass + Helios 58 + 1:1 crop
//!   Right: Resulting clean 480×480 square shutter capture from the exact same controls
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_track1_media`

use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use gm1_ui_core::{ActiveScreen, FixedName, PhysicalButton};
use image::{ImageBuffer, Rgb};

fn main() {
    let scene = generate_scene_rgb(PhotoScene::Skin, 720, 480);
    let mut sim = SimHarness::new(scene, VirtualSdCard::with_default_luts());
    sim.ui.active_slot_mut().lut_name = FixedName::new("NEUTRAL");
    sim.ui.active_slot_mut().params.opacity_pct = 0;
    sim.rebake_lut();

    sim.ui.active_screen = ActiveScreen::Studio;
    sim.ui.studio_cursor = 180;
    sim.rotate_dial(1); // Portra 400
    sim.press_button(PhysicalButton::DpadDown);
    sim.rotate_dial(1); // +1 EV push
    sim.press_button(PhysicalButton::DpadDown);
    sim.rotate_dial(2); // Cross-Process E-6
    sim.press_button(PhysicalButton::DpadDown);
    sim.rotate_dial(1); // Optical Fiber
    sim.press_button(PhysicalButton::DpadDown);
    sim.rotate_dial(2); // Helios 58
    sim.press_button(PhysicalButton::DpadDown);
    sim.rotate_dial(3); // 1:1 Aspect Crop
    sim.ui.studio_cursor = 180;
    sim.render_frame();
    let ui_rgb = sim.framebuffer().rgb.clone();

    sim.shot_counter = 19;
    assert!(sim.trigger_shutter_capture());
    let cap = sim.last_capture.as_ref().unwrap();
    assert_eq!((cap.width, cap.height), (480, 480));

    let mut pair: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(720 + 8 + 480, 480, Rgb([16, 16, 20]));
    for y in 0..480u32 {
        for x in 0..720u32 {
            let i = (y as usize * 720 + x as usize) * 3;
            pair.put_pixel(x, y, Rgb([ui_rgb[i], ui_rgb[i + 1], ui_rgb[i + 2]]));
        }
        for x in 0..480u32 {
            let i = (y as usize * 480 + x as usize) * 3;
            pair.put_pixel(
                728 + x,
                y,
                Rgb([cap.rgb[i], cap.rgb[i + 1], cap.rgb[i + 2]]),
            );
        }
    }
    pair.save("docs/media/pr_track1_studio_page19.png")
        .expect("save media");
    println!("Saved docs/media/pr_track1_studio_page19.png");
}
