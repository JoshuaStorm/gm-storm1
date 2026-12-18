//! Renders PR review media & calibration metrics for Tasks 05–07:
//! - `docs/media/pr_05_07_studio_controls.png`
//! - `docs/media/pr_05_07_portrait_milestone.png`
//! - `docs/media/pr_05_07_calibration_grid.png`
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_05_07_media`

use gm1_lut::diffusion::{apply_diffusion_rgb8, DiffusionGrade, DiffusionProfile};
use gm1_lut::grain_textures::{apply_grain_texture_rgb8, GrainTexture, GrainTextureConfig};
use gm1_lut::GrainStrength;
use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use gm1_ui_core::{ActiveScreen, PhysicalButton};
use image::{ImageBuffer, Rgb};
use std::path::PathBuf;

fn main() {
    let portrait = generate_scene_rgb(PhotoScene::Skin, 720, 480);

    // 1. Capture 4 milestone variants through the real simulator shutter path (seed 42).
    let capture_variant = |tex_steps: i8, diff_steps: i8| -> (Vec<u8>, Option<SimHarness>) {
        let mut sim = SimHarness::new(portrait.clone(), VirtualSdCard::with_default_luts());
        sim.ui.active_screen = ActiveScreen::Studio;
        sim.ui.studio_cursor = 176; // Grain tex (Silk)
        sim.press_button(PhysicalButton::DpadDown); // 177: Tex str
        if tex_steps != 0 {
            sim.rotate_dial(tex_steps);
        }
        sim.press_button(PhysicalButton::DpadDown); // 178: Diffusion (AmberEdge)
        sim.press_button(PhysicalButton::DpadDown); // 179: Diff grade
        if diff_steps != 0 {
            sim.rotate_dial(diff_steps);
        }
        let ui_keep = if tex_steps == 2 && diff_steps == 1 {
            sim.render_frame();
            let ui_path = PathBuf::from("docs/media/pr_05_07_studio_controls.png");
            sim.framebuffer().save_png(&ui_path).unwrap();
            Some(())
        } else {
            None
        };
        sim.press_button(PhysicalButton::Playback);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        let rgb = sim.last_capture.as_ref().unwrap().rgb.clone();
        (rgb, ui_keep.map(|_| sim))
    };

    let (rgb_clean, _) = capture_variant(0, 0);
    let (rgb_silk, _) = capture_variant(2, 0); // Fine
    let (rgb_amber, _) = capture_variant(0, 1); // 1/16
    let (rgb_both, _) = capture_variant(2, 1); // Silk Fine + Amber Edge 1/16

    // Compose 4-column x 2-row sheet: Row 0 = 360x240 scaled full frame, Row 1 = 360x240 100% crop.
    let pw = 360u32;
    let ph = 240u32;
    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(pw * 4 + gap * 3, ph * 2 + gap, Rgb([18, 18, 22]));
    let variants = [&rgb_clean, &rgb_silk, &rgb_amber, &rgb_both];
    for (col, rgb) in variants.iter().enumerate() {
        let ox = col as u32 * (pw + gap);
        // Top row: 2x box downscale of 720x480 -> 360x240
        for y in 0..ph {
            for x in 0..pw {
                let sx = (x * 2) as usize;
                let sy = (y * 2) as usize;
                let idx = (sy * 720 + sx) * 3;
                sheet.put_pixel(ox + x, y, Rgb([rgb[idx], rgb[idx + 1], rgb[idx + 2]]));
            }
        }
        // Bottom row: 100% crop from x=180..540, y=120..360
        for y in 0..ph {
            for x in 0..pw {
                let sx = 180 + x as usize;
                let sy = 120 + y as usize;
                let idx = (sy * 720 + sx) * 3;
                sheet.put_pixel(
                    ox + x,
                    ph + gap + y,
                    Rgb([rgb[idx], rgb[idx + 1], rgb[idx + 2]]),
                );
            }
        }
    }
    sheet
        .save("docs/media/pr_05_07_portrait_milestone.png")
        .unwrap();

    // 2. Calibration metrics & grid for all 8 grain textures (Fine) + all 10 diffusion profiles (1/8).
    let gw = 160usize;
    let gh = 120usize;
    let ramp: Vec<u8> = (0..gh)
        .flat_map(|_| {
            (0..gw).flat_map(|x| {
                let v = ((x * 255) / (gw - 1)) as u8;
                [v, v, v]
            })
        })
        .collect();

    println!("=== Grain Texture Calibration (Fine, 160x120 neutral ramp) ===");
    println!("Texture     | ShadowL | MidL    | HighL   | ChromaStd");
    let mut grain_tiles = Vec::new();
    for tex in GrainTexture::ALL {
        let mut buf = ramp.clone();
        apply_grain_texture_rgb8(
            &mut buf,
            gw,
            gh,
            GrainTextureConfig {
                texture: tex,
                strength: GrainStrength::Fine,
                seed: 42,
                ..GrainTextureConfig::default()
            },
        );
        let (mut s_sum, mut m_sum, mut h_sum, mut c_sum) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let (mut s_n, mut m_n, mut h_n, mut c_n) = (0u64, 0u64, 0u64, 0u64);
        for i in 0..(gw * gh) {
            let r0 = ramp[i * 3] as f64;
            let r1 = buf[i * 3] as f64;
            let g1 = buf[i * 3 + 1] as f64;
            let b1 = buf[i * 3 + 2] as f64;
            let l1 = 0.299 * r1 + 0.587 * g1 + 0.114 * b1;
            let dl = (l1 - r0).powi(2);
            if r0 < 64.0 {
                s_sum += dl;
                s_n += 1;
            } else if r0 < 192.0 {
                m_sum += dl;
                m_n += 1;
            } else {
                h_sum += dl;
                h_n += 1;
            }
            let dc = ((r1 - g1).powi(2) + (b1 - g1).powi(2)) * 0.5;
            c_sum += dc;
            c_n += 1;
        }
        println!(
            "{:<11} | {:7.2} | {:7.2} | {:7.2} | {:9.2}",
            tex.label(),
            (s_sum / s_n.max(1) as f64).sqrt(),
            (m_sum / m_n.max(1) as f64).sqrt(),
            (h_sum / h_n.max(1) as f64).sqrt(),
            (c_sum / c_n.max(1) as f64).sqrt()
        );
        grain_tiles.push(buf);
    }

    // Point-light scatter scene for all 10 diffusion profiles at Grade 1/8
    let mut point_scene = vec![14u8; gw * gh * 3];
    let cx = gw / 2;
    let cy = gh / 2;
    for y in (cy - 4)..=(cy + 4) {
        for x in (cx - 4)..=(cx + 4) {
            let idx = (y * gw + x) * 3;
            point_scene[idx] = 255;
            point_scene[idx + 1] = 250;
            point_scene[idx + 2] = 240;
        }
    }
    println!("\n=== Diffusion Profile Calibration (Grade 1/8, 160x120 point light) ===");
    println!("Profile     | OuterEnergy | CentroidDx | MeanRadius");
    let mut diff_tiles = Vec::new();
    for prof in DiffusionProfile::ALL {
        let mut buf = point_scene.clone();
        apply_diffusion_rgb8(&mut buf, gw, gh, prof, DiffusionGrade::Grade1_8);
        let (mut energy, mut wx, mut wr) = (0.0f64, 0.0f64, 0.0f64);
        for y in 0..gh {
            for x in 0..gw {
                let dx = x as f64 - cx as f64;
                let dy = y as f64 - cy as f64;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > 6.5 {
                    let idx = (y * gw + x) * 3;
                    let de = ((buf[idx] as f64 - point_scene[idx] as f64).max(0.0)
                        + (buf[idx + 1] as f64 - point_scene[idx + 1] as f64).max(0.0)
                        + (buf[idx + 2] as f64 - point_scene[idx + 2] as f64).max(0.0))
                        / 3.0;
                    energy += de;
                    wx += de * dx;
                    wr += de * dist;
                }
            }
        }
        let cdx = if energy > 0.0 { wx / energy } else { 0.0 };
        let mrad = if energy > 0.0 { wr / energy } else { 0.0 };
        println!(
            "{:<11} | {:11.1} | {:+10.2} | {:10.2}",
            prof.label(),
            energy,
            cdx,
            mrad
        );
        diff_tiles.push(buf);
    }

    // Compose 10-column x 2-row calibration grid (Row 0: 8 grain textures; Row 1: 10 diffusion profiles)
    let cols = 10u32;
    let tw = gw as u32;
    let th = gh as u32;
    let g = 4u32;
    let mut cal: ImageBuffer<Rgb<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(cols * tw + (cols - 1) * g, th * 2 + g, Rgb([16, 16, 20]));
    for (i, tile) in grain_tiles.iter().enumerate() {
        let ox = i as u32 * (tw + g);
        for y in 0..th {
            for x in 0..tw {
                let idx = (y as usize * gw + x as usize) * 3;
                cal.put_pixel(ox + x, y, Rgb([tile[idx], tile[idx + 1], tile[idx + 2]]));
            }
        }
    }
    for (i, tile) in diff_tiles.iter().enumerate() {
        let ox = i as u32 * (tw + g);
        for y in 0..th {
            for x in 0..tw {
                let idx = (y as usize * gw + x as usize) * 3;
                cal.put_pixel(
                    ox + x,
                    th + g + y,
                    Rgb([tile[idx], tile[idx + 1], tile[idx + 2]]),
                );
            }
        }
    }
    cal.save("docs/media/pr_05_07_calibration_grid.png")
        .unwrap();
    println!("\nSaved docs/media/pr_05_07_*.png");
}
