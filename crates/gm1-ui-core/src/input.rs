//! Decoupled, data-driven physical input remapper (`InputMapper` + `KeymapTable`).
//! Changing any hardware button binding modifies only `KeymapTable` with zero changes
//! to UI state or theme rendering logic.

/// Physical controls on the Panasonic Lumix DMC-GM1 body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicalButton {
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    MenuSet,
    Display,
    Playback,
    Fn1,
    Fn2QMenu,
    /// Legacy alias kept for C-ABI compatibility (physical DMC-GM1 uses a rotary ring around
    /// the D-pad with no separate dial-push switch; Live View slot cycling uses `Fn1` press).
    RearDialPush,
    ShutterHalfPress,
}

/// Raw hardware input event emitted by RTOS queue or desktop simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareEvent {
    ButtonPress(PhysicalButton),
    ButtonHold(PhysicalButton),
    RearDial(i8),
    TouchPoint { x: u16, y: u16 },
}

/// Semantic actions consumed by `UiController`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraAction {
    OpenLab,
    None,
    AdjustExposureComp,
    AdjustAperture,
    AdjustIso,
    CycleExposureTarget(i8),
    AdjustSelectedExposure(i8),
    DialDelta(i8),
    OpenLutQuickMenu,
    ToggleQuickMenuMode,
    OpenLutEditor,
    CycleCustomSlot,
    ToggleSplitCompare,
    NavigateUp,
    NavigateDown,
    NavigateLeft,
    NavigateRight,
    Confirm,
    Back,
    ToggleStockFallback,
    ShutterHalfPress,
    TouchAt { x: u16, y: u16 },
}

/// Context-aware keymap separating Live View direct-access controls from menu navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeymapTable {
    // Live View controls select an exposure field horizontally and edit it vertically.
    pub live_dpad_up: CameraAction,
    pub live_dpad_down: CameraAction,
    pub live_dpad_left: CameraAction,
    pub live_dpad_right: CameraAction,
    pub live_menu_set: CameraAction,
    pub live_display: CameraAction,
    pub live_playback: CameraAction,
    pub live_fn1_press: CameraAction,
    pub live_fn2_qmenu: CameraAction,
    pub live_dial_push: CameraAction,

    // Global safety fallback chord (default: hold Fn1 / Wi-Fi)
    pub fn1_hold: CameraAction,
    pub display_hold: CameraAction,
}

impl Default for KeymapTable {
    fn default() -> Self {
        Self {
            live_dpad_up: CameraAction::AdjustSelectedExposure(1),
            live_dpad_down: CameraAction::AdjustSelectedExposure(-1),
            live_dpad_right: CameraAction::CycleExposureTarget(1),
            live_dpad_left: CameraAction::CycleExposureTarget(-1),
            live_menu_set: CameraAction::Confirm,
            live_display: CameraAction::ToggleQuickMenuMode,
            live_playback: CameraAction::Back,
            // Physical GM1 top-plate Fn1 short press cycles C1..C5; Fn1 hold toggles Stock Fallback.
            live_fn1_press: CameraAction::CycleCustomSlot,
            live_fn2_qmenu: CameraAction::OpenLutQuickMenu,
            live_dial_push: CameraAction::CycleCustomSlot,
            fn1_hold: CameraAction::ToggleStockFallback,
            display_hold: CameraAction::OpenLab,
        }
    }
}

/// Translates `HardwareEvent` into `CameraAction` using a configurable `KeymapTable`.
#[derive(Debug, Clone, Copy, Default)]
pub struct InputMapper {
    pub keymap: KeymapTable,
}

impl InputMapper {
    pub const fn new(keymap: KeymapTable) -> Self {
        Self { keymap }
    }

    /// Maps a hardware event into a semantic `CameraAction`.
    /// When `in_menu` is true, D-pad buttons act as directional navigation while global
    /// holds (like `Fn1` hold -> `ToggleStockFallback`) remain active.
    pub fn map(&self, event: HardwareEvent, in_menu: bool) -> CameraAction {
        match event {
            HardwareEvent::RearDial(steps) => CameraAction::DialDelta(steps),
            HardwareEvent::TouchPoint { x, y } => CameraAction::TouchAt { x, y },
            HardwareEvent::ButtonHold(btn) => match btn {
                PhysicalButton::Fn1 => self.keymap.fn1_hold,
                PhysicalButton::Display => self.keymap.display_hold,
                _ => CameraAction::None,
            },
            HardwareEvent::ButtonPress(btn) => {
                if in_menu {
                    match btn {
                        PhysicalButton::DpadUp => CameraAction::NavigateUp,
                        PhysicalButton::DpadDown => CameraAction::NavigateDown,
                        PhysicalButton::DpadLeft => CameraAction::NavigateLeft,
                        PhysicalButton::DpadRight => CameraAction::NavigateRight,
                        PhysicalButton::MenuSet | PhysicalButton::RearDialPush => {
                            CameraAction::Confirm
                        }
                        PhysicalButton::Playback => CameraAction::Back,
                        PhysicalButton::Display => self.keymap.live_display,
                        PhysicalButton::Fn2QMenu | PhysicalButton::Fn1 => {
                            CameraAction::OpenLutQuickMenu
                        }
                        PhysicalButton::ShutterHalfPress => CameraAction::ShutterHalfPress,
                    }
                } else {
                    match btn {
                        PhysicalButton::DpadUp => self.keymap.live_dpad_up,
                        PhysicalButton::DpadDown => self.keymap.live_dpad_down,
                        PhysicalButton::DpadLeft => self.keymap.live_dpad_left,
                        PhysicalButton::DpadRight => self.keymap.live_dpad_right,
                        PhysicalButton::MenuSet => self.keymap.live_menu_set,
                        PhysicalButton::Display => self.keymap.live_display,
                        PhysicalButton::Playback => self.keymap.live_playback,
                        PhysicalButton::Fn1 => self.keymap.live_fn1_press,
                        PhysicalButton::Fn2QMenu => self.keymap.live_fn2_qmenu,
                        PhysicalButton::RearDialPush => self.keymap.live_dial_push,
                        PhysicalButton::ShutterHalfPress => CameraAction::ShutterHalfPress,
                    }
                }
            }
        }
    }
}
