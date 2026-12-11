//! Interactive macOS desktop simulator and headless E2E runner for GM-STORM1.

use std::path::PathBuf;

use gm1_sim::harness::{generate_test_scene_rgb, load_photo_rgb, SimHarness, VirtualSdCard};
use gm1_ui_core::PhysicalButton;
use gm1_ui_theme::{OSD_HEIGHT, OSD_WIDTH};
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let headless = args.iter().any(|a| a == "--headless");
    let sim_latency = args.iter().any(|a| a == "--sim-latency");
    let record_demo = args
        .windows(2)
        .find(|w| w[0] == "--record-demo")
        .map(|w| PathBuf::from(&w[1]));
    let export_stills = args
        .windows(2)
        .find(|w| w[0] == "--export-stills")
        .map(|w| PathBuf::from(&w[1]));
    let export_sd = args
        .windows(2)
        .find(|w| w[0] == "--export-sd")
        .map(|w| PathBuf::from(&w[1]));
    let load_luts: Vec<PathBuf> = args
        .windows(2)
        .filter(|w| matches!(w[0].as_str(), "--load-cube" | "--load-lut" | "--load-hald"))
        .map(|w| PathBuf::from(&w[1]))
        .collect();
    let img_path = args
        .windows(2)
        .find(|w| w[0] == "--image")
        .map(|w| PathBuf::from(&w[1]));

    let source_rgb = match img_path {
        Some(ref p) => load_photo_rgb(p).unwrap_or_else(|e| {
            eprintln!(
                "Failed to load {}: {e}; using synthetic test chart",
                p.display()
            );
            generate_test_scene_rgb()
        }),
        None => generate_test_scene_rgb(),
    };

    let mut sim = SimHarness::new(source_rgb, VirtualSdCard::with_default_luts());
    sim.simulate_gm1_latency = sim_latency;

    for lut_path in &load_luts {
        match sim.import_lut_file(lut_path) {
            Ok(name) => println!("Loaded LUT '{name}' from {}", lut_path.display()),
            Err(e) => eprintln!("Failed to load LUT {}: {e}", lut_path.display()),
        }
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

    let mut window = Window::new(
        "GM-STORM1 Studio (Arrows=D-pad, [/]=Dial, Q=QMenu, S=Slot, F=Fn1 Hold, D=Disp, B=Split, E=Export SD)",
        OSD_WIDTH as usize,
        OSD_HEIGHT as usize,
        WindowOptions::default(),
    )
    .expect("unable to open simulator window");
    window.set_target_fps(60);

    let mut mouse_was_down = false;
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
            (Key::Backspace, PhysicalButton::Playback),
            (Key::Escape, PhysicalButton::Playback),
        ];
        for (k, btn) in key_map {
            if window.is_key_pressed(k, KeyRepeat::No) {
                sim.press_button(btn);
            }
        }
        if window.is_key_pressed(Key::F, KeyRepeat::No) {
            sim.hold_button(PhysicalButton::Fn1);
        }
        if window.is_key_pressed(Key::B, KeyRepeat::No) {
            sim.toggle_split_compare();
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
