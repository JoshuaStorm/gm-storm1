//! Renders a full-color 4x2 1:1 (100%) crop film-grain comparison sheet comparing
//! real Fujifilm X-T30 III OOC grain (`Off`, `Weak+Small`, `Strong+Small`) against
//! GM-STORM1's top-matching core `GrainAlgorithm`s and physical `GrainTexture`s.
//!
//! Run with:
//! `cargo run -p gm1-sim --release --example render_grain_bench_media`

use gm1_lut::grain::{apply_grain_rgb8, GrainAlgorithm, GrainConfig, GrainSize, GrainStrength};
use gm1_lut::grain_textures::{apply_grain_texture_rgb8, GrainTexture, GrainTextureConfig};
use image::{Rgb, RgbImage};
use std::path::Path;

const TILE: u32 = 256;
const HDR: u32 = 24;
const COLS: u32 = 4;
const ROWS: u32 = 2;

fn draw_char(img: &mut RgbImage, x0: u32, y0: u32, ch: char, color: Rgb<u8>) {
    let glyph: [u8; 7] = match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x11, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        _ => [0; 7],
    };
    for (row, bits) in glyph.iter().enumerate() {
        for col in 0..5u32 {
            if (bits >> (4 - col)) & 1 != 0 {
                let px = x0 + col;
                let py = y0 + row as u32;
                if px < img.width() && py < img.height() {
                    img.put_pixel(px, py, color);
                }
            }
        }
    }
}

fn draw_label(img: &mut RgbImage, x0: u32, y0: u32, text: &str, color: Rgb<u8>) {
    for (i, ch) in text.chars().enumerate() {
        draw_char(img, x0 + (i as u32) * 6, y0, ch.to_ascii_uppercase(), color);
    }
}

fn crop_center_256(path: &Path, x_off: u32, y_off: u32) -> Vec<u8> {
    let img = image::open(path)
        .unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
        .to_rgb8();
    let (w, h) = img.dimensions();
    let cx = x_off.min(w.saturating_sub(TILE));
    let cy = y_off.min(h.saturating_sub(TILE));
    let mut buf = vec![0u8; (TILE * TILE * 3) as usize];
    for y in 0..TILE {
        for x in 0..TILE {
            let p = img.get_pixel(cx + x, cy + y).0;
            let idx = ((y * TILE + x) * 3) as usize;
            buf[idx..idx + 3].copy_from_slice(&p);
        }
    }
    buf
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let samples = root.join("docs/media/fuji_samples");

    // 1:1 (100%) pixel crops from tracked EXIF-stripped Fuji X-T30 III samples.
    let base_off = crop_center_256(&samples.join("fuji_shiba_classic_chrome_off.jpg"), 420, 260);
    let fuji_weak = crop_center_256(&samples.join("fuji_riverwalk_nostalgic_weak.jpg"), 380, 240);
    let fuji_strong = crop_center_256(&samples.join("fuji_mural_classic_neg_strong.jpg"), 460, 420);

    // Apply GM-STORM1 grain profiles onto the clean Fuji Grain-Off 1:1 crop.
    let mut gm_paper_extra = base_off.clone();
    apply_grain_texture_rgb8(
        &mut gm_paper_extra,
        TILE as usize,
        TILE as usize,
        GrainTextureConfig {
            texture: GrainTexture::Paper,
            strength: GrainStrength::Extra,
            size: GrainSize::Large,
            seed: 42,
            ..GrainTextureConfig::default()
        },
    );

    let mut gm_organic = base_off.clone();
    apply_grain_rgb8(
        &mut gm_organic,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::OrganicHalide,
            strength: GrainStrength::Strong,
            size: GrainSize::Small,
            seed: 42,
        },
    );

    let mut gm_blue_large = base_off.clone();
    apply_grain_rgb8(
        &mut gm_blue_large,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::BlueNoiseDither,
            strength: GrainStrength::Extra,
            size: GrainSize::Large,
            seed: 42,
        },
    );

    let mut gm_chrome = base_off.clone();
    apply_grain_texture_rgb8(
        &mut gm_chrome,
        TILE as usize,
        TILE as usize,
        GrainTextureConfig {
            texture: GrainTexture::Chrome,
            strength: GrainStrength::Strong,
            size: GrainSize::Small,
            seed: 42,
            ..GrainTextureConfig::default()
        },
    );

    let mut gm_opal = base_off.clone();
    apply_grain_texture_rgb8(
        &mut gm_opal,
        TILE as usize,
        TILE as usize,
        GrainTextureConfig {
            texture: GrainTexture::Opal,
            strength: GrainStrength::Strong,
            size: GrainSize::Large,
            seed: 42,
            ..GrainTextureConfig::default()
        },
    );

    let tiles: [(&str, &Vec<u8>); 8] = [
        ("FUJI OOC: GRAIN OFF", &base_off),
        ("FUJI OOC: WEAK+SMALL", &fuji_weak),
        ("FUJI OOC: STRONG+SMALL", &fuji_strong),
        ("GM1: TEX PAPER / EXTRA", &gm_paper_extra),
        ("GM1: ORGANIC HALIDE", &gm_organic),
        ("GM1: BLUE NOISE LARGE", &gm_blue_large),
        ("GM1: TEX CHROME / STR", &gm_chrome),
        ("GM1: TEX OPAL / LARGE", &gm_opal),
    ];

    let out_w = COLS * TILE;
    let out_h = ROWS * (TILE + HDR);
    let mut canvas = RgbImage::from_pixel(out_w, out_h, Rgb([18, 19, 22]));

    for (idx, (title, rgb)) in tiles.iter().enumerate() {
        let col = (idx as u32) % COLS;
        let row = (idx as u32) / COLS;
        let x0 = col * TILE;
        let y0 = row * (TILE + HDR);

        // Header bar
        for y in y0..y0 + HDR {
            for x in x0..x0 + TILE {
                canvas.put_pixel(x, y, Rgb([26, 28, 33]));
            }
        }
        let accent = if idx < 3 {
            Rgb([145, 220, 255])
        } else {
            Rgb([255, 214, 130])
        };
        draw_label(&mut canvas, x0 + 8, y0 + 8, title, accent);

        // 1:1 image crop
        for y in 0..TILE {
            for x in 0..TILE {
                let p = ((y * TILE + x) * 3) as usize;
                canvas.put_pixel(x0 + x, y0 + HDR + y, Rgb([rgb[p], rgb[p + 1], rgb[p + 2]]));
            }
        }
    }

    let out_path = root.join("docs/media/pr_fuji_grain_benchmark.png");
    canvas
        .save(&out_path)
        .unwrap_or_else(|e| panic!("save {}: {e}", out_path.display()));
    println!("Wrote {} ({}x{})", out_path.display(), out_w, out_h);

    // Also render the dedicated Fuji X-Trans replica sheet (Weak/Strong x Small/Medium/Large).
    let mut fx_weak_s = base_off.clone();
    apply_grain_rgb8(
        &mut fx_weak_s,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::FujiXTrans,
            strength: GrainStrength::Weak,
            size: GrainSize::Small,
            seed: 42,
        },
    );
    let mut fx_strong_s = base_off.clone();
    apply_grain_rgb8(
        &mut fx_strong_s,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::FujiXTrans,
            strength: GrainStrength::Strong,
            size: GrainSize::Small,
            seed: 42,
        },
    );
    let mut fx_strong_m = base_off.clone();
    apply_grain_rgb8(
        &mut fx_strong_m,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::FujiXTrans,
            strength: GrainStrength::Strong,
            size: GrainSize::Medium,
            seed: 42,
        },
    );
    let mut fx_weak_l = base_off.clone();
    apply_grain_rgb8(
        &mut fx_weak_l,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::FujiXTrans,
            strength: GrainStrength::Weak,
            size: GrainSize::Large,
            seed: 42,
        },
    );
    let mut fx_strong_l = base_off.clone();
    apply_grain_rgb8(
        &mut fx_strong_l,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::FujiXTrans,
            strength: GrainStrength::Strong,
            size: GrainSize::Large,
            seed: 42,
        },
    );

    let fx_tiles: [(&str, &Vec<u8>); 8] = [
        ("FUJI OOC: GRAIN OFF", &base_off),
        ("FUJI OOC: WEAK+SMALL", &fuji_weak),
        ("FUJI OOC: STRONG+SMALL", &fuji_strong),
        ("GM1: FUJI-X WEAK S", &fx_weak_s),
        ("GM1: FUJI-X STRONG S", &fx_strong_s),
        ("GM1: FUJI-X STRONG M", &fx_strong_m),
        ("GM1: FUJI-X WEAK L", &fx_weak_l),
        ("GM1: FUJI-X STRONG L", &fx_strong_l),
    ];
    let mut fx_canvas = RgbImage::from_pixel(out_w, out_h, Rgb([18, 19, 22]));
    for (idx, (title, rgb)) in fx_tiles.iter().enumerate() {
        let col = (idx as u32) % COLS;
        let row = (idx as u32) / COLS;
        let x0 = col * TILE;
        let y0 = row * (TILE + HDR);
        for y in y0..y0 + HDR {
            for x in x0..x0 + TILE {
                fx_canvas.put_pixel(x, y, Rgb([26, 28, 33]));
            }
        }
        let accent = if idx < 3 {
            Rgb([145, 220, 255])
        } else {
            Rgb([255, 214, 130])
        };
        draw_label(&mut fx_canvas, x0 + 8, y0 + 8, title, accent);
        for y in 0..TILE {
            for x in 0..TILE {
                let p = ((y * TILE + x) * 3) as usize;
                fx_canvas.put_pixel(x0 + x, y0 + HDR + y, Rgb([rgb[p], rgb[p + 1], rgb[p + 2]]));
            }
        }
    }
    let fx_path = root.join("docs/media/pr_fuji_xtrans_grain_replica.png");
    fx_canvas
        .save(&fx_path)
        .unwrap_or_else(|e| panic!("save {}: {e}", fx_path.display()));
    println!("Wrote {} ({}x{})", fx_path.display(), out_w, out_h);

    // Also render the novel physically-based grain engines showcase (POISSON, GABOR, TRIPACK).
    let make_grain = |algo: GrainAlgorithm, size: GrainSize| {
        let mut buf = base_off.clone();
        apply_grain_rgb8(
            &mut buf,
            TILE as usize,
            TILE as usize,
            GrainConfig {
                algo,
                strength: GrainStrength::Strong,
                size,
                seed: 42,
            },
        );
        buf
    };
    let poisson_s = make_grain(GrainAlgorithm::PoissonBoolean, GrainSize::Small);
    let poisson_l = make_grain(GrainAlgorithm::PoissonBoolean, GrainSize::Large);
    let gabor_s = make_grain(GrainAlgorithm::AnisoGabor, GrainSize::Small);
    let gabor_l = make_grain(GrainAlgorithm::AnisoGabor, GrainSize::Large);
    let tripack_s = make_grain(GrainAlgorithm::TripackCmy, GrainSize::Small);
    let tripack_l = make_grain(GrainAlgorithm::TripackCmy, GrainSize::Large);

    let novel_tiles: [(&str, &Vec<u8>); 8] = [
        ("CLEAN BASE (GRAIN OFF)", &base_off),
        ("FUJI-X (X-T30 III S)", &fx_strong_s),
        ("POISSON BOOLEAN / S", &poisson_s),
        ("POISSON BOOLEAN / L", &poisson_l),
        ("ANISO GABOR / SMALL", &gabor_s),
        ("ANISO GABOR / LARGE", &gabor_l),
        ("TRIPACK CMY / SMALL", &tripack_s),
        ("TRIPACK CMY / LARGE", &tripack_l),
    ];
    let mut novel_canvas = RgbImage::from_pixel(out_w, out_h, Rgb([18, 19, 22]));
    for (idx, (title, rgb)) in novel_tiles.iter().enumerate() {
        let col = (idx as u32) % COLS;
        let row = (idx as u32) / COLS;
        let x0 = col * TILE;
        let y0 = row * (TILE + HDR);
        for y in y0..y0 + HDR {
            for x in x0..x0 + TILE {
                novel_canvas.put_pixel(x, y, Rgb([26, 28, 33]));
            }
        }
        let accent = if idx == 0 {
            Rgb([145, 220, 255])
        } else if idx == 1 {
            Rgb([255, 214, 130])
        } else {
            Rgb([155, 240, 175])
        };
        draw_label(&mut novel_canvas, x0 + 8, y0 + 8, title, accent);
        for y in 0..TILE {
            for x in 0..TILE {
                let p = ((y * TILE + x) * 3) as usize;
                novel_canvas.put_pixel(x0 + x, y0 + HDR + y, Rgb([rgb[p], rgb[p + 1], rgb[p + 2]]));
            }
        }
    }
    let novel_path = root.join("docs/media/pr_novel_grain_engines.png");
    novel_canvas
        .save(&novel_path)
        .unwrap_or_else(|e| panic!("save {}: {e}", novel_path.display()));
    println!("Wrote {} ({}x{})", novel_path.display(), out_w, out_h);

    // Sheet 4: Full 11-engine camera arsenal on a clean Shiba portrait/fur 1:1 crop (4x3 grid).
    let shiba_face = crop_center_256(&samples.join("fuji_shiba_classic_chrome_off.jpg"), 470, 440);
    let make_on =
        |src: &Vec<u8>, algo: GrainAlgorithm, strength: GrainStrength, size: GrainSize| {
            let mut buf = src.clone();
            apply_grain_rgb8(
                &mut buf,
                TILE as usize,
                TILE as usize,
                GrainConfig {
                    algo,
                    strength,
                    size,
                    seed: 42,
                },
            );
            buf
        };

    let arsenal_specs: [(&str, Vec<u8>, Rgb<u8>); 12] = [
        (
            "00: OFF / CLEAN BASE",
            shiba_face.clone(),
            Rgb([145, 220, 255]),
        ),
        (
            "01: HASH / FAST LUMA",
            make_on(
                &shiba_face,
                GrainAlgorithm::FastHashLuma,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "02: HALIDE / ORGANIC",
            make_on(
                &shiba_face,
                GrainAlgorithm::OrganicHalide,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "03: BLUE / BLUE NOISE",
            make_on(
                &shiba_face,
                GrainAlgorithm::BlueNoiseDither,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "04: HALIDE+ / COPRIME",
            make_on(
                &shiba_face,
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "05: DYECLOUD / LARGE",
            make_on(
                &shiba_face,
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "06: T-GRAIN / TABULAR",
            make_on(
                &shiba_face,
                GrainAlgorithm::TabularTGrain,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "07: PRINT / SCAN",
            make_on(
                &shiba_face,
                GrainAlgorithm::PrintScanGrain,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "08: FUJI-X / X-T30 S",
            make_on(
                &shiba_face,
                GrainAlgorithm::FujiXTrans,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([255, 214, 130]),
        ),
        (
            "09: POISSON / BOOLEAN",
            make_on(
                &shiba_face,
                GrainAlgorithm::PoissonBoolean,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Rgb([155, 240, 175]),
        ),
        (
            "10: GABOR / ANISO",
            make_on(
                &shiba_face,
                GrainAlgorithm::AnisoGabor,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([155, 240, 175]),
        ),
        (
            "11: TRIPACK / CMY L",
            make_on(
                &shiba_face,
                GrainAlgorithm::TripackCmy,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Rgb([155, 240, 175]),
        ),
    ];
    let grid3_h = 3 * (TILE + HDR);
    let mut arsenal_canvas = RgbImage::from_pixel(out_w, grid3_h, Rgb([18, 19, 22]));
    for (idx, (title, rgb, accent)) in arsenal_specs.iter().enumerate() {
        let col = (idx as u32) % COLS;
        let row = (idx as u32) / COLS;
        let x0 = col * TILE;
        let y0 = row * (TILE + HDR);
        for y in y0..y0 + HDR {
            for x in x0..x0 + TILE {
                arsenal_canvas.put_pixel(x, y, Rgb([26, 28, 33]));
            }
        }
        draw_label(&mut arsenal_canvas, x0 + 8, y0 + 8, title, *accent);
        for y in 0..TILE {
            for x in 0..TILE {
                let p = ((y * TILE + x) * 3) as usize;
                arsenal_canvas.put_pixel(
                    x0 + x,
                    y0 + HDR + y,
                    Rgb([rgb[p], rgb[p + 1], rgb[p + 2]]),
                );
            }
        }
    }
    let arsenal_path = root.join("docs/media/pr_grain_all_11_arsenal.png");
    arsenal_canvas
        .save(&arsenal_path)
        .unwrap_or_else(|e| panic!("save {}: {e}", arsenal_path.display()));
    println!("Wrote {} ({}x{})", arsenal_path.display(), out_w, grid3_h);

    // Sheet 5: Multi-scene real-world grain showcase (Street, Architecture, Forest — 4x3 grid).
    let street_crop = crop_center_256(&root.join("tests/testImage.jpeg"), 460, 200);
    let arch_crop = crop_center_256(&samples.join("fuji_riverwalk_nostalgic_weak.jpg"), 460, 260);
    let forest_crop = crop_center_256(&samples.join("fuji_forest_nostalgic_weak.jpg"), 270, 420);

    let multi_specs: [(&str, Vec<u8>, Rgb<u8>); 12] = [
        (
            "STREET: CLEAN BASE",
            street_crop.clone(),
            Rgb([145, 220, 255]),
        ),
        (
            "STREET: FUJI-X STR S",
            make_on(
                &street_crop,
                GrainAlgorithm::FujiXTrans,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([255, 214, 130]),
        ),
        (
            "STREET: POISSON L",
            make_on(
                &street_crop,
                GrainAlgorithm::PoissonBoolean,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Rgb([155, 240, 175]),
        ),
        (
            "STREET: TRIPACK CMY",
            make_on(
                &street_crop,
                GrainAlgorithm::TripackCmy,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Rgb([155, 240, 175]),
        ),
        ("ARCH: CLEAN / REF", arch_crop.clone(), Rgb([145, 220, 255])),
        (
            "ARCH: FUJI-X STR L",
            make_on(
                &arch_crop,
                GrainAlgorithm::FujiXTrans,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Rgb([255, 214, 130]),
        ),
        (
            "ARCH: ANISO GABOR S",
            make_on(
                &arch_crop,
                GrainAlgorithm::AnisoGabor,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([155, 240, 175]),
        ),
        (
            "ARCH: PRINT SCAN S",
            make_on(
                &arch_crop,
                GrainAlgorithm::PrintScanGrain,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
        (
            "FOREST: CLEAN / REF",
            forest_crop.clone(),
            Rgb([145, 220, 255]),
        ),
        (
            "FOREST: FUJI-X WEAK S",
            make_on(
                &forest_crop,
                GrainAlgorithm::FujiXTrans,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Rgb([255, 214, 130]),
        ),
        (
            "FOREST: POISSON S",
            make_on(
                &forest_crop,
                GrainAlgorithm::PoissonBoolean,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([155, 240, 175]),
        ),
        (
            "FOREST: T-GRAIN S",
            make_on(
                &forest_crop,
                GrainAlgorithm::TabularTGrain,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Rgb([220, 220, 220]),
        ),
    ];
    let mut multi_canvas = RgbImage::from_pixel(out_w, grid3_h, Rgb([18, 19, 22]));
    for (idx, (title, rgb, accent)) in multi_specs.iter().enumerate() {
        let col = (idx as u32) % COLS;
        let row = (idx as u32) / COLS;
        let x0 = col * TILE;
        let y0 = row * (TILE + HDR);
        for y in y0..y0 + HDR {
            for x in x0..x0 + TILE {
                multi_canvas.put_pixel(x, y, Rgb([26, 28, 33]));
            }
        }
        draw_label(&mut multi_canvas, x0 + 8, y0 + 8, title, *accent);
        for y in 0..TILE {
            for x in 0..TILE {
                let p = ((y * TILE + x) * 3) as usize;
                multi_canvas.put_pixel(x0 + x, y0 + HDR + y, Rgb([rgb[p], rgb[p + 1], rgb[p + 2]]));
            }
        }
    }
    let multi_path = root.join("docs/media/pr_grain_scenes_multi.png");
    multi_canvas
        .save(&multi_path)
        .unwrap_or_else(|e| panic!("save {}: {e}", multi_path.display()));
    println!("Wrote {} ({}x{})", multi_path.display(), out_w, grid3_h);

    // Sheet 6: Visual Diff & Spectral/Zone Analysis on the Real White Building RAW Conversions.
    render_visual_diff_sheet(&root, &samples);
}

fn draw_line(
    img: &mut RgbImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Rgb<u8>,
    thickness: i32,
) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for s in 0..=steps {
        let x = x0 + (x1 - x0) * s / steps;
        let y = y0 + (y1 - y0) * s / steps;
        for dy in -thickness..=thickness {
            for dx in -thickness..=thickness {
                let px = x + dx;
                let py = y + dy;
                if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                    img.put_pixel(px as u32, py as u32, color);
                }
            }
        }
    }
}

fn fill_rect(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, color: Rgb<u8>) {
    for y in y0..(y0 + h).min(img.height()) {
        for x in x0..(x0 + w).min(img.width()) {
            img.put_pixel(x, y, color);
        }
    }
}

fn render_visual_diff_sheet(root: &Path, samples: &Path) {
    let wb_off = crop_center_256(&samples.join("white_building_fuji_off_crop.png"), 0, 0);
    let wb_fuji_s = crop_center_256(&samples.join("white_building_fuji_strong_s_crop.png"), 0, 0);
    let wb_fuji_l = crop_center_256(&samples.join("white_building_fuji_strong_l_crop.png"), 0, 0);

    let mut wb_gm_s = wb_off.clone();
    apply_grain_rgb8(
        &mut wb_gm_s,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::FujiXTrans,
            strength: GrainStrength::Strong,
            size: GrainSize::Small,
            seed: 42,
        },
    );
    let mut wb_gm_l = wb_off.clone();
    apply_grain_rgb8(
        &mut wb_gm_l,
        TILE as usize,
        TILE as usize,
        GrainConfig {
            algo: GrainAlgorithm::FujiXTrans,
            strength: GrainStrength::Strong,
            size: GrainSize::Large,
            seed: 42,
        },
    );

    let out_w = COLS * TILE; // 1024
    let plot_h = 280u32;
    let out_h = 2 * (TILE + HDR) + HDR + plot_h; // 864
    let mut canvas = RgbImage::from_pixel(out_w, out_h, Rgb([18, 19, 22]));

    // Build 4x amplified neutral-128 residual diffs (128 + 4 * (grain - off)).
    let make_diff = |grain: &[u8]| -> Vec<u8> {
        wb_off
            .iter()
            .zip(grain.iter())
            .map(|(&b, &g)| (128 + (g as i32 - b as i32) * 4).clamp(0, 255) as u8)
            .collect()
    };
    let diff_fuji_s = make_diff(&wb_fuji_s);
    let diff_gm_s = make_diff(&wb_gm_s);
    let diff_fuji_l = make_diff(&wb_fuji_l);
    let diff_gm_l = make_diff(&wb_gm_l);

    type TileSpec<'a> = (&'a str, &'a [u8], Rgb<u8>);
    let img_rows: [[TileSpec<'_>; 4]; 2] = [
        [
            ("FUJI OOC: GRAIN OFF", &wb_off, Rgb([145, 220, 255])),
            ("FUJI OOC: STRONG S", &wb_fuji_s, Rgb([145, 220, 255])),
            ("GM1: FUJI-X STRONG S", &wb_gm_s, Rgb([255, 214, 130])),
            ("GM1: FUJI-X STRONG L", &wb_gm_l, Rgb([255, 214, 130])),
        ],
        [
            ("4X DIFF: FUJI OOC S", &diff_fuji_s, Rgb([90, 185, 255])),
            ("4X DIFF: GM1 FUJI-X S", &diff_gm_s, Rgb([255, 200, 80])),
            ("4X DIFF: FUJI OOC L", &diff_fuji_l, Rgb([130, 235, 220])),
            ("4X DIFF: GM1 FUJI-X L", &diff_gm_l, Rgb([120, 240, 130])),
        ],
    ];
    for (row_idx, row) in img_rows.iter().enumerate() {
        let y0 = (row_idx as u32) * (TILE + HDR);
        for (col, (title, rgb, accent)) in row.iter().enumerate() {
            let x0 = (col as u32) * TILE;
            fill_rect(&mut canvas, x0, y0, TILE, HDR, Rgb([26, 28, 33]));
            draw_label(&mut canvas, x0 + 8, y0 + 8, title, *accent);
            for y in 0..TILE {
                for x in 0..TILE {
                    let p = ((y * TILE + x) * 3) as usize;
                    canvas.put_pixel(x0 + x, y0 + HDR + y, Rgb([rgb[p], rgb[p + 1], rgb[p + 2]]));
                }
            }
        }
    }

    // Bottom Row: Two 512px-wide quantitative visual diff plots.
    let py0 = 2 * (TILE + HDR);
    fill_rect(&mut canvas, 0, py0, 512, HDR, Rgb([26, 28, 33]));
    draw_label(
        &mut canvas,
        8,
        py0 + 8,
        "ZONE I-IX RMS: FUJI X-T30 III VS GM1 FUJI-X",
        Rgb([255, 214, 130]),
    );
    fill_rect(&mut canvas, 512, py0, 512, HDR, Rgb([26, 28, 33]));
    draw_label(
        &mut canvas,
        520,
        py0 + 8,
        "AUTOCORR LAG 1-5 + PSD L/M/H: FUJI VS GM1",
        Rgb([155, 240, 175]),
    );

    // Measure live GM1 FujiXTrans Zone I-IX raw RMS (unfiltered against flat patch).
    let zones: [u8; 9] = [16, 48, 80, 112, 144, 176, 208, 240, 252];
    let measure_raw_rms = |size: GrainSize| -> [f64; 9] {
        let mut out = [0.0f64; 9];
        for (zi, &luma) in zones.iter().enumerate() {
            let mut p = vec![luma; 96 * 96 * 3];
            apply_grain_rgb8(
                &mut p,
                96,
                96,
                GrainConfig {
                    algo: GrainAlgorithm::FujiXTrans,
                    strength: GrainStrength::Strong,
                    size,
                    seed: 42,
                },
            );
            let mut var = 0.0f64;
            for px in p.as_chunks::<3>().0 {
                let d = px[0] as f64 - luma as f64;
                var += d * d;
            }
            out[zi] = (var / (96.0 * 96.0)).sqrt();
        }
        out
    };
    let gm_s_z = measure_raw_rms(GrainSize::Small);
    let gm_l_z = measure_raw_rms(GrainSize::Large);
    // Measured X-T30 III differential (Grain - Off) Zone I-IX RMS from DSCF3759..3761.
    let fuji_s_z = [12.58, 16.36, 18.43, 18.15, 17.93, 17.18, 17.01, 13.23, 2.39];
    let fuji_l_z = [7.06, 8.73, 9.08, 9.12, 8.85, 8.77, 8.49, 6.97, 1.24];

    // Left plot frame
    let lx0 = 42i32;
    let ly0 = (py0 + HDR + 18) as i32;
    let lw = 448i32;
    let lh = 210i32;
    fill_rect(
        &mut canvas,
        lx0 as u32,
        ly0 as u32,
        lw as u32,
        lh as u32,
        Rgb([24, 26, 31]),
    );
    // Grid lines (Y = 0, 5, 10, 15, 20 RMS)
    for g in 0..=4 {
        let gy = ly0 + lh - (g * lh) / 4;
        draw_line(&mut canvas, lx0, gy, lx0 + lw, gy, Rgb([45, 48, 56]), 0);
        let lbl = match g {
            0 => "0",
            1 => "5",
            2 => "10",
            3 => "15",
            _ => "20",
        };
        draw_label(&mut canvas, 16, (gy - 3) as u32, lbl, Rgb([150, 155, 165]));
    }
    for zi in 0..9 {
        let gx = lx0 + (zi as i32 * lw) / 8;
        draw_line(&mut canvas, gx, ly0, gx, ly0 + lh, Rgb([36, 39, 46]), 0);
        let zlbl = ["Z1", "Z2", "Z3", "Z4", "Z5", "Z6", "Z7", "Z8", "Z9"][zi];
        draw_label(
            &mut canvas,
            (gx - 6) as u32,
            (ly0 + lh + 6) as u32,
            zlbl,
            Rgb([150, 155, 165]),
        );
    }

    let plot_curve = |img: &mut RgbImage, vals: &[f64; 9], color: Rgb<u8>| {
        for zi in 0..8 {
            let x0 = lx0 + (zi as i32 * lw) / 8;
            let x1 = lx0 + ((zi + 1) as i32 * lw) / 8;
            let y0 = ly0 + lh - ((vals[zi] / 20.0).clamp(0.0, 1.0) * lh as f64) as i32;
            let y1 = ly0 + lh - ((vals[zi + 1] / 20.0).clamp(0.0, 1.0) * lh as f64) as i32;
            draw_line(img, x0, y0, x1, y1, color, 1);
        }
    };
    plot_curve(&mut canvas, &fuji_s_z, Rgb([90, 185, 255]));
    plot_curve(&mut canvas, &gm_s_z, Rgb([255, 200, 80]));
    plot_curve(&mut canvas, &fuji_l_z, Rgb([130, 235, 220]));
    plot_curve(&mut canvas, &gm_l_z, Rgb([120, 240, 130]));

    // Legend for Left Plot
    draw_label(
        &mut canvas,
        48,
        (ly0 + lh + 24) as u32,
        "FUJI S",
        Rgb([90, 185, 255]),
    );
    draw_label(
        &mut canvas,
        118,
        (ly0 + lh + 24) as u32,
        "GM1 S",
        Rgb([255, 200, 80]),
    );
    draw_label(
        &mut canvas,
        188,
        (ly0 + lh + 24) as u32,
        "FUJI L",
        Rgb([130, 235, 220]),
    );
    draw_label(
        &mut canvas,
        258,
        (ly0 + lh + 24) as u32,
        "GM1 L",
        Rgb([120, 240, 130]),
    );

    // Right plot: Autocorrelation Lag 1..5 (left half) + PSD L/M/H bars (right half).
    let rx0 = 548i32;
    let rw = 452i32;
    fill_rect(
        &mut canvas,
        rx0 as u32,
        ly0 as u32,
        rw as u32,
        lh as u32,
        Rgb([24, 26, 31]),
    );
    let zero_y = ly0 + (lh * 3) / 4; // y=0 line (range -0.25..+0.85)
    draw_line(
        &mut canvas,
        rx0,
        zero_y,
        rx0 + rw,
        zero_y,
        Rgb([85, 90, 102]),
        0,
    );
    draw_label(
        &mut canvas,
        524,
        (zero_y - 3) as u32,
        "0",
        Rgb([160, 165, 175]),
    );
    draw_label(
        &mut canvas,
        518,
        (ly0 + 4) as u32,
        "08",
        Rgb([160, 165, 175]),
    );

    // Grouped bars: 5 Lag-1..5 autocorr pairs (Small) + 3 PSD L/M/H pairs (Small)
    let fuji_bars = [0.216, -0.104, 0.002, 0.723, 0.279, 0.426, 0.392, 0.182];
    let gm1_bars = [0.216, -0.103, -0.018, 0.739, 0.250, 0.417, 0.398, 0.186];
    let bar_labels = ["S1", "S2", "S3", "L1", "L2", "PL", "PM", "PH"];
    for i in 0..8 {
        let bx = rx0 + 16 + (i as i32) * 54;
        for (k, (&val, col)) in [
            (&fuji_bars[i], Rgb([90, 185, 255])),
            (&gm1_bars[i], Rgb([255, 200, 80])),
        ]
        .iter()
        .enumerate()
        {
            let bh = (val * (lh as f64) * 0.85) as i32;
            let x = (bx + (k as i32) * 18) as u32;
            if bh >= 0 {
                fill_rect(&mut canvas, x, (zero_y - bh) as u32, 14, bh as u32, *col);
            } else {
                fill_rect(&mut canvas, x, zero_y as u32, 14, (-bh) as u32, *col);
            }
        }
        draw_label(
            &mut canvas,
            (bx + 8) as u32,
            (ly0 + lh + 6) as u32,
            bar_labels[i],
            Rgb([150, 155, 165]),
        );
    }
    draw_label(
        &mut canvas,
        552,
        (ly0 + lh + 24) as u32,
        "BLUE=FUJI X-T30 III   GOLD=GM1 FUJI-X   S1-S3/L1-L2=LAG   PL/PM/PH=PSD",
        Rgb([180, 185, 195]),
    );

    let diff_path = root.join("docs/media/pr_fuji_grain_visual_diff.png");
    canvas
        .save(&diff_path)
        .unwrap_or_else(|e| panic!("save {}: {e}", diff_path.display()));
    println!("Wrote {} ({}x{})", diff_path.display(), out_w, out_h);
}
