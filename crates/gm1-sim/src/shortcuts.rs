//! Single-source-of-truth desktop simulator shortcut map and testable event dispatcher.
//!
//! Fixes #75: every desktop key maps to at most one `DesktopAction`. Navigation and
//! display-aid keys never write files or mutate unrelated aids.

use crate::harness::SimHarness;
use gm1_ui_core::PhysicalButton;
use minifb::{Key, KeyRepeat, Window};
use std::path::{Path, PathBuf};

/// All desktop keys recognized by the `gm1-sim` interactive window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum DesktopKey {
    Up = 0,
    Down,
    Left,
    Right,
    Enter,
    Q,
    D,
    S,
    Space,
    Backspace,
    Escape,
    F,
    B,
    Z,
    H,
    K,
    W,
    T,
    R,
    N,
    P,
    A,
    V,
    L,
    C,
    O,
    G,
    X,
    E,
    LeftBracket,
    Minus,
    RightBracket,
    Equal,
}

impl DesktopKey {
    pub const COUNT: usize = 33;

    pub const fn to_minifb(self) -> Key {
        match self {
            Self::Up => Key::Up,
            Self::Down => Key::Down,
            Self::Left => Key::Left,
            Self::Right => Key::Right,
            Self::Enter => Key::Enter,
            Self::Q => Key::Q,
            Self::D => Key::D,
            Self::S => Key::S,
            Self::Space => Key::Space,
            Self::Backspace => Key::Backspace,
            Self::Escape => Key::Escape,
            Self::F => Key::F,
            Self::B => Key::B,
            Self::Z => Key::Z,
            Self::H => Key::H,
            Self::K => Key::K,
            Self::W => Key::W,
            Self::T => Key::T,
            Self::R => Key::R,
            Self::N => Key::N,
            Self::P => Key::P,
            Self::A => Key::A,
            Self::V => Key::V,
            Self::L => Key::L,
            Self::C => Key::C,
            Self::O => Key::O,
            Self::G => Key::G,
            Self::X => Key::X,
            Self::E => Key::E,
            Self::LeftBracket => Key::LeftBracket,
            Self::Minus => Key::Minus,
            Self::RightBracket => Key::RightBracket,
            Self::Equal => Key::Equal,
        }
    }
}

/// Logical grouping for help text and shortcut regression assertions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutCategory {
    CameraControl,
    DisplayAid,
    PhotoNav,
    Export,
}

/// Single semantic action executed by a desktop shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopAction {
    ButtonPress(PhysicalButton),
    ButtonHold(PhysicalButton),
    DialStep(i8),
    ToggleSplitCompare,
    ToggleLoupeZoom,
    TogglePerfOverlay,
    CycleFocusPeaking,
    ToggleZebra,
    CycleUiPalette,
    ResetActiveSliders,
    NextPhoto,
    PrevPhoto,
    ToggleZoneFocus,
    CloneLook,
    CaptureStill,
    ExportPrintProof,
    FreezeAccidentRecipe,
    ExportFramePng,
    ExportSdCard,
}

/// Authoritative binding entry used by both input dispatch and help/title generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutSpec {
    pub key: DesktopKey,
    pub key_label: &'static str,
    pub short_label: &'static str,
    pub description: &'static str,
    pub category: ShortcutCategory,
    pub repeatable: bool,
    pub action: DesktopAction,
}

/// Complete, collision-free desktop shortcut table.
pub const DESKTOP_SHORTCUTS: &[ShortcutSpec] = &[
    ShortcutSpec {
        key: DesktopKey::Up,
        key_label: "Up",
        short_label: "D-Up",
        description: "D-pad Up (Live: ISO / Menu: Up)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::DpadUp),
    },
    ShortcutSpec {
        key: DesktopKey::Down,
        key_label: "Down",
        short_label: "D-Down",
        description: "D-pad Down (Live: Aperture / Menu: Down)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::DpadDown),
    },
    ShortcutSpec {
        key: DesktopKey::Left,
        key_label: "Left",
        short_label: "D-Left",
        description: "D-pad Left (Live: LUT Editor / Menu: Left)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::DpadLeft),
    },
    ShortcutSpec {
        key: DesktopKey::Right,
        key_label: "Right",
        short_label: "D-Right",
        description: "D-pad Right (Live: EV Comp / Menu: Right)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::DpadRight),
    },
    ShortcutSpec {
        key: DesktopKey::Enter,
        key_label: "Enter",
        short_label: "SET",
        description: "Menu/SET confirm or row action",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::MenuSet),
    },
    ShortcutSpec {
        key: DesktopKey::Q,
        key_label: "Q",
        short_label: "QMenu",
        description: "Open or close Quick Menu (Fn2)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::Fn2QMenu),
    },
    ShortcutSpec {
        key: DesktopKey::D,
        key_label: "D",
        short_label: "Disp",
        description: "Cycle HUD density / Q.Menu layout / Lab & Studio page",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::Display),
    },
    ShortcutSpec {
        key: DesktopKey::S,
        key_label: "S",
        short_label: "Slot",
        description: "Fn1 press (Live: cycle C1..C5 / Menu: Quick Menu)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::Fn1),
    },
    ShortcutSpec {
        key: DesktopKey::Space,
        key_label: "Space",
        short_label: "HalfPress",
        description: "Shutter half-press (dismiss tool to Live View)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::ShutterHalfPress),
    },
    ShortcutSpec {
        key: DesktopKey::Backspace,
        key_label: "Backspace",
        short_label: "Back",
        description: "Playback / Back (retrace navigation route)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::Playback),
    },
    ShortcutSpec {
        key: DesktopKey::Escape,
        key_label: "Esc",
        short_label: "Back",
        description: "Playback / Back (alternate key)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonPress(PhysicalButton::Playback),
    },
    ShortcutSpec {
        key: DesktopKey::F,
        key_label: "F",
        short_label: "Fn1",
        description: "Hold Fn1 (toggle Stock Fallback mode)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonHold(PhysicalButton::Fn1),
    },
    ShortcutSpec {
        key: DesktopKey::A,
        key_label: "A",
        short_label: "Lab/Studio",
        description: "Hold DISP (open Analog Lab, press again for Studio)",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ButtonHold(PhysicalButton::Display),
    },
    ShortcutSpec {
        key: DesktopKey::LeftBracket,
        key_label: "[",
        short_label: "Dial-",
        description: "Rear dial -1 step (repeatable)",
        category: ShortcutCategory::CameraControl,
        repeatable: true,
        action: DesktopAction::DialStep(-1),
    },
    ShortcutSpec {
        key: DesktopKey::Minus,
        key_label: "-",
        short_label: "Dial-",
        description: "Rear dial -1 step (alternate, repeatable)",
        category: ShortcutCategory::CameraControl,
        repeatable: true,
        action: DesktopAction::DialStep(-1),
    },
    ShortcutSpec {
        key: DesktopKey::RightBracket,
        key_label: "]",
        short_label: "Dial+",
        description: "Rear dial +1 step (repeatable)",
        category: ShortcutCategory::CameraControl,
        repeatable: true,
        action: DesktopAction::DialStep(1),
    },
    ShortcutSpec {
        key: DesktopKey::Equal,
        key_label: "=",
        short_label: "Dial+",
        description: "Rear dial +1 step (alternate, repeatable)",
        category: ShortcutCategory::CameraControl,
        repeatable: true,
        action: DesktopAction::DialStep(1),
    },
    ShortcutSpec {
        key: DesktopKey::B,
        key_label: "B",
        short_label: "Split",
        description: "Toggle before/after A|B split comparison",
        category: ShortcutCategory::DisplayAid,
        repeatable: false,
        action: DesktopAction::ToggleSplitCompare,
    },
    ShortcutSpec {
        key: DesktopKey::Z,
        key_label: "Z",
        short_label: "2xLoupe",
        description: "Toggle 2x center magnification loupe",
        category: ShortcutCategory::DisplayAid,
        repeatable: false,
        action: DesktopAction::ToggleLoupeZoom,
    },
    ShortcutSpec {
        key: DesktopKey::H,
        key_label: "H",
        short_label: "Perf",
        description: "Toggle simulator performance overlay",
        category: ShortcutCategory::DisplayAid,
        repeatable: false,
        action: DesktopAction::TogglePerfOverlay,
    },
    ShortcutSpec {
        key: DesktopKey::K,
        key_label: "K",
        short_label: "Peak",
        description: "Cycle focus peaking aid (Off/Cyan/Amber/Red)",
        category: ShortcutCategory::DisplayAid,
        repeatable: false,
        action: DesktopAction::CycleFocusPeaking,
    },
    ShortcutSpec {
        key: DesktopKey::W,
        key_label: "W",
        short_label: "Zebra",
        description: "Toggle 95% IRE highlight zebra warning",
        category: ShortcutCategory::DisplayAid,
        repeatable: false,
        action: DesktopAction::ToggleZebra,
    },
    ShortcutSpec {
        key: DesktopKey::T,
        key_label: "T",
        short_label: "Theme",
        description: "Toggle UI palette (Twilight / Classic)",
        category: ShortcutCategory::DisplayAid,
        repeatable: false,
        action: DesktopAction::CycleUiPalette,
    },
    ShortcutSpec {
        key: DesktopKey::V,
        key_label: "V",
        short_label: "Zone",
        description: "Toggle hyperfocal / zone-focus distance bar",
        category: ShortcutCategory::DisplayAid,
        repeatable: false,
        action: DesktopAction::ToggleZoneFocus,
    },
    ShortcutSpec {
        key: DesktopKey::R,
        key_label: "R",
        short_label: "ResetSlot",
        description: "Reset active slot sliders & grain to neutral",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::ResetActiveSliders,
    },
    ShortcutSpec {
        key: DesktopKey::L,
        key_label: "L",
        short_label: "Clone",
        description: "Synthesize Color Clone 33^3 LUT into active slot",
        category: ShortcutCategory::CameraControl,
        repeatable: false,
        action: DesktopAction::CloneLook,
    },
    ShortcutSpec {
        key: DesktopKey::N,
        key_label: "N",
        short_label: "NextPhoto",
        description: "Load next photo in simulator playlist",
        category: ShortcutCategory::PhotoNav,
        repeatable: false,
        action: DesktopAction::NextPhoto,
    },
    ShortcutSpec {
        key: DesktopKey::P,
        key_label: "P",
        short_label: "PrevPhoto",
        description: "Load previous photo in simulator playlist",
        category: ShortcutCategory::PhotoNav,
        repeatable: false,
        action: DesktopAction::PrevPhoto,
    },
    ShortcutSpec {
        key: DesktopKey::C,
        key_label: "C",
        short_label: "Shot",
        description: "Capture clean still into shots directory",
        category: ShortcutCategory::Export,
        repeatable: false,
        action: DesktopAction::CaptureStill,
    },
    ShortcutSpec {
        key: DesktopKey::O,
        key_label: "O",
        short_label: "Proof1:1",
        description: "Export 1:1 print proof PNG to exports directory",
        category: ShortcutCategory::Export,
        repeatable: false,
        action: DesktopAction::ExportPrintProof,
    },
    ShortcutSpec {
        key: DesktopKey::G,
        key_label: "G",
        short_label: "Freeze",
        description: "Freeze current recipe snapshot (.gm1r) to exports directory",
        category: ShortcutCategory::Export,
        repeatable: false,
        action: DesktopAction::FreezeAccidentRecipe,
    },
    ShortcutSpec {
        key: DesktopKey::X,
        key_label: "X",
        short_label: "PNG",
        description: "Export current rendered frame PNG to exports directory",
        category: ShortcutCategory::Export,
        repeatable: false,
        action: DesktopAction::ExportFramePng,
    },
    ShortcutSpec {
        key: DesktopKey::E,
        key_label: "E",
        short_label: "SD",
        description: "Export virtual SD card contents to disk",
        category: ShortcutCategory::Export,
        repeatable: false,
        action: DesktopAction::ExportSdCard,
    },
];

/// Looks up the single `ShortcutSpec` bound to `key`.
pub fn lookup_shortcut(key: DesktopKey) -> Option<&'static ShortcutSpec> {
    DESKTOP_SHORTCUTS.iter().find(|s| s.key == key)
}

/// Builds the desktop simulator window title directly from `DESKTOP_SHORTCUTS`.
pub fn format_window_title() -> String {
    let mut parts = Vec::new();
    for key in [
        DesktopKey::Q,
        DesktopKey::S,
        DesktopKey::F,
        DesktopKey::D,
        DesktopKey::A,
        DesktopKey::K,
        DesktopKey::W,
        DesktopKey::V,
        DesktopKey::B,
        DesktopKey::Z,
        DesktopKey::N,
        DesktopKey::P,
        DesktopKey::C,
        DesktopKey::O,
        DesktopKey::G,
        DesktopKey::X,
        DesktopKey::E,
    ] {
        if let Some(spec) = lookup_shortcut(key) {
            parts.push(format!("{}={}", spec.key_label, spec.short_label));
        }
    }
    format!(
        "GM-STORM1 Studio (Arrows=D-pad, [/]=Dial, Space=HalfPress, {})",
        parts.join(", ")
    )
}

/// Formats a human-readable multi-line guide generated directly from `DESKTOP_SHORTCUTS`.
pub fn format_shortcut_guide() -> String {
    let mut out = String::from("GM-STORM1 Desktop Shortcuts:\n");
    for spec in DESKTOP_SHORTCUTS {
        out.push_str(&format!("  {:>9} : {}\n", spec.key_label, spec.description));
    }
    out
}

/// Outcome of executing a single desktop shortcut action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchOutcome {
    pub action: DesktopAction,
    pub message: Option<String>,
    pub exported_path: Option<PathBuf>,
}

/// Stateful desktop shortcut dispatcher shared by the `minifb` event loop and automated tests.
pub struct DesktopDispatcher {
    pub photo_playlist: Vec<PathBuf>,
    pub photo_idx: usize,
    pub shots_dir: PathBuf,
    pub exports_dir: PathBuf,
    pub sd_export_dir: PathBuf,
    held: [bool; DesktopKey::COUNT],
}

impl DesktopDispatcher {
    pub fn new(
        photo_playlist: Vec<PathBuf>,
        shots_dir: PathBuf,
        exports_dir: PathBuf,
        sd_export_dir: PathBuf,
    ) -> Self {
        Self {
            photo_playlist,
            photo_idx: 0,
            shots_dir,
            exports_dir,
            sd_export_dir,
            held: [false; DesktopKey::COUNT],
        }
    }

    pub fn current_photo(&self) -> Option<&Path> {
        self.photo_playlist
            .get(self.photo_idx)
            .map(PathBuf::as_path)
    }

    /// Polls a live `minifb::Window` using the single `DESKTOP_SHORTCUTS` table.
    pub fn poll_window(&mut self, sim: &mut SimHarness, window: &Window) -> Vec<DispatchOutcome> {
        let mut outcomes = Vec::new();
        for spec in DESKTOP_SHORTCUTS {
            let repeat = if spec.repeatable {
                KeyRepeat::Yes
            } else {
                KeyRepeat::No
            };
            if window.is_key_pressed(spec.key.to_minifb(), repeat) {
                outcomes.push(self.execute(sim, spec.action));
            }
        }
        outcomes
    }

    /// Polls one frame from a deterministic key-down predicate, enforcing edge-triggering
    /// for non-repeatable keys and continuous firing for repeatable dial keys.
    pub fn poll_frame(
        &mut self,
        sim: &mut SimHarness,
        is_down: impl Fn(DesktopKey) -> bool,
    ) -> Vec<DispatchOutcome> {
        let mut outcomes = Vec::new();
        for spec in DESKTOP_SHORTCUTS {
            let idx = spec.key as usize;
            let down = is_down(spec.key);
            let fire = down && (!self.held[idx] || spec.repeatable);
            self.held[idx] = down;
            if fire {
                outcomes.push(self.execute(sim, spec.action));
            }
        }
        outcomes
    }

    /// Dispatches a single tap (press + release) of `key`.
    pub fn tap_key(&mut self, sim: &mut SimHarness, key: DesktopKey) -> Vec<DispatchOutcome> {
        let outcomes = self.poll_frame(sim, |k| k == key);
        let _ = self.poll_frame(sim, |_| false);
        outcomes
    }

    /// Executes one `DesktopAction` against `sim`.
    pub fn execute(&mut self, sim: &mut SimHarness, action: DesktopAction) -> DispatchOutcome {
        match action {
            DesktopAction::ButtonPress(btn) => {
                sim.press_button(btn);
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::ButtonHold(btn) => {
                sim.hold_button(btn);
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::DialStep(delta) => {
                sim.rotate_dial(delta);
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::ToggleSplitCompare => {
                sim.toggle_split_compare();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::ToggleLoupeZoom => {
                sim.toggle_loupe_zoom();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::TogglePerfOverlay => {
                sim.toggle_perf_overlay();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::CycleFocusPeaking => {
                sim.ui.cycle_focus_peaking();
                sim.render_frame();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::ToggleZebra => {
                sim.toggle_zebra();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::CycleUiPalette => {
                sim.ui.cycle_ui_palette();
                sim.render_frame();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::ResetActiveSliders => {
                sim.reset_active_sliders();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::ToggleZoneFocus => {
                sim.ui.toggle_zone_focus();
                sim.render_frame();
                DispatchOutcome {
                    action,
                    message: None,
                    exported_path: None,
                }
            }
            DesktopAction::NextPhoto => self.step_photo(sim, 1, action),
            DesktopAction::PrevPhoto => self.step_photo(sim, -1, action),
            DesktopAction::CloneLook => {
                let res = sim.handle_clone_look_shortcut("CLONED_LOOK");
                DispatchOutcome {
                    action,
                    message: Some(format!(
                        "COLOR CLONE synthesized 33^3 LUT ({} ref(s), hash {:016x}) -> 0ms hardware ISP!",
                        res.target_count, res.lut_hash
                    )),
                    exported_path: None,
                }
            }
            DesktopAction::CaptureStill => {
                let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                else {
                    return DispatchOutcome {
                        action,
                        message: Some("Invalid system time".into()),
                        exported_path: None,
                    };
                };
                match sim.save_shot(&self.shots_dir, now.as_nanos()) {
                    Ok(saved) => {
                        let mut msg = format!(
                            "Saved {} (~{} ms estimated 16 MP processing)",
                            saved.directory.display(),
                            sim.ui.estimated_shot_ms()
                        );
                        for w in &saved.warnings {
                            msg.push_str(&format!("\n  warning: {w}"));
                        }
                        DispatchOutcome {
                            action,
                            message: Some(msg),
                            exported_path: Some(saved.directory),
                        }
                    }
                    Err(e) => DispatchOutcome {
                        action,
                        message: Some(format!("Shutter unavailable or save failed: {e}")),
                        exported_path: None,
                    },
                }
            }
            DesktopAction::ExportPrintProof => {
                if let Some(proof) =
                    crate::experiments::render_print_proof_crop(sim, 0.5, 0.5, 360, 240)
                {
                    let _ = std::fs::create_dir_all(&self.exports_dir);
                    let path = self.exports_dir.join("print_proof_1to1.png");
                    if let Some(img) = image::RgbImage::from_raw(
                        proof.width as u32,
                        proof.height as u32,
                        proof.capture_proof_rgb,
                    ) {
                        if img.save(&path).is_ok() {
                            return DispatchOutcome {
                                action,
                                message: Some(format!(
                                    "1:1 Print Proof ({}x{} from {}x{}) saved to {}",
                                    proof.width,
                                    proof.height,
                                    proof.full_dimensions.0,
                                    proof.full_dimensions.1,
                                    path.display()
                                )),
                                exported_path: Some(path),
                            };
                        }
                    }
                }
                DispatchOutcome {
                    action,
                    message: Some("1:1 Print Proof export failed".into()),
                    exported_path: None,
                }
            }
            DesktopAction::FreezeAccidentRecipe => {
                match crate::experiments::freeze_accident_recipe(sim, "ACCIDENT_SNAP") {
                    Ok((recipe, report)) => {
                        let _ = std::fs::create_dir_all(&self.exports_dir);
                        let path = self
                            .exports_dir
                            .join(format!("accident_{:04x}.gm1r", report.locked_seed));
                        match recipe.write_atomic(&path) {
                            Ok(()) => {
                                let mut msg = format!(
                                    "KEEP THIS ACCIDENT saved {} (seed=0x{:04x}, history_dependent={})",
                                    path.display(),
                                    report.locked_seed,
                                    report.has_history_dependence
                                );
                                for reason in &report.non_reconstructible_reasons {
                                    msg.push_str(&format!("\n  note: {reason}"));
                                }
                                DispatchOutcome {
                                    action,
                                    message: Some(msg),
                                    exported_path: Some(path),
                                }
                            }
                            Err(e) => DispatchOutcome {
                                action,
                                message: Some(format!(
                                    "Failed to save frozen accident recipe: {e:?}"
                                )),
                                exported_path: None,
                            },
                        }
                    }
                    Err(e) => DispatchOutcome {
                        action,
                        message: Some(format!("Keep-this-accident failed: {e:?}")),
                        exported_path: None,
                    },
                }
            }
            DesktopAction::ExportFramePng => {
                match sim.export_current_frame_png(&self.exports_dir) {
                    Ok(p) => DispatchOutcome {
                        action,
                        message: Some(format!("Exported PNG frame to {}", p.display())),
                        exported_path: Some(p),
                    },
                    Err(e) => DispatchOutcome {
                        action,
                        message: Some(format!("PNG export failed: {e}")),
                        exported_path: None,
                    },
                }
            }
            DesktopAction::ExportSdCard => match sim.export_to_sd_dir(&self.sd_export_dir) {
                Ok(n) => DispatchOutcome {
                    action,
                    message: Some(format!(
                        "Exported {n} SD files to {}",
                        self.sd_export_dir.display()
                    )),
                    exported_path: Some(self.sd_export_dir.clone()),
                },
                Err(e) => DispatchOutcome {
                    action,
                    message: Some(format!("SD export failed: {e}")),
                    exported_path: None,
                },
            },
        }
    }

    fn step_photo(
        &mut self,
        sim: &mut SimHarness,
        delta: isize,
        action: DesktopAction,
    ) -> DispatchOutcome {
        if self.photo_playlist.is_empty() {
            return DispatchOutcome {
                action,
                message: None,
                exported_path: None,
            };
        }
        let len = self.photo_playlist.len() as isize;
        self.photo_idx = (self.photo_idx as isize + delta).rem_euclid(len) as usize;
        let path = self.photo_playlist[self.photo_idx].clone();
        let message = match sim.set_source_photo(&path) {
            Ok(()) => Some(format!("Loaded photo: {}", path.display())),
            Err(e) => Some(format!("Failed to load {}: {e}", path.display())),
        };
        DispatchOutcome {
            action,
            message,
            exported_path: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::{generate_test_scene_rgb, VirtualSdCard};
    use gm1_ui_core::FocusPeakingMode;
    use std::collections::HashSet;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gm1-shortcuts-{}-{}-{}",
            label,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_solid_png(path: &Path, rgb: [u8; 3]) {
        let mut img = image::RgbImage::new(16, 16);
        for p in img.pixels_mut() {
            *p = image::Rgb(rgb);
        }
        img.save(path).unwrap();
    }

    fn dir_entries(dir: &Path) -> Vec<PathBuf> {
        if !dir.exists() {
            return Vec::new();
        }
        let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        out.sort();
        out
    }

    #[test]
    fn shortcut_table_has_unique_keys_and_drives_title_and_guide() {
        let mut seen = HashSet::new();
        for spec in DESKTOP_SHORTCUTS {
            assert!(
                seen.insert(spec.key),
                "duplicate shortcut key {:?} in DESKTOP_SHORTCUTS",
                spec.key
            );
        }
        assert_eq!(seen.len(), DesktopKey::COUNT);

        let title = format_window_title();
        let guide = format_shortcut_guide();
        assert!(title.contains("K=Peak"));
        assert!(title.contains("W=Zebra"));
        assert!(title.contains("P=PrevPhoto"));
        assert!(title.contains("O=Proof1:1"));
        assert!(title.contains("G=Freeze"));
        for spec in DESKTOP_SHORTCUTS {
            assert!(
                guide.contains(spec.description),
                "guide missing description for {:?}",
                spec.key
            );
        }
    }

    #[test]
    fn issue75_k_w_g_and_p_o_are_strictly_isolated_for_empty_and_populated_playlists() {
        let root = temp_dir("issue75");
        let shots = root.join("shots");
        let exports = root.join("exports");
        let sd_out = root.join("sd_export");
        let photo_a = root.join("a.png");
        let photo_b = root.join("b.png");
        write_solid_png(&photo_a, [200, 40, 40]);
        write_solid_png(&photo_b, [40, 200, 40]);

        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let initial_seed = sim.ui.active_slot().params.glitch_rack.seed;

        // 1. Empty playlist: P and N do nothing and write nothing.
        let mut empty_disp =
            DesktopDispatcher::new(Vec::new(), shots.clone(), exports.clone(), sd_out.clone());
        let out_p = empty_disp.tap_key(&mut sim, DesktopKey::P);
        assert_eq!(out_p.len(), 1);
        assert_eq!(out_p[0].action, DesktopAction::PrevPhoto);
        assert!(out_p[0].exported_path.is_none());
        assert!(dir_entries(&exports).is_empty());
        assert!(dir_entries(&shots).is_empty());
        assert!(!sim.view_model().zebra_enabled);
        assert_eq!(sim.view_model().focus_peaking, FocusPeakingMode::Off);
        assert_eq!(sim.ui.active_slot().params.glitch_rack.seed, initial_seed);

        // 2. Populated playlist: K ONLY cycles focus peaking (no zebra, no seed lock, no file write).
        let mut disp = DesktopDispatcher::new(
            vec![photo_a.clone(), photo_b.clone()],
            shots.clone(),
            exports.clone(),
            sd_out.clone(),
        );
        let out_k = disp.tap_key(&mut sim, DesktopKey::K);
        assert_eq!(out_k.len(), 1);
        assert_eq!(out_k[0].action, DesktopAction::CycleFocusPeaking);
        assert_eq!(sim.view_model().focus_peaking, FocusPeakingMode::Cyan);
        assert!(!sim.view_model().zebra_enabled);
        assert_eq!(sim.ui.active_slot().params.glitch_rack.seed, initial_seed);
        assert_eq!(disp.photo_idx, 0);
        assert!(dir_entries(&exports).is_empty());

        // 3. W ONLY toggles zebra (no peaking change, no seed lock, no file write).
        let out_w = disp.tap_key(&mut sim, DesktopKey::W);
        assert_eq!(out_w.len(), 1);
        assert_eq!(out_w[0].action, DesktopAction::ToggleZebra);
        assert!(sim.view_model().zebra_enabled);
        assert_eq!(sim.view_model().focus_peaking, FocusPeakingMode::Cyan);
        assert_eq!(sim.ui.active_slot().params.glitch_rack.seed, initial_seed);
        assert!(dir_entries(&exports).is_empty());

        // 4. P ONLY navigates to previous photo (wraps 0 -> 1) and NEVER writes print proof!
        let out_p = disp.tap_key(&mut sim, DesktopKey::P);
        assert_eq!(out_p.len(), 1);
        assert_eq!(out_p[0].action, DesktopAction::PrevPhoto);
        assert_eq!(disp.photo_idx, 1);
        assert_eq!(disp.current_photo(), Some(photo_b.as_path()));
        assert!(out_p[0].exported_path.is_none());
        assert!(dir_entries(&exports).is_empty());
        assert!(sim.view_model().zebra_enabled);
        assert_eq!(sim.view_model().focus_peaking, FocusPeakingMode::Cyan);

        // 5. O ONLY writes print_proof_1to1.png without moving photo_idx or mutating aids.
        let out_o = disp.tap_key(&mut sim, DesktopKey::O);
        assert_eq!(out_o.len(), 1);
        assert_eq!(out_o[0].action, DesktopAction::ExportPrintProof);
        assert_eq!(disp.photo_idx, 1);
        assert!(exports.join("print_proof_1to1.png").is_file());
        assert_eq!(dir_entries(&exports).len(), 1);

        // 6. G ONLY freezes accident recipe (.gm1r) without toggling zebra or peaking.
        let out_g = disp.tap_key(&mut sim, DesktopKey::G);
        assert_eq!(out_g.len(), 1);
        assert_eq!(out_g[0].action, DesktopAction::FreezeAccidentRecipe);
        let recipe_path = out_g[0]
            .exported_path
            .as_ref()
            .expect("recipe file written");
        assert!(recipe_path.is_file());
        assert_eq!(
            recipe_path.extension().and_then(|s| s.to_str()),
            Some("gm1r")
        );
        assert!(sim.view_model().zebra_enabled);
        assert_eq!(sim.view_model().focus_peaking, FocusPeakingMode::Cyan);
        assert_eq!(disp.photo_idx, 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn held_non_repeat_key_fires_once_while_dial_repeats() {
        let root = temp_dir("repeat");
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let mut disp = DesktopDispatcher::new(
            Vec::new(),
            root.join("shots"),
            root.join("exports"),
            root.join("sd"),
        );

        // Hold K across 4 frames: cycles focus peaking ONCE (Off -> Cyan), never repeats.
        for _ in 0..4 {
            let _ = disp.poll_frame(&mut sim, |k| k == DesktopKey::K);
        }
        assert_eq!(sim.view_model().focus_peaking, FocusPeakingMode::Cyan);

        // Release K, then tap again: cycles Cyan -> Amber.
        let _ = disp.poll_frame(&mut sim, |_| false);
        let _ = disp.poll_frame(&mut sim, |k| k == DesktopKey::K);
        assert_eq!(sim.view_model().focus_peaking, FocusPeakingMode::Amber);
        let _ = disp.poll_frame(&mut sim, |_| false);

        // Select EV Comp (D-pad Left wraps from Shutter), then hold `]` across 3 frames: dial repeats 3 times (+3 thirds).
        let _ = disp.tap_key(&mut sim, DesktopKey::Left);
        assert_eq!(sim.view_model().exposure.ev_thirds, 0);
        for _ in 0..3 {
            let _ = disp.poll_frame(&mut sim, |k| k == DesktopKey::RightBracket);
        }
        assert_eq!(sim.view_model().exposure.ev_thirds, 3);

        let _ = std::fs::remove_dir_all(&root);
    }
}
