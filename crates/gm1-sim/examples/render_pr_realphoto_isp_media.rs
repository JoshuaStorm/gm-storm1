//! Renders full-color real-photo hardware ISP benchmark PR media on tracked `tests/testImage.jpeg`:
//! - `docs/media/pr_realphoto_isp_benchmark.png` (4×2 sheet):
//!   Row 0: Original `testImage.jpeg` | Portra 400 (33³ ref) | Portra 400 (ModeA 10³ ISP) | 10× Amplified RGB Diff
//!   Row 1: Gold 200 (ModeA ISP) | CineStill 800T (ModeA ISP) | Bleach Bypass (ModeA ISP) | Cross-Process E-6 (ModeA ISP)
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_realphoto_isp_media`

use gm1_lut::film_stock::{apply_film_stock_lut33, DevProcess, FilmDevConfig, FilmStock};
use gm1_lut::pipeline::{apply_mode_b_rgb8, HybridIspLut};
use gm1_sim::calibration::{apply_hybrid_isp_rgb8, identity_lut_33};
use image::{imageops::FilterType, ImageBuffer, Rgb};

fn main() {
    let src_img = image::open("tests/testImage.jpeg")
        .expect("open tracked tests/testImage.jpeg")
        .resize_exact(360, 204, FilterType::Triangle)
        .to_rgb8();
    let tw = src_img.width() as usize;
    let th = src_img.height() as usize;
    let base = src_img.into_raw();

    let render = |stock: FilmStock, proc: DevProcess, use_isp: bool| -> Vec<u8> {
        let mut lut = identity_lut_33();
        let cfg = FilmDevConfig {
            stock,
            process: proc,
            ..FilmDevConfig::default()
        };
        apply_film_stock_lut33(cfg, &mut lut);
        let mut out = base.clone();
        if use_isp {
            let hybrid = HybridIspLut::solve_from_33(&lut);
            apply_hybrid_isp_rgb8(&hybrid, &mut out);
        } else {
            apply_mode_b_rgb8(&lut, &mut out);
        }
        out
    };

    let p_ref = render(FilmStock::Portra400, DevProcess::StandardC41, false);
    let p_isp = render(FilmStock::Portra400, DevProcess::StandardC41, true);
    let mut diff10x = vec![0u8; base.len()];
    for i in 0..base.len() {
        let d = (p_ref[i] as i32 - p_isp[i] as i32).abs() * 10;
        diff10x[i] = d.min(255) as u8;
    }

    let panels = [
        base.clone(),
        p_ref,
        p_isp,
        diff10x,
        render(FilmStock::Gold200, DevProcess::StandardC41, true),
        render(FilmStock::Cinestill800T, DevProcess::StandardC41, true),
        render(FilmStock::Portra400, DevProcess::BleachBypass, true),
        render(FilmStock::Portra400, DevProcess::CrossProcessE6, true),
    ];

    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_pixel(
        tw as u32 * 4 + gap * 3,
        th as u32 * 2 + gap,
        Rgb([16, 16, 20]),
    );
    for (idx, rgb) in panels.iter().enumerate() {
        let col = (idx % 4) as u32;
        let row = (idx / 4) as u32;
        let ox = col * (tw as u32 + gap);
        let oy = row * (th as u32 + gap);
        for y in 0..th {
            for x in 0..tw {
                let i = (y * tw + x) * 3;
                sheet.put_pixel(
                    ox + x as u32,
                    oy + y as u32,
                    Rgb([rgb[i], rgb[i + 1], rgb[i + 2]]),
                );
            }
        }
    }
    sheet
        .save("docs/media/pr_realphoto_isp_benchmark.png")
        .expect("save real-photo ISP sheet");
    println!("Saved docs/media/pr_realphoto_isp_benchmark.png");
}
