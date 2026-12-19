//! Visual & 4x-amplified diff audit for `LensProfile` (optical lens character) and
//! `HalationMode` (remjet-free halation, Black Pro-Mist, and anamorphic flares) on tracked
//! full-color photographs.
//!
//! Run with:
//! `cargo run -p gm1-sim --release --example render_optics_audit`

use gm1_lut::diffusion::{apply_diffusion_rgb8, DiffusionGrade, DiffusionProfile};
use gm1_lut::film_stock::{apply_film_stock_lut33, FilmDevConfig, FilmStock};
use gm1_lut::halation::{apply_halation_rgb8, HalationMode};
use gm1_lut::lens::{apply_lens_profile_rgb8, LensConfig, LensProfile};
use gm1_lut::light_leak::{apply_light_leak_rgb8, LightLeakMode};
use gm1_lut::pipeline::{apply_mode_b_rgb8, Q12_ONE};
use gm1_lut::{WORKING_LUT_ENTRIES, WORKING_LUT_SIZE};
use image::imageops::FilterType;
use image::{Rgb, RgbImage};
use std::path::Path;

const W: u32 = 320;
const H: u32 = 216;
const HDR: u32 = 24;
const COLS: u32 = 4;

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
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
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

fn load_resized(path: &Path) -> Vec<u8> {
    let img = image::open(path)
        .unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
        .to_rgb8();
    image::imageops::resize(&img, W, H, FilterType::Lanczos3).into_raw()
}

fn make_diff_4x(base: &[u8], fx: &[u8]) -> Vec<u8> {
    base.iter()
        .zip(fx.iter())
        .map(|(&b, &g)| (128 + (g as i32 - b as i32) * 4).clamp(0, 255) as u8)
        .collect()
}

fn render_grid(tiles: &[(&str, &Vec<u8>, Rgb<u8>); 8], out_path: &Path) {
    let out_w = COLS * W;
    let out_h = 2 * (H + HDR);
    let mut canvas = RgbImage::from_pixel(out_w, out_h, Rgb([18, 19, 22]));
    for (idx, (title, rgb, accent)) in tiles.iter().enumerate() {
        let col = (idx as u32) % COLS;
        let row = (idx as u32) / COLS;
        let x0 = col * W;
        let y0 = row * (H + HDR);
        for y in y0..y0 + HDR {
            for x in x0..x0 + W {
                canvas.put_pixel(x, y, Rgb([26, 28, 33]));
            }
        }
        draw_label(&mut canvas, x0 + 8, y0 + 8, title, *accent);
        for y in 0..H {
            for x in 0..W {
                let p = ((y * W + x) * 3) as usize;
                canvas.put_pixel(x0 + x, y0 + HDR + y, Rgb([rgb[p], rgb[p + 1], rgb[p + 2]]));
            }
        }
    }
    canvas
        .save(out_path)
        .unwrap_or_else(|e| panic!("save {}: {e}", out_path.display()));
    println!("Wrote {} ({}x{})", out_path.display(), out_w, out_h);
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let samples = root.join("docs/media/fuji_samples");

    // 1. Lens Character Audit on high-contrast Gothic architecture & sky.
    let lens_base = load_resized(&samples.join("fuji_gothic_classic_neg_strong.jpg"));
    let apply_lens = |profile: LensProfile| {
        let mut buf = lens_base.clone();
        apply_lens_profile_rgb8(
            &mut buf,
            W as usize,
            H as usize,
            LensConfig {
                profile,
                aperture_f10: 17, // wide open f/1.7
                strength_pct: 100,
            },
        );
        buf
    };
    let l_35 = apply_lens(LensProfile::Summicron35);
    let l_helios = apply_lens(LensProfile::Helios58);
    let l_pancake = apply_lens(LensProfile::Pancake20);
    let l_soft85 = apply_lens(LensProfile::SoftFocus85);
    let l_anam = apply_lens(LensProfile::CineAnamorphic);
    let d_helios = make_diff_4x(&lens_base, &l_helios);
    let d_anam = make_diff_4x(&lens_base, &l_anam);

    let lens_tiles = [
        ("CLEAN BASE (OFF)", &lens_base, Rgb([145, 220, 255])),
        ("35MM F2 (SUMMICRON)", &l_35, Rgb([255, 214, 130])),
        ("HELIOS 58 (F/1.7)", &l_helios, Rgb([255, 214, 130])),
        ("PANCAKE 20 (F/1.7)", &l_pancake, Rgb([255, 214, 130])),
        ("PORTRAIT 85 (SOFT)", &l_soft85, Rgb([255, 214, 130])),
        ("CINE ANAMORPHIC", &l_anam, Rgb([255, 214, 130])),
        ("4X DIFF: HELIOS 58", &d_helios, Rgb([155, 240, 175])),
        ("4X DIFF: ANAMORPHIC", &d_anam, Rgb([155, 240, 175])),
    ];
    render_grid(
        &lens_tiles,
        &root.join("docs/media/pr_lens_character_audit.png"),
    );

    // 2. Halation & Highlight Optics Audit on high-contrast backlit Gothic skyline.
    let hal_base = load_resized(&samples.join("fuji_gothic_classic_neg_strong.jpg"));
    let apply_hal = |mode: HalationMode| {
        let mut buf = hal_base.clone();
        apply_halation_rgb8(&mut buf, W as usize, H as usize, mode);
        buf
    };
    let h_cine = apply_hal(HalationMode::Cine800T);
    let h_pm = apply_hal(HalationMode::ProMist);
    let h_ab = apply_hal(HalationMode::AnamBlue);
    let h_ag = apply_hal(HalationMode::AnamGold);
    let h_ekta = apply_hal(HalationMode::EktachromeBlue);
    let d_cine = make_diff_4x(&hal_base, &h_cine);
    let d_pm = make_diff_4x(&hal_base, &h_pm);

    let hal_tiles = [
        ("CLEAN BASE (OFF)", &hal_base, Rgb([145, 220, 255])),
        ("CINE 800T (REMJET)", &h_cine, Rgb([255, 214, 130])),
        ("BLACK PRO-MIST", &h_pm, Rgb([255, 214, 130])),
        ("ANAMORPHIC BLUE", &h_ab, Rgb([255, 214, 130])),
        ("ANAMORPHIC GOLD", &h_ag, Rgb([255, 214, 130])),
        ("EKTACHROME BLUE", &h_ekta, Rgb([255, 214, 130])),
        ("4X DIFF: CINE 800T", &d_cine, Rgb([155, 240, 175])),
        ("4X DIFF: PRO-MIST", &d_pm, Rgb([155, 240, 175])),
    ];
    render_grid(
        &hal_tiles,
        &root.join("docs/media/pr_halation_optics_audit.png"),
    );

    // 3. Optical Diffusion Audit (Grade 1) on high-contrast backlit Gothic skyline.
    let apply_diff = |profile: DiffusionProfile| {
        let mut buf = hal_base.clone();
        apply_diffusion_rgb8(
            &mut buf,
            W as usize,
            H as usize,
            profile,
            DiffusionGrade::Grade1,
        );
        buf
    };
    let df_amber = apply_diff(DiffusionProfile::AmberEdge);
    let df_satin = apply_diff(DiffusionProfile::BlackSatin);
    let df_glim = apply_diff(DiffusionProfile::Glimmer);
    let df_pearl = apply_diff(DiffusionProfile::Pearlescent);
    let df_ruby = apply_diff(DiffusionProfile::Ruby);
    let df_cold = apply_diff(DiffusionProfile::ColdGlass);
    let d_glim = make_diff_4x(&hal_base, &df_glim);
    let diff_tiles = [
        ("CLEAN BASE (OFF)", &hal_base, Rgb([145, 220, 255])),
        ("AMBER EDGE (G1)", &df_amber, Rgb([255, 214, 130])),
        ("BLACK SATIN (G1)", &df_satin, Rgb([255, 214, 130])),
        ("GLIMMER (G1)", &df_glim, Rgb([255, 214, 130])),
        ("PEARLESCENT (G1)", &df_pearl, Rgb([255, 214, 130])),
        ("RUBY (G1)", &df_ruby, Rgb([255, 214, 130])),
        ("COLD GLASS (G1)", &df_cold, Rgb([255, 214, 130])),
        ("4X DIFF: GLIMMER", &d_glim, Rgb([155, 240, 175])),
    ];
    render_grid(&diff_tiles, &root.join("docs/media/pr_diffusion_audit.png"));

    // 4. Analog Light Leak Audit on warm urban riverwalk.
    let leak_base = load_resized(&samples.join("fuji_riverwalk_nostalgic_weak.jpg"));
    let apply_leak = |mode: LightLeakMode, seed: u32| {
        let mut buf = leak_base.clone();
        apply_light_leak_rgb8(&mut buf, W as usize, H as usize, mode, seed);
        buf
    };
    let lk_left = apply_leak(LightLeakMode::LeftWarm, 17);
    let lk_right = apply_leak(LightLeakMode::RightAmber, 17);
    let lk_dual = apply_leak(LightLeakMode::DualEdge, 17);
    let lk_rand1 = apply_leak(LightLeakMode::Random, 42);
    let lk_rand2 = apply_leak(LightLeakMode::Random, 99);
    let d_left = make_diff_4x(&leak_base, &lk_left);
    let d_dual = make_diff_4x(&leak_base, &lk_dual);
    let leak_tiles = [
        ("CLEAN BASE (OFF)", &leak_base, Rgb([145, 220, 255])),
        ("LEFT WARM", &lk_left, Rgb([255, 214, 130])),
        ("RIGHT AMBER", &lk_right, Rgb([255, 214, 130])),
        ("DUAL EDGE", &lk_dual, Rgb([255, 214, 130])),
        ("RANDOM (SEED 42)", &lk_rand1, Rgb([255, 214, 130])),
        ("RANDOM (SEED 99)", &lk_rand2, Rgb([255, 214, 130])),
        ("4X DIFF: LEFT WARM", &d_left, Rgb([155, 240, 175])),
        ("4X DIFF: DUAL EDGE", &d_dual, Rgb([155, 240, 175])),
    ];
    render_grid(
        &leak_tiles,
        &root.join("docs/media/pr_light_leak_audit.png"),
    );

    // 5. Film Stock Emulsion Audit on full-spectrum painted mural.
    let stock_base = load_resized(&samples.join("fuji_mural_classic_neg_strong.jpg"));
    let apply_stock = |stock: FilmStock| {
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        for b in 0..WORKING_LUT_SIZE {
            for g in 0..WORKING_LUT_SIZE {
                for r in 0..WORKING_LUT_SIZE {
                    let idx = (b * WORKING_LUT_SIZE + g) * WORKING_LUT_SIZE + r;
                    lut[idx] = [
                        ((r * Q12_ONE as usize) / (WORKING_LUT_SIZE - 1)) as u16,
                        ((g * Q12_ONE as usize) / (WORKING_LUT_SIZE - 1)) as u16,
                        ((b * Q12_ONE as usize) / (WORKING_LUT_SIZE - 1)) as u16,
                    ];
                }
            }
        }
        apply_film_stock_lut33(
            FilmDevConfig {
                stock,
                ..FilmDevConfig::default()
            },
            &mut lut,
        );
        let mut buf = stock_base.clone();
        apply_mode_b_rgb8(&lut, &mut buf);
        buf
    };
    let st_portra = apply_stock(FilmStock::Portra400);
    let st_800t = apply_stock(FilmStock::Cinestill800T);
    let st_velvia = apply_stock(FilmStock::Velvia50);
    let st_gold = apply_stock(FilmStock::Gold200);
    let st_trix = apply_stock(FilmStock::TriX400);
    let d_portra = make_diff_4x(&stock_base, &st_portra);
    let d_velvia = make_diff_4x(&stock_base, &st_velvia);
    let stock_tiles = [
        ("CLEAN BASE (OFF)", &stock_base, Rgb([145, 220, 255])),
        ("PORTRA 400", &st_portra, Rgb([255, 214, 130])),
        ("CINESTILL 800T", &st_800t, Rgb([255, 214, 130])),
        ("VELVIA 50", &st_velvia, Rgb([255, 214, 130])),
        ("GOLD 200", &st_gold, Rgb([255, 214, 130])),
        ("TRI-X 400", &st_trix, Rgb([255, 214, 130])),
        ("4X DIFF: PORTRA 400", &d_portra, Rgb([155, 240, 175])),
        ("4X DIFF: VELVIA 50", &d_velvia, Rgb([155, 240, 175])),
    ];
    render_grid(
        &stock_tiles,
        &root.join("docs/media/pr_film_stock_audit.png"),
    );
}
