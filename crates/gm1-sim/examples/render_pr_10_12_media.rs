//! Renders PR review media for Tasks 10–12:
//! - `docs/media/pr_10_12_film_lens_sweep.png` (Neutral | Portra 400 | Helios 58 f/1.7 | Portra 400 + Helios 58 f/1.7)
//! - `docs/media/pr_10_12_aspect_finder_vs_file.png` (1:1 Finder matte vs saved 1:1 primary with boundary marker)
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_10_12_media`

use gm1_lut::film_stock::FilmStock;
use gm1_lut::lens::{AspectRatio, LensProfile};
use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use gm1_ui_core::PhysicalButton;
use image::{ImageBuffer, Rgb};

fn select_standard_lut(sim: &mut SimHarness) {
    sim.press_button(PhysicalButton::DpadLeft);
    sim.rotate_dial(-1); // wraps from ACROS_MONO to STANDARD
    sim.press_button(PhysicalButton::Playback);
}

fn main() {
    let scene = generate_scene_rgb(PhotoScene::Daylight, 360, 240);

    let capture = |stock: FilmStock, lens: LensProfile, f10: u16| -> Vec<u8> {
        let mut sim = SimHarness::new_with_fullres_rgb(
            360,
            240,
            scene.clone(),
            VirtualSdCard::with_default_luts(),
        );
        select_standard_lut(&mut sim);
        sim.ui.ext_mut().film_stock = stock;
        sim.ui.ext_mut().lens_profile = lens;
        sim.ui.exposure.aperture_tenths = f10;
        sim.rebake_lut();
        sim.shot_counter = 7;
        assert!(sim.trigger_shutter_capture());
        sim.last_capture.as_ref().unwrap().rgb.clone()
    };

    let p0 = capture(FilmStock::Off, LensProfile::Off, 20);
    let p1 = capture(FilmStock::Portra400, LensProfile::Off, 20);
    let p2 = capture(FilmStock::Off, LensProfile::Helios58, 17);
    let p3 = capture(FilmStock::Portra400, LensProfile::Helios58, 17);

    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(360 * 4 + gap * 3, 240, Rgb([16, 16, 20]));
    for (idx, panel) in [&p0, &p1, &p2, &p3].iter().enumerate() {
        let ox = idx as u32 * (360 + gap);
        for y in 0..240u32 {
            for x in 0..360u32 {
                let i = (y as usize * 360 + x as usize) * 3;
                sheet.put_pixel(ox + x, y, Rgb([panel[i], panel[i + 1], panel[i + 2]]));
            }
        }
    }
    sheet
        .save("docs/media/pr_10_12_film_lens_sweep.png")
        .unwrap();

    // 1:1 Finder vs Saved Primary comparison
    let mut finder_scene = generate_scene_rgb(PhotoScene::Skin, 720, 480);
    for dy in 0..10 {
        for dx in 0..10 {
            let i = ((235 + dy) * 720 + (132 + dx)) * 3;
            finder_scene[i] = 250;
            finder_scene[i + 1] = 40;
            finder_scene[i + 2] = 220;
        }
    }
    let mut sim = SimHarness::new(finder_scene, VirtualSdCard::with_default_luts());
    select_standard_lut(&mut sim);
    sim.ui.ext_mut().aspect_ratio = Some(AspectRatio::Ratio1x1);
    sim.render_frame();
    let finder_rgb = sim.framebuffer().rgb.clone();
    assert!(sim.trigger_shutter_capture());
    let cap = sim.last_capture.as_ref().unwrap();
    assert_eq!((cap.width, cap.height), (480, 480));

    let mut pair: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(720 + 8 + 480, 480, Rgb([16, 16, 20]));
    for y in 0..480u32 {
        for x in 0..720u32 {
            let i = (y as usize * 720 + x as usize) * 3;
            pair.put_pixel(
                x,
                y,
                Rgb([finder_rgb[i], finder_rgb[i + 1], finder_rgb[i + 2]]),
            );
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
    pair.save("docs/media/pr_10_12_aspect_finder_vs_file.png")
        .unwrap();
    println!(
        "Saved docs/media/pr_10_12_film_lens_sweep.png and pr_10_12_aspect_finder_vs_file.png"
    );
}
