//! Renders deterministic simulator UI workflow screens and clean shutter captures into `docs/media/ui-workflow/`.

use std::path::Path;

use gm1_sim::harness::{SimHarness, VirtualSdCard};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use gm1_ui_core::PhysicalButton;
use gm1_ui_theme::{OSD_HEIGHT, OSD_WIDTH};
use image::{ImageBuffer, Rgb};

const W: usize = OSD_WIDTH as usize;
const H: usize = OSD_HEIGHT as usize;
const GAP: usize = 12;

fn save_rgb(path: &Path, w: usize, h: usize, rgb: Vec<u8>) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let img: ImageBuffer<Rgb<u8>, _> = ImageBuffer::from_raw(w as u32, h as u32, rgb).unwrap();
    img.save(path).unwrap();
}

fn save_grid_2x2(path: &Path, tiles: [&[u8]; 4]) {
    let gw = W * 2 + GAP * 3;
    let gh = H * 2 + GAP * 3;
    let mut canvas = vec![16u8; gw * gh * 3];
    for (idx, tile) in tiles.iter().enumerate() {
        let c = idx % 2;
        let r = idx / 2;
        let ox = GAP + c * (W + GAP);
        let oy = GAP + r * (H + GAP);
        for y in 0..H {
            let src = y * W * 3;
            let dst = ((oy + y) * gw + ox) * 3;
            canvas[dst..dst + W * 3].copy_from_slice(&tile[src..src + W * 3]);
        }
    }
    save_rgb(path, gw, gh, canvas);
}

fn main() {
    let out_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/media/ui-workflow");
    let frames_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/ui-workflow/frames");
    let count = render_ui_workflow_artifacts(&out_dir, &frames_dir);
    println!(
        "Wrote P0 + P1 + P2 UI workflow media to {} and {} walkthrough frames to {}",
        out_dir.display(),
        count,
        frames_dir.display()
    );
}

fn render_ui_workflow_artifacts(out_dir: &Path, frames_dir: &Path) -> usize {
    let scene = generate_scene_rgb(PhotoScene::Daylight, W, H);
    let mut sim = SimHarness::new(scene, VirtualSdCard::with_default_luts());

    // 1. LiveView Full HUD with active ISO target clearly marked before turning the dial.
    sim.press_button(PhysicalButton::Fn2QMenu);
    sim.tap(420, 76 + 3 * 42 + 12); // CLASSIC_NEG
    sim.press_button(PhysicalButton::Playback);
    sim.press_button(PhysicalButton::DpadUp); // ISO active
    let frame_live_full = sim.framebuffer().rgb.clone();

    // 2. LiveView Minimal HUD with active EV Comp target visible.
    sim.press_button(PhysicalButton::DpadRight); // EV Comp
    sim.rotate_dial(2); // +0.6 EV
    sim.press_button(PhysicalButton::Display); // Minimal HUD
    let frame_live_min = sim.framebuffer().rgb.clone();
    sim.press_button(PhysicalButton::Display); // Clean
    sim.press_button(PhysicalButton::Display); // Full

    // 3. Editor active row with left accent bar, > cursor, < value >, and SET/RST scope footer.
    sim.press_button(PhysicalButton::DpadLeft); // Editor
    sim.press_button(PhysicalButton::DpadDown); // Opacity
    sim.rotate_dial(-5); // 75%
    let frame_editor = sim.framebuffer().rgb.clone();

    // 4. Studio SHOOTING page with active row highlight and SET:NEW ROLL | RST PG footer.
    sim.press_button(PhysicalButton::ShutterHalfPress);
    sim.hold_button(PhysicalButton::Display); // Lab
    sim.hold_button(PhysicalButton::Display); // Studio
    sim.ui.studio_cursor = 164; // New roll on SHOOTING page
    sim.render_frame();
    let frame_studio = sim.framebuffer().rgb.clone();

    // Half-press back to live view and capture clean shutter still (no HUD/menu pixels).
    sim.press_button(PhysicalButton::ShutterHalfPress);
    sim.shot_counter = 42;
    assert!(sim.trigger_shutter_capture());
    let clean = sim.last_capture.as_ref().unwrap().clone();

    save_grid_2x2(
        &out_dir.join("p0_controls_grid.png"),
        [
            &frame_live_full,
            &frame_live_min,
            &frame_editor,
            &frame_studio,
        ],
    );
    save_rgb(
        &out_dir.join("p0_clean_capture.png"),
        clean.width,
        clean.height,
        clean.rgb,
    );

    // --- P1: Connected tools, comparison cues, scope IN/GRADE, isolated recipe banner, & 2-action Save ---
    let hc_scene = generate_scene_rgb(PhotoScene::HighContrast, W, H);
    let mut sim1 = SimHarness::new(hc_scene, VirtualSdCard::with_default_luts());
    sim1.press_button(PhysicalButton::Fn2QMenu);
    sim1.tap(420, 76 + 3 * 42 + 12); // CLASSIC_NEG
    sim1.press_button(PhysicalButton::MenuSet); // Editor
    sim1.press_button(PhysicalButton::DpadDown); // Opacity
    sim1.rotate_dial(-5); // 75%
    sim1.press_button(PhysicalButton::DpadDown); // Contrast
    sim1.rotate_dial(4); // +20

    // Panel 1: Linked Grain -> Studio HALATION + GRAIN with prerequisite ON cue
    sim1.ui.set_editor_tab(gm1_ui_core::EditorTab::Fx);
    sim1.ui.editor_field = gm1_ui_core::LutEditorField::GrainAlgo;
    sim1.press_button(PhysicalButton::MenuSet); // 1-action jump -> Studio 175
    sim1.press_button(PhysicalButton::Fn2QMenu); // Enable Grain prerequisite
    sim1.rotate_dial(1); // Plate
    let p1_linked_studio = sim1.framebuffer().rgb.clone();

    // Panel 2: Split comparison (ORIG | GRADE) + SCOPE:GRADE waveform readout
    sim1.press_button(PhysicalButton::Playback); // Back to Editor GrainAlgo
    sim1.press_button(PhysicalButton::Display); // 1-action jump to SaveCustomSlot
    let p1_save_dest = sim1.framebuffer().rgb.clone();
    sim1.press_button(PhysicalButton::MenuSet); // Confirm Save C1
    sim1.press_button(PhysicalButton::ShutterHalfPress);
    sim1.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAD_ND] = 4;
    sim1.ui.studio_mut().0[gm1_ui_core::studio::Studio::SCOPE] = 3; // Waveform
    sim1.ui.studio_mut().0[gm1_ui_core::studio::Studio::SIGNAL_MODE] = 1; // GRADE
    sim1.toggle_split_compare();
    let p1_split_scope = sim1.framebuffer().rgb.clone();

    // Panel 3: Recipe browser showing isolated-look banner while local mask is active
    sim1.toggle_split_compare();
    sim1.ui.studio_mut().0[gm1_ui_core::studio::Studio::SCOPE] = 0;
    sim1.hold_button(PhysicalButton::Display); // Lab
    sim1.hold_button(PhysicalButton::Display); // Studio
    sim1.ui.studio_cursor = 151; // Browser on RECIPES page
    sim1.rotate_dial(1); // Browser ON
    let p1_browser = sim1.framebuffer().rgb.clone();
    sim1.rotate_dial(-1); // Browser OFF
    sim1.press_button(PhysicalButton::ShutterHalfPress);

    sim1.shot_counter = 42;
    assert!(sim1.trigger_shutter_capture());
    let clean1 = sim1.last_capture.as_ref().unwrap().clone();

    save_grid_2x2(
        &out_dir.join("p1_connected_tools_grid.png"),
        [
            &p1_linked_studio,
            &p1_save_dest,
            &p1_split_scope,
            &p1_browser,
        ],
    );
    save_rgb(
        &out_dir.join("p1_clean_capture.png"),
        clean1.width,
        clean1.height,
        clean1.rgb,
    );

    // --- P2: Actionable capture states & First Shoot animated walkthrough GIF ---
    let mut sim2 = SimHarness::new(
        generate_scene_rgb(PhotoScene::Daylight, W, H),
        VirtualSdCard::with_default_luts(),
    );
    let mut gif_frames: Vec<(Vec<u8>, u32)> = Vec::new();
    gif_frames.push((sim2.framebuffer().rgb.clone(), 900));

    // Step 1: Choose CLASSIC_NEG in Q.Menu -> Editor -> Opacity 75%
    sim2.press_button(PhysicalButton::Fn2QMenu);
    sim2.tap(420, 76 + 3 * 42 + 12);
    gif_frames.push((sim2.framebuffer().rgb.clone(), 900));
    sim2.press_button(PhysicalButton::MenuSet);
    sim2.press_button(PhysicalButton::DpadDown);
    sim2.rotate_dial(-5); // 75%
    gif_frames.push((sim2.framebuffer().rgb.clone(), 900));

    // Step 2: Linked Grain -> Studio Plate -> Back -> Split Compare
    sim2.ui.set_editor_tab(gm1_ui_core::EditorTab::Fx);
    sim2.ui.editor_field = gm1_ui_core::LutEditorField::GrainAlgo;
    sim2.rotate_dial(2); // OrganicHalide
    sim2.press_button(PhysicalButton::MenuSet); // Linked Studio 175
    sim2.rotate_dial(1); // Plate
    gif_frames.push((sim2.framebuffer().rgb.clone(), 900));
    sim2.press_button(PhysicalButton::Playback); // Back to Editor GrainAlgo
    sim2.press_button(PhysicalButton::Display); // Jump to SaveCustomSlot
    gif_frames.push((sim2.framebuffer().rgb.clone(), 900));
    sim2.press_button(PhysicalButton::MenuSet); // Save C1

    // Step 3: Half-press to Live View, Split Compare, then Peaking + Zebra + Capture
    sim2.press_button(PhysicalButton::ShutterHalfPress);
    sim2.toggle_split_compare();
    gif_frames.push((sim2.framebuffer().rgb.clone(), 1000));
    sim2.toggle_split_compare();
    sim2.press_button(PhysicalButton::DpadRight);
    sim2.rotate_dial(1); // +0.3 EV
    sim2.ui.cycle_focus_peaking();
    sim2.toggle_zebra();
    gif_frames.push((sim2.framebuffer().rgb.clone(), 900));

    // Capture clean still for walkthrough finale & clean proof
    sim2.shot_counter = 42;
    assert!(sim2.trigger_shutter_capture());
    let first_shoot_clean = sim2.last_capture.as_ref().unwrap().clone();
    save_rgb(
        &out_dir.join("first_shoot_clean_capture.png"),
        first_shoot_clean.width,
        first_shoot_clean.height,
        first_shoot_clean.rgb.clone(),
    );

    // P2 Capture states grid: Writing, Advance Required (Full & Minimal), Roll Full (distinct from Lab Chem)
    sim2.toggle_zebra();
    sim2.ui.focus_peaking = gm1_ui_core::FocusPeakingMode::Off;
    sim2.ui.active_slot_mut().lab.set(52, 1); // 24-frame chemistry cycle
    sim2.ui.studio_mut().0[gm1_ui_core::studio::Studio::ROLL_LIMIT] = 1; // 6-shot limit
    sim2.ui.studio_mut().0[gm1_ui_core::studio::Studio::MANUAL_ADVANCE] = 1;
    sim2.ui.start_capture_progress();
    sim2.render_frame();
    let p2_writing = sim2.framebuffer().rgb.clone();
    gif_frames.push((p2_writing.clone(), 900));
    sim2.ui.finish_capture_progress();

    // Take 1 exposure -> Advance Required (1/6) while Chemistry is 2/24
    assert!(sim2.trigger_shutter_capture());
    sim2.render_frame();
    let p2_advance_full = sim2.framebuffer().rgb.clone();
    gif_frames.push((p2_advance_full.clone(), 1100));

    // Minimal HUD still surfaces the blocked-shutter Advance Required banner!
    sim2.press_button(PhysicalButton::Display); // Minimal HUD
    let p2_advance_min = sim2.framebuffer().rgb.clone();
    sim2.press_button(PhysicalButton::Display); // Clean
    sim2.press_button(PhysicalButton::Display); // Full

    // Fill remaining 5 exposures -> Roll Full (6/6) distinct from Lab Chemistry (7/24)
    for _ in 0..5 {
        sim2.ui.studio_mut().set_advance_lock(false);
        assert!(sim2.trigger_shutter_capture());
    }
    sim2.render_frame();
    let p2_roll_full = sim2.framebuffer().rgb.clone();
    gif_frames.push((first_shoot_clean.rgb.clone(), 1400));

    save_grid_2x2(
        &out_dir.join("p2_capture_states_grid.png"),
        [
            &p2_writing,
            &p2_advance_full,
            &p2_advance_min,
            &p2_roll_full,
        ],
    );

    // Save ordered walkthrough frames under `frames_dir` for GIF assembly
    std::fs::create_dir_all(frames_dir).unwrap();
    let frame_count = gif_frames.len();
    for (idx, (rgb, _ms)) in gif_frames.into_iter().enumerate() {
        save_rgb(&frames_dir.join(format!("frame_{idx:02}.png")), W, H, rgb);
    }
    frame_count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_ui_workflow_media_smoke_test() {
        let root = std::env::temp_dir().join(format!(
            "gm1-ui-workflow-media-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let out_dir = root.join("media");
        let frames_dir = root.join("frames");
        let frame_count = render_ui_workflow_artifacts(&out_dir, &frames_dir);
        assert_eq!(frame_count, 10);

        for name in [
            "p0_controls_grid.png",
            "p0_clean_capture.png",
            "p1_connected_tools_grid.png",
            "p1_clean_capture.png",
            "p2_capture_states_grid.png",
            "first_shoot_clean_capture.png",
        ] {
            let path = out_dir.join(name);
            let img = image::open(&path)
                .unwrap_or_else(|e| panic!("failed to decode {}: {e}", path.display()))
                .to_rgb8();
            if name.ends_with("_grid.png") {
                assert_eq!(
                    img.dimensions(),
                    ((W * 2 + GAP * 3) as u32, (H * 2 + GAP * 3) as u32)
                );
            } else {
                assert_eq!(img.dimensions(), (W as u32, H as u32));
            }
        }
        for idx in 0..frame_count {
            let path = frames_dir.join(format!("frame_{idx:02}.png"));
            assert!(
                path.is_file(),
                "missing walkthrough frame {}",
                path.display()
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
