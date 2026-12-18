//! Renders PR review media for Extension 13 (Virtual Darkroom):
//! - `docs/media/pr_13_virtual_darkroom.png`
//!   Row 0: Box-speed Portra 400 | -2 EV + 2-stop Push | Bleach Bypass | Cross-Process E-6
//!   Row 1: Matched 100% crops of each variant (same Silk Fine grain setting & seed 21)
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_13_media`

use gm1_lut::film_stock::{DevProcess, FilmStock, PrintResponse};
use gm1_lut::grain_textures::GrainTexture;
use gm1_lut::GrainStrength;
use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use gm1_ui_core::FixedName;
use image::{ImageBuffer, Rgb};

fn main() {
    let scene = generate_scene_rgb(PhotoScene::Skin, 720, 480);

    let capture = |ev: i8, push: i8, proc: DevProcess, print: PrintResponse| -> Vec<u8> {
        let mut sim = SimHarness::new(scene.clone(), VirtualSdCard::with_default_luts());
        // Bypass default B&W C1 LUT so Portra 400 + chemical processes render in full color
        let slot = sim.ui.active_slot_mut();
        slot.lut_name = FixedName::new("NEUTRAL");
        slot.params.opacity_pct = 0;

        sim.ui.exposure.ev_thirds = ev;
        sim.ui.ext_mut().film_stock = FilmStock::Portra400;
        sim.ui.ext_mut().film_push_pull = push;
        sim.ui.ext_mut().dev_process = proc;
        sim.ui.ext_mut().print_response = print;
        sim.ui.ext_mut().grain_texture = GrainTexture::Silk;
        sim.ui.ext_mut().grain_texture_strength = GrainStrength::Fine;
        sim.rebake_lut();
        sim.shot_counter = 21;
        assert!(sim.trigger_shutter_capture());
        sim.last_capture.as_ref().unwrap().rgb.clone()
    };

    let p_box = capture(0, 0, DevProcess::StandardC41, PrintResponse::ScanNeutral);
    let p_push = capture(-6, 2, DevProcess::HighTempPush, PrintResponse::OpticalFiber);
    let p_bleach = capture(0, 0, DevProcess::BleachBypass, PrintResponse::OpticalGlossy);
    let p_cross = capture(0, 0, DevProcess::CrossProcessE6, PrintResponse::ScanNeutral);

    let pw = 360u32;
    let ph = 240u32;
    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(pw * 4 + gap * 3, ph * 2 + gap, Rgb([16, 16, 20]));
    for (col, rgb) in [&p_box, &p_push, &p_bleach, &p_cross].iter().enumerate() {
        let ox = col as u32 * (pw + gap);
        for y in 0..ph {
            for x in 0..pw {
                let i = ((y * 2) as usize * 720 + (x * 2) as usize) * 3;
                sheet.put_pixel(ox + x, y, Rgb([rgb[i], rgb[i + 1], rgb[i + 2]]));
                let ci = ((120 + y) as usize * 720 + (180 + x) as usize) * 3;
                sheet.put_pixel(
                    ox + x,
                    ph + gap + y,
                    Rgb([rgb[ci], rgb[ci + 1], rgb[ci + 2]]),
                );
            }
        }
    }
    sheet.save("docs/media/pr_13_virtual_darkroom.png").unwrap();
    println!("Saved docs/media/pr_13_virtual_darkroom.png");
}
