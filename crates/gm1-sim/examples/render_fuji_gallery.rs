//! Renders a full-color 4×4 gallery across the EXIF-stripped Fujifilm X-T30 III sample photos
//! in `docs/media/fuji_samples/`:
//! - `docs/media/pr_fuji_real_photo_gallery.png`
//!   Rows: Shiba (Classic Chrome) | Chicago Riverwalk (Nostalgic Neg) | Powerlines (Classic Neg) | NYC Mural (Classic Neg)
//!   Cols: Fuji OOC | GM-STORM1 Portra 400 (ModeA 10³ ISP) | GM-STORM1 Cross-Process E-6 (ModeA ISP) | 10× Amplified 33³ vs ModeA ISP Diff
//!
//! Usage: `cargo run -p gm1-sim --release --example render_fuji_gallery`

use gm1_lut::film_stock::{apply_film_stock_lut33, DevProcess, FilmDevConfig, FilmStock};
use gm1_lut::pipeline::{apply_mode_b_rgb8, HybridIspLut};
use gm1_sim::calibration::{apply_hybrid_isp_rgb8, identity_lut_33};
use image::{imageops::FilterType, ImageBuffer, Rgb};

fn main() {
    let sources = [
        "docs/media/fuji_samples/fuji_shiba_classic_chrome_off.jpg",
        "docs/media/fuji_samples/fuji_riverwalk_nostalgic_weak.jpg",
        "docs/media/fuji_samples/fuji_powerlines_classic_neg_strong.jpg",
        "docs/media/fuji_samples/fuji_mural_classic_neg_strong.jpg",
    ];

    let mut lut_portra = identity_lut_33();
    apply_film_stock_lut33(
        FilmDevConfig {
            stock: FilmStock::Portra400,
            process: DevProcess::StandardC41,
            ..FilmDevConfig::default()
        },
        &mut lut_portra,
    );
    let isp_portra = HybridIspLut::solve_from_33(&lut_portra);

    let mut lut_cross = identity_lut_33();
    apply_film_stock_lut33(
        FilmDevConfig {
            stock: FilmStock::Portra400,
            process: DevProcess::CrossProcessE6,
            ..FilmDevConfig::default()
        },
        &mut lut_cross,
    );
    let isp_cross = HybridIspLut::solve_from_33(&lut_cross);

    let tw = 320u32;
    let th = 220u32;
    let gap = 6u32;
    let mut sheet: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_pixel(
        tw * 4 + gap * 3,
        th * sources.len() as u32 + gap * (sources.len() as u32 - 1),
        Rgb([16, 16, 20]),
    );

    for (row_idx, path) in sources.iter().enumerate() {
        let img = image::open(path)
            .unwrap_or_else(|e| panic!("failed to open {path}: {e}"))
            .resize_to_fill(tw, th, FilterType::Triangle)
            .to_rgb8();
        let base = img.into_raw();

        let mut portra_ref = base.clone();
        apply_mode_b_rgb8(&lut_portra, &mut portra_ref);

        let mut portra_isp = base.clone();
        apply_hybrid_isp_rgb8(&isp_portra, &mut portra_isp);

        let mut cross_isp = base.clone();
        apply_hybrid_isp_rgb8(&isp_cross, &mut cross_isp);

        let mut diff10x = vec![0u8; base.len()];
        for i in 0..base.len() {
            diff10x[i] = ((portra_ref[i] as i32 - portra_isp[i] as i32).abs() * 10).min(255) as u8;
        }

        let cols = [&base, &portra_isp, &cross_isp, &diff10x];
        let oy = row_idx as u32 * (th + gap);
        for (col_idx, rgb) in cols.iter().enumerate() {
            let ox = col_idx as u32 * (tw + gap);
            for y in 0..th {
                for x in 0..tw {
                    let i = (y as usize * tw as usize + x as usize) * 3;
                    sheet.put_pixel(ox + x, oy + y, Rgb([rgb[i], rgb[i + 1], rgb[i + 2]]));
                }
            }
        }
    }

    sheet
        .save("docs/media/pr_fuji_real_photo_gallery.png")
        .expect("save fuji gallery");
    println!("Saved docs/media/pr_fuji_real_photo_gallery.png");
}
