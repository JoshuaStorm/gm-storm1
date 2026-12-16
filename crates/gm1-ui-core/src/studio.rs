//! Per-slot photographic tools. Separate CRC sector preserves STM1 compatibility.
use super::{
    crc32_ieee, ActiveScreen, CameraAction, UiController, UiSideEffect, CUSTOM_SLOT_COUNT,
};

pub const PAGES: &[&str] = &["EXPOSURE"];
pub const LABELS: &[[&str; 10]] = &[[
    "Scope",
    "Skin zebra",
    "High zebra",
    "Spot RGB",
    "Spot X",
    "Spot Y",
    "Floor alert",
    "Clip alert",
    "Signal",
    "Guides",
]];
pub const SCOPES: &[&str] = &["Off", "False color", "Zones", "Waveform", "RGB parade"];
pub const GUIDES: &[&str] = &["Off", "65:24", "1:1", "6:7", "4:5", "16:9", "2.39:1"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Studio(pub [u8; 180]);
impl Default for Studio {
    fn default() -> Self {
        let mut s = Self([0; 180]);
        s.0[4] = 8;
        s.0[5] = 8;
        s
    }
}
impl Studio {
    pub fn choices(i: usize) -> &'static [&'static str] {
        match i {
            0 => SCOPES,
            3 => &["Off", "On"],
            8 => &["Input", "Grade"],
            9 => GUIDES,
            _ => &[],
        }
    }
    fn max(i: usize) -> u8 {
        let n = Self::choices(i).len();
        if n == 0 {
            15
        } else {
            (n - 1) as u8
        }
    }
    pub fn exposure(self) -> [u8; 10] {
        self.0[..10].try_into().unwrap()
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Toolkit(pub [Studio; CUSTOM_SLOT_COUNT]);
impl Toolkit {
    pub fn encode(&self) -> [u8; 512] {
        let mut buf = [0; 512];
        buf[..5].copy_from_slice(b"STTL\x01");
        for (slot, dst) in self.0.iter().zip(buf[8..508].chunks_exact_mut(90)) {
            for (p, b) in slot.0.chunks_exact(2).zip(dst) {
                *b = p[0].min(15) + 16 * p[1].min(15);
            }
        }
        let sum = crc32_ieee(&buf[..508]);
        buf[508..].copy_from_slice(&sum.to_le_bytes());
        buf
    }
    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() != 512
            || &buf[..5] != b"STTL\x01"
            || buf[508..] != crc32_ieee(&buf[..508]).to_le_bytes()
        {
            return None;
        }
        let mut out = Self::default();
        for (slot, src) in out.0.iter_mut().zip(buf[8..508].chunks_exact(90)) {
            for (i, p) in slot.0.iter_mut().enumerate() {
                *p = ((src[i / 2] >> (4 * (i % 2))) & 15).min(Studio::max(i));
            }
        }
        Some(out)
    }
}
impl UiController {
    pub fn studio(&self) -> &Studio {
        &self.tools.0[(self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1)]
    }
    pub fn studio_mut(&mut self) -> &mut Studio {
        &mut self.tools.0[(self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1)]
    }
    pub(super) fn handle_studio(&mut self, action: CameraAction) -> UiSideEffect {
        use CameraAction::*;
        let n = PAGES.len() * 10;
        let cursor = &mut self.studio_cursor;
        let delta = match action {
            Back
            | TouchAt {
                x: 360..=450,
                y: 0..=39,
            }
            | ShutterHalfPress => {
                self.active_screen = ActiveScreen::LiveViewHud;
                return UiSideEffect::None;
            }
            ToggleQuickMenuMode
            | TouchAt {
                x: 451..,
                y: 0..=39,
            } => {
                *cursor = (*cursor + 10) % n;
                return UiSideEffect::None;
            }
            NavigateUp => {
                *cursor = (*cursor + n - 1) % n;
                return UiSideEffect::None;
            }
            NavigateDown => {
                *cursor = (*cursor + 1) % n;
                return UiSideEffect::None;
            }
            TouchAt { x, y } if x >= 360 && (40..440).contains(&y) => {
                *cursor = *cursor / 10 * 10 + (y as usize - 40) / 40;
                if x < 540 {
                    -1
                } else {
                    1
                }
            }
            NavigateLeft => -1,
            NavigateRight => 1,
            DialDelta(d) => d,
            Confirm => 0,
            TouchAt { x: 630.., y: 440.. } => {
                let start = *cursor / 10 * 10;
                self.studio_mut().0[start..start + 10]
                    .copy_from_slice(&Studio::default().0[start..start + 10]);
                return UiSideEffect::LutParamsChanged;
            }
            _ => return UiSideEffect::None,
        };
        let i = *cursor;
        let v = &mut self.studio_mut().0[i];
        *v = if action == Confirm {
            Studio::default().0[i]
        } else {
            v.saturating_add_signed(delta).min(Studio::max(i))
        };
        if i < 10 {
            UiSideEffect::None
        } else {
            UiSideEffect::LutParamsChanged
        }
    }
}
