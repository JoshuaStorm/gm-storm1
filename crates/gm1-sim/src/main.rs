//! Interactive macOS desktop simulator and headless E2E runner for GM-STORM1.

use std::path::PathBuf;
use std::time::Instant;

use gm1_sim::harness::{generate_test_scene_rgb, load_photo_rgb, SimHarness, VirtualSdCard};
use gm1_sim::raw::{decode_raw_to_linear, decode_raw_to_linear_sized, is_raw_extension};
use gm1_ui_core::PhysicalButton;
use gm1_ui_theme::{OSD_HEIGHT, OSD_WIDTH};
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};

fn source_error(path: &std::path::Path, error: impl std::fmt::Display) -> ! {
    eprintln!("Could not decode {} ({error})", path.display());
    std::process::exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let option = |flag: &str| {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| PathBuf::from(&w[1]))
    };
    let capture_dir = option("--capture-dir");
    let resume = option("--resume-shot");
    let headless = args.iter().any(|a| a == "--headless");
    let bench_raw = args.iter().any(|a| a == "--bench-raw");
    let sim_latency = args.iter().any(|a| a == "--sim-latency");
    let record_demo = args
        .windows(2)
        .find(|w| w[0] == "--record-demo")
        .map(|w| PathBuf::from(&w[1]));
    let record_splash = args
        .windows(2)
        .find(|w| w[0] == "--record-splash")
        .map(|w| PathBuf::from(&w[1]));
    let export_stills = args
        .windows(2)
        .find(|w| w[0] == "--export-stills")
        .map(|w| PathBuf::from(&w[1]));
    let export_sd = args
        .windows(2)
        .find(|w| w[0] == "--export-sd")
        .map(|w| PathBuf::from(&w[1]));
    let grain_sheet = args
        .windows(2)
        .find(|w| w[0] == "--grain-sheet")
        .map(|w| PathBuf::from(&w[1]));
    let recipe_sheet = args
        .windows(2)
        .find(|w| w[0] == "--recipe-sheet")
        .map(|w| PathBuf::from(&w[1]));
    let styles_grid = args
        .windows(2)
        .find(|w| w[0] == "--styles-grid")
        .map(|w| PathBuf::from(&w[1]));
    let grain_showcase = args
        .windows(2)
        .find(|w| w[0] == "--grain-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let grain_profiles_showcase = args
        .windows(2)
        .find(|w| w[0] == "--grain-profiles-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let grain_levels_showcase = args
        .windows(2)
        .find(|w| w[0] == "--grain-levels-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let grain_motion_frames = args
        .windows(2)
        .find(|w| w[0] == "--grain-motion-frames")
        .map(|w| PathBuf::from(&w[1]));
    let live_vs_capture = args
        .windows(2)
        .find(|w| w[0] == "--live-vs-capture")
        .map(|w| PathBuf::from(&w[1]));
    let halation_showcase = args
        .windows(2)
        .find(|w| w[0] == "--halation-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let halation_lab_showcase = args
        .windows(2)
        .find(|w| w[0] == "--halation-lab-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let glitch_showcase = args
        .windows(2)
        .find(|w| w[0] == "--glitch-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let warp_showcase = args
        .windows(2)
        .find(|w| w[0] == "--warp-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let analog_fx_showcase = args
        .windows(2)
        .find(|w| w[0] == "--analog-fx-showcase")
        .map(|w| PathBuf::from(&w[1]));
    let validate_lut = args
        .windows(2)
        .find(|w| w[0] == "--validate-lut")
        .map(|w| PathBuf::from(&w[1]));
    let clone_roll = args
        .windows(2)
        .find(|w| w[0] == "--clone-roll")
        .map(|w| w[1].clone());
    let clone_out = args
        .windows(2)
        .find(|w| w[0] == "--clone-out")
        .map(|w| PathBuf::from(&w[1]));
    let bench_isp = args
        .windows(2)
        .find(|w| w[0] == "--bench-isp")
        .map(|w| PathBuf::from(&w[1]));
    let compare_grain_ref = args
        .windows(2)
        .find(|w| w[0] == "--compare-grain-ref")
        .map(|w| PathBuf::from(&w[1]));
    let bench_grain = args.iter().any(|a| a == "--bench-grain");
    let load_luts: Vec<PathBuf> = args
        .windows(2)
        .filter(|w| matches!(w[0].as_str(), "--load-cube" | "--load-lut" | "--load-hald"))
        .map(|w| PathBuf::from(&w[1]))
        .collect();
    let img_path = args
        .windows(2)
        .find(|w| w[0] == "--image")
        .map(|w| PathBuf::from(&w[1]));

    let t_load = Instant::now();
    let mut sim = match img_path.as_deref() {
        Some(path) if is_raw_extension(path) => {
            let preview = decode_raw_to_linear(path).unwrap_or_else(|e| source_error(path, e));
            if bench_raw {
                println!(
                    "Preview decode took {:.2} ms",
                    t_load.elapsed().as_secs_f64() * 1000.0
                );
            }
            if !headless || capture_dir.is_some() {
                let full = decode_raw_to_linear_sized(path, 2160, 1440)
                    .unwrap_or_else(|e| source_error(path, e));
                SimHarness::new_with_fullres_raw(preview, full, VirtualSdCard::with_default_luts())
            } else {
                SimHarness::new_with_raw(preview, VirtualSdCard::with_default_luts())
            }
        }
        Some(path) if !headless || capture_dir.is_some() => {
            let image = image::open(path)
                .unwrap_or_else(|e| source_error(path, e))
                .to_rgb8();
            SimHarness::new_with_fullres_rgb(
                image.width() as usize,
                image.height() as usize,
                image.into_raw(),
                VirtualSdCard::with_default_luts(),
            )
        }
        Some(path) => SimHarness::new(
            load_photo_rgb(path).unwrap_or_else(|e| source_error(path, e)),
            VirtualSdCard::with_default_luts(),
        ),
        None => SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        ),
    };
    sim.simulate_gm1_latency = sim_latency;
    if let Some(path) = args.windows(2).find(|pair| pair[0] == "--lab-showcase") {
        sim.hold_button(PhysicalButton::Display);
        sim.rotate_dial(3);
        sim.press_button(PhysicalButton::Display);
        sim.rotate_dial(3);
        sim.tap(610, 175);
        sim.rotate_dial(3);
        sim.framebuffer()
            .save_png(std::path::Path::new(&path[1]))
            .expect("save Analog Lab showcase");
        return;
    }

    if bench_raw {
        let iters = 30usize;
        let t0 = Instant::now();
        for i in 0..iters {
            sim.ui.exposure.ev_thirds = ((i as i8) % 7) - 3;
            sim.render_frame();
        }
        let ms = (t0.elapsed().as_secs_f64() * 1000.0) / iters as f64;
        println!(
            "Linear RAW + LUT + HUD render_frame avg: {:.2} ms ({:.1} fps)",
            ms,
            1000.0 / ms
        );
    }

    for lut_path in &load_luts {
        match sim.import_lut_file(lut_path) {
            Ok(name) => println!("Loaded LUT '{name}' from {}", lut_path.display()),
            Err(e) => eprintln!("Failed to load LUT {}: {e}", lut_path.display()),
        }
    }

    if let Some(path) = resume {
        sim.resume_shot(&path).unwrap_or_else(|e| {
            eprintln!("Cannot resume shot: {e}");
            std::process::exit(1)
        });
    }
    if let Some(path) = capture_dir {
        if !save_photo(&mut sim, &path) {
            std::process::exit(1);
        }
        return;
    }

    if let Some(ref sd_dir) = export_sd {
        let count = sim
            .export_to_sd_dir(sd_dir)
            .expect("failed to export SD card LUT package");
        println!(
            "Exported {count} files (STORM1_CFG.BIN + .cube LUTs) to {}",
            sd_dir.display()
        );
        if headless && record_demo.is_none() {
            return;
        }
    }

    if let Some(ref sheet_out) = grain_sheet {
        sim.render_grain_comparison_sheet(sheet_out)
            .expect("failed to render grain comparison sheet");
        println!("Rendered grain comparison sheet to {}", sheet_out.display());
        return;
    }

    if let Some(ref sheet_out) = recipe_sheet {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 1440, 960).ok());
        sim.render_recipe_contact_sheet(fullres.as_ref(), sheet_out)
            .expect("failed to render recipe contact sheet");
        println!(
            "Rendered 12-recipe contact sheet to {}",
            sheet_out.display()
        );
        return;
    }

    if let Some(ref grid_out) = styles_grid {
        let p1 = PathBuf::from("tests/raw/_DSC3228.ARW");
        let p2 = PathBuf::from("tests/raw/_DSC2828.ARW");
        let p3 = PathBuf::from("tests/raw/_DSC3489.ARW");
        sim.render_styles_showcase_grid(&[p1.as_path(), p2.as_path(), p3.as_path()], grid_out)
            .expect("failed to render styles showcase grid");
        println!(
            "Rendered 3x6 styles showcase grid to {}",
            grid_out.display()
        );
        return;
    }

    if let Some(ref out_p) = grain_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_grain_modes_showcase(fullres.as_ref(), out_p)
            .expect("failed to render grain modes showcase");
        println!("Rendered grain modes showcase to {}", out_p.display());
        return;
    }

    if let Some(ref out_dir) = grain_motion_frames {
        sim.render_grain_motion_frames(out_dir, 12)
            .expect("failed to render grain motion frames");
        println!("Rendered 12 grain motion frames to {}", out_dir.display());
        return;
    }

    if let Some(ref out_p) = grain_levels_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_grain_levels_showcase(fullres.as_ref(), out_p)
            .expect("failed to render grain levels showcase");
        println!("Rendered grain levels showcase to {}", out_p.display());
        return;
    }

    if let Some(ref out_p) = grain_profiles_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_grain_profiles_showcase(fullres.as_ref(), out_p)
            .expect("failed to render grain profiles showcase");
        println!("Rendered grain profiles showcase to {}", out_p.display());
        return;
    }

    if let Some(ref out_p) = live_vs_capture {
        sim.render_live_vs_capture_comparison(out_p)
            .expect("failed to render live vs capture comparison");
        println!("Rendered live vs capture comparison to {}", out_p.display());
        return;
    }

    if let Some(ref out_p) = halation_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_halation_showcase(fullres.as_ref(), out_p)
            .expect("failed to render halation showcase");
        println!("Rendered halation showcase to {}", out_p.display());
        return;
    }

    if let Some(ref out_p) = halation_lab_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_halation_lab_showcase(fullres.as_ref(), out_p)
            .expect("failed to render halation lab showcase");
        println!("Rendered halation lab showcase to {}", out_p.display());
        return;
    }

    if let Some(ref out_p) = glitch_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_glitch_showcase(fullres.as_ref(), out_p)
            .expect("failed to render glitch showcase");
        println!("Rendered glitch showcase to {}", out_p.display());
        return;
    }

    if let Some(ref out_p) = warp_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_warp_showcase(fullres.as_ref(), out_p)
            .expect("failed to render warp showcase");
        println!("Rendered warp showcase to {}", out_p.display());
        return;
    }

    if let Some(ref out_p) = analog_fx_showcase {
        let fullres = img_path
            .as_ref()
            .filter(|p| is_raw_extension(p))
            .and_then(|p| decode_raw_to_linear_sized(p, 2160, 1440).ok());
        sim.render_analog_fx_showcase(fullres.as_ref(), out_p)
            .expect("failed to render analog fx showcase");
        println!("Rendered analog fx showcase to {}", out_p.display());
        return;
    }

    if let Some(ref lut_p) = validate_lut {
        match sim.validate_lut_file_mode_a(lut_p) {
            Ok((name, mean_de, max_de, rec)) => {
                println!(
                    "{{\"name\":\"{name}\",\"mean_de\":{mean_de:.3},\"max_de\":{max_de:.3},\"recommended_mode\":\"{rec}\"}}"
                );
                return;
            }
            Err(e) => {
                eprintln!("LUT validation failed for {}: {e}", lut_p.display());
                std::process::exit(1);
            }
        }
    }

    if let Some(ref paths_csv) = clone_roll {
        let out_p = clone_out.unwrap_or_else(|| PathBuf::from("build/exports/ROLL_CLONE.cube"));
        let mut frames: Vec<Vec<u8>> = Vec::new();
        for raw_p in paths_csv.split(',').filter(|s| !s.is_empty()) {
            let img = image::open(raw_p)
                .unwrap_or_else(|e| panic!("failed to open reference image {raw_p}: {e}"))
                .to_rgb8();
            frames.push(img.into_raw());
        }
        let slices: Vec<&[u8]> = frames.iter().map(|v| v.as_slice()).collect();
        let title = out_p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("ROLL_CLONE");
        let cube_bytes = gm1_sim::experiments::synthesize_roll_clone_cube_from_rgb(
            title,
            &slices,
            gm1_lut::color_clone::CloneRefinement {
                strength: 0.90,
                split_tone_weight: 0.50,
                highlight_rolloff: 0.25,
            },
        )
        .expect("roll clone synthesis failed");
        if let Some(parent) = out_p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&out_p, &cube_bytes).expect("failed to write .cube");
        match sim.validate_lut_file_mode_a(&out_p) {
            Ok((name, mean_de, max_de, rec)) => {
                println!(
                    "Synthesized roll-clone LUT {} from {} ref(s) -> {} (ModeA mean dE00={:.3}, max={:.3}, rec={})",
                    name,
                    frames.len(),
                    out_p.display(),
                    mean_de,
                    max_de,
                    rec
                );
            }
            Err(e) => {
                eprintln!("Validation failed after roll clone write: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(ref photo_p) = bench_isp {
        let img = image::open(photo_p)
            .unwrap_or_else(|e| panic!("failed to open {}: {e}", photo_p.display()))
            .to_rgb8();
        let reports = gm1_sim::calibration::benchmark_isp_on_photo(img.as_raw());
        println!(
            "Real-photo ModeA_HybridIsp benchmark on {} ({}x{}):",
            photo_p.display(),
            img.width(),
            img.height()
        );
        for r in reports {
            println!(
                "  {:<28} ModeA dE00={:.3} (p95={:.3} max={:.3} PSNR={:.2}dB) | ModeB vs f64 dE00={:.3} (max={:.3} PSNR={:.2}dB) | ModeC live-vs-still={:.3} | rec={}",
                r.label,
                r.mean_de00,
                r.p95_de00,
                r.max_de00,
                r.psnr_db,
                r.mode_b_mean_de00,
                r.mode_b_max_de00,
                r.mode_b_psnr_db,
                r.mode_c_live_vs_still_de00,
                r.recommended_mode
            );
        }
        return;
    }

    if let Some(ref ref_p) = compare_grain_ref {
        let img = image::open(ref_p)
            .unwrap_or_else(|e| panic!("failed to open {}: {e}", ref_p.display()))
            .to_rgb8();
        let (bx, by, patch) = gm1_sim::calibration::extract_smoothest_midtone_patch(
            img.as_raw(),
            img.width() as usize,
            img.height() as usize,
            128,
        );
        let ref_sig = gm1_sim::calibration::analyze_grain_patch(&patch, 128, 128);
        println!(
            "Reference grain patch {} @ ({},{}) [128x128]: meanY={:.1} | sigmaY={:.2} | sigmaC={:.2} (ratio={:.2}) | R1_h={:.2} R1_v={:.2} | PSD low/mid/high={:.2}/{:.2}/{:.2} | FFT_p2m={:.2}",
            ref_p.display(),
            bx,
            by,
            ref_sig.mean_luma,
            ref_sig.sigma_y,
            ref_sig.sigma_c,
            ref_sig.chroma_ratio,
            ref_sig.lag1_h,
            ref_sig.lag1_v,
            ref_sig.psd_low,
            ref_sig.psd_mid,
            ref_sig.psd_high,
            ref_sig.peak_to_mean_fft
        );
        let matches = gm1_sim::calibration::match_grain_reference(ref_sig);
        println!("Top 5 closest GM-STORM1 grain matches:");
        for m in matches.iter().take(5) {
            println!(
                "  dist={:.3} | {} / {:?} / {:?} | sigmaY={:.2} chromaRatio={:.2} R1={:.2} PSD={:.2}/{:.2}/{:.2}",
                m.distance,
                m.label,
                m.strength,
                m.size,
                m.signature.sigma_y,
                m.signature.chroma_ratio,
                m.signature.lag1_h,
                m.signature.psd_low,
                m.signature.psd_mid,
                m.signature.psd_high
            );
        }
        return;
    }

    if bench_grain {
        let rows = gm1_sim::calibration::benchmark_all_grain_profiles();
        println!("GM-STORM1 Film Grain Zone I–IX RMS & Spectral Benchmark (Strong):");
        println!(
            "  {:<28} | {:>5} {:>5} {:>5} {:>5} {:>5} | {:>5} {:>5} | {:>14} | {:>4}",
            "Profile",
            "Z1(16)",
            "Z3(80)",
            "Z5(144)",
            "Z7(208)",
            "Z9(252)",
            "R1_h",
            "Ch/Y",
            "PSD L/M/H",
            "FFT"
        );
        for r in rows {
            let s = r.midtone_sig;
            println!(
                "  {:<28} | {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} | {:>5.2} {:>5.2} | {:.2}/{:.2}/{:.2} | {:>4.2}",
                r.label,
                r.zone_sigma_y[0],
                r.zone_sigma_y[2],
                r.zone_sigma_y[4],
                r.zone_sigma_y[6],
                r.zone_sigma_y[8],
                s.lag1_h,
                s.chroma_ratio,
                s.psd_low,
                s.psd_mid,
                s.psd_high,
                s.peak_to_mean_fft
            );
        }
        return;
    }

    if let Some(ref splash_dir) = record_splash {
        std::fs::create_dir_all(splash_dir).expect("failed to create splash output dir");
        sim.ui.start_splash();
        let mut key_frames: Vec<Vec<u8>> = Vec::new();
        for f in 0..gm1_ui_core::SPLASH_TOTAL_FRAMES {
            sim.render_frame();
            let png_path = splash_dir.join(format!("splash_{f:02}.png"));
            sim.framebuffer()
                .save_png(&png_path)
                .expect("failed to write splash frame PNG");
            if matches!(f, 0 | 12 | 16 | 28 | 44) {
                let mut rgb = Vec::with_capacity((OSD_WIDTH * OSD_HEIGHT * 3) as usize);
                for px in sim.framebuffer().to_argb32() {
                    rgb.push(((px >> 16) & 0xFF) as u8);
                    rgb.push(((px >> 8) & 0xFF) as u8);
                    rgb.push((px & 0xFF) as u8);
                }
                key_frames.push(rgb);
            }
            sim.ui.tick_splash();
        }
        // Stitch 5 key frames into a horizontal storyboard strip (1800x240 half-scale)
        let tile_w = (OSD_WIDTH / 2) as usize;
        let tile_h = (OSD_HEIGHT / 2) as usize;
        let strip_w = tile_w * key_frames.len();
        let mut strip = vec![0u8; strip_w * tile_h * 3];
        for (i, rgb) in key_frames.iter().enumerate() {
            for y in 0..tile_h {
                for x in 0..tile_w {
                    let src = ((y * 2) * OSD_WIDTH as usize + (x * 2)) * 3;
                    let dst = (y * strip_w + i * tile_w + x) * 3;
                    strip[dst..dst + 3].copy_from_slice(&rgb[src..src + 3]);
                }
            }
        }
        let strip_path = splash_dir.join("splash_storyboard.png");
        let img = image::RgbImage::from_raw(strip_w as u32, tile_h as u32, strip)
            .expect("valid storyboard dimensions");
        img.save(&strip_path).expect("failed to save storyboard");
        println!(
            "Rendered {} splash frames + storyboard to {}",
            gm1_ui_core::SPLASH_TOTAL_FRAMES,
            splash_dir.display()
        );
        return;
    }

    if let Some(ref out_raw) = record_demo {
        let frames = sim
            .record_demo_rgb24(out_raw, export_stills.as_deref())
            .expect("failed to record demo frames");
        println!(
            "Recorded {frames} frames (720x480 RGB24) to {}",
            out_raw.display()
        );
        return;
    }

    if headless {
        println!(
            "gm1-sim headless OK | active_lut={} | frame_hash=0x{:016x}",
            sim.view_model().active_lut_name.as_str(),
            sim.framebuffer().pixel_hash()
        );
        return;
    }

    // Build live photo/RAW playlist (`--image` + `tests/raw/*` + `tests/testImage.jpeg`)
    let mut photo_playlist: Vec<PathBuf> = Vec::new();
    if let Some(ref p) = img_path {
        photo_playlist.push(p.clone());
    }
    if let Ok(rd) = std::fs::read_dir("tests/raw") {
        let mut raws: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_raw_extension(p))
            .collect();
        raws.sort();
        for r in raws {
            if !photo_playlist.contains(&r) {
                photo_playlist.push(r);
            }
        }
    }
    let fallback_jpg = PathBuf::from("tests/testImage.jpeg");
    if fallback_jpg.is_file() && !photo_playlist.contains(&fallback_jpg) {
        photo_playlist.push(fallback_jpg);
    }
    let mut photo_idx = 0usize;

    let mut window = Window::new(
        "GM-STORM1 Studio (Arrows=D-pad, [/]=Dial, Q=QMenu, S=Slot, F=Fn1, D=Disp, A=Lab, V=Zone, B=Split, Z=2xLoupe, H=Perf, N/P=Photo, X=PNG, E=SD)",
        OSD_WIDTH as usize,
        OSD_HEIGHT as usize,
        WindowOptions::default(),
    )
    .expect("unable to open simulator window");
    window.set_target_fps(60);

    sim.ui.start_splash();
    let mut splash_tick_div: u8 = 0;
    let mut mouse_was_down = false;
    let mut drift_frame_div: u8 = 0;
    while window.is_open() {
        let key_map = [
            (Key::Up, PhysicalButton::DpadUp),
            (Key::Down, PhysicalButton::DpadDown),
            (Key::Left, PhysicalButton::DpadLeft),
            (Key::Right, PhysicalButton::DpadRight),
            (Key::Enter, PhysicalButton::MenuSet),
            (Key::Q, PhysicalButton::Fn2QMenu),
            (Key::D, PhysicalButton::Display),
            (Key::S, PhysicalButton::RearDialPush),
            (Key::Space, PhysicalButton::ShutterHalfPress),
            (Key::Backspace, PhysicalButton::Playback),
            (Key::Escape, PhysicalButton::Playback),
        ];
        for (k, btn) in key_map {
            if window.is_key_pressed(k, KeyRepeat::No) {
                sim.press_button(btn);
            }
        }
        // Advance 30 fps splash every 2nd 60 fps window tick (0.5 s total)
        if sim.ui.active_screen == gm1_ui_core::ActiveScreen::StartupSplash {
            splash_tick_div = splash_tick_div.wrapping_add(1);
            if splash_tick_div & 1 == 0 {
                sim.ui.tick_splash();
                sim.render_frame();
            }
        }
        if window.is_key_pressed(Key::F, KeyRepeat::No) {
            sim.hold_button(PhysicalButton::Fn1);
        }
        if window.is_key_pressed(Key::B, KeyRepeat::No) {
            sim.toggle_split_compare();
        }
        if window.is_key_pressed(Key::Z, KeyRepeat::No) {
            sim.toggle_loupe_zoom();
        }
        if window.is_key_pressed(Key::H, KeyRepeat::No) {
            sim.toggle_perf_overlay();
        }
        if window.is_key_pressed(Key::K, KeyRepeat::No) {
            sim.toggle_zebra();
        }
        if window.is_key_pressed(Key::T, KeyRepeat::No) {
            sim.ui.cycle_ui_palette();
            sim.render_frame();
        }
        if window.is_key_pressed(Key::R, KeyRepeat::No) {
            sim.reset_active_sliders();
        }
        if window.is_key_pressed(Key::N, KeyRepeat::No) && !photo_playlist.is_empty() {
            photo_idx = (photo_idx + 1) % photo_playlist.len();
            let p = &photo_playlist[photo_idx];
            match sim.set_source_photo(p) {
                Ok(()) => println!("Loaded photo: {}", p.display()),
                Err(e) => eprintln!("Failed to load {}: {e}", p.display()),
            }
        }
        if window.is_key_pressed(Key::P, KeyRepeat::No) && !photo_playlist.is_empty() {
            photo_idx = (photo_idx + photo_playlist.len() - 1) % photo_playlist.len();
            let p = &photo_playlist[photo_idx];
            match sim.set_source_photo(p) {
                Ok(()) => println!("Loaded photo: {}", p.display()),
                Err(e) => eprintln!("Failed to load {}: {e}", p.display()),
            }
        }
        if window.is_key_pressed(Key::K, KeyRepeat::No) {
            sim.ui.cycle_focus_peaking();
            sim.render_frame();
        }
        if window.is_key_pressed(Key::A, KeyRepeat::No) {
            sim.hold_button(PhysicalButton::Display);
        }
        if window.is_key_pressed(Key::V, KeyRepeat::No) {
            sim.ui.toggle_zone_focus();
            sim.render_frame();
        }
        if window.is_key_pressed(Key::L, KeyRepeat::No) {
            let res = sim.handle_clone_look_shortcut("CLONED_LOOK");
            println!(
                "COLOR CLONE synthesized 33^3 LUT ({} ref(s), hash {:016x}) -> 0ms hardware ISP!",
                res.target_count, res.lut_hash
            );
        }
        if window.is_key_pressed(Key::C, KeyRepeat::No) {
            save_photo(&mut sim, std::path::Path::new("build/shots"));
        }
        if window.is_key_pressed(Key::P, KeyRepeat::No) {
            if let Some(proof) =
                gm1_sim::experiments::render_print_proof_crop(&mut sim, 0.5, 0.5, 360, 240)
            {
                let out_dir = PathBuf::from("build/exports");
                let _ = std::fs::create_dir_all(&out_dir);
                let path = out_dir.join("print_proof_1to1.png");
                if let Some(img) = image::RgbImage::from_raw(
                    proof.width as u32,
                    proof.height as u32,
                    proof.capture_proof_rgb,
                ) {
                    if img.save(&path).is_ok() {
                        println!(
                            "1:1 Print Proof ({}x{} from {}x{}) saved to {}",
                            proof.width,
                            proof.height,
                            proof.full_dimensions.0,
                            proof.full_dimensions.1,
                            path.display()
                        );
                    }
                }
            }
        }
        if window.is_key_pressed(Key::K, KeyRepeat::No) {
            match gm1_sim::experiments::freeze_accident_recipe(&mut sim, "ACCIDENT_SNAP") {
                Ok((recipe, report)) => {
                    let out_dir = PathBuf::from("build/exports");
                    let _ = std::fs::create_dir_all(&out_dir);
                    let path = out_dir.join(format!("accident_{:04x}.gm1r", report.locked_seed));
                    if let Err(e) = recipe.write_atomic(&path) {
                        eprintln!("Failed to save frozen accident recipe: {e:?}");
                    } else {
                        println!(
                            "KEEP THIS ACCIDENT saved {} (seed=0x{:04x}, history_dependent={})",
                            path.display(),
                            report.locked_seed,
                            report.has_history_dependence
                        );
                        for reason in &report.non_reconstructible_reasons {
                            println!("  note: {reason}");
                        }
                    }
                }
                Err(e) => eprintln!("Keep-this-accident failed: {e:?}"),
            }
        }
        if sim.ui.capture_busy_frames > 0 {
            sim.ui.tick_capture_progress();
            sim.render_frame();
        }
        drift_frame_div = drift_frame_div.wrapping_add(1);
        if drift_frame_div.is_multiple_of(6)
            && (sim.ui.tick_live_drift()
                || sim.ui.active_slot().lab.animated()
                || sim.ui.studio().animated())
        {
            sim.render_frame();
        }
        if window.is_key_pressed(Key::X, KeyRepeat::No) {
            match sim.export_current_frame_png(&PathBuf::from("build/exports")) {
                Ok(p) => println!("Exported PNG frame to {}", p.display()),
                Err(e) => eprintln!("PNG export failed: {e}"),
            }
        }
        if window.is_key_pressed(Key::E, KeyRepeat::No) {
            let out = PathBuf::from("build/sd_export");
            match sim.export_to_sd_dir(&out) {
                Ok(n) => println!("Exported {n} SD files to {}", out.display()),
                Err(e) => eprintln!("SD export failed: {e}"),
            }
        }
        if window.is_key_pressed(Key::LeftBracket, KeyRepeat::Yes)
            || window.is_key_pressed(Key::Minus, KeyRepeat::Yes)
        {
            sim.rotate_dial(-1);
        }
        if window.is_key_pressed(Key::RightBracket, KeyRepeat::Yes)
            || window.is_key_pressed(Key::Equal, KeyRepeat::Yes)
        {
            sim.rotate_dial(1);
        }

        let mouse_down = window.get_mouse_down(MouseButton::Left);
        if mouse_down && !mouse_was_down {
            if let Some((mx, my)) = window.get_mouse_pos(MouseMode::Clamp) {
                sim.tap(mx as u16, my as u16);
            }
        }
        mouse_was_down = mouse_down;

        let argb = sim.framebuffer().to_argb32();
        window
            .update_with_buffer(&argb, OSD_WIDTH as usize, OSD_HEIGHT as usize)
            .expect("window update failed");
    }
}

fn save_photo(sim: &mut SimHarness, root: &std::path::Path) -> bool {
    let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        eprintln!("Invalid system time");
        return false;
    };
    match sim.save_shot(root, now.as_nanos()) {
        Ok(saved) => {
            println!(
                "Saved {} (~{} ms estimated 16 MP processing)",
                saved.directory.display(),
                sim.ui.estimated_shot_ms()
            );
            for warning in saved.warnings {
                eprintln!("Photo saved with warning: {warning}");
            }
            true
        }
        Err(e) => {
            eprintln!("Shutter unavailable or save failed: {e}");
            false
        }
    }
}
