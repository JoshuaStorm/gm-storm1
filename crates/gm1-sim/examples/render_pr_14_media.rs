//! Renders PR review media for Extension 14 (Scene-Reactive Analog Synthesis):
//! - `docs/media/pr_14_reactive_stills.png` (Untreated | NEON FEVER | SEISMIC (mid-pan) | INFECTED LIGHT)
//! - `build/pr_14_frames/frame_00..09.png` (pan past neon sign -> stop & decay sequence for GIF)
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_14_media`

use gm1_lut::glitch_fx::reactive::{ReactiveConfig, ReactivePatch};
use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_ui_core::FixedName;
use image::{ImageBuffer, Rgb};

fn make_street(sign_x: usize) -> Vec<u8> {
    let mut buf = vec![14u8; 720 * 480 * 3];
    // Quiet dark night street gradient (deep indigo sky -> dark wet asphalt) + vivid neon sign
    for y in 0..480usize {
        for x in 0..720usize {
            let i = (y * 720 + x) * 3;
            buf[i] = 10 + (y / 48) as u8;
            buf[i + 1] = 14 + (y / 40) as u8;
            buf[i + 2] = 28 + ((480 - y) / 24) as u8;
        }
    }
    for y in 80..220usize {
        for x in sign_x..(sign_x + 180).min(720) {
            let i = (y * 720 + x) * 3;
            buf[i] = 250;
            buf[i + 1] = 32;
            buf[i + 2] = 220;
        }
    }
    // Secondary cyan neon accent strip below the main sign
    for y in 236..268usize {
        for x in (sign_x + 20)..(sign_x + 160).min(720) {
            let i = (y * 720 + x) * 3;
            buf[i] = 24;
            buf[i + 1] = 235;
            buf[i + 2] = 250;
        }
    }
    buf
}

fn select_color_lut(sim: &mut SimHarness) {
    let slot = sim.ui.active_slot_mut();
    slot.lut_name = FixedName::new("NEUTRAL");
    slot.params.opacity_pct = 0;
    sim.rebake_lut();
}

fn main() {
    let f0 = make_street(80);
    let f1 = make_street(240);

    let capture = |patch: ReactivePatch| -> Vec<u8> {
        let mut sim = SimHarness::new(f0.clone(), VirtualSdCard::with_default_luts());
        select_color_lut(&mut sim);
        sim.ui.ext_mut().reactive = ReactiveConfig {
            patch,
            intensity: 90,
            decay: 8,
        };
        sim.advance_scene_frame(f0.clone());
        sim.advance_scene_frame(f1.clone());
        sim.shot_counter = 33;
        assert!(sim.trigger_shutter_capture());
        sim.last_capture.as_ref().unwrap().rgb.clone()
    };

    let c0 = capture(ReactivePatch::Off);
    let c1 = capture(ReactivePatch::NeonFever);
    let c2 = capture(ReactivePatch::Seismic);
    let c3 = capture(ReactivePatch::InfectedLight);

    let pw = 360u32;
    let ph = 240u32;
    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(pw * 4 + gap * 3, ph, Rgb([16, 16, 20]));
    for (idx, rgb) in [&c0, &c1, &c2, &c3].iter().enumerate() {
        let ox = idx as u32 * (pw + gap);
        for y in 0..ph {
            for x in 0..pw {
                let i = ((y * 2) as usize * 720 + (x * 2) as usize) * 3;
                sheet.put_pixel(ox + x, y, Rgb([rgb[i], rgb[i + 1], rgb[i + 2]]));
            }
        }
    }
    sheet.save("docs/media/pr_14_reactive_stills.png").unwrap();

    // 10-frame pan-then-settle sequence for SEISMIC motion GIF
    let frames_dir = std::path::Path::new("build/pr_14_frames");
    std::fs::create_dir_all(frames_dir).unwrap();
    let mut sim = SimHarness::new(f0.clone(), VirtualSdCard::with_default_luts());
    select_color_lut(&mut sim);
    sim.ui.ext_mut().reactive = ReactiveConfig {
        patch: ReactivePatch::Seismic,
        intensity: 90,
        decay: 8,
    };
    let positions = [80, 140, 220, 320, 420, 420, 420, 420, 420, 420];
    for (idx, &sx) in positions.iter().enumerate() {
        sim.advance_scene_frame(make_street(sx));
        sim.shot_counter = idx as u32 + 1;
        assert!(sim.trigger_shutter_capture());
        let rgb = &sim.last_capture.as_ref().unwrap().rgb;
        let mut small: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(360, 240);
        for y in 0..240u32 {
            for x in 0..360u32 {
                let i = ((y * 2) as usize * 720 + (x * 2) as usize) * 3;
                small.put_pixel(x, y, Rgb([rgb[i], rgb[i + 1], rgb[i + 2]]));
            }
        }
        small
            .save(frames_dir.join(format!("frame_{idx:02}.png")))
            .unwrap();
    }
    println!("Saved docs/media/pr_14_reactive_stills.png and 10 SEISMIC pan/settle frames");
}
