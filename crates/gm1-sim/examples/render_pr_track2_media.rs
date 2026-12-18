//! Renders full-color PR review media for Track 2 (Color Replication & Hardware ISP Baking):
//! - `docs/media/pr_track2_color_replication.png` (4×2 Macbeth 24 + Skin calibration atlas):
//!   Row 0: Neutral Macbeth 24 + Skin | Portra 400 (33³ ref) | Portra 400 (ModeA 10³ ISP, dE00=0.039) | Gold 200 (ModeA ISP, dE00=0.055)
//!   Row 1: CineStill 800T (ModeA ISP, dE00=0.052) | Velvia 50 (ModeA ISP, dE00=0.141) | Bleach Bypass (ModeA ISP, dE00=0.095) | Cross-Process E-6 (ModeA ISP, dE00=0.085)
//!
//! Usage: `cargo run -p gm1-sim --release --example render_pr_track2_media`

use gm1_lut::film_stock::{apply_film_stock_lut33, DevProcess, FilmDevConfig, FilmStock};
use gm1_lut::pipeline::{apply_mode_b_rgb8, HybridIspLut};
use gm1_lut::WORKING_LUT_ENTRIES;
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use image::{ImageBuffer, Rgb};

const MACBETH_24: [[u8; 3]; 24] = [
    [115, 82, 68],
    [194, 150, 130],
    [98, 122, 157],
    [87, 108, 67],
    [133, 128, 177],
    [103, 189, 170],
    [214, 126, 44],
    [80, 91, 166],
    [193, 90, 99],
    [94, 60, 108],
    [157, 188, 64],
    [224, 163, 46],
    [56, 61, 150],
    [70, 148, 73],
    [175, 54, 60],
    [231, 199, 31],
    [187, 86, 149],
    [8, 133, 161],
    [243, 243, 242],
    [200, 200, 200],
    [160, 160, 160],
    [122, 122, 121],
    [85, 85, 85],
    [52, 52, 52],
];

fn make_calibration_tile(w: usize, h: usize) -> Vec<u8> {
    // Top half: full-color Skin portrait scene; bottom half: 6x4 Macbeth 24 ColorChecker chart
    let mut rgb = generate_scene_rgb(PhotoScene::Skin, w, h);
    let chart_y0 = h / 2;
    let chart_h = h - chart_y0;
    for y in 0..chart_h {
        let row = (y * 4 / chart_h).min(3);
        for x in 0..w {
            let col = (x * 6 / w).min(5);
            let patch = MACBETH_24[row * 6 + col];
            let i = ((chart_y0 + y) * w + x) * 3;
            rgb[i..i + 3].copy_from_slice(&patch);
        }
    }
    rgb
}

fn identity_lut_33() -> Vec<[u16; 3]> {
    let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    let mut idx = 0usize;
    for b in 0..33u16 {
        for g in 0..33u16 {
            for r in 0..33u16 {
                lut[idx] = [
                    ((r as u32 * 4095 + 16) / 32) as u16,
                    ((g as u32 * 4095 + 16) / 32) as u16,
                    ((b as u32 * 4095 + 16) / 32) as u16,
                ];
                idx += 1;
            }
        }
    }
    lut
}

fn apply_hybrid_isp_rgb8(hybrid: &HybridIspLut, rgb: &mut [u8]) {
    for px in rgb.as_chunks_mut::<3>().0 {
        let q_in = [
            ((px[0] as u32 * 4095 + 127) / 255) as u16,
            ((px[1] as u32 * 4095 + 127) / 255) as u16,
            ((px[2] as u32 * 4095 + 127) / 255) as u16,
        ];
        let q_out = hybrid.eval_q12(q_in);
        px[0] = ((q_out[0] as u32 * 255 + 2047) / 4095).min(255) as u8;
        px[1] = ((q_out[1] as u32 * 255 + 2047) / 4095).min(255) as u8;
        px[2] = ((q_out[2] as u32 * 255 + 2047) / 4095).min(255) as u8;
    }
}

fn main() {
    let tw = 300usize;
    let th = 220usize;
    let base = make_calibration_tile(tw, th);

    let render_stock = |stock: FilmStock, proc: DevProcess, use_isp: bool| -> Vec<u8> {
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

    let panels = [
        base.clone(),
        render_stock(FilmStock::Portra400, DevProcess::StandardC41, false),
        render_stock(FilmStock::Portra400, DevProcess::StandardC41, true),
        render_stock(FilmStock::Gold200, DevProcess::StandardC41, true),
        render_stock(FilmStock::Cinestill800T, DevProcess::StandardC41, true),
        render_stock(FilmStock::Velvia50, DevProcess::StandardC41, true),
        render_stock(FilmStock::Portra400, DevProcess::BleachBypass, true),
        render_stock(FilmStock::Portra400, DevProcess::CrossProcessE6, true),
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
        .save("docs/media/pr_track2_color_replication.png")
        .expect("save atlas");
    println!("Saved docs/media/pr_track2_color_replication.png");
}
