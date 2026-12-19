//! Renders before/subset/after visual comparison sheet for the 4 Halation v2 optical
//! fidelity upgrades (`docs/media/pr_halation_v2_ablation.png`):
//!   #1 Red-weighted emulsion trigger (warm/white bloom crimson; blue/cyan neon stays clean)
//!   #2 Soft vertical core on horizontal anamorphic flares (no 1-cell razor laser bars)
//!   #3 Deeper Cine800T 8-bit spectral tint matching the linear-RAW remjet curve
//!   #4 Stronger YUYV white-core chroma roll-off (pure white specular cores matching RGB888)

use gm1_lut::glitch::{apply_glitch_rack_rgb8, GlitchRack};
use gm1_lut::halation::{apply_halation_rgb8, apply_halation_yuyv, HalationMode};
use gm1_lut::pipeline::{q12_to_u8, yuv8_to_rgb_q12};
use gm1_lut::verified_kernels::{bt601_rgb_to_u_u8, bt601_rgb_to_v_u8, bt601_rgb_to_y_u8};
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
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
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

/// Synthetic night streetlamp/neon test scene:
/// Left = warm red-orange lamp (255, 160, 70), Center = pure white bulb (255, 255, 255),
/// Right = pure cyan-blue neon sign (30, 235, 255) on dark night backdrop (14, 16, 22).
fn make_neon_scene() -> Vec<u8> {
    let mut rgb = vec![0u8; (W * H * 3) as usize];
    for y in 0..H {
        for x in 0..W {
            let p = ((y * W + x) * 3) as usize;
            let mut r = 14u8;
            let mut g = 16u8;
            let mut b = 22u8;
            // Warm tungsten lamp
            let d1 = (x as i32 - 72).pow(2) + (y as i32 - 108).pow(2);
            if d1 <= 14 * 14 {
                r = 255;
                g = 175;
                b = 85;
            }
            // Pure white headlight/bulb
            let d2 = (x as i32 - 160).pow(2) + (y as i32 - 108).pow(2);
            if d2 <= 14 * 14 {
                r = 255;
                g = 255;
                b = 255;
            }
            // Pure cyan-blue neon sign
            let d3 = (x as i32 - 248).pow(2) + (y as i32 - 108).pow(2);
            if d3 <= 14 * 14 {
                r = 35;
                g = 235;
                b = 255;
            }
            rgb[p] = r;
            rgb[p + 1] = g;
            rgb[p + 2] = b;
        }
    }
    rgb
}

fn rgb_to_yuyv(rgb: &[u8]) -> Vec<u8> {
    let mut yuyv = vec![0u8; (W * H * 2) as usize];
    for i in 0..((W * H) as usize / 2) {
        let p0 = i * 6;
        let p1 = p0 + 3;
        let y0 = bt601_rgb_to_y_u8(rgb[p0], rgb[p0 + 1], rgb[p0 + 2]);
        let u0 = bt601_rgb_to_u_u8(rgb[p0], rgb[p0 + 1], rgb[p0 + 2]);
        let v0 = bt601_rgb_to_v_u8(rgb[p0], rgb[p0 + 1], rgb[p0 + 2]);
        let y1 = bt601_rgb_to_y_u8(rgb[p1], rgb[p1 + 1], rgb[p1 + 2]);
        let u1 = bt601_rgb_to_u_u8(rgb[p1], rgb[p1 + 1], rgb[p1 + 2]);
        let v1 = bt601_rgb_to_v_u8(rgb[p1], rgb[p1 + 1], rgb[p1 + 2]);
        let q = i * 4;
        yuyv[q] = y0;
        yuyv[q + 1] = u0.midpoint(u1);
        yuyv[q + 2] = y1;
        yuyv[q + 3] = v0.midpoint(v1);
    }
    yuyv
}

fn yuyv_to_rgb(yuyv: &[u8]) -> Vec<u8> {
    let mut rgb = vec![0u8; (W * H * 3) as usize];
    for i in 0..((W * H) as usize / 2) {
        let q = i * 4;
        let c0 = yuv8_to_rgb_q12(yuyv[q], yuyv[q + 1], yuyv[q + 3]);
        let c1 = yuv8_to_rgb_q12(yuyv[q + 2], yuyv[q + 1], yuyv[q + 3]);
        let p0 = i * 6;
        rgb[p0..p0 + 3].copy_from_slice(&[q12_to_u8(c0[0]), q12_to_u8(c0[1]), q12_to_u8(c0[2])]);
        rgb[p0 + 3..p0 + 6].copy_from_slice(&[
            q12_to_u8(c1[0]),
            q12_to_u8(c1[1]),
            q12_to_u8(c1[2]),
        ]);
    }
    rgb
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let gothic_img =
        image::open(root.join("docs/media/fuji_samples/fuji_gothic_classic_neg_strong.jpg"))
            .unwrap()
            .to_rgb8();
    let gothic = image::imageops::resize(&gothic_img, W, H, FilterType::Lanczos3).into_raw();
    let neon = make_neon_scene();

    let mut g_cine = gothic.clone();
    apply_halation_rgb8(&mut g_cine, W as usize, H as usize, HalationMode::Cine800T);

    let mut g_anam = gothic.clone();
    apply_halation_rgb8(&mut g_anam, W as usize, H as usize, HalationMode::AnamBlue);

    let mut n_cine = neon.clone();
    apply_halation_rgb8(&mut n_cine, W as usize, H as usize, HalationMode::Cine800T);

    let mut n_yuyv = rgb_to_yuyv(&neon);
    apply_halation_yuyv(&mut n_yuyv, W as usize, H as usize, HalationMode::Cine800T);
    let n_yuyv_rgb = yuyv_to_rgb(&n_yuyv);

    let cache_dir = root.join("build/hal_before");
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--capture-before") {
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join("g_cine.rgb"), &g_cine).unwrap();
        std::fs::write(cache_dir.join("g_anam.rgb"), &g_anam).unwrap();
        std::fs::write(cache_dir.join("n_cine.rgb"), &n_cine).unwrap();
        std::fs::write(cache_dir.join("n_yuyv.rgb"), &n_yuyv_rgb).unwrap();
        println!("Captured BEFORE baselines to {}", cache_dir.display());
        return;
    }

    let b_g_cine =
        std::fs::read(cache_dir.join("g_cine.rgb")).expect("run with --capture-before first");
    let b_g_anam = std::fs::read(cache_dir.join("g_anam.rgb")).unwrap();
    let b_n_cine = std::fs::read(cache_dir.join("n_cine.rgb")).unwrap();
    let b_n_yuyv = std::fs::read(cache_dir.join("n_yuyv.rgb")).unwrap();

    let tiles: [(&str, &[u8], Rgb<u8>); 8] = [
        ("BEFORE: CINE 800T", &b_g_cine, Rgb([145, 220, 255])),
        ("AFTER #1+#3: CINE 800T", &g_cine, Rgb([155, 240, 175])),
        ("BEFORE: ANAM BLUE", &b_g_anam, Rgb([145, 220, 255])),
        ("AFTER #2: SOFT ANAM BLUE", &g_anam, Rgb([155, 240, 175])),
        ("BEFORE: NEON RGB (800T)", &b_n_cine, Rgb([255, 175, 130])),
        ("AFTER #1+#3: NEON RGB", &n_cine, Rgb([155, 240, 175])),
        ("BEFORE: YUYV WHITE CORE", &b_n_yuyv, Rgb([255, 175, 130])),
        (
            "AFTER #1+#3+#4: YUYV CORE",
            &n_yuyv_rgb,
            Rgb([155, 240, 175]),
        ),
    ];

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
    let out_path = root.join("docs/media/pr_halation_v2_ablation.png");
    canvas.save(&out_path).unwrap();
    println!("Wrote {} ({}x{})", out_path.display(), out_w, out_h);

    // 2. Save 2x2 before/after frames for animated toggle GIF (docs/media/pr_halation_v2_toggle.gif).
    let make_2x2 = |banner_tag: &str,
                    accent: Rgb<u8>,
                    t0: &[u8],
                    t1: &[u8],
                    t2: &[u8],
                    t3: &[u8]|
     -> RgbImage {
        let fw = 2 * W;
        let fh = 2 * (H + HDR);
        let mut img = RgbImage::from_pixel(fw, fh, Rgb([18, 19, 22]));
        let quads = [
            (format!("{banner_tag}: CINE 800T"), t0),
            (format!("{banner_tag}: ANAM BLUE"), t1),
            (format!("{banner_tag}: NEON RGB"), t2),
            (format!("{banner_tag}: YUYV WHITE CORE"), t3),
        ];
        for (idx, (lbl, buf)) in quads.iter().enumerate() {
            let col = (idx as u32) % 2;
            let row = (idx as u32) / 2;
            let x0 = col * W;
            let y0 = row * (H + HDR);
            for y in y0..y0 + HDR {
                for x in x0..x0 + W {
                    img.put_pixel(x, y, Rgb([26, 28, 33]));
                }
            }
            draw_label(&mut img, x0 + 8, y0 + 8, lbl, accent);
            for y in 0..H {
                for x in 0..W {
                    let p = ((y * W + x) * 3) as usize;
                    img.put_pixel(x0 + x, y0 + HDR + y, Rgb([buf[p], buf[p + 1], buf[p + 2]]));
                }
            }
        }
        img
    };
    make_2x2(
        "BEFORE V1",
        Rgb([255, 175, 130]),
        &b_g_cine,
        &b_g_anam,
        &b_n_cine,
        &b_n_yuyv,
    )
    .save(cache_dir.join("frame_0.png"))
    .unwrap();
    make_2x2(
        "AFTER V2",
        Rgb([155, 240, 175]),
        &g_cine,
        &g_anam,
        &n_cine,
        &n_yuyv_rgb,
    )
    .save(cache_dir.join("frame_1.png"))
    .unwrap();

    // 3. Glitch Rack 4-workload benchmark showcase (exact 4 masks locked by bench_fx_opt.py).
    let mural_img =
        image::open(root.join("docs/media/fuji_samples/fuji_mural_classic_neg_strong.jpg"))
            .unwrap()
            .to_rgb8();
    let mural = image::imageops::resize(&mural_img, W, H, FilterType::Lanczos3).into_raw();
    let run_glitch = |mask: u32| {
        let mut buf = mural.clone();
        let rack = GlitchRack {
            enabled_mask: mask,
            seed: 0x1337,
            ..GlitchRack::default()
        };
        apply_glitch_rack_rgb8(&mut buf, W as usize, H as usize, rack);
        buf
    };
    let g_bent = run_glitch((1 << 5) | (1 << 8) | (1 << 2));
    let g_dig = run_glitch((1 << 0) | (1 << 1) | (1 << 4));
    let g_ana = run_glitch((1 << 7) | (1 << 9) | (1 << 10));
    let g_warp = run_glitch((1 << 14) | (1 << 15) | (1 << 17));
    let g_tiles: [(&str, &[u8], Rgb<u8>); 4] = [
        ("BENT CMOS (58 INSN/PX)", &g_bent, Rgb([255, 214, 130])),
        ("DIGITAL 3-STAGE (62)", &g_dig, Rgb([255, 214, 130])),
        ("ANALOG 3-STAGE (112)", &g_ana, Rgb([255, 214, 130])),
        ("WARP 3-STAGE (354)", &g_warp, Rgb([255, 145, 130])),
    ];
    let mut g_canvas = RgbImage::from_pixel(4 * W, H + HDR, Rgb([18, 19, 22]));
    for (idx, (lbl, buf, accent)) in g_tiles.iter().enumerate() {
        let x0 = (idx as u32) * W;
        for y in 0..HDR {
            for x in x0..x0 + W {
                g_canvas.put_pixel(x, y, Rgb([26, 28, 33]));
            }
        }
        draw_label(&mut g_canvas, x0 + 8, 8, lbl, *accent);
        for y in 0..H {
            for x in 0..W {
                let p = ((y * W + x) * 3) as usize;
                g_canvas.put_pixel(x0 + x, HDR + y, Rgb([buf[p], buf[p + 1], buf[p + 2]]));
            }
        }
    }
    let g_out = root.join("docs/media/pr_glitch_bench_workloads.png");
    g_canvas.save(&g_out).unwrap();
    println!("Wrote {} ({}x{})", g_out.display(), 4 * W, H + HDR);
}
