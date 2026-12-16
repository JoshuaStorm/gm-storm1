//! Optional capture restrictions and reproducible settings snapshots.
use super::{crc32_ieee, studio::Studio, CameraAction, UiController};
pub const META_BYTES: usize = 1044;
pub const BLOCKED: u32 = 0xffff_fffc;
pub const DISTANCES: [u16; 6] = [10, 15, 20, 30, 50, 0];
impl Studio {
    pub fn limit(&self) -> u8 {
        [0, 6, 12, 24, 36][self.0[Self::ROLL_LIMIT].min(4) as usize]
    }
    pub fn used(&self) -> u8 {
        self.roll_used()
    }
    pub fn locked(&self) -> bool {
        let manual = self.0[Self::MANUAL_ADVANCE] != 0;
        self.limit() > 0 && (self.used() >= self.limit() || (manual && self.advance_lock()))
    }
    pub fn review_allowed(&self) -> bool {
        self.0[Self::DELAY_REVIEW] == 0 || self.used() >= self.limit()
    }
    pub fn expose(&mut self) {
        if self.limit() == 0 || self.locked() {
            return;
        }
        self.set_roll_used(self.used() + 1);
        self.set_advance_lock(self.0[Self::MANUAL_ADVANCE] != 0);
    }
    pub fn new_roll(&mut self) {
        self.set_roll_used(0);
        self.set_advance_lock(false);
        self.bump_generation();
    }
    pub fn randomize(&mut self) {
        let mut seed = u32::from(self.0[156]) + 1;
        let strength = i16::from(self.0[157].min(7));
        // Only grade controls. Never change capture, storage or navigation.
        for i in [11, 12, 13, 34, 38, 39, 40, 42, 43, 50, 54, 58, 62] {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            self.0[i] = (8 + ((seed >> 16) as i16).rem_euclid(2 * strength + 1) - strength) as u8;
        }
    }
}
impl UiController {
    pub fn sync_shooting(&mut self) {
        let v = self.studio().0;
        if let Some(&dm) = DISTANCES.get(v[Studio::SNAP_FOCUS].wrapping_sub(1) as usize) {
            self.zone_focus.enabled = true;
            self.zone_focus.focus_dist_dm = dm;
        }
    }
    pub(super) fn remap(
        &self,
        button: super::PhysicalButton,
        original: CameraAction,
    ) -> CameraAction {
        use super::PhysicalButton::*;
        let i = match button {
            Fn2QMenu => Studio::SHORTCUT_QMENU,
            RearDialPush => Studio::SHORTCUT_DIAL,
            Playback => Studio::SHORTCUT_PLAYBACK,
            _ => return original,
        };
        match self.studio().0[i] {
            1 => CameraAction::OpenLab,
            2 => CameraAction::OpenLutEditor,
            3 => CameraAction::CycleCustomSlot,
            4 => CameraAction::ToggleSplitCompare,
            5 => CameraAction::OpenLutQuickMenu,
            _ => original,
        }
    }
    pub fn metadata(&self, seed: u32, out: &mut [u8; META_BYTES]) {
        out[..4].copy_from_slice(b"GM1S");
        out[4..8].copy_from_slice(&seed.to_le_bytes());
        out[8] = self.config.active_slot;
        out[9] = self.audio_level;
        out[10..12].copy_from_slice(&self.exposure.iso.to_le_bytes());
        out[12..14].copy_from_slice(&self.exposure.shutter_denom.to_le_bytes());
        out[14] = self.exposure.ev_thirds as u8;
        out[15] = 1;
        out[16..528].copy_from_slice(&self.config.encode());
        out[528..1040].copy_from_slice(&self.tools.encode());
        let crc = crc32_ieee(&out[..1040]);
        out[1040..].copy_from_slice(&crc.to_le_bytes());
    }
}

#[test]
fn roll_and_randomization() {
    let mut a = Studio::default();
    let mut b = a;
    a.randomize();
    b.randomize();
    assert_eq!(a, b);
    assert_ne!(a, Studio::default());
    assert_eq!(a.0[150..], Studio::default().0[150..]);
    a.0[160] = 1;
    a.0[162] = 1;
    for _ in 0..6 {
        assert!(!a.review_allowed());
        a.expose();
    }
    assert!(a.locked() && a.review_allowed());
    a.expose();
    assert_eq!(a.used(), 6);
    a.new_roll();
    assert!(!a.locked());
}

#[test]
fn shortcuts_are_live_only_and_preserve_fallback() {
    use super::{ActiveScreen, HardwareEvent, PhysicalButton, ShellMode};
    let mut ui = UiController::default();
    ui.studio_mut().0[167] = 1;
    ui.studio_mut().0[166] = 5;
    ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
    assert_eq!(ui.active_screen, ActiveScreen::AnalogLab);
    assert_eq!(ui.zone_focus.focus_dist_dm, 50);
    ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Fn1));
    assert_eq!(ui.shell_mode, ShellMode::StockFallbackMode);
}
