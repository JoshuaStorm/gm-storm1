//! Per-slot photographic tools. Separate CRC sector preserves STM1 compatibility.
use super::{
    crc32_ieee, ActiveScreen, CameraAction, UiController, UiSideEffect, CUSTOM_SLOT_COUNT,
};

pub const PAGES: &[&str] = &[
    "EXPOSURE",
    "MASTER + RED",
    "GREEN + BLUE",
    "TONE",
    "COLOR",
    "HUE",
    "SAT + LIGHT",
    "SELECTIVE",
    "MASK",
    "LOCAL",
    "PRINT",
    "CHEMISTRY",
    "FEEDBACK",
    "SIGNAL",
    "SEQUENCE",
    "RECIPES",
    "SHOOTING",
];
pub const LABELS: &[[&str; 10]] = &[
    [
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
    ],
    [
        "Master 0",
        "Master 25",
        "Master 50",
        "Master 75",
        "Master 100",
        "Red 0",
        "Red 25",
        "Red 50",
        "Red 75",
        "Red 100",
    ],
    [
        "Green 0",
        "Green 25",
        "Green 50",
        "Green 75",
        "Green 100",
        "Blue 0",
        "Blue 25",
        "Blue 50",
        "Blue 75",
        "Blue 100",
    ],
    [
        "Black point",
        "White point",
        "Shoulder",
        "Lift",
        "Contrast",
        "Pivot",
        "Highlight fade",
        "Gamut",
        "Density",
        "Warmth",
    ],
    [
        "Tint",
        "Mono mix",
        "Shadow sat",
        "High sat",
        "Red weight",
        "Green weight",
        "Blue weight",
        "Shadow hue",
        "High hue",
        "Split tone",
    ],
    [
        "Red hue",
        "Orange hue",
        "Lime hue",
        "Green hue",
        "Cyan hue",
        "Blue hue",
        "Violet hue",
        "Pink hue",
        "Red sat",
        "Orange sat",
    ],
    [
        "Lime sat",
        "Green sat",
        "Cyan sat",
        "Blue sat",
        "Violet sat",
        "Pink sat",
        "Red light",
        "Orange light",
        "Lime light",
        "Green light",
    ],
    [
        "Cyan light",
        "Blue light",
        "Violet light",
        "Pink light",
        "Key hue",
        "Key width",
        "Replace hue",
        "Replace mix",
        "Isolation",
        "Skin protect",
    ],
    [
        "Grad ND",
        "From",
        "Center X",
        "Center Y",
        "Radius",
        "Luma key",
        "Luma width",
        "Color key",
        "Color width",
        "Invert",
    ],
    [
        "Dodge / burn",
        "Clarity",
        "Dehaze",
        "Diffuse",
        "Cool shadows",
        "Saturation",
        "Detail size",
        "Exposure",
        "Soften",
        "Sharpen",
    ],
    [
        "Negative",
        "Paper",
        "Paper grade",
        "Cyan",
        "Magenta",
        "Yellow",
        "Inhibition",
        "Reciprocity",
        "Enlarger",
        "Paper toe",
    ],
    [
        "Silver",
        "Cluster",
        "Dye grain",
        "Correlation",
        "Mackie",
        "Remjet loss",
        "Develop",
        "Uneven",
        "Decay",
        "Fog",
    ],
    [
        "Feedback",
        "Tap",
        "Shift X",
        "Shift Y",
        "Routing",
        "Blend",
        "R / Y osc",
        "G / U osc",
        "B / V osc",
        "Rate",
    ],
    [
        "Luma min",
        "Luma max",
        "Displace",
        "Row span",
        "DCT band",
        "DCT mix",
        "Red delay",
        "Green delay",
        "Blue delay",
        "Motion sort",
    ],
    [
        "Threshold",
        "Sort span",
        "Diffusion",
        "Feed",
        "Audio gain",
        "Roll rate",
        "Roll depth",
        "Channels",
        "Slope",
        "Wave",
    ],
    [
        "Camera",
        "Browser",
        "Bracket",
        "Look A",
        "Look B",
        "Look C",
        "Seed",
        "Variation",
        "Randomize",
        "Sidecar",
    ],
    [
        "Roll limit",
        "Manual",
        "Delay review",
        "Advance",
        "New roll",
        "Sheet",
        "Snap focus",
        "Q.Menu",
        "Dial push",
        "Playback",
    ],
];
pub const SCOPES: &[&str] = &["Off", "False color", "Zones", "Waveform", "RGB parade"];
pub const GUIDES: &[&str] = &["Off", "65:24", "1:1", "6:7", "4:5", "16:9", "2.39:1"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Studio(pub [u8; 180]);
impl Default for Studio {
    fn default() -> Self {
        let mut s = Self([0; 180]);
        for (i, v) in s.0.iter_mut().enumerate() {
            if gm1_lut::darkroom::centered(i) {
                *v = 8;
            }
        }
        s.0[153..156].copy_from_slice(&[1, 3, 4]);
        s.0[157] = 3;
        s.0[82] = 8;
        s.0[83] = 8;
        s.0[84] = 5;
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
            150 | 153..=155 => gm1_lut::shooting::PROFILES,
            151 | 159 | 161 | 162 | 165 => &["Off", "On"],
            152 => &["Off", "Two", "Three"],
            158 | 163 | 164 => &["Press SET"],
            160 => &["Off", "6", "12", "24", "36"],
            166 => &["Off", "1 m", "1.5 m", "2 m", "3 m", "5 m", "Infinity"],
            167..=169 => &[
                "Default",
                "Lab",
                "Editor",
                "Next slot",
                "Compare",
                "Quick menu",
            ],
            100 => &["Neutral", "Warm", "Cool", "Silver"],
            101 => &["Neutral", "Fiber", "Pearl", "Gloss"],
            121 => &["Latest", "1", "2", "3", "4"],
            136..=138 => &["Off", "1", "2", "3", "4"],
            124 => &["RGB", "GBR", "BRG"],
            125 => &["Mix", "Inverse", "Difference", "Lighten"],
            134 => &["Low", "Low mid", "High mid", "High"],
            147 => &["RGB", "YUV"],
            149 => &["Triangle", "Saw", "Square"],
            81 => &["Top", "Bottom", "Left", "Right"],
            89 => &["Off", "On"],
            _ => &[],
        }
    }
    fn max(i: usize) -> u8 {
        if i == 157 {
            return 7;
        }
        let n = Self::choices(i).len();
        if n == 0 {
            15
        } else {
            (n - 1) as u8
        }
    }
    pub fn animated(&self) -> bool {
        self.0[116..150].iter().any(|&v| v != 0)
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
            for (i, b) in dst.iter_mut().enumerate() {
                let code = |j: usize| {
                    if gm1_lut::darkroom::centered(j) {
                        (slot.0[j].min(15) + 8) % 16
                    } else {
                        slot.0[j].min(15)
                    }
                };
                *b = code(2 * i) + 16 * code(2 * i + 1);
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
                if gm1_lut::darkroom::centered(i) {
                    *p = (*p + 8) % 16;
                }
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
            TouchAt { x, y }
                if x < 360
                    && (60..420).contains(&y)
                    && (150..160).contains(cursor)
                    && self.tools.0
                        [(self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1)]
                    .0[151]
                        != 0 =>
            {
                let s = self.studio_mut();
                s.0[150] = (1 + x / 180 + 2 * ((y - 60) / 120)) as u8;
                s.0[151] = 0;
                return UiSideEffect::LutParamsChanged;
            }
            TouchAt { x, y } if x < 360 && (80..100).contains(cursor) => {
                let v = &mut self.studio_mut().0;
                v[82] = (x / 48).min(15) as u8;
                v[83] = (y / 32).min(15) as u8;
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
        if action == Confirm || matches!(action, TouchAt { .. }) {
            match i {
                158 => {
                    self.studio_mut().randomize();
                    return UiSideEffect::LutParamsChanged;
                }
                163 => {
                    self.studio_mut().0[172] = 0;
                    return UiSideEffect::None;
                }
                164 => {
                    self.studio_mut().new_roll();
                    self.active_slot_mut().roll_shot = 0;
                    return UiSideEffect::None;
                }
                _ => {}
            }
        }
        let v = &mut self.studio_mut().0[i];
        *v = if action == Confirm {
            Studio::default().0[i]
        } else {
            v.saturating_add_signed(delta).min(Studio::max(i))
        };
        if i == 151 && *v != 0 {
            self.studio_mut().0[165] = 0;
        } else if i == 165 && *v != 0 {
            self.studio_mut().0[151] = 0;
        }
        if !(10..80).contains(&i) && !(100..110).contains(&i) && i != 150 {
            UiSideEffect::None
        } else {
            UiSideEffect::LutParamsChanged
        }
    }
}

#[test]
fn all_studio_slots_roundtrip_and_reject_damage() {
    assert_eq!(PAGES.len(), LABELS.len());
    let mut tools = Toolkit::default();
    for (i, slot) in tools.0.iter_mut().enumerate() {
        for (j, v) in slot.0.iter_mut().enumerate() {
            *v = ((i * 5 + j) % 16) as u8;
            *v = (*v).min(Studio::max(j));
        }
    }
    let mut bytes = tools.encode();
    assert_eq!(Toolkit::decode(&bytes), Some(tools));
    bytes[42] ^= 1;
    assert!(Toolkit::decode(&bytes).is_none());
    assert!(Toolkit::decode(&bytes[..511]).is_none());
    let defaults = Toolkit::default().encode();
    assert!(defaults[13..48].iter().all(|&v| v == 0));
}
