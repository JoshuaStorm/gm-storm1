//! Per-slot photographic tools. Separate CRC sector preserves STM1 compatibility.
use super::{crc32_ieee, CameraAction, Crc32, UiController, UiSideEffect, CUSTOM_SLOT_COUNT};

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
    "HALATION + GRAIN",
    "FILM + OPTICS + FX",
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
    [
        "Gain",
        "Spread",
        "Threshold",
        "Tint",
        "Streak",
        "Grain seed",
        "Grain tex",
        "Tex str",
        "Diffusion",
        "Diff grade",
    ],
    [
        "Film stock",
        "Push / Pull",
        "Dev process",
        "Print resp",
        "Lens profile",
        "Aspect crop",
        "Reactive fx",
        "React amt",
        "React decay",
        "Extreme fx",
    ],
];
pub const SCOPES: &[&str] = &["Off", "False color", "Zones", "Waveform", "RGB parade"];
pub const GUIDES: &[&str] = &["Off", "65:24", "1:1", "6:7", "4:5", "16:9", "2.39:1"];

/// Number of per-slot Studio setting bytes persisted in a sector bank.
pub const STUDIO_BYTES: usize = 180;
/// First byte of the mutable roll counter/lock/generation state.
pub const ROLL_STATE_START: usize = 170;
/// One past the last mutable roll state byte.
pub const ROLL_STATE_END: usize = 174;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Studio(pub [u8; STUDIO_BYTES]);
impl Default for Studio {
    fn default() -> Self {
        Self(core::array::from_fn(Studio::default_value))
    }
}
impl Studio {
    pub const SCOPE: usize = 0;
    pub const SPOT_X: usize = 4;
    pub const SPOT_Y: usize = 5;
    pub const SIGNAL_MODE: usize = 8;
    pub const GUIDES: usize = 9;
    pub const TONE_CONTRAST: usize = 34;
    pub const TONE_WARMTH: usize = 39;
    pub const KEY_HUE: usize = 74;
    pub const KEY_WIDTH: usize = 75;
    pub const REPLACE_HUE: usize = 76;
    pub const REPLACE_MIX: usize = 77;
    pub const ISOLATION: usize = 78;
    pub const SKIN_PROTECT: usize = 79;
    pub const GRAD_ND: usize = 80;
    pub const CENTER_X: usize = 82;
    pub const CENTER_Y: usize = 83;
    pub const RADIUS: usize = 84;
    pub const DODGE_BURN: usize = 90;
    pub const CLARITY: usize = 91;
    pub const NEGATIVE: usize = 100;
    pub const PAPER: usize = 101;
    pub const FEEDBACK: usize = 120;
    pub const CAMERA_PROFILE: usize = 150;
    pub const BROWSER: usize = 151;
    pub const BRACKET: usize = 152;
    pub const LOOK_A: usize = 153;
    pub const LOOK_B: usize = 154;
    pub const LOOK_C: usize = 155;
    pub const SEED: usize = 156;
    pub const VARIATION: usize = 157;
    pub const RANDOMIZE: usize = 158;
    pub const SIDECAR: usize = 159;
    pub const ROLL_LIMIT: usize = 160;
    pub const MANUAL_ADVANCE: usize = 161;
    pub const DELAY_REVIEW: usize = 162;
    pub const ADVANCE: usize = 163;
    pub const NEW_ROLL: usize = 164;
    pub const SHEET: usize = 165;
    pub const SNAP_FOCUS: usize = 166;
    pub const SHORTCUT_QMENU: usize = 167;
    pub const SHORTCUT_DIAL: usize = 168;
    pub const SHORTCUT_PLAYBACK: usize = 169;
    pub const ROLL_USED_LO: usize = 170;
    pub const ROLL_USED_HI: usize = 171;
    pub const ROLL_ADVANCE_LOCK: usize = 172;
    pub const ROLL_GENERATION: usize = 173;
    pub const HALATION_GAIN: usize = 174;
    pub const HALATION_SPREAD: usize = 175;
    pub const HALATION_THRESHOLD: usize = 176;
    pub const HALATION_TINT: usize = 177;
    pub const HALATION_STREAK: usize = 178;
    pub const GRAIN_PLATE: usize = 179;

    /// Mutable roll state must never enter a saved-look grade digest.
    pub const fn is_roll_state(i: usize) -> bool {
        i >= ROLL_STATE_START && i < ROLL_STATE_END
    }

    /// Maps a Studio drawer cursor (`0..180`) to a real setting byte.
    /// The final page reuses rows 0..5 for halation tuning bytes 174..178 and grain
    /// motion byte 179 without exposing the mutable roll state at 170..173.
    /// Rows 6..9 (cursors `176..=179`) edit `SlotExt` grain texture and optical diffusion.
    pub const fn setting_index(cursor: usize) -> Option<usize> {
        if cursor < 170 {
            Some(cursor)
        } else if cursor < 176 {
            Some(174 + (cursor - 170))
        } else {
            None
        }
    }

    /// Returns true if a Studio drawer cursor selects either a `Studio` byte or an extended row.
    pub const fn is_selectable(cursor: usize) -> bool {
        Self::setting_index(cursor).is_some()
            || (cursor >= 176 && cursor <= 179)
            || (cursor >= 180 && cursor <= 189)
    }

    /// Central default for every setting slot, including the non-zero neutral controls.
    pub fn default_value(i: usize) -> u8 {
        match i {
            4 | 5 | 82 | 83 => 8,
            84 => 5,
            153 => 1,
            154 => 3,
            155 => 4,
            157 => 3,
            174..=178 => 8,
            _ if Self::is_centered(i) => 8,
            _ => 0,
        }
    }

    pub fn is_centered(i: usize) -> bool {
        gm1_lut::darkroom::centered(i)
    }

    /// Nibble encoding used by `STORM1_TOOLS.BIN`; centered controls store `value + 8 mod 16`.
    pub fn encode_value(i: usize, value: u8) -> u8 {
        if Self::is_centered(i) {
            (value.min(15) + 8) % 16
        } else {
            value.min(15)
        }
    }

    /// Reference decoding for one nibble: clamp choices, then center signed controls.
    pub fn decode_value(i: usize, raw: u8) -> u8 {
        let mut value = raw.min(15).min(Self::max_value(i));
        if Self::is_centered(i) {
            value = (value + 8) % 16;
        }
        value
    }

    /// Canonical value after a wire encode/decode round trip.
    pub fn canonical_value(i: usize, value: u8) -> u8 {
        Self::decode_value(i, Self::encode_value(i, value))
    }

    /// Signed control offset from neutral for centered fields, raw code otherwise.
    pub fn signed(&self, i: usize) -> i16 {
        let value = i16::from(self.0[i]);
        if Self::is_centered(i) || matches!(i, Self::HALATION_GAIN..=Self::HALATION_STREAK) {
            value - 8
        } else {
            value
        }
    }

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
            179 => &["Boil", "Plate"],
            _ => &[],
        }
    }
    pub fn max_value(i: usize) -> u8 {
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
    pub fn scope(&self) -> u8 {
        self.0[Self::SCOPE]
    }
    pub fn set_scope(&mut self, value: u8) {
        self.0[Self::SCOPE] = value.min(Self::max_value(Self::SCOPE));
    }
    pub fn profile(&self) -> u8 {
        self.0[Self::CAMERA_PROFILE]
    }
    pub fn set_profile(&mut self, value: u8) {
        self.0[Self::CAMERA_PROFILE] = value.min(Self::max_value(Self::CAMERA_PROFILE));
    }
    pub fn browser(&self) -> bool {
        self.0[Self::BROWSER] != 0
    }
    pub fn set_browser(&mut self, on: bool) {
        self.0[Self::BROWSER] = u8::from(on);
    }
    pub fn bracket_count(&self) -> u8 {
        self.0[Self::BRACKET].min(2)
    }
    pub fn roll_used(&self) -> u8 {
        self.0[Self::ROLL_USED_LO] + 16 * self.0[Self::ROLL_USED_HI]
    }
    pub fn set_roll_used(&mut self, used: u8) {
        self.0[Self::ROLL_USED_LO] = used % 16;
        self.0[Self::ROLL_USED_HI] = used / 16;
    }
    pub fn advance_lock(&self) -> bool {
        self.0[Self::ROLL_ADVANCE_LOCK] != 0
    }
    pub fn set_advance_lock(&mut self, locked: bool) {
        self.0[Self::ROLL_ADVANCE_LOCK] = u8::from(locked);
    }
    pub fn generation(&self) -> u8 {
        self.0[Self::ROLL_GENERATION]
    }
    pub fn set_generation(&mut self, value: u8) {
        self.0[Self::ROLL_GENERATION] = value % 16;
    }
    pub fn bump_generation(&mut self) {
        self.set_generation(self.generation() + 1);
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Toolkit(pub [Studio; CUSTOM_SLOT_COUNT]);
impl Toolkit {
    pub fn encode(&self) -> [u8; 512] {
        let mut buf = [0; 512];
        buf[..5].copy_from_slice(b"STTL\x01");
        for (slot, dst) in self.0.iter().zip(buf[8..508].as_chunks_mut::<90>().0) {
            for (i, b) in dst.iter_mut().enumerate() {
                let low = Studio::encode_value(2 * i, slot.0[2 * i]);
                let high = Studio::encode_value(2 * i + 1, slot.0[2 * i + 1]);
                *b = low + 16 * high;
            }
        }
        let sum = crc32_ieee(&buf[..508]);
        buf[508..].copy_from_slice(&sum.to_le_bytes());
        buf
    }
    pub fn valid_bytes(buf: &[u8]) -> bool {
        buf.len() == 512
            && &buf[..5] == b"STTL\x01"
            && buf[508..] == crc32_ieee(&buf[..508]).to_le_bytes()
    }
    pub fn decode_into(&mut self, buf: &[u8]) -> bool {
        if !Self::valid_bytes(buf) {
            return false;
        }
        for (slot, src) in self.0.iter_mut().zip(buf[8..508].as_chunks::<90>().0) {
            for (i, p) in slot.0.iter_mut().enumerate() {
                *p = Studio::decode_value(i, (src[i / 2] >> (4 * (i % 2))) & 15);
            }
        }
        true
    }
    pub fn decode(buf: &[u8]) -> Option<Self> {
        let mut out = Self::default();
        if out.decode_into(buf) {
            Some(out)
        } else {
            None
        }
    }
    /// Feeds canonical Studio grade bytes to a digest, skipping mutable roll state.
    pub fn update_grade_crc(&self, crc: &mut Crc32) {
        for slot in &self.0 {
            for (i, &value) in slot.0.iter().enumerate() {
                if !Studio::is_roll_state(i) {
                    crc.update_byte(Studio::canonical_value(i, value));
                }
            }
        }
    }
    /// Feeds the persisted sector bytes to a digest with mutable roll nibbles masked.
    /// Settings 170..173 occupy the two nibbles of bank bytes 85 and 86.
    pub fn update_encoded_grade_crc(bytes: &[u8; 512], crc: &mut Crc32) {
        for slot in 0..CUSTOM_SLOT_COUNT {
            let base = 8 + slot * 90;
            for i in 0..90 {
                let byte = if i == 85 || i == 86 {
                    0
                } else {
                    bytes[base + i]
                };
                crc.update_byte(byte);
            }
        }
    }
}
impl UiController {
    pub fn studio(&self) -> &Studio {
        &self.tools.0[(self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1)]
    }
    pub fn studio_mut(&mut self) -> &mut Studio {
        &mut self.tools.0[(self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1)]
    }
    /// Directly enables or disables the parent Editor prerequisite (Halation or Grain)
    /// from Studio page 17 (`HALATION + GRAIN`), mutating the same slot settings with no duplicate copy.
    pub fn toggle_studio_prerequisite(&mut self) -> UiSideEffect {
        let cur = usize::from(self.studio_cursor);
        if (170..=174).contains(&cur) {
            let p = &mut self.active_slot_mut().params;
            p.halation = if p.halation == gm1_lut::HalationMode::Off {
                gm1_lut::HalationMode::Subtle
            } else {
                gm1_lut::HalationMode::Off
            };
            self.mark_active_slot_dirty();
            return UiSideEffect::LutParamsChanged;
        }
        if (175..=177).contains(&cur) {
            let p = &mut self.active_slot_mut().params;
            let active = p.grain_algo != gm1_lut::GrainAlgorithm::Off
                && p.grain_strength != gm1_lut::GrainStrength::Off;
            if active {
                p.grain_algo = gm1_lut::GrainAlgorithm::Off;
                p.grain_strength = gm1_lut::GrainStrength::Off;
            } else {
                if p.grain_algo == gm1_lut::GrainAlgorithm::Off {
                    p.grain_algo = gm1_lut::GrainAlgorithm::OrganicHalide;
                }
                if p.grain_strength == gm1_lut::GrainStrength::Off {
                    p.grain_strength = gm1_lut::GrainStrength::Weak;
                }
            }
            self.mark_active_slot_dirty();
            return UiSideEffect::LutParamsChanged;
        }
        UiSideEffect::None
    }

    pub(super) fn handle_studio(&mut self, action: CameraAction) -> UiSideEffect {
        use CameraAction::*;
        let n = PAGES.len() * 10;
        let cur_before = usize::from(self.studio_cursor);
        if (170..=177).contains(&cur_before)
            && matches!(
                action,
                OpenLutQuickMenu
                    | TouchAt {
                        x: 370..=626,
                        y: 440..=479
                    }
            )
        {
            return self.toggle_studio_prerequisite();
        }
        let cursor = &mut self.studio_cursor;
        let delta = match action {
            Back
            | TouchAt {
                x: 360..=450,
                y: 0..=39,
            } => {
                self.pop_screen();
                return UiSideEffect::None;
            }
            ToggleQuickMenuMode
            | TouchAt {
                x: 451..,
                y: 0..=39,
            } => {
                *cursor = ((usize::from(*cursor) + 10) % n) as u8;
                return UiSideEffect::None;
            }
            NavigateUp => {
                let mut next = usize::from(*cursor);
                for _ in 0..n {
                    next = (next + n - 1) % n;
                    if Studio::is_selectable(next) {
                        break;
                    }
                }
                *cursor = next as u8;
                return UiSideEffect::None;
            }
            NavigateDown => {
                let mut next = usize::from(*cursor);
                for _ in 0..n {
                    next = (next + 1) % n;
                    if Studio::is_selectable(next) {
                        break;
                    }
                }
                *cursor = next as u8;
                return UiSideEffect::None;
            }
            TouchAt { x, y }
                if x < 360
                    && (60..420).contains(&y)
                    && (150..160).contains(&usize::from(*cursor))
                    && self.tools.0
                        [(self.config.active_slot as usize).min(CUSTOM_SLOT_COUNT - 1)]
                    .browser() =>
            {
                let s = self.studio_mut();
                s.set_profile((1 + x / 180 + 2 * ((y - 60) / 120)) as u8);
                s.set_browser(false);
                return UiSideEffect::LutParamsChanged;
            }
            TouchAt { x, y } if x < 360 && (80..100).contains(&usize::from(*cursor)) => {
                let v = &mut self.studio_mut().0;
                v[82] = (x / 48).min(15) as u8;
                v[83] = (y / 32).min(15) as u8;
                return UiSideEffect::None;
            }
            TouchAt { x, y } if x >= 360 && (40..440).contains(&y) => {
                let row = ((y - 40) / 40) as u8;
                let candidate = (*cursor / 10) * 10 + row;
                if Studio::is_selectable(usize::from(candidate)) {
                    *cursor = candidate;
                }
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
                let start = usize::from(*cursor / 10 * 10);
                if start == 170 {
                    for i in Studio::HALATION_GAIN..=Studio::GRAIN_PLATE {
                        self.studio_mut().0[i] = Studio::default_value(i);
                    }
                    let ext = self.ext_mut();
                    ext.grain_texture = gm1_lut::grain_textures::GrainTexture::Silk;
                    ext.grain_texture_strength = gm1_lut::GrainStrength::Off;
                    ext.diffusion_profile = gm1_lut::diffusion::DiffusionProfile::AmberEdge;
                    ext.diffusion_grade = gm1_lut::diffusion::DiffusionGrade::Off;
                } else if start == 180 {
                    let ext = self.ext_mut();
                    ext.film_stock = gm1_lut::film_stock::FilmStock::Off;
                    ext.film_push_pull = 0;
                    ext.dev_process = gm1_lut::film_stock::DevProcess::StandardC41;
                    ext.print_response = gm1_lut::film_stock::PrintResponse::ScanNeutral;
                    ext.lens_profile = gm1_lut::lens::LensProfile::Off;
                    ext.aspect_ratio = Option::None;
                    ext.reactive = gm1_lut::glitch_fx::reactive::ReactiveConfig::default();
                    ext.set_extreme_rack(&gm1_lut::glitch_fx::ExtremeRack::default());
                } else {
                    self.studio_mut().0[start..start + 10]
                        .copy_from_slice(&Studio::default().0[start..start + 10]);
                }
                return UiSideEffect::LutParamsChanged;
            }
            _ => return UiSideEffect::None,
        };
        let cur = usize::from(*cursor);
        if (176..=179).contains(&cur) {
            let d = i32::from(delta);
            let ext = self.ext_mut();
            match cur {
                176 => {
                    if action == Confirm {
                        ext.grain_texture = gm1_lut::grain_textures::GrainTexture::Silk;
                    } else {
                        let len = gm1_lut::grain_textures::GrainTexture::ALL.len() as i32;
                        let next = (ext.grain_texture as i32 + d).rem_euclid(len) as u8;
                        ext.grain_texture = gm1_lut::grain_textures::GrainTexture::from_u8(next);
                    }
                }
                177 => {
                    if action == Confirm {
                        ext.grain_texture_strength = gm1_lut::GrainStrength::Off;
                    } else {
                        let pos = gm1_lut::GrainStrength::ORDERED
                            .iter()
                            .position(|&s| s == ext.grain_texture_strength)
                            .unwrap_or(0) as i32;
                        let len = gm1_lut::GrainStrength::ORDERED.len() as i32;
                        let next = (pos + d).rem_euclid(len) as usize;
                        ext.grain_texture_strength = gm1_lut::GrainStrength::ORDERED[next];
                    }
                }
                178 => {
                    if action == Confirm {
                        ext.diffusion_profile = gm1_lut::diffusion::DiffusionProfile::AmberEdge;
                    } else {
                        let len = gm1_lut::diffusion::DiffusionProfile::ALL.len() as i32;
                        let next = (ext.diffusion_profile as i32 + d).rem_euclid(len) as u8;
                        ext.diffusion_profile = gm1_lut::diffusion::DiffusionProfile::from_u8(next);
                    }
                }
                179 => {
                    if action == Confirm {
                        ext.diffusion_grade = gm1_lut::diffusion::DiffusionGrade::Off;
                    } else {
                        let len = gm1_lut::diffusion::DiffusionGrade::ALL.len() as i32;
                        let next = (ext.diffusion_grade as i32 + d).rem_euclid(len) as u8;
                        ext.diffusion_grade = gm1_lut::diffusion::DiffusionGrade::from_u8(next);
                    }
                }
                _ => {}
            }
            return UiSideEffect::None;
        }
        if (180..=189).contains(&cur) {
            let d = i32::from(delta);
            let ext = self.ext_mut();
            match cur {
                180 => {
                    if action == Confirm {
                        ext.film_stock = gm1_lut::film_stock::FilmStock::Off;
                    } else {
                        let len = gm1_lut::film_stock::FilmStock::ALL.len() as i32;
                        let next = (ext.film_stock as i32 + d).rem_euclid(len) as u8;
                        ext.film_stock = gm1_lut::film_stock::FilmStock::from_u8(next);
                    }
                }
                181 => {
                    ext.film_push_pull = if action == Confirm {
                        0
                    } else {
                        (i32::from(ext.film_push_pull) + d).clamp(-2, 3) as i8
                    };
                }
                182 => {
                    if action == Confirm {
                        ext.dev_process = gm1_lut::film_stock::DevProcess::StandardC41;
                    } else {
                        let len = gm1_lut::film_stock::DevProcess::ALL.len() as i32;
                        let next = (ext.dev_process as i32 + d).rem_euclid(len) as u8;
                        ext.dev_process = gm1_lut::film_stock::DevProcess::from_u8(next);
                    }
                }
                183 => {
                    if action == Confirm {
                        ext.print_response = gm1_lut::film_stock::PrintResponse::ScanNeutral;
                    } else {
                        let len = gm1_lut::film_stock::PrintResponse::ALL.len() as i32;
                        let next = (ext.print_response as i32 + d).rem_euclid(len) as u8;
                        ext.print_response = gm1_lut::film_stock::PrintResponse::from_u8(next);
                    }
                }
                184 => {
                    if action == Confirm {
                        ext.lens_profile = gm1_lut::lens::LensProfile::Off;
                    } else {
                        let len = gm1_lut::lens::LensProfile::ALL.len() as i32;
                        let next = (ext.lens_profile as i32 + d).rem_euclid(len) as u8;
                        ext.lens_profile = gm1_lut::lens::LensProfile::from_u8(next);
                    }
                }
                185 => {
                    if action == Confirm {
                        ext.aspect_ratio = Option::None;
                    } else {
                        let cur_idx = match ext.aspect_ratio {
                            Option::None => 0i32,
                            Some(gm1_lut::lens::AspectRatio::Ratio4x3) => 1,
                            Some(gm1_lut::lens::AspectRatio::Ratio3x2) => 2,
                            Some(gm1_lut::lens::AspectRatio::Ratio1x1) => 3,
                        };
                        ext.aspect_ratio = match (cur_idx + d).rem_euclid(4) {
                            1 => Some(gm1_lut::lens::AspectRatio::Ratio4x3),
                            2 => Some(gm1_lut::lens::AspectRatio::Ratio3x2),
                            3 => Some(gm1_lut::lens::AspectRatio::Ratio1x1),
                            _ => Option::None,
                        };
                    }
                }
                186 => {
                    if action == Confirm {
                        ext.reactive.patch = gm1_lut::glitch_fx::reactive::ReactivePatch::Off;
                    } else {
                        let len = gm1_lut::glitch_fx::reactive::ReactivePatch::ALL.len() as i32;
                        let next = (ext.reactive.patch as i32 + d).rem_euclid(len) as u8;
                        ext.reactive.patch =
                            gm1_lut::glitch_fx::reactive::ReactivePatch::from_u8(next);
                        if ext.reactive.patch != gm1_lut::glitch_fx::reactive::ReactivePatch::Off
                            && ext.reactive.intensity == 0
                        {
                            ext.reactive.intensity = 80;
                        }
                    }
                }
                187 => {
                    ext.reactive.intensity = if action == Confirm {
                        0
                    } else {
                        (i32::from(ext.reactive.intensity) + d * 10).clamp(0, 100) as u8
                    };
                }
                188 => {
                    ext.reactive.decay = if action == Confirm {
                        6
                    } else {
                        (i32::from(ext.reactive.decay) + d).clamp(1, 16) as u8
                    };
                }
                189 => {
                    if action == Confirm {
                        ext.set_extreme_rack(&gm1_lut::glitch_fx::ExtremeRack::default());
                    } else {
                        let rack = ext.extreme_rack();
                        let cur_idx = if !rack.is_active() {
                            0i32
                        } else {
                            gm1_lut::glitch_fx::CuratedPatch::ALL
                                .iter()
                                .position(|&p| {
                                    let mut probe = gm1_lut::glitch_fx::ExtremeRack::default();
                                    probe.load_patch(p);
                                    probe.stages == rack.stages
                                })
                                .map(|i| i as i32 + 1)
                                .unwrap_or(0)
                        };
                        let total = gm1_lut::glitch_fx::CuratedPatch::ALL.len() as i32 + 1;
                        let next = (cur_idx + d).rem_euclid(total);
                        let mut updated = gm1_lut::glitch_fx::ExtremeRack::default();
                        if next > 0 {
                            updated.load_patch(
                                gm1_lut::glitch_fx::CuratedPatch::ALL[(next - 1) as usize],
                            );
                        }
                        ext.set_extreme_rack(&updated);
                    }
                }
                _ => {}
            }
            return UiSideEffect::LutParamsChanged;
        }
        let Some(i) = Studio::setting_index(cur) else {
            return UiSideEffect::None;
        };
        if action == Confirm || matches!(action, TouchAt { .. }) {
            match i {
                158 => {
                    self.studio_mut().randomize();
                    return UiSideEffect::LutParamsChanged;
                }
                163 => {
                    self.studio_mut().set_advance_lock(false);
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
            Studio::default_value(i)
        } else {
            v.saturating_add_signed(delta).min(Studio::max_value(i))
        };
        if i == 151 && *v != 0 {
            self.studio_mut().0[165] = 0;
        } else if i == 165 && *v != 0 {
            self.studio_mut().set_browser(false);
        }
        if (10..80).contains(&i)
            || (100..110).contains(&i)
            || i == 150
            || (Studio::HALATION_GAIN..=Studio::HALATION_STREAK).contains(&i)
            || i == Studio::GRAIN_PLATE
        {
            UiSideEffect::LutParamsChanged
        } else {
            UiSideEffect::None
        }
    }
}

#[cfg(test)]
const GOLDEN_TOOLS_HEX: &str = concat!(
    "5354544c01000000e309af054149af056bc1278de349af8d63c1af8d6349af85e3c1278de349af056bc1278de3c1278d",
    "2b49af050b49270d634923056bc1278de349af054bc1228de349af0104c1278de3091f01610327000301004223c1278d",
    "e309301ef45a609ef45ab0167cd2389ef4d2b816f4d2b89ef4da38167cd2389ef45ab0167cd238167cd2309ef45a109e",
    "7c52b89e305ab0167cd2389ef45a101630d2389ef45221137cd2381e241312257c101000105434167cd2381e820349af",
    "11e349af056bc1278de349270d6b49270de3492f8d6bc1278de349af056bc1278d6bc12705e349af05e3c1a70de301af",
    "056bc1278de349af356b01278de349a34360c1278d0309053040410002010006456bc1278d03d4189ef430389ef45ab0",
    "167cd2389e7c52b09e7c52389e74d2b0167cd2389ef45ab0167cd2b0167c1a389ef41a3816fc523812f45ab0167cd238",
    "9ef40ab0127cd2389ef010b2167cd2181e10516216101400101150b0167cd218210de349518de349af056bc1278de3c1",
    "a705e3c1a78de3c927056bc1278de349af056bc127056bc12f8de3490f8d6b41a78d2349af056bc1278de3492f0520c1",
    "278de34132046bc1270d230202146b000101002301056bc1270d00000000000000000000000000000000000000000000",
    "000000000000000000000000000000000000000000000000000000009bcc16e9",
);

#[cfg(test)]
fn golden_tools() -> Toolkit {
    let mut tools = Toolkit::default();
    for (slot, bank) in tools.0.iter_mut().enumerate() {
        for (i, v) in bank.0.iter_mut().enumerate() {
            let max = usize::from(Studio::max_value(i));
            *v = ((slot * 37 + i * 11 + 3) % (max + 1)) as u8;
        }
    }
    tools
}

#[cfg(test)]
fn golden_bytes() -> [u8; 512] {
    let mut out = [0u8; 512];
    for (i, dst) in out.iter_mut().enumerate() {
        let hi = GOLDEN_TOOLS_HEX.as_bytes()[2 * i];
        let lo = GOLDEN_TOOLS_HEX.as_bytes()[2 * i + 1];
        let nibble = |b: u8| match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            _ => 0,
        };
        *dst = nibble(hi) * 16 + nibble(lo);
    }
    out
}

#[test]
fn all_studio_slots_roundtrip_and_reject_damage() {
    assert_eq!(PAGES.len(), LABELS.len());
    let mut tools = Toolkit::default();
    for (i, slot) in tools.0.iter_mut().enumerate() {
        for (j, v) in slot.0.iter_mut().enumerate() {
            *v = ((i * 5 + j) % 16) as u8;
            *v = (*v).min(Studio::max_value(j));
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

#[test]
fn golden_five_bank_sector_and_legacy_decoding_are_pinned() {
    let tools = golden_tools();
    let encoded = tools.encode();
    assert_eq!(encoded, golden_bytes());
    assert_eq!(Toolkit::decode(&encoded), Some(tools));

    // Every bank contributes to the pinned fixture.
    for slot in 0..CUSTOM_SLOT_COUNT {
        assert_ne!(tools.0[slot], Studio::default());
        assert!(encoded[8 + slot * 90..8 + (slot + 1) * 90]
            .iter()
            .any(|&b| b != 0));
    }

    // Older zero-filled banks decode centered controls to neutral and leave
    // non-centered controls off without inventing new defaults.
    let mut legacy = [0u8; 512];
    legacy[..5].copy_from_slice(b"STTL\x01");
    legacy[5..8].copy_from_slice(&[0xaa, 0xbb, 0xcc]);
    let crc = crc32_ieee(&legacy[..508]);
    legacy[508..].copy_from_slice(&crc.to_le_bytes());
    let decoded = Toolkit::decode(&legacy).unwrap();
    let expected = Studio(core::array::from_fn(|i| {
        if Studio::is_centered(i) {
            8
        } else {
            0
        }
    }));
    assert!(decoded.0.iter().all(|slot| *slot == expected));

    for bad in [
        {
            let mut b = encoded;
            b[42] ^= 1;
            b
        },
        {
            let mut b = encoded;
            b[508] ^= 1;
            b
        },
        {
            let mut b = encoded;
            b[0] = b'X';
            b
        },
        {
            let mut b = encoded;
            b[4] = 2;
            b
        },
    ] {
        assert!(Toolkit::decode(&bad).is_none());
    }
    assert!(Toolkit::decode(&encoded[..511]).is_none());
    assert!(Toolkit::decode(&[0u8; 513]).is_none());
}

#[test]
fn halation_page_edits_only_tuning_bytes_and_resets() {
    let mut ui = UiController {
        active_screen: super::ActiveScreen::Studio,
        studio_cursor: 170,
        ..UiController::default()
    };
    ui.handle_action(CameraAction::DialDelta(2));
    assert_eq!(ui.studio().0[Studio::HALATION_GAIN], 10);
    ui.handle_action(CameraAction::NavigateDown);
    assert_eq!(ui.studio_cursor, 171);
    ui.handle_action(CameraAction::DialDelta(1));
    assert_eq!(ui.studio().0[Studio::HALATION_SPREAD], 9);
    assert_eq!(ui.studio().0[Studio::ROLL_USED_LO], 0);
    for _ in 0..12 {
        ui.handle_action(CameraAction::NavigateDown);
    }
    assert!(Studio::is_selectable(usize::from(ui.studio_cursor)));
    ui.studio_cursor = 175;
    ui.handle_action(CameraAction::DialDelta(1));
    assert_eq!(ui.studio().0[Studio::GRAIN_PLATE], 1);
    ui.handle_action(CameraAction::DialDelta(-1));
    assert_eq!(ui.studio().0[Studio::GRAIN_PLATE], 0);
    ui.studio_cursor = 170;
    ui.handle_action(CameraAction::TouchAt { x: 650, y: 459 });
    for i in Studio::HALATION_GAIN..=Studio::HALATION_STREAK {
        assert_eq!(ui.studio().0[i], 8);
    }
    assert_eq!(ui.studio().0[Studio::GRAIN_PLATE], 0);
    ui.handle_action(CameraAction::DialDelta(1));
    assert_eq!(ui.studio().0[Studio::HALATION_GAIN], 9);
}

#[test]
fn named_accessors_signed_decode_and_roll_exclusion() {
    let mut studio = Studio::default();
    assert_eq!(studio.signed(Studio::TONE_CONTRAST), 0);
    studio.0[Studio::TONE_CONTRAST] = 0;
    assert_eq!(studio.signed(Studio::TONE_CONTRAST), -8);
    studio.0[Studio::TONE_CONTRAST] = 15;
    assert_eq!(studio.signed(Studio::TONE_CONTRAST), 7);
    studio.0[Studio::ROLL_LIMIT] = 5;
    assert_eq!(studio.signed(Studio::ROLL_LIMIT), 5);
    studio.set_scope(4);
    studio.set_profile(3);
    studio.set_browser(true);
    assert_eq!(
        (studio.scope(), studio.profile(), studio.browser()),
        (4, 3, true)
    );
    for used in [0, 5, 15, 16, 43, 255] {
        studio.set_roll_used(used);
        assert_eq!(studio.roll_used(), used);
    }
    studio.set_advance_lock(true);
    studio.set_generation(15);
    studio.bump_generation();
    assert_eq!((studio.advance_lock(), studio.generation()), (true, 0));

    let tools = golden_tools();
    let mut first = Crc32::new();
    tools.update_grade_crc(&mut first);
    let mut changed = tools;
    for (slot, bank) in changed.0.iter_mut().enumerate() {
        bank.set_roll_used(1 + slot as u8);
        bank.set_advance_lock(slot % 2 == 0);
        bank.set_generation(7 + slot as u8);
    }
    let mut second = Crc32::new();
    changed.update_grade_crc(&mut second);
    assert_eq!(first.finish(), second.finish());

    changed.0[3].0[Studio::TONE_CONTRAST] ^= 1;
    let mut third = Crc32::new();
    changed.update_grade_crc(&mut third);
    assert_ne!(first.finish(), third.finish());

    let encoded = tools.encode();
    let mut wire_a = Crc32::new();
    Toolkit::update_encoded_grade_crc(&encoded, &mut wire_a);
    let mut roll_changed = encoded;
    for slot in 0..CUSTOM_SLOT_COUNT {
        let base = 8 + slot * 90;
        roll_changed[base + 85] ^= 0x5a;
        roll_changed[base + 86] ^= 0xa5;
    }
    let mut wire_b = Crc32::new();
    Toolkit::update_encoded_grade_crc(&roll_changed, &mut wire_b);
    assert_eq!(wire_a.finish(), wire_b.finish());
    roll_changed[8 + Studio::TONE_CONTRAST / 2] ^= 0x10;
    let mut wire_c = Crc32::new();
    Toolkit::update_encoded_grade_crc(&roll_changed, &mut wire_c);
    assert_ne!(wire_a.finish(), wire_c.finish());
    assert!(Toolkit::valid_bytes(&encoded));
    assert!(!Toolkit::valid_bytes(&roll_changed));
}
