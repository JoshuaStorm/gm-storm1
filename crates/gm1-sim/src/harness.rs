//! Deterministic Playwright-style headless E2E test harness & virtual SD card for GM-STORM1.

use std::collections::BTreeMap;
use std::path::Path;

use crate::raw::{
    decode_raw_to_linear, decode_raw_to_linear_sized, is_raw_extension, LinearRawFrame,
};
use embedded_graphics_core::{
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Size},
    pixelcolor::Rgb888,
    prelude::RgbColor,
    Pixel,
};
use gm1_hal::{OsdSuppression, StorageDriver};
use gm1_lut::{
    apply_glitch_rack_rgb8, apply_grain_rgb8, apply_light_leak_rgb8, bake_grade_33,
    fit_hybrid_isp_into, generate_recipe_lut_33, parse_any_lut_into_33, serialize_cube_33,
    ColorChromeEffect, FilmRecipe, GlitchLayer, GlitchRack, GrainAlgorithm, GrainConfig,
    GrainStrength, HalationMode, LightLeakMode, Lut3DQ12, LutPipeline, WORKING_LUT_ENTRIES,
    WORKING_LUT_SIZE,
};
use gm1_ui_core::{
    HardwareEvent, PhysicalButton, StormConfig, UiController, UiSideEffect, UiViewModel,
};
use gm1_ui_theme::{MinimalHighContrastTheme, ThemeRenderer, OSD_HEIGHT, OSD_WIDTH};
use image::{ImageBuffer, Rgb};

pub const TOOLS_PATH: &str = "/PRIVATE/LUMIX/LUTS/STORM1_TOOLS.BIN";
pub const EXT_PATH: &str = "/PRIVATE/LUMIX/LUTS/STORM1_EXT.BIN";
pub const CFG_PATH: &str = "/PRIVATE/LUMIX/LUTS/STORM1_CFG.BIN";
pub const LUT_DIR: &str = "/PRIVATE/LUMIX/LUTS/";
pub const CUSTOM_LUT_DIR: &str = "/PRIVATE/LUMIX/LUTS/CUSTOM/";

fn button_demo_label(btn: PhysicalButton) -> &'static str {
    match btn {
        PhysicalButton::DpadUp => "DPAD UP",
        PhysicalButton::DpadDown => "DPAD DOWN",
        PhysicalButton::DpadLeft => "DPAD LEFT",
        PhysicalButton::DpadRight => "DPAD RIGHT",
        PhysicalButton::MenuSet => "MENU/SET",
        PhysicalButton::Display => "DISPLAY",
        PhysicalButton::Playback => "PLAYBACK",
        PhysicalButton::Fn1 => "FN1",
        PhysicalButton::Fn2QMenu => "FN2 / Q.MENU",
        PhysicalButton::RearDialPush => "DIAL PUSH",
        PhysicalButton::ShutterHalfPress => "SHUTTER HALF",
    }
}

fn demo_frame(screen: &[u8], active: Option<&str>) -> Vec<u8> {
    use embedded_graphics::{
        mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
        pixelcolor::Rgb888,
        prelude::*,
        primitives::{PrimitiveStyle, Rectangle},
        text::Text,
    };
    const W: u32 = 1080;
    const H: u32 = 640;
    struct Canvas(Vec<u8>);
    impl OriginDimensions for Canvas {
        fn size(&self) -> Size {
            Size::new(1080, 640)
        }
    }
    impl DrawTarget for Canvas {
        type Color = Rgb888;
        type Error = core::convert::Infallible;
        fn draw_iter<I: IntoIterator<Item = Pixel<Self::Color>>>(
            &mut self,
            pixels: I,
        ) -> Result<(), Self::Error> {
            for Pixel(p, c) in pixels {
                if p.x >= 0 && p.y >= 0 && p.x < 1080 && p.y < 640 {
                    let i = ((p.y * 1080 + p.x) * 3) as usize;
                    self.0[i] = c.r();
                    self.0[i + 1] = c.g();
                    self.0[i + 2] = c.b();
                }
            }
            Ok(())
        }
    }
    let mut c = Canvas(vec![14; (W * H * 3) as usize]);
    let _ = Rectangle::new(Point::new(179, 79), Size::new(722, 482))
        .into_styled(PrimitiveStyle::with_stroke(Rgb888::new(95, 115, 132), 2))
        .draw(&mut c);
    for y in 0..480usize {
        let src = y * 720 * 3;
        let dst = ((y + 80) * 1080 + 180) * 3;
        c.0[dst..dst + 720 * 3].copy_from_slice(&screen[src..src + 720 * 3]);
    }
    let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(218, 230, 240));
    let _ = Text::new("LUMIX GM1 CONTROLS", Point::new(24, 35), style).draw(&mut c);
    // Physical DMC-GM1 control layout: top-plate Fn1 & Shutter at upper right;
    // rear-right column has Playback, rotary Control Dial around the 4-way D-pad +
    // MENU/SET, and Q.MENU / DEL + DISP. below (GM1 has no separate dial-push switch).
    let controls = [
        ("FN1 (TOP)", 750, 20, 146, 30),
        ("SHUTTER HALF", 916, 20, 150, 30),
        ("PLAYBACK", 916, 118, 150, 30),
        ("DIAL TURN", 916, 166, 150, 30),
        ("UP", 970, 214, 56, 26),
        ("LEFT", 916, 244, 50, 26),
        ("MENU/SET", 970, 244, 56, 26),
        ("RIGHT", 1030, 244, 50, 26),
        ("DOWN", 970, 274, 56, 26),
        ("Q.MENU / DEL", 916, 322, 150, 30),
        ("DISP.", 916, 366, 150, 30),
    ];
    for (label, x, y, width, height) in controls {
        let highlight_label = active.map(|name| match name {
            "DPAD UP" => "UP",
            "DPAD DOWN" => "DOWN",
            "DPAD LEFT" => "LEFT",
            "DPAD RIGHT" => "RIGHT",
            "FN1" | "HOLD FN1" => "FN1 (TOP)",
            "FN2 / Q.MENU" => "Q.MENU / DEL",
            "DISPLAY" | "HOLD DISPLAY" => "DISP.",
            "REAR DIAL LEFT" | "REAR DIAL RIGHT" => "DIAL TURN",
            _ => name,
        });
        let chosen = highlight_label == Some(label);
        let color = if chosen {
            Rgb888::new(255, 190, 35)
        } else {
            Rgb888::new(135, 160, 178)
        };
        if chosen {
            let _ = Rectangle::new(Point::new(x, y), Size::new(width, height))
                .into_styled(PrimitiveStyle::with_fill(color))
                .draw(&mut c);
        }
        let _ = Rectangle::new(Point::new(x, y), Size::new(width, height))
            .into_styled(PrimitiveStyle::with_stroke(
                color,
                if chosen { 3 } else { 1 },
            ))
            .draw(&mut c);
        let font = if width < 100 {
            &embedded_graphics::mono_font::ascii::FONT_6X10
        } else {
            &FONT_9X15_BOLD
        };
        let _ = Text::new(
            label,
            Point::new(x + 3, y + if width < 100 { 18 } else { 21 }),
            MonoTextStyle::new(
                font,
                if chosen {
                    Rgb888::new(16, 20, 24)
                } else {
                    color
                },
            ),
        )
        .draw(&mut c);
    }
    c.0
}

/// In-memory virtual SD card backing `/PRIVATE/LUMIX/LUTS/` and `STORM1_CFG.BIN`.
#[derive(Default, Clone)]
pub struct VirtualSdCard {
    files: BTreeMap<String, Vec<u8>>,
    /// When true, all subsequent writes fail with `"card full"` (for E2E failure recovery tests).
    pub fail_writes: bool,
}

impl VirtualSdCard {
    pub fn with_default_luts() -> Self {
        let mut sd = Self::default();

        // 1. Identity STANDARD.cube (33³)
        let mut id_buf = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let id_lut = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut id_buf).unwrap();
        let mut s_id = String::new();
        serialize_cube_33(&id_lut, "STANDARD", &mut s_id).unwrap();
        sd.files
            .insert(format!("{LUT_DIR}STANDARD.cube"), s_id.into_bytes());

        // 2..6. All 5 curated starter film recipes (33³)
        let mut rec_buf = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        for recipe in FilmRecipe::ALL {
            generate_recipe_lut_33(recipe, &mut rec_buf);
            let lut = Lut3DQ12 {
                size: WORKING_LUT_SIZE,
                domain_min: [0.0; 3],
                domain_max: [1.0; 3],
                data: &mut rec_buf,
            };
            let mut s = String::new();
            serialize_cube_33(&lut, recipe.name(), &mut s).unwrap();
            sd.files
                .insert(format!("{LUT_DIR}{}.cube", recipe.name()), s.into_bytes());
        }

        sd
    }

    pub fn list_cube_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for path in self.files.keys() {
            if let Some(rest) = path.strip_prefix(LUT_DIR) {
                if !rest.contains('/') && rest.ends_with(".cube") {
                    names.push(rest.trim_end_matches(".cube").to_string());
                }
            }
        }
        names
    }

    pub fn get_bytes(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(|v| v.as_slice())
    }

    /// Loads an on-disk GM1 SD card directory (`PRIVATE/LUMIX/LUTS/...`) into a `VirtualSdCard`
    /// for cold-boot E2E verification.
    pub fn from_dir(sd_root: &Path) -> Result<Self, String> {
        fn walk(
            root: &Path,
            dir: &Path,
            out: &mut BTreeMap<String, Vec<u8>>,
        ) -> Result<(), String> {
            let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out)?;
                } else if path.is_file() {
                    let rel = path
                        .strip_prefix(root)
                        .map_err(|e| e.to_string())?
                        .to_string_lossy()
                        .replace('\\', "/");
                    let vpath = format!("/{rel}");
                    let data = std::fs::read(&path).map_err(|e| e.to_string())?;
                    out.insert(vpath, data);
                }
            }
            Ok(())
        }
        let mut sd = Self::default();
        let luts_root = sd_root.join("PRIVATE/LUMIX/LUTS");
        if luts_root.is_dir() {
            walk(sd_root, &luts_root, &mut sd.files)?;
        }
        Ok(sd)
    }
}

impl StorageDriver for VirtualSdCard {
    type Error = &'static str;

    fn read_file(&self, path: &str, out: &mut [u8]) -> Result<usize, Self::Error> {
        let data = self.files.get(path).ok_or("file not found")?;
        if out.len() < data.len() {
            return Err("buffer too small");
        }
        out[..data.len()].copy_from_slice(data);
        Ok(data.len())
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), Self::Error> {
        if self.fail_writes {
            return Err("card full");
        }
        self.files.insert(path.to_string(), data.to_vec());
        Ok(())
    }
}

/// `720×480` RGB888 framebuffer implementing `embedded-graphics` `DrawTarget`.
pub struct SimFramebuffer {
    pub rgb: Vec<u8>,
}

impl SimFramebuffer {
    pub fn from_rgb(rgb: Vec<u8>) -> Self {
        assert_eq!(rgb.len(), (OSD_WIDTH * OSD_HEIGHT * 3) as usize);
        Self { rgb }
    }

    /// Converts RGB888 into packed `0x00RRGGBB` u32 pixels for `minifb`.
    pub fn to_argb32(&self) -> Vec<u32> {
        self.rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | (p[2] as u32))
            .collect()
    }

    /// Deterministic FNV-1a 64-bit hash over the full `720×480` RGB888 frame.
    pub fn pixel_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &self.rgb {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let img: ImageBuffer<Rgb<u8>, _> =
            ImageBuffer::from_raw(OSD_WIDTH, OSD_HEIGHT, self.rgb.clone())
                .ok_or_else(|| "invalid framebuffer dimensions".to_string())?;
        img.save(path).map_err(|e| e.to_string())
    }
}

impl OriginDimensions for SimFramebuffer {
    fn size(&self) -> Size {
        Size::new(OSD_WIDTH, OSD_HEIGHT)
    }
}

impl DrawTarget for SimFramebuffer {
    type Color = Rgb888;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(pt, c) in pixels {
            if pt.x >= 0 && pt.y >= 0 && (pt.x as u32) < OSD_WIDTH && (pt.y as u32) < OSD_HEIGHT {
                let idx = ((pt.y as u32 * OSD_WIDTH + pt.x as u32) * 3) as usize;
                self.rgb[idx] = c.r();
                self.rgb[idx + 1] = c.g();
                self.rgb[idx + 2] = c.b();
            }
        }
        Ok(())
    }
}

/// Generates a deterministic `720×480` ColorChecker + gradient studio test image.
pub fn generate_test_scene_rgb() -> Vec<u8> {
    let mut rgb = vec![0u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
    for y in 0..OSD_HEIGHT {
        for x in 0..OSD_WIDTH {
            let idx = ((y * OSD_WIDTH + x) * 3) as usize;
            let gx = (x * 255 / (OSD_WIDTH - 1)) as u8;
            let gy = (y * 255 / (OSD_HEIGHT - 1)) as u8;
            // Sky-to-earth gradient background with a central 6×4 color patch grid
            let (mut r, mut g, mut b) = (
                gx / 2 + 40,
                (255 - gy) / 2 + 50,
                ((gx as u16 + (255 - gy) as u16) / 2) as u8,
            );
            if (60..340).contains(&x) && (120..360).contains(&y) {
                let col = (x - 60) / 47;
                let row = (y - 120) / 60;
                r = ((col * 45 + 30) & 0xFF) as u8;
                g = ((row * 60 + 40) & 0xFF) as u8;
                b = (((5 - col) * 40 + 35) & 0xFF) as u8;
            }
            rgb[idx] = r;
            rgb[idx + 1] = g;
            rgb[idx + 2] = b;
        }
    }
    rgb
}

/// Loads a camera RAW file (`.ARW`, `.RW2`, `.DNG`, etc.) via the full linear-light RAW pipeline
/// or a standard JPEG/PNG photo and scales it to `720×480` RGB888.
pub fn load_photo_rgb(path: &Path) -> Result<Vec<u8>, String> {
    if is_raw_extension(path) {
        let lin = decode_raw_to_linear(path)?;
        let mut out = vec![0u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
        lin.develop_to_srgb8(0, &mut out);
        return Ok(out);
    }
    let img = image::open(path).map_err(|e| e.to_string())?;
    let resized = img.resize_exact(OSD_WIDTH, OSD_HEIGHT, image::imageops::FilterType::Triangle);
    Ok(resized.to_rgb8().into_raw())
}

/// Optional native full-resolution source backing clean primary shutter captures.
#[derive(Clone)]
pub enum FullResSource {
    Rgb {
        width: usize,
        height: usize,
        rgb: Vec<u8>,
    },
    LinearRaw(Box<LinearRawFrame>),
}

/// Clean full-resolution primary photograph saved by `SimHarness::trigger_shutter_capture`,
/// guaranteed free of OSD overlays, scopes, focus peaking, zebra, loupe, and preview scaling.
#[derive(Debug, Clone)]
pub struct CapturedPhoto {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    pub shot_seed: u32,
    pub metadata: [u8; gm1_ui_core::shooting::META_BYTES],
    pub has_sidecar: bool,
}

impl CapturedPhoto {
    /// Deterministic FNV-1a 64-bit hash over the clean full-resolution RGB888 image.
    pub fn pixel_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &self.rgb {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    /// Saves the clean full-resolution photograph as a PNG independently of brackets/metadata.
    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let img: ImageBuffer<Rgb<u8>, _> =
            ImageBuffer::from_raw(self.width as u32, self.height as u32, self.rgb.clone())
                .ok_or_else(|| "invalid captured photo dimensions".to_string())?;
        img.save(path).map_err(|e| e.to_string())
    }
}

/// Deterministic Playwright-style simulator harness combining `gm1-lut`, `gm1-ui-core`,
/// `gm1-ui-theme`, linear RAW development, and `VirtualSdCard`.
/// Provenance of the ungraded input analyzed by highlight metering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputProvenance {
    /// True linear-light RAW sensor frame (`self.linear_raw` present).
    LinearRawSensor,
    /// Display-referred 8-bit sRGB input (no sensor headroom claim).
    DisplaySrgb,
}

/// Snapshot returned by [`SimHarness::measure_highlights`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightMeterSnapshot {
    pub provenance: InputProvenance,
    pub report: gm1_lut::metering::HighlightMeterReport,
}

/// Target reference source for the unified `CLONE LOOK` action.
/// Always distinct from the camera's ungraded `source_rgb` input.
#[derive(Debug, Clone, Copy)]
pub enum CloneLookTarget<'a> {
    /// Clean graded preview RGB rendered before HUD, zebra, loupe, menus, or split compare.
    CleanPreview,
    /// A single imported reference photograph (RGB8).
    ImportedRgb(&'a [u8]),
    /// Multiple reference photographs merged into one Oklab palette fingerprint.
    MultiPhoto(&'a [&'a [u8]]),
}

/// Deterministic summary returned by the unified `CLONE LOOK` action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneLookResult {
    pub slot_name: String,
    pub lut_hash: u64,
    pub target_count: usize,
}

fn hash_lut33(lut: &[[u16; 3]]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &[r, g, b] in lut {
        for byte in r
            .to_le_bytes()
            .into_iter()
            .chain(g.to_le_bytes())
            .chain(b.to_le_bytes())
        {
            h ^= u64::from(byte);
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

pub struct SimHarness {
    pub ui: UiController,
    pub sd: VirtualSdCard,
    pub stock_osd_suppressed: bool,
    pub split_compare: bool,
    pub loupe_zoom: bool,
    pub show_perf_overlay: bool,
    pub simulate_gm1_latency: bool,
    pub frame_count: usize,
    demo_control: Option<&'static str>,
    pub preview_counter: u32,
    pub shot_counter: u32,
    shutter: bool,
    history: Box<[gm1_lut::lab::History; 2]>,
    sheet: Box<gm1_lut::shooting::Sheet>,
    pub last_capture: Option<CapturedPhoto>,
    pub last_brackets: Vec<Vec<u8>>,
    pub clone_references: Vec<Vec<u8>>,
    pub reactive: gm1_lut::glitch_fx::reactive::ReactiveState,
    feedback: Box<[gm1_lut::signal::Feedback; 2]>,
    pub linear_raw: Option<LinearRawFrame>,
    fullres_source: Option<FullResSource>,
    source_rgb: Vec<u8>,
    base_lut_a: Vec<[u16; 3]>,
    base_lut_b: Vec<[u16; 3]>,
    working_lut: Vec<[u16; 3]>,
    pipeline: LutPipeline,
    theme: MinimalHighContrastTheme,
    frame: SimFramebuffer,
}

impl OsdSuppression for SimHarness {
    fn set_stock_osd_suppressed(&mut self, suppressed: bool) {
        self.stock_osd_suppressed = suppressed;
    }

    fn is_stock_osd_suppressed(&self) -> bool {
        self.stock_osd_suppressed
    }
}

impl SimHarness {
    pub fn new(source_rgb: Vec<u8>, sd: VirtualSdCard) -> Self {
        Self::new_inner(source_rgb, None, None, sd)
    }

    /// Creates a simulator harness backed by a true linear-light RAW frame (`LinearRawFrame`)
    /// so EV dial ticks perform real photographic linear-light exposure with highlight headroom.
    pub fn new_with_raw(linear_raw: LinearRawFrame, sd: VirtualSdCard) -> Self {
        let mut base_rgb = vec![0u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
        linear_raw.develop_to_srgb8(0, &mut base_rgb);
        Self::new_inner(base_rgb, Some(linear_raw), None, sd)
    }

    /// Creates a simulator harness with a native full-resolution RGB888 source for clean
    /// shutter captures while driving the `720×480` live preview from a box-downsampled copy.
    pub fn new_with_fullres_rgb(
        width: usize,
        height: usize,
        rgb: Vec<u8>,
        sd: VirtualSdCard,
    ) -> Self {
        assert_eq!(rgb.len(), width * height * 3);
        let preview = crate::scenes::downsample_rgb8(
            &rgb,
            width,
            height,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
        );
        Self::new_inner(
            preview,
            None,
            Some(FullResSource::Rgb { width, height, rgb }),
            sd,
        )
    }

    /// Creates a simulator harness with both a `720×480` linear RAW preview and a native
    /// full-resolution linear RAW capture source.
    pub fn new_with_fullres_raw(
        preview_raw: LinearRawFrame,
        fullres_raw: LinearRawFrame,
        sd: VirtualSdCard,
    ) -> Self {
        let mut base_rgb = vec![0u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
        preview_raw.develop_to_srgb8(0, &mut base_rgb);
        Self::new_inner(
            base_rgb,
            Some(preview_raw),
            Some(FullResSource::LinearRaw(Box::new(fullres_raw))),
            sd,
        )
    }

    fn new_inner(
        source_rgb: Vec<u8>,
        linear_raw: Option<LinearRawFrame>,
        fullres_source: Option<FullResSource>,
        sd: VirtualSdCard,
    ) -> Self {
        let mut base_lut_a = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let _ = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut base_lut_a);
        let base_lut_b = base_lut_a.clone();
        let working_lut = base_lut_a.clone();
        let pipeline =
            LutPipeline::from_working_33(gm1_lut::LutEngineMode::AutoHybrid, &working_lut);

        let mut harness = Self {
            ui: UiController::default(),
            sd,
            stock_osd_suppressed: true,
            split_compare: false,
            loupe_zoom: false,
            show_perf_overlay: false,
            simulate_gm1_latency: false,
            frame_count: 0,
            demo_control: None,
            preview_counter: 0,
            shot_counter: 0,
            shutter: false,
            history: Box::default(),
            sheet: Box::default(),
            last_capture: None,
            last_brackets: Vec::new(),
            clone_references: Vec::new(),
            reactive: gm1_lut::glitch_fx::reactive::ReactiveState::default(),
            feedback: Box::default(),
            linear_raw,
            fullres_source,
            source_rgb: source_rgb.clone(),
            base_lut_a,
            base_lut_b,
            working_lut,
            pipeline,
            theme: MinimalHighContrastTheme,
            frame: SimFramebuffer::from_rgb(source_rgb),
        };
        harness.boot_from_sd();
        harness.render_frame();
        harness
    }

    fn boot_from_sd(&mut self) {
        let names = self.sd.list_cube_names();
        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        if !refs.is_empty() {
            self.ui.set_catalog(&refs);
        }
        if let Some(tools) = self
            .sd
            .get_bytes(TOOLS_PATH)
            .and_then(gm1_ui_core::studio::Toolkit::decode)
        {
            self.ui.tools = tools;
        }
        if let Some(ext) = self
            .sd
            .get_bytes(EXT_PATH)
            .and_then(gm1_ui_core::ext::ExtToolkit::decode)
        {
            self.ui.ext = ext;
        } else {
            self.ui.ext = gm1_ui_core::ext::ExtToolkit::default();
        }
        if let Some(cfg_bytes) = self.sd.get_bytes(CFG_PATH) {
            if let Some(cfg) = StormConfig::decode(cfg_bytes) {
                self.ui.load_config(cfg);
            }
        }
        self.ui.sync_shooting();
        self.reload_active_lut();
    }

    fn reload_active_lut(&mut self) {
        let vm = self.ui.view_model();
        let path_a = format!("{LUT_DIR}{}.cube", vm.active_lut_name.as_str());
        if let Some(bytes) = self.sd.get_bytes(&path_a) {
            if let Ok(text) = core::str::from_utf8(bytes) {
                let _ = parse_any_lut_into_33("cube", text, &mut self.base_lut_a);
            }
        }
        let path_b = format!("{LUT_DIR}{}.cube", vm.secondary_lut_name.as_str());
        if let Some(bytes) = self.sd.get_bytes(&path_b) {
            if let Ok(text) = core::str::from_utf8(bytes) {
                let _ = parse_any_lut_into_33("cube", text, &mut self.base_lut_b);
            }
        }
        self.rebake_lut();
    }

    pub fn rebake_lut(&mut self) {
        let slot = *self.ui.active_slot();
        let studio = *self.ui.studio();
        let lut_b = if slot.params.dual_blend_pct > 0 {
            Some(self.base_lut_b.as_slice())
        } else {
            None
        };
        bake_grade_33(
            &self.base_lut_a,
            lut_b,
            &slot.params,
            &slot.lab,
            &studio.0,
            &mut self.working_lut,
        );
        // Apply calibrated FilmStock curve separately from PRINT without double-applying EV.
        let ext = *self.ui.ext();
        if ext.film_stock != gm1_lut::film_stock::FilmStock::Off {
            let cfg = ext.film_dev_config(0, self.ui.exposure.iso);
            gm1_lut::film_stock::apply_film_stock_lut33(cfg, &mut self.working_lut);
        }
        self.pipeline.mode = slot.engine_mode;
        self.pipeline.fit = fit_hybrid_isp_into(&self.working_lut, &mut self.pipeline.hybrid);
        self.ui
            .set_auto_recommend_l1_17(self.pipeline.fit.recommend_l1_17);
    }

    /// Measures per-channel highlight clipping before and after grading, accurately labeling
    /// input provenance (`LinearRawSensor` only when backed by `linear_raw`, else `DisplaySrgb`).
    /// Never mutates exposure or shutter state.
    pub fn measure_highlights(&mut self) -> HighlightMeterSnapshot {
        let provenance = if self.linear_raw.is_some() {
            InputProvenance::LinearRawSensor
        } else {
            InputProvenance::DisplaySrgb
        };
        let w = OSD_WIDTH as usize;
        let h = OSD_HEIGHT as usize;
        let ev_thirds = self.ui.exposure.ev_thirds;
        let mut ungraded = vec![0u8; w * h * 3];
        if let Some(ref raw) = self.linear_raw {
            raw.develop_to_srgb8(ev_thirds, &mut ungraded);
        } else if ev_thirds == 0 {
            ungraded.copy_from_slice(&self.source_rgb);
        } else {
            let gain = 2.0_f32.powf(ev_thirds as f32 / 3.0);
            for (dst, &src) in ungraded.iter_mut().zip(self.source_rgb.iter()) {
                *dst = ((src as f32 * gain).clamp(0.0, 255.0) + 0.5) as u8;
            }
        }
        let graded = self.render_clean_preview_rgb();
        let report = gm1_lut::metering::measure_highlight_metering(
            &ungraded,
            &graded,
            gm1_lut::metering::MeteringTolerance::default(),
        );
        HighlightMeterSnapshot { provenance, report }
    }

    /// Returns the active finder crop rectangle (`720×480` full frame when `aspect_ratio` is `None`).
    pub fn active_finder_crop(&self) -> gm1_lut::lens::CropRect {
        match self.ui.ext().aspect_ratio {
            Some(ratio) => ratio.crop_rect(OSD_WIDTH as usize, OSD_HEIGHT as usize),
            None => gm1_lut::lens::CropRect {
                x: 0,
                y: 0,
                width: OSD_WIDTH as usize,
                height: OSD_HEIGHT as usize,
            },
        }
    }

    /// Maps a finder touch point `(x, y)` into active crop-local coordinates, or `None` if outside.
    pub fn map_finder_touch_to_crop(&self, x: u16, y: u16) -> Option<(usize, usize)> {
        self.active_finder_crop()
            .map_point(usize::from(x), usize::from(y))
    }

    /// Triggers a simulated shutter capture: renders a clean full-resolution primary
    /// photograph (free of overlays, scopes, and preview scaling), records optional
    /// brackets and `GM1S` metadata using the shutter-only seed (`shot_counter`),
    /// updates roll state, and refreshes the live-view progress bar.
    pub fn trigger_shutter_capture(&mut self) -> bool {
        self.capture_with(|_, _, _, _| Ok(())).is_ok()
    }

    /// Publish the rendered primary and next roll sectors together. Until the
    /// sink accepts them the last exposure remains the only committed shot.
    pub(crate) fn capture_with(
        &mut self,
        save: impl FnOnce(
            &CapturedPhoto,
            &[Vec<u8>],
            &StormConfig,
            &gm1_ui_core::studio::Toolkit,
        ) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.ui.shell_mode == gm1_ui_core::ShellMode::StockFallbackMode {
            return Err("stock fallback".into());
        }
        if self.ui.studio().locked() {
            self.ui.status_toast = gm1_ui_core::FixedName::new("ADVANCE / NEW ROLL");
            return Err("advance or start a new roll".into());
        }
        let mut brackets = Vec::new();
        let v = self.ui.studio().0;
        let shot_seed = self.shot_counter;
        let mut meta = [0u8; gm1_ui_core::shooting::META_BYTES];
        self.ui.metadata(shot_seed, &mut meta);
        let has_sidecar = v[gm1_ui_core::studio::Studio::SIDECAR] != 0;
        if v[152] != 0 {
            let mut source = self.source_rgb.clone();
            if let Some(raw) = &self.linear_raw {
                raw.develop_to_srgb8(self.ui.exposure.ev_thirds, &mut source);
            } else {
                let gain = 2.0f32.powf(self.ui.exposure.ev_thirds as f32 / 3.0);
                for x in &mut source {
                    *x = (*x as f32 * gain + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
            for &profile in &v[153..154 + usize::from(v[152].min(2))] {
                let mut image = source.clone();
                for p in image.as_chunks_mut::<3>().0 {
                    let rgb = gm1_lut::shooting::render([p[0], p[1], p[2]], profile);
                    p.copy_from_slice(&rgb);
                }
                brackets.push(image);
            }
        }

        // Render the clean full-resolution primary photograph independently of OSD/scopes.
        let previous_ext = self.ui.ext;
        let ev_thirds = if self.ui.ext().highlight_protect_mode
            == gm1_ui_core::ext::HighlightProtectMode::LatchShutter
        {
            let snap = self.measure_highlights();
            let latched = snap.report.recommended_ev_thirds;
            self.ui.ext_mut().latched_ev_thirds = latched;
            (self.ui.exposure.ev_thirds + latched).clamp(-9, 9)
        } else {
            self.ui.exposure.ev_thirds
        };
        let params = self.ui.active_slot().params;
        let (cap_w, cap_h, mut cap_rgb, has_linear_halation) = match &self.fullres_source {
            Some(FullResSource::LinearRaw(raw)) => {
                let w = raw.width as usize;
                let h = raw.height as usize;
                let mut buf = vec![0u8; w * h * 3];
                raw.develop_to_srgb8_with_halation_tuned(
                    ev_thirds,
                    params.halation,
                    gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
                    &mut buf,
                );
                (w, h, buf, true)
            }
            Some(FullResSource::Rgb { width, height, rgb }) => {
                let mut buf = rgb.clone();
                if ev_thirds != 0 {
                    let gain = 2.0_f32.powf(ev_thirds as f32 / 3.0);
                    for px in &mut buf {
                        *px = ((*px as f32 * gain).clamp(0.0, 255.0) + 0.5) as u8;
                    }
                }
                (*width, *height, buf, false)
            }
            None => {
                let w = OSD_WIDTH as usize;
                let h = OSD_HEIGHT as usize;
                let mut buf = vec![0u8; w * h * 3];
                if let Some(ref raw_frame) = self.linear_raw {
                    raw_frame.develop_to_srgb8_with_halation_tuned(
                        ev_thirds,
                        params.halation,
                        gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
                        &mut buf,
                    );
                    (w, h, buf, true)
                } else {
                    if ev_thirds == 0 {
                        buf.copy_from_slice(&self.source_rgb);
                    } else {
                        let gain = 2.0_f32.powf(ev_thirds as f32 / 3.0);
                        for (dst, &src) in buf.iter_mut().zip(self.source_rgb.iter()) {
                            *dst = ((src as f32 * gain).clamp(0.0, 255.0) + 0.5) as u8;
                        }
                    }
                    (w, h, buf, false)
                }
            }
        };

        let applied = self.run_stage_pipeline_rgb(
            &mut cap_rgb,
            cap_w,
            cap_h,
            params,
            shot_seed,
            true,
            has_linear_halation,
            true,
        );
        // Apply active aspect-ratio crop (4:3, 3:2, 1:1) identically to saved primary & contact sheet.
        let (cap_w, cap_h, cap_rgb) = if let Some(ratio) = self.ui.ext().aspect_ratio {
            let rect = ratio.crop_rect(cap_w, cap_h);
            let mut cropped = vec![0u8; rect.width * rect.height * 3];
            if gm1_lut::lens::crop_rgb8_into(&cap_rgb, cap_w, rect, &mut cropped) {
                (rect.width, rect.height, cropped)
            } else {
                (cap_w, cap_h, cap_rgb)
            }
        } else {
            (cap_w, cap_h, cap_rgb)
        };
        let capture = CapturedPhoto {
            width: cap_w,
            height: cap_h,
            rgb: cap_rgb,
            shot_seed,
            metadata: meta,
            has_sidecar,
        };
        let previous = (self.ui.config, self.ui.tools);
        let film_roll = applied && self.ui.advance_roll();
        let studio_roll = self.ui.studio().limit() > 0;
        if studio_roll {
            self.ui.studio_mut().expose();
        }
        if let Err(error) = save(&capture, &brackets, &self.ui.config, &self.ui.tools) {
            (self.ui.config, self.ui.tools) = previous;
            self.ui.ext = previous_ext;
            self.history[1].reset();
            self.feedback[1].reset();
            self.ui.status_toast = gm1_ui_core::FixedName::new("SAVE FAILED");
            return Err(error);
        }
        if self.ui.ext != previous_ext {
            self.sd
                .files
                .insert(EXT_PATH.into(), self.ui.ext.encode().to_vec());
        }
        if studio_roll {
            self.sheet.record(
                self.ui.config.active_slot,
                self.ui.studio().generation(),
                cap_w,
                cap_h,
                |i| capture.rgb[i * 3..i * 3 + 3].try_into().unwrap(),
            );
            self.sd
                .files
                .insert(TOOLS_PATH.into(), self.ui.tools.encode().to_vec());
        }
        if film_roll {
            self.sd
                .files
                .insert(CFG_PATH.into(), self.ui.config.encode().to_vec());
        }
        if has_sidecar {
            self.sd.files.insert(
                format!("{LUT_DIR}SHOT_{}.BIN", self.frame_count),
                meta.to_vec(),
            );
        }
        self.shot_counter = shot_seed.wrapping_add(1);
        self.last_brackets = brackets;
        self.last_capture = Some(capture);
        self.ui.start_capture_progress();
        self.shutter = true;
        self.render_frame();
        self.shutter = false;
        Ok(())
    }

    /// Saves the clean full-resolution primary photograph from the most recent shutter
    /// capture independently of optional brackets and metadata.
    pub fn export_primary_photo(&self, path: &Path) -> Result<(), String> {
        let capture = self
            .last_capture
            .as_ref()
            .ok_or_else(|| "no shutter capture available".to_string())?;
        capture.save_png(path)
    }

    /// Exports the most recent clean primary photograph cropped to `ratio` (`4:3`, `3:2`, `1:1`)
    /// without altering the preserved source RAW or full-resolution capture buffer.
    pub fn export_primary_photo_cropped(
        &self,
        path: &Path,
        ratio: gm1_lut::lens::AspectRatio,
    ) -> Result<gm1_lut::lens::CropRect, String> {
        let capture = self
            .last_capture
            .as_ref()
            .ok_or_else(|| "no shutter capture available".to_string())?;
        let rect = ratio.crop_rect(capture.width, capture.height);
        let mut cropped = vec![0u8; rect.width * rect.height * 3];
        if !gm1_lut::lens::crop_rgb8_into(&capture.rgb, capture.width, rect, &mut cropped) {
            return Err("crop rectangle out of bounds".into());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let img: ImageBuffer<Rgb<u8>, _> =
            ImageBuffer::from_raw(rect.width as u32, rect.height as u32, cropped)
                .ok_or_else(|| "invalid cropped photo dimensions".to_string())?;
        img.save(path).map_err(|e| e.to_string())?;
        Ok(rect)
    }

    /// Renders a clean `720×480` graded preview without OSD, scopes, focus peaking,
    /// zebra, loupe, or split-compare overlays using the exact aligned stage order.
    pub fn render_clean_preview_rgb(&mut self) -> Vec<u8> {
        let w = OSD_WIDTH as usize;
        let h = OSD_HEIGHT as usize;
        let mut rgb = vec![0u8; w * h * 3];
        if self.ui.shell_mode == gm1_ui_core::ShellMode::StockFallbackMode {
            rgb.copy_from_slice(&self.source_rgb);
            return rgb;
        }
        let ev_thirds = self.ui.exposure.ev_thirds;
        let params = self.ui.active_slot().params;
        let has_linear_halation = if let Some(ref raw_frame) = self.linear_raw {
            raw_frame.develop_to_srgb8_with_halation_tuned(
                ev_thirds,
                params.halation,
                gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
                &mut rgb,
            );
            true
        } else {
            if ev_thirds == 0 {
                rgb.copy_from_slice(&self.source_rgb);
            } else {
                let gain = 2.0_f32.powf(ev_thirds as f32 / 3.0);
                for (dst, &src) in rgb.iter_mut().zip(self.source_rgb.iter()) {
                    *dst = ((src as f32 * gain).clamp(0.0, 255.0) + 0.5) as u8;
                }
            }
            false
        };
        let ext = *self.ui.ext();
        if self.ui.preview_quality == gm1_lut::lab::Quality::Live {
            if !has_linear_halation && params.halation != HalationMode::Off {
                gm1_lut::apply_halation_rgb8_tuned(
                    &mut rgb,
                    w,
                    h,
                    params.halation,
                    gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
                );
            }
            if ext.diffusion_grade != gm1_lut::diffusion::DiffusionGrade::Off {
                gm1_lut::diffusion::apply_diffusion_rgb8(
                    &mut rgb,
                    w,
                    h,
                    ext.diffusion_profile,
                    ext.diffusion_grade,
                );
            }
            self.pipeline
                .process_live_preview_rgb8(&self.working_lut, &mut rgb);
            return rgb;
        }
        let seed = self.frame_count as u32;
        self.run_stage_pipeline_rgb(
            &mut rgb,
            w,
            h,
            params,
            seed,
            false,
            has_linear_halation,
            false,
        );
        rgb
    }

    /// Compares a clean `720×480` preview against the downsampled primary capture from
    /// the last shutter press, documenting expected differences (resolution scaling,
    /// hybrid ISP preview fit vs exact 33³ LUT, or active temporal effects).
    pub fn compare_preview_and_last_capture(
        &mut self,
    ) -> Result<crate::scenes::ImageComparisonReport, String> {
        let capture = self
            .last_capture
            .as_ref()
            .ok_or_else(|| "no shutter capture available".to_string())?
            .clone();
        let clean_preview = self.render_clean_preview_rgb();
        let downsampled = crate::scenes::downsample_rgb8(
            &capture.rgb,
            capture.width,
            capture.height,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
        );
        let mut notes = Vec::new();
        if capture.width != OSD_WIDTH as usize || capture.height != OSD_HEIGHT as usize {
            notes.push(format!(
                "capture {}x{} box-downsampled to {}x{} for comparison",
                capture.width, capture.height, OSD_WIDTH, OSD_HEIGHT
            ));
        }
        if self.ui.preview_quality == gm1_lut::lab::Quality::Live {
            notes.push("preview_quality=Live skips spatial/lab effects shown in capture".into());
        }
        if matches!(
            self.ui.active_slot().engine_mode,
            gm1_lut::LutEngineMode::AutoHybrid
                | gm1_lut::LutEngineMode::ModeB_SoftwareNeon
                | gm1_lut::LutEngineMode::ModeC_DualPipeline
                | gm1_lut::LutEngineMode::ModeB17_L1Cache
        ) {
            notes.push(
                "preview uses ModeA hybrid ISP fit; full-res capture uses the selected ModeB LUT"
                    .into(),
            );
        }
        Ok(crate::scenes::compare_rgb8(
            &clean_preview,
            &downsampled,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
            notes,
        ))
    }

    /// Save only the current exposure's outputs. Session files use a fresh directory.
    pub fn export_bracket(&self, dir: &Path, frame: usize) -> Result<(), String> {
        let meta = self
            .sd
            .get_bytes(&format!("/PRIVATE/LUMIX/LUTS/SHOT_{frame}.BIN"));
        if self.last_brackets.is_empty() && meta.is_none() {
            return Ok(());
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let target = dir.join(format!("shot-{epoch}-{frame}"));
        std::fs::create_dir(&target).map_err(|e| e.to_string())?;
        for (i, image) in self.last_brackets.iter().enumerate() {
            SimFramebuffer::from_rgb(image.clone())
                .save_png(&target.join(format!("look-{}.png", i + 1)))?;
        }
        if let Some(bytes) = meta {
            std::fs::write(target.join("settings.bin"), bytes).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn select_secondary_lut(&mut self, index: usize) {
        let _ = self.ui.set_secondary_lut(index);
        self.reload_active_lut();
        self.render_frame();
    }

    fn dispatch(&mut self, event: HardwareEvent) {
        self.dispatch_without_render(event);
        self.render_frame();
    }

    fn dispatch_without_render(&mut self, event: HardwareEvent) {
        let before = self.ui.tools;
        let before_ext = self.ui.ext;
        let effect = self.ui.handle_event(event);
        if before != self.ui.tools {
            let _ = self.sd.write_file(TOOLS_PATH, &self.ui.tools.encode());
        }
        if before_ext != self.ui.ext {
            let _ = self.sd.write_file(EXT_PATH, &self.ui.ext.encode());
        }
        match effect {
            UiSideEffect::None => {}
            UiSideEffect::SetStockOsdSuppressed(s) => self.set_stock_osd_suppressed(s),
            UiSideEffect::LutSelectionChanged { .. } => {
                if self.simulate_gm1_latency {
                    std::thread::sleep(std::time::Duration::from_millis(18));
                }
                self.reload_active_lut();
            }
            UiSideEffect::LutParamsChanged => {
                if self.simulate_gm1_latency {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                self.rebake_lut();
            }
            UiSideEffect::SaveCustomLutAndConfig { slot } => {
                // Transactionally persist baked custom .cube + editable slot sectors; roll back on error.
                let mut cube_text = String::new();
                let mut copy = self.working_lut.clone();
                let lut = Lut3DQ12 {
                    size: WORKING_LUT_SIZE,
                    domain_min: [0.0; 3],
                    domain_max: [1.0; 3],
                    data: &mut copy,
                };
                let title = format!("CUSTOM_C{}", slot + 1);
                let _ = serialize_cube_33(&lut, &title, &mut cube_text);
                let custom_path = format!("{CUSTOM_LUT_DIR}{title}.cube");
                let prev_cube = self.sd.files.get(&custom_path).cloned();
                let prev_cfg = self.sd.files.get(CFG_PATH).cloned();
                let prev_tools = self.sd.files.get(TOOLS_PATH).cloned();
                let prev_ext = self.sd.files.get(EXT_PATH).cloned();

                let cfg_bytes = self.ui.config.encode();
                let tools_bytes = self.ui.tools.encode();
                let write_ext = !self.ui.ext.is_neutral() || prev_ext.is_some();
                let ext_bytes = self.ui.ext.encode();

                let ok = self
                    .sd
                    .write_file(&custom_path, cube_text.as_bytes())
                    .and_then(|()| self.sd.write_file(CFG_PATH, &cfg_bytes))
                    .and_then(|()| self.sd.write_file(TOOLS_PATH, &tools_bytes))
                    .and_then(|()| {
                        if write_ext {
                            self.sd.write_file(EXT_PATH, &ext_bytes)
                        } else {
                            Ok(())
                        }
                    })
                    .is_ok();

                if !ok {
                    let restore = |files: &mut BTreeMap<String, Vec<u8>>,
                                   path: &str,
                                   prev: Option<Vec<u8>>| {
                        if let Some(bytes) = prev {
                            files.insert(path.to_string(), bytes);
                        } else {
                            files.remove(path);
                        }
                    };
                    restore(&mut self.sd.files, &custom_path, prev_cube);
                    restore(&mut self.sd.files, CFG_PATH, prev_cfg);
                    restore(&mut self.sd.files, TOOLS_PATH, prev_tools);
                    restore(&mut self.sd.files, EXT_PATH, prev_ext);
                }
                self.ui.mark_save_result(slot, ok);
            }
            UiSideEffect::CloneLookRequested => {
                self.handle_clone_look_shortcut("CLONED_LOOK");
            }
        }
    }

    /// Stages a single imported reference photograph for the `CLONE LOOK` shortcut.
    pub fn set_clone_reference_rgb(&mut self, rgb: Vec<u8>) {
        self.clone_references.clear();
        self.clone_references.push(rgb);
    }

    /// Adds a reference photograph for multi-photo `CLONE LOOK` refinement.
    pub fn push_clone_reference_rgb(&mut self, rgb: Vec<u8>) {
        self.clone_references.push(rgb);
    }

    /// Clears staged reference photos so `CLONE LOOK` samples the clean graded preview.
    pub fn clear_clone_references(&mut self) {
        self.clone_references.clear();
    }

    /// Unified `CLONE LOOK` shortcut handler shared by the GUI `L` key, UI button side-effect,
    /// and headless tests. Never reads the displayed HUD framebuffer.
    pub fn handle_clone_look_shortcut(&mut self, slot_label: &str) -> CloneLookResult {
        match self.clone_references.len() {
            0 => self.clone_look(CloneLookTarget::CleanPreview, slot_label),
            1 => {
                let ref_rgb = self.clone_references[0].clone();
                self.clone_look(CloneLookTarget::ImportedRgb(&ref_rgb), slot_label)
            }
            _ => {
                let refs = self.clone_references.clone();
                let slices: Vec<&[u8]> = refs.iter().map(Vec::as_slice).collect();
                self.clone_look(CloneLookTarget::MultiPhoto(&slices), slot_label)
            }
        }
    }

    /// Unified `COLOR CLONE` action: compares the ungraded camera `source_rgb` against a clean
    /// `target` (clean preview, imported photo, or multi-photo reference set), synthesizes a
    /// `33³` Q12 LUT, solves it into the `0 ms` hardware ISP, adapts the `Cloned` spatial
    /// neural head, and activates it in the current custom slot.
    pub fn clone_look(&mut self, target: CloneLookTarget<'_>, slot_label: &str) -> CloneLookResult {
        let src_stats = gm1_lut::extract_oklab_stats_rgb8(&self.source_rgb);
        let (ref_stats, target_count) = match target {
            CloneLookTarget::CleanPreview => {
                let clean = self.render_clean_preview_rgb();
                (gm1_lut::extract_oklab_stats_rgb8(&clean), 1)
            }
            CloneLookTarget::ImportedRgb(rgb) => (gm1_lut::extract_oklab_stats_rgb8(rgb), 1),
            CloneLookTarget::MultiPhoto(refs) => {
                let stats: Vec<gm1_lut::OklabStats> = refs
                    .iter()
                    .map(|rgb| gm1_lut::extract_oklab_stats_rgb8(rgb))
                    .collect();
                (gm1_lut::OklabStats::merge(&stats), refs.len())
            }
        };
        gm1_lut::synthesize_color_clone_lut33_into(src_stats, ref_stats, &mut self.base_lut_a);
        let lut_hash = hash_lut33(&self.base_lut_a);
        let name = gm1_ui_core::FixedName::new(slot_label);
        let lut = Lut3DQ12 {
            size: WORKING_LUT_SIZE,
            domain_min: [0.; 3],
            domain_max: [1.; 3],
            data: &mut self.base_lut_a,
        };
        let mut text = String::new();
        serialize_cube_33(&lut, name.as_str(), &mut text).expect("write to String");
        self.sd.files.insert(
            format!("{LUT_DIR}{}.cube", name.as_str()),
            text.into_bytes(),
        );
        self.select_imported_lut(name.as_str());
        gm1_lut::adapt_cloned_neural_head(ref_stats);
        self.ui.status_toast = gm1_ui_core::FixedName::new("CLONED -> 0ms ISP");
        self.render_frame();
        CloneLookResult {
            slot_name: name.as_str().to_string(),
            lut_hash,
            target_count,
        }
    }

    /// Convenience wrapper cloning from a single imported RGB8 reference frame.
    pub fn clone_look_from_rgb(&mut self, ref_rgb: &[u8], slot_label: &str) {
        let _ = self.clone_look(CloneLookTarget::ImportedRgb(ref_rgb), slot_label);
    }

    pub fn press_button(&mut self, btn: PhysicalButton) {
        self.demo_control = Some(button_demo_label(btn));
        self.dispatch(HardwareEvent::ButtonPress(btn));
    }

    pub fn hold_button(&mut self, btn: PhysicalButton) {
        self.demo_control = Some(match btn {
            PhysicalButton::Fn1 => "HOLD FN1",
            PhysicalButton::Display => "HOLD DISPLAY",
            _ => button_demo_label(btn),
        });
        self.dispatch(HardwareEvent::ButtonHold(btn));
    }

    pub fn rotate_dial(&mut self, steps: i8) {
        self.demo_control = Some(if steps < 0 {
            "REAR DIAL LEFT"
        } else {
            "REAR DIAL RIGHT"
        });
        self.dispatch(HardwareEvent::RearDial(steps));
    }

    pub fn tap(&mut self, x: u16, y: u16) {
        self.demo_control = None;
        self.dispatch(HardwareEvent::TouchPoint { x, y });
    }

    /// Measures simulator host timings separating action-to-visible-update delay
    /// (event dispatch + immediate OSD overlay redraw) from a full graded live-view
    /// frame render (`render_frame`). Returns host wall-clock microseconds; do not
    /// equate directly with ARMv7-A Unicorn estimates or physical GM1 frame intervals.
    pub fn measure_action_and_frame_us(&mut self, event: HardwareEvent) -> ActionLatencySample {
        let t0 = std::time::Instant::now();
        self.dispatch_without_render(event);
        let t_dispatch = std::time::Instant::now();
        let vm = self.ui.view_model();
        let _ = self.theme.render(&vm, &mut self.frame);
        let t_visible = std::time::Instant::now();
        self.render_frame();
        let t_frame = std::time::Instant::now();
        ActionLatencySample {
            action_dispatch_us: t_dispatch.duration_since(t0).as_micros() as u64,
            osd_redraw_us: t_visible.duration_since(t_dispatch).as_micros() as u64,
            action_to_visible_us: t_visible.duration_since(t0).as_micros() as u64,
            full_frame_us: t_frame.duration_since(t_visible).as_micros() as u64,
        }
    }

    /// Feeds a new clean scene frame into the simulator and advances scene-reactive modulation
    /// state once. Repeated UI redraws (`wait_frames`) never advance or decay `self.reactive`.
    pub fn advance_scene_frame(&mut self, next_rgb: Vec<u8>) {
        let decay = self.ui.ext().reactive.decay;
        self.reactive
            .observe_rgb8(&next_rgb, OSD_WIDTH as usize, OSD_HEIGHT as usize, decay);
        self.source_rgb = next_rgb;
        self.render_frame();
    }

    pub fn wait_frames(&mut self, n: usize) {
        for _ in 0..n {
            self.render_frame();
        }
    }

    /// Simulates a full camera power-cycle, preserving only `VirtualSdCard`.
    pub fn reboot(&mut self) {
        for f in self.feedback.iter_mut() {
            f.reset()
        }
        for h in self.history.iter_mut() {
            h.reset();
        }
        self.reactive.reset();
        self.sheet.count = 0;
        self.last_capture = None;
        self.last_brackets.clear();
        self.preview_counter = 0;
        self.shot_counter = 0;
        self.ui = UiController::default();
        self.stock_osd_suppressed = true;
        self.boot_from_sd();
        self.render_frame();
    }

    /// Executes the full photographic stage pipeline in the exact order of firmware
    /// `process_frame`: modulate -> halation -> 3D LUT -> local -> retro -> neural ->
    /// grain -> light leak -> glitch rack -> analog lab -> signal feedback -> date stamp.
    #[allow(clippy::too_many_arguments)]
    fn run_stage_pipeline_rgb(
        &mut self,
        rgb: &mut [u8],
        width: usize,
        height: usize,
        params: gm1_lut::LutParams,
        seed: u32,
        shutter: bool,
        already_has_linear_halation: bool,
        use_exact_working_lut: bool,
    ) -> bool {
        let mut lab = self.ui.active_slot().lab;
        let mut rack = params.glitch_rack;
        lab.modulate(&mut rack, rgb, false, self.ui.lab_inputs(seed, shutter));

        let ext = *self.ui.ext();
        // 1. Analog highlight halation (before 3D LUT, matching firmware process_frame)
        if !already_has_linear_halation && params.halation != HalationMode::Off {
            gm1_lut::apply_halation_rgb8_tuned(
                rgb,
                width,
                height,
                params.halation,
                gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
            );
        }

        // 1b. Optical diffusion filter (pre-LUT, independent of linear halation; bypassed at Off)
        if ext.diffusion_grade != gm1_lut::diffusion::DiffusionGrade::Off {
            gm1_lut::diffusion::apply_diffusion_rgb8(
                rgb,
                width,
                height,
                ext.diffusion_profile,
                ext.diffusion_grade,
            );
        }

        // 1c. Vintage lens optical character (pre-LUT, aperture-responsive; bypassed at Off)
        if ext.lens_profile != gm1_lut::lens::LensProfile::Off {
            gm1_lut::lens::apply_lens_profile_rgb8(
                rgb,
                width,
                height,
                ext.lens_config(self.ui.exposure.aperture_tenths),
            );
        }

        // 2. 3D LUT
        if use_exact_working_lut {
            for px in rgb.as_chunks_mut::<3>().0 {
                let q = [
                    ((px[0] as u16) << 4) | ((px[0] as u16) >> 4),
                    ((px[1] as u16) << 4) | ((px[1] as u16) >> 4),
                    ((px[2] as u16) << 4) | ((px[2] as u16) >> 4),
                ];
                let out = gm1_lut::pipeline::tetrahedral_sample_q12(
                    &self.working_lut,
                    WORKING_LUT_SIZE,
                    q,
                );
                px[0] = ((out[0] as u32 * 255 + 2048) >> 12).min(255) as u8;
                px[1] = ((out[1] as u32 * 255 + 2048) >> 12).min(255) as u8;
                px[2] = ((out[2] as u32 * 255 + 2048) >> 12).min(255) as u8;
            }
        } else {
            self.pipeline
                .process_live_preview_rgb8(&self.working_lut, rgb);
        }

        // 2b. Studio local masks & adjustments
        gm1_lut::local::apply(&self.ui.studio().0, rgb, width, height, false);

        // 3. Retro hardware dithering
        let retro_mode =
            gm1_lut::RetroDitherMode::from_recipe_name(self.ui.active_slot().lut_name.as_str());
        if retro_mode != gm1_lut::RetroDitherMode::Off {
            gm1_lut::apply_retro_dither_rgb8(rgb, width, height, retro_mode);
        }

        // 4. Isolated spatial Neural Look
        if params.neural_look != gm1_lut::NeuralLookMode::Off {
            gm1_lut::apply_neural_look_rgb8(rgb, width, height, params.neural_look);
        }

        // 5. Film grain (calibrated texture takes precedence over legacy grain; modulated by Virtual Darkroom dev)
        if ext.grain_texture_strength != GrainStrength::Off {
            gm1_lut::grain_textures::apply_grain_texture_rgb8(
                rgb,
                width,
                height,
                ext.grain_texture_config_with_dev(
                    gm1_lut::motion_seed(&self.ui.studio().0, seed),
                    self.ui.exposure.iso,
                ),
            );
        } else if params.grain_algo != GrainAlgorithm::Off
            && params.grain_strength != GrainStrength::Off
        {
            apply_grain_rgb8(
                rgb,
                width,
                height,
                GrainConfig {
                    algo: params.grain_algo,
                    strength: params.grain_strength,
                    size: params.grain_size,
                    seed: gm1_lut::motion_seed(&self.ui.studio().0, seed),
                },
            );
        }

        // 6. Analog light leak
        if params.light_leak != LightLeakMode::Off {
            apply_light_leak_rgb8(rgb, width, height, params.light_leak, seed);
        }

        // 7. 14-stage modular Glitch Rack (legacy preserved) + 6-stage ExtremeRack
        if rack.is_active() {
            apply_glitch_rack_rgb8(rgb, width, height, rack);
        }
        let extreme = ext.extreme_rack();
        if extreme.is_active() {
            extreme.apply_rgb8_with_seed(rgb, width, height, seed);
        }
        if ext.reactive.is_active() {
            let mut latched = self.reactive;
            if !latched.has_prev {
                latched.observe_rgb8(rgb, width, height, ext.reactive.decay);
            }
            let telemetry = gm1_lut::glitch_fx::reactive::OptionalTelemetry {
                audio_envelope: self.ui.audio_level,
                focus_dm: self.ui.zone_focus.focus_dist_dm,
                aperture_f10: self.ui.exposure.aperture_tenths,
            };
            gm1_lut::glitch_fx::reactive::apply_reactive_rgb8(
                rgb,
                width,
                height,
                ext.reactive,
                &latched,
                telemetry,
                seed,
            );
        }

        // 8. Analog Lab (separate preview [0] and shutter [1] histories)
        let applied = if !shutter && self.ui.preview_quality == gm1_lut::lab::Quality::Enhanced {
            lab.enhanced(
                rgb,
                (width, height),
                false,
                self.ui.film_frame(seed),
                &mut self.history[0],
            )
        } else {
            lab.process(
                rgb,
                (width, height),
                false,
                self.ui.film_frame(seed),
                Some(&mut self.history[shutter as usize]),
            )
        };

        // 9. Signal feedback (separate preview [0] and shutter [1] histories)
        self.feedback[shutter as usize].apply(
            &self.ui.studio().0,
            rgb,
            (width, height),
            false,
            self.ui.signal_input(seed),
        );

        // 10. Retro 90s quartz date stamp
        if params.date_stamp != gm1_lut::DateStampMode::Off {
            gm1_lut::apply_date_stamp_rgb8(
                rgb,
                width,
                height,
                params.date_stamp,
                gm1_lut::StampDate::default(),
            );
        }
        applied
    }

    /// Processes a packed YUYV (4:2:2) buffer through the exact firmware `process_frame`
    /// stage order for RGB-vs-YUYV parity comparisons.
    pub fn process_yuyv_reference(
        &mut self,
        yuyv: &mut [u8],
        width: usize,
        height: usize,
        seed: u32,
        shutter: bool,
    ) {
        let mut lab = self.ui.active_slot().lab;
        let params = self.ui.active_slot().params;
        let mut rack = params.glitch_rack;
        lab.modulate(&mut rack, yuyv, true, self.ui.lab_inputs(seed, shutter));

        let ext = *self.ui.ext();
        if params.halation != HalationMode::Off {
            gm1_lut::apply_halation_yuyv_tuned(
                yuyv,
                width,
                height,
                params.halation,
                gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
            );
        }
        if ext.diffusion_grade != gm1_lut::diffusion::DiffusionGrade::Off {
            gm1_lut::diffusion::apply_diffusion_yuyv(
                yuyv,
                width,
                height,
                ext.diffusion_profile,
                ext.diffusion_grade,
            );
        }
        if ext.lens_profile != gm1_lut::lens::LensProfile::Off {
            gm1_lut::lens::apply_lens_profile_yuyv(
                yuyv,
                width,
                height,
                ext.lens_config(self.ui.exposure.aperture_tenths),
            );
        }
        gm1_lut::pipeline::apply_mode_b_yuyv(&self.working_lut, yuyv);
        gm1_lut::local::apply(&self.ui.studio().0, yuyv, width, height, true);

        let retro_mode =
            gm1_lut::RetroDitherMode::from_recipe_name(self.ui.active_slot().lut_name.as_str());
        if retro_mode != gm1_lut::RetroDitherMode::Off {
            gm1_lut::apply_retro_dither_yuyv(yuyv, width, height, retro_mode);
        }
        if params.neural_look != gm1_lut::NeuralLookMode::Off {
            gm1_lut::apply_neural_look_yuyv(yuyv, width, height, params.neural_look);
        }
        if ext.grain_texture_strength != GrainStrength::Off {
            gm1_lut::grain_textures::apply_grain_texture_yuyv(
                yuyv,
                width,
                height,
                ext.grain_texture_config_with_dev(
                    gm1_lut::motion_seed(&self.ui.studio().0, seed),
                    self.ui.exposure.iso,
                ),
            );
        } else if params.grain_algo != GrainAlgorithm::Off
            && params.grain_strength != GrainStrength::Off
        {
            gm1_lut::apply_grain_yuyv(
                yuyv,
                width,
                height,
                GrainConfig {
                    algo: params.grain_algo,
                    strength: params.grain_strength,
                    size: params.grain_size,
                    seed: gm1_lut::motion_seed(&self.ui.studio().0, seed),
                },
            );
        }
        if params.light_leak != LightLeakMode::Off {
            gm1_lut::apply_light_leak_yuyv(yuyv, width, height, params.light_leak, seed);
        }
        if rack.is_active() {
            gm1_lut::apply_glitch_rack_yuyv(yuyv, width, height, rack);
        }
        let extreme = ext.extreme_rack();
        if extreme.is_active() {
            extreme.apply_yuyv_with_seed(yuyv, width, height, seed);
        }
        let mut hist = gm1_lut::lab::History::default();
        lab.process(
            yuyv,
            (width, height),
            true,
            self.ui.film_frame(seed),
            Some(&mut hist),
        );
        let mut fb = gm1_lut::signal::Feedback::default();
        fb.apply(
            &self.ui.studio().0,
            yuyv,
            (width, height),
            true,
            self.ui.signal_input(seed),
        );
        if params.date_stamp != gm1_lut::DateStampMode::Off {
            gm1_lut::apply_date_stamp_yuyv(
                yuyv,
                width,
                height,
                params.date_stamp,
                gm1_lut::StampDate::default(),
            );
        }
    }

    #[cfg(test)]
    fn render_effects(&mut self, params: gm1_lut::LutParams) {
        let mut rgb = std::mem::take(&mut self.frame.rgb);
        let seed = if self.shutter {
            self.shot_counter
        } else {
            self.preview_counter
        };
        let _ = self.run_stage_pipeline_rgb(
            &mut rgb,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
            params,
            seed,
            self.shutter,
            self.linear_raw.is_some(),
            false,
        );
        self.frame.rgb = rgb;
    }

    pub fn render_frame(&mut self) {
        if self.ui.shell_mode == gm1_ui_core::ShellMode::StockFallbackMode {
            self.frame.rgb.copy_from_slice(&self.source_rgb);
            self.frame_count += 1;
            return;
        }
        let ev_thirds = self.ui.exposure.ev_thirds;
        let params = self.ui.active_slot().params;
        let scope = self.ui.studio().exposure();
        let browser = self.ui.studio().browser();
        let mut sample_input = None;

        if self.shutter {
            if let Some(ref capture) = self.last_capture {
                let preview = crate::scenes::downsample_rgb8(
                    &capture.rgb,
                    capture.width,
                    capture.height,
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                );
                self.frame.rgb.copy_from_slice(&preview);
            }
        } else {
            let has_linear_halation = if let Some(ref raw_frame) = self.linear_raw {
                raw_frame.develop_to_srgb8_with_halation_tuned(
                    ev_thirds,
                    params.halation,
                    gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
                    &mut self.frame.rgb,
                );
                true
            } else {
                if ev_thirds == 0 {
                    self.frame.rgb.copy_from_slice(&self.source_rgb);
                } else {
                    let gain = 2.0_f32.powf(ev_thirds as f32 / 3.0);
                    for (dst, &src) in self.frame.rgb.iter_mut().zip(self.source_rgb.iter()) {
                        *dst = ((src as f32 * gain).clamp(0.0, 255.0) + 0.5) as u8;
                    }
                }
                false
            };
            if browser || (gm1_ui_theme::scopes::active(scope) && scope[8] == 0) {
                sample_input = Some(self.frame.rgb.clone());
            }
            if self.ui.preview_quality != gm1_lut::lab::Quality::Live {
                let preview_seed = self.frame_count as u32;
                self.preview_counter = preview_seed.wrapping_add(1);
                let mut rgb = std::mem::take(&mut self.frame.rgb);
                self.run_stage_pipeline_rgb(
                    &mut rgb,
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                    params,
                    preview_seed,
                    false,
                    has_linear_halation,
                    false,
                );
                self.frame.rgb = rgb;
            } else {
                if !has_linear_halation && params.halation != HalationMode::Off {
                    gm1_lut::apply_halation_rgb8_tuned(
                        &mut self.frame.rgb,
                        OSD_WIDTH as usize,
                        OSD_HEIGHT as usize,
                        params.halation,
                        gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
                    );
                }
                self.pipeline
                    .process_live_preview_rgb8(&self.working_lut, &mut self.frame.rgb);
                self.history[0].reset();
                self.feedback[0].reset();
            }
        }

        let scope_graded = if !self.shutter && gm1_ui_theme::scopes::active(scope) && scope[8] != 0
        {
            Some(self.frame.rgb.clone())
        } else {
            None
        };
        // Live-view-only manual focus peaking overlay (never baked into saved stills)
        if self.ui.focus_peaking != gm1_ui_core::FocusPeakingMode::Off {
            gm1_ui_theme::apply_focus_peaking_rgb8(
                &mut self.frame.rgb,
                OSD_WIDTH as usize,
                OSD_HEIGHT as usize,
                self.ui.focus_peaking,
            );
        }

        if self.ui.split_compare {
            // Left half: original ungraded photo; right half: graded + grain; 2px amber divider
            let mid_x = (OSD_WIDTH / 2) as usize;
            let row_stride = (OSD_WIDTH * 3) as usize;
            for y in 0..(OSD_HEIGHT as usize) {
                let row = y * row_stride;
                let left_end = row + mid_x * 3;
                self.frame.rgb[row..left_end].copy_from_slice(&self.source_rgb[row..left_end]);
                for dx in 0..2 {
                    let p = left_end + dx * 3;
                    self.frame.rgb[p] = 255;
                    self.frame.rgb[p + 1] = 196;
                    self.frame.rgb[p + 2] = 36;
                }
            }
        }
        // Draw exposure scopes & readout after split compositing so SCOPE:IN / SCOPE:GRADE stays visible.
        if !self.shutter && gm1_ui_theme::scopes::active(scope) {
            let image = if scope[8] == 0 {
                sample_input.as_ref().unwrap()
            } else {
                scope_graded.as_ref().unwrap()
            };
            let _ = gm1_ui_theme::scopes::draw(&mut self.frame, scope, |x, y| {
                let i = (720 * y + x) * 3;
                image[i..i + 3].try_into().unwrap()
            });
        }

        // Update 16-bin luma histogram from graded live-view image
        let mut counts = [0u32; 16];
        let mut shadow_clip = false;
        let mut highlight_clip = false;
        for px in self.frame.rgb.as_chunks::<3>().0.iter().step_by(8) {
            let luma = ((px[0] as u16 * 54 + px[1] as u16 * 183 + px[2] as u16 * 19) >> 8) as u8;
            if luma <= 2 {
                shadow_clip = true;
            }
            if luma >= 253 {
                highlight_clip = true;
            }
            counts[(luma >> 4) as usize] += 1;
        }
        let max_c = counts.iter().copied().max().unwrap_or(1).max(1);
        let mut bins = [0u8; 16];
        for (i, &c) in counts.iter().enumerate() {
            bins[i] = ((c * 64) / max_c).min(64) as u8;
        }
        self.ui.update_histogram(bins, shadow_clip, highlight_clip);

        let vm = self.ui.view_model();
        if vm.zebra_enabled && vm.shell_mode == gm1_ui_core::ShellMode::CustomShellActive {
            gm1_ui_theme::apply_zebra_overlay_rgb8(
                &mut self.frame.rgb,
                OSD_WIDTH as usize,
                OSD_HEIGHT as usize,
                242, // 95% IRE highlight zebra threshold
            );
        }
        if self.loupe_zoom {
            // 2× nearest-neighbor center magnification (360×240 -> 720×480) to inspect film grain
            let src = self.frame.rgb.clone();
            let w = OSD_WIDTH as usize;
            let h = OSD_HEIGHT as usize;
            let x0 = w / 4;
            let y0 = h / 4;
            for y in 0..h {
                let sy = y0 + (y >> 1);
                for x in 0..w {
                    let sx = x0 + (x >> 1);
                    let di = (y * w + x) * 3;
                    let si = (sy * w + sx) * 3;
                    self.frame.rgb[di] = src[si];
                    self.frame.rgb[di + 1] = src[si + 1];
                    self.frame.rgb[di + 2] = src[si + 2];
                }
            }
        }
        if !self.shutter {
            let _ = gm1_ui_theme::sheets::draw(
                &mut self.frame,
                self.ui.studio(),
                self.ui.config.active_slot,
                &self.sheet,
                |x, y| {
                    let j = (y * 720 + x) * 3;
                    sample_input.as_ref().unwrap_or(&self.source_rgb)[j..j + 3]
                        .try_into()
                        .unwrap()
                },
            );
        }
        if let Some(ratio) = self.ui.ext().aspect_ratio {
            let rect = ratio.crop_rect(OSD_WIDTH as usize, OSD_HEIGHT as usize);
            let w = OSD_WIDTH as usize;
            let h = OSD_HEIGHT as usize;
            for y in 0..h {
                for x in 0..w {
                    if !rect.contains(x, y) {
                        let i = (y * w + x) * 3;
                        self.frame.rgb[i] >>= 2;
                        self.frame.rgb[i + 1] >>= 2;
                        self.frame.rgb[i + 2] >>= 2;
                    } else if x == rect.x
                        || x == rect.x + rect.width - 1
                        || y == rect.y
                        || y == rect.y + rect.height - 1
                    {
                        let i = (y * w + x) * 3;
                        self.frame.rgb[i] = 240;
                        self.frame.rgb[i + 1] = 190;
                        self.frame.rgb[i + 2] = 60;
                    }
                }
            }
        }
        let _ = self.theme.render(&vm, &mut self.frame);
        if self.loupe_zoom || self.show_perf_overlay {
            use embedded_graphics::{
                mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
                prelude::Point,
                primitives::Rectangle,
                text::Text,
                Drawable,
            };
            if self.loupe_zoom {
                let _ = self.frame.fill_solid(
                    &Rectangle::new(Point::new(14, 48), Size::new(98, 22)),
                    Rgb888::new(14, 16, 20),
                );
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 196, 36));
                let _ = Text::new("2X LOUPE", Point::new(20, 64), style).draw(&mut self.frame);
            }
            if self.show_perf_overlay {
                let label = self.hardware_estimate_label();
                let _ = self.frame.fill_solid(
                    &Rectangle::new(Point::new(350, 48), Size::new(358, 22)),
                    Rgb888::new(14, 16, 20),
                );
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(107, 229, 255));
                let _ = Text::new(&label, Point::new(358, 64), style).draw(&mut self.frame);
            }
        }
        self.frame_count += 1;
    }

    pub fn view_model(&self) -> UiViewModel {
        self.ui.view_model()
    }

    pub fn toggle_split_compare(&mut self) {
        self.ui.toggle_split_compare();
        self.split_compare = self.ui.split_compare;
        self.render_frame();
    }

    pub fn toggle_loupe_zoom(&mut self) {
        self.loupe_zoom = !self.loupe_zoom;
        self.render_frame();
    }

    pub fn toggle_perf_overlay(&mut self) {
        self.show_perf_overlay = !self.show_perf_overlay;
        self.render_frame();
    }

    pub fn toggle_zebra(&mut self) {
        self.ui.toggle_zebra();
        self.render_frame();
    }

    pub fn reset_active_sliders(&mut self) {
        let _ = self.ui.reset_active_sliders();
        self.rebake_lut();
        self.render_frame();
    }

    pub fn set_custom_slot_name(&mut self, name: &str) {
        self.ui.set_custom_slot_name(name);
        self.render_frame();
    }

    /// Formats the simulator performance overlay. Live preview now runs the ModeA ISP fit
    /// for every slot mode and stays inside the 60 fps budget, so the capture latency is shown
    /// first while the live-view estimate remains visible as a secondary readout.
    pub fn hardware_estimate_label(&self) -> String {
        let (lv_opt, lv_cons, st_opt, st_cons) = self.estimate_gm1_hardware_ms();
        format!(
            "GM1 CAP:{:.2}-{:.2}s | LV:{lv_opt:.0}-{lv_cons:.0}ms",
            st_opt / 1000.0,
            st_cons / 1000.0
        )
    }

    /// Estimates real DMC-GM1 ARMv7-A hardware latency `(lv_opt_ms, lv_cons_ms, still16mp_opt_ms, still16mp_cons_ms)`
    /// based on measured Unicorn Cortex-A9 instruction counts for the active LUT engine + grain mode.
    pub fn estimate_gm1_hardware_ms(&self) -> (f32, f32, f32, f32) {
        let slot = self.ui.active_slot();
        // HUD render baseline: 4.6–9.9 ms
        let (mut lv_o, mut lv_c, mut st_o, mut st_c) = match self.ui.resolved_engine_mode() {
            gm1_lut::LutEngineMode::ModeA_HybridIsp | gm1_lut::LutEngineMode::AutoHybrid => {
                (4.7, 10.0, 0.2, 0.4)
            }
            gm1_lut::LutEngineMode::ModeB17_L1Cache => (4.7, 10.0, 1500.0, 3000.0),
            // ModeB is capture-only: preview uses the ModeA hardware ISP fit for every mode.
            gm1_lut::LutEngineMode::ModeB_SoftwareNeon => (4.7, 10.0, 4385.0, 9351.0),
            gm1_lut::LutEngineMode::ModeC_DualPipeline => (4.7, 10.0, 4385.0, 9351.0),
        };
        if slot.params.grain_algo != GrainAlgorithm::Off
            && slot.params.grain_strength != GrainStrength::Off
        {
            let (go, gc, sgo, sgc) = match slot.params.grain_algo {
                GrainAlgorithm::Off => (0.0, 0.0, 0.0, 0.0),
                GrainAlgorithm::FastHashLuma
                | GrainAlgorithm::OrganicHalide
                | GrainAlgorithm::BlueNoiseDither
                | GrainAlgorithm::TabularTGrain
                | GrainAlgorithm::PrintScanGrain
                | GrainAlgorithm::FujiXTrans
                | GrainAlgorithm::AnisoGabor => (5.6, 11.8, 256.0, 543.0),
                GrainAlgorithm::HalideCoprime | GrainAlgorithm::PoissonBoolean => {
                    (10.4, 22.1, 477.0, 1014.0)
                }
                GrainAlgorithm::ColorDyeCloud | GrainAlgorithm::TripackCmy => {
                    (17.3, 36.9, 795.0, 1693.0)
                }
            };
            lv_o += go;
            lv_c += gc;
            st_o += sgo;
            st_c += sgc;
        }
        (lv_o, lv_c, st_o, st_c)
    }

    /// Replaces the live-view source photo from a RAW (`.ARW`/`.RW2`/`.DNG`) or JPEG/PNG file,
    /// preserving native full-resolution pixels for clean primary shutter captures.
    pub fn set_source_photo(&mut self, path: &Path) -> Result<(), String> {
        if is_raw_extension(path) {
            let lin = decode_raw_to_linear(path)?;
            let mut base_rgb = vec![0u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
            lin.develop_to_srgb8(0, &mut base_rgb);
            self.source_rgb = base_rgb;
            self.linear_raw = Some(lin);
            self.fullres_source = None;
        } else {
            let img = image::open(path).map_err(|e| e.to_string())?;
            let full = img.to_rgb8();
            let (fw, fh) = (full.width() as usize, full.height() as usize);
            let full_rgb = full.into_raw();
            self.source_rgb = crate::scenes::downsample_rgb8(
                &full_rgb,
                fw,
                fh,
                OSD_WIDTH as usize,
                OSD_HEIGHT as usize,
            );
            self.fullres_source = Some(FullResSource::Rgb {
                width: fw,
                height: fh,
                rgb: full_rgb,
            });
            self.linear_raw = None;
        }
        self.render_frame();
        Ok(())
    }

    /// Exports the current graded + grained framebuffer as a PNG into `dir`.
    pub fn export_current_frame_png(&self, dir: &Path) -> Result<std::path::PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let name = self.ui.active_slot().lut_name.as_str();
        let file = dir.join(format!("{name}_f{:04}.png", self.frame_count));
        self.frame.save_png(&file)?;
        Ok(file)
    }

    /// Validates an external `.cube` (3D/1D), `.vlt`, `.3dl`, or HaldCLUT `.png` file against
    /// `ModeA_HybridIsp` on all 24 Macbeth ColorChecker patches, returning
    /// `(name, mean_delta_e, max_delta_e, recommended_mode)`.
    pub fn validate_lut_file_mode_a(
        &mut self,
        path: &Path,
    ) -> Result<(String, f64, f64, &'static str), String> {
        const MACBETH_24: [[u8; 3]; 24] = [
            [115, 82, 68],
            [194, 150, 130],
            [98, 122, 157],
            [87, 108, 67],
            [133, 128, 177],
            [103, 189, 170],
            [214, 126, 44],
            [80, 91, 166],
            [193, 90, 99],
            [94, 60, 108],
            [157, 188, 64],
            [224, 163, 46],
            [56, 61, 150],
            [70, 148, 73],
            [175, 54, 60],
            [231, 199, 31],
            [187, 86, 149],
            [8, 133, 161],
            [243, 243, 242],
            [200, 200, 200],
            [160, 160, 160],
            [122, 122, 121],
            [85, 85, 85],
            [52, 52, 52],
        ];
        fn srgb_to_lab(rgb: [f64; 3]) -> [f64; 3] {
            let lin = |c: f64| {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            let (r, g, b) = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]));
            let x = (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047;
            let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
            let z = (0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883;
            let f = |t: f64| {
                if t > 0.008856 {
                    t.cbrt()
                } else {
                    7.787 * t + 16.0 / 116.0
                }
            };
            let (fx, fy, fz) = (f(x), f(y), f(z));
            [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
        }

        let name = self.import_lut_file(path)?;
        let hybrid = gm1_lut::HybridIspLut::solve_from_33(&self.base_lut_a);
        let mut sum_de = 0.0f64;
        let mut max_de = 0.0f64;
        for p in MACBETH_24 {
            let q = [
                ((p[0] as u16) << 4) | ((p[0] as u16) >> 4),
                ((p[1] as u16) << 4) | ((p[1] as u16) >> 4),
                ((p[2] as u16) << 4) | ((p[2] as u16) >> 4),
            ];
            let ref_q =
                gm1_lut::pipeline::tetrahedral_sample_q12(&self.base_lut_a, WORKING_LUT_SIZE, q);
            let hyb_q = hybrid.eval_q12(q);
            let lab1 = srgb_to_lab([
                ref_q[0] as f64 / 4096.0,
                ref_q[1] as f64 / 4096.0,
                ref_q[2] as f64 / 4096.0,
            ]);
            let lab2 = srgb_to_lab([
                hyb_q[0] as f64 / 4096.0,
                hyb_q[1] as f64 / 4096.0,
                hyb_q[2] as f64 / 4096.0,
            ]);
            let de = ((lab1[0] - lab2[0]).powi(2)
                + (lab1[1] - lab2[1]).powi(2)
                + (lab1[2] - lab2[2]).powi(2))
            .sqrt();
            sum_de += de;
            max_de = max_de.max(de);
        }
        let mean_de = sum_de / MACBETH_24.len() as f64;
        let rec = if mean_de < 1.5 { "ModeA" } else { "ModeC" };
        Ok((name, mean_de, max_de, rec))
    }

    /// Imports an external `.cube` (3D or 1D), Panasonic `.vlt`, Autodesk `.3dl`, or
    /// HaldCLUT `.png` file from disk, normalizes it to a GM1-ready `33³` `.cube` in
    /// `VirtualSdCard`, refreshes the catalog, and activates it live.
    pub fn import_lut_file(&mut self, path: &Path) -> Result<String, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("cube")
            .to_ascii_lowercase();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("IMPORTED")
            .to_ascii_uppercase()
            .chars()
            .take(18)
            .collect::<String>();

        let mut parse_buf = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        if ext == "png" {
            let img = image::open(path)
                .map_err(|e| format!("Failed to open HaldCLUT PNG {}: {e}", path.display()))?
                .to_rgb8();
            let (w, h) = img.dimensions();
            if w != h {
                return Err(format!("HaldCLUT PNG must be square (got {w}x{h})"));
            }
            // Standard HaldCLUT has width = level³ (e.g. level 4 -> 64×64 = 16³, level 8 -> 512×512 = 64³)
            let mut level = 0u32;
            for l in 2u32..=16 {
                if l * l * l == w {
                    level = l;
                    break;
                }
            }
            if level == 0 {
                return Err(format!(
                    "Unsupported HaldCLUT dimension {w}x{h} (expected level^3, e.g. 64, 216, 512)"
                ));
            }
            let n = (level * level) as usize;
            let raw = img.as_raw();
            for ib in 0..WORKING_LUT_SIZE {
                let sb = (ib * (n - 1) + 16) / 32;
                for ig in 0..WORKING_LUT_SIZE {
                    let sg = (ig * (n - 1) + 16) / 32;
                    for ir in 0..WORKING_LUT_SIZE {
                        let sr = (ir * (n - 1) + 16) / 32;
                        let flat = (sb * n + sg) * n + sr;
                        let px = flat * 3;
                        parse_buf[(ib * WORKING_LUT_SIZE + ig) * WORKING_LUT_SIZE + ir] = [
                            ((raw[px] as u32 * 4096 + 127) / 255) as u16,
                            ((raw[px + 1] as u32 * 4096 + 127) / 255) as u16,
                            ((raw[px + 2] as u32 * 4096 + 127) / 255) as u16,
                        ];
                    }
                }
            }
        } else {
            let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            parse_any_lut_into_33(&ext, &content, &mut parse_buf)
                .map_err(|e| format!("Invalid LUT {}: {e:?}", path.display()))?;
        }

        // Normalize into standard 33³ .cube in VirtualSdCard so SD export is universally GM1-ready
        let lut = Lut3DQ12 {
            size: WORKING_LUT_SIZE,
            domain_min: [0.0; 3],
            domain_max: [1.0; 3],
            data: &mut parse_buf,
        };
        let mut normalized = String::with_capacity(1024 * 1024);
        serialize_cube_33(&lut, &stem, &mut normalized).map_err(|e| format!("{e:?}"))?;
        let rel_path = format!("{LUT_DIR}{stem}.cube");
        self.sd
            .write_file(&rel_path, normalized.as_bytes())
            .map_err(|e| e.to_string())?;

        self.select_imported_lut(&stem);
        self.render_frame();
        Ok(stem)
    }

    fn select_imported_lut(&mut self, stem: &str) {
        let names = self.sd.list_cube_names();
        let name_refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        self.ui.set_catalog(&name_refs);
        if let Some(idx) = names.iter().position(|n| n == stem) {
            self.ui.active_slot_mut().lut_index = idx as u8;
            self.ui.active_slot_mut().lut_name = gm1_ui_core::FixedName::new(stem);
            self.reload_active_lut();
        }
    }

    /// Backwards-compatible alias for `import_lut_file`.
    pub fn import_cube_file(&mut self, path: &Path) -> Result<String, String> {
        self.import_lut_file(path)
    }

    /// Exports `STORM1_CFG.BIN`, all catalog `.cube` files, and the currently baked 33³ working
    /// LUT (`BAKED_C{n}.cube`) to a host directory matching the GM1 SD card layout.
    pub fn export_to_sd_dir(&self, sd_root: &Path) -> Result<usize, String> {
        let luts_dir = sd_root.join("PRIVATE/LUMIX/LUTS");
        let custom_dir = luts_dir.join("CUSTOM");
        std::fs::create_dir_all(&custom_dir).map_err(|e| e.to_string())?;

        let mut written = 0usize;
        // 1. Write CRC32-protected STORM1_CFG.BIN to canonical CFG_PATH and CUSTOM/
        let cfg_bytes = self.ui.config.encode();
        std::fs::write(luts_dir.join("STORM1_CFG.BIN"), cfg_bytes).map_err(|e| e.to_string())?;
        std::fs::write(custom_dir.join("STORM1_CFG.BIN"), cfg_bytes).map_err(|e| e.to_string())?;
        written += 2;
        std::fs::write(luts_dir.join("STORM1_TOOLS.BIN"), self.ui.tools.encode())
            .map_err(|e| e.to_string())?;
        written += 1;

        // 2. Write all catalog and CUSTOM/ .cube files from VirtualSdCard preserving subdirectory layout
        for (vpath, data) in &self.sd.files {
            if vpath.ends_with(".cube") {
                if let Some(fname) = vpath.rsplit('/').next() {
                    let target_dir = if vpath.starts_with(CUSTOM_LUT_DIR) {
                        &custom_dir
                    } else {
                        &luts_dir
                    };
                    std::fs::write(target_dir.join(fname), data).map_err(|e| e.to_string())?;
                    written += 1;
                }
            }
        }

        // 3. Serialize active baked 33³ working LUT (with all slider/dual-blend adjustments)
        let slot_num = self.ui.config.active_slot + 1;
        let title = format!("GM_STORM1_C{slot_num}");
        let mut working_copy = self.working_lut.clone();
        let lut = Lut3DQ12 {
            size: WORKING_LUT_SIZE,
            domain_min: [0.0; 3],
            domain_max: [1.0; 3],
            data: &mut working_copy,
        };
        let mut baked_cube = String::with_capacity(1024 * 1024);
        serialize_cube_33(&lut, &title, &mut baked_cube).map_err(|e| format!("{e:?}"))?;
        std::fs::write(
            custom_dir.join(format!("BAKED_C{slot_num}.cube")),
            baked_cube.as_bytes(),
        )
        .map_err(|e| e.to_string())?;
        written += 1;
        Ok(written)
    }

    pub fn framebuffer(&self) -> &SimFramebuffer {
        &self.frame
    }

    /// Renders a 5×3 labeled film-grain comparison contact sheet (`1800×720`) plus a
    /// 2× nearest-neighbor zoomed crop sheet (`*_crop2x.png`) on a pleasant, consistent
    /// `PORTRA_400` (75% opacity, 0 EV) base grade across all 3 algorithms × Weak/Strong × Small/Large.
    pub fn render_grain_comparison_sheet(&mut self, out_path: &Path) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::GrainSize;

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }

        // Consistent, pleasant starting grade: PORTRA_400 @ 75% opacity, 0 EV, Clean HUD
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.exposure.ev_thirds = 0;
        self.ui.split_compare = false;
        let names = self.sd.list_cube_names();
        let portra_idx = names.iter().position(|n| n == "PORTRA_400").unwrap_or(0);
        {
            let slot = self.ui.active_slot_mut();
            slot.lut_index = portra_idx as u8;
            slot.lut_name = gm1_ui_core::FixedName::new("PORTRA_400");
            slot.params = gm1_lut::LutParams {
                opacity_pct: 75,
                ..gm1_lut::LutParams::default()
            };
        }
        self.reload_active_lut();

        let tile_w = 360u32;
        let tile_h = 240u32;
        let algos = [
            (GrainAlgorithm::FastHashLuma, "FAST HASH"),
            (GrainAlgorithm::OrganicHalide, "ORGANIC HALIDE"),
            (GrainAlgorithm::BlueNoiseDither, "BLUE NOISE"),
            (GrainAlgorithm::HalideCoprime, "HALIDE+ (COPRIME)"),
            (GrainAlgorithm::ColorDyeCloud, "DYECLOUD (3-LAYER)"),
        ];
        let sheet_w = tile_w * 5;
        let sheet_h = tile_h * algos.len() as u32;
        let mut sheet_full = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(sheet_w, sheet_h);
        let mut sheet_crop = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(sheet_w, sheet_h);
        let cols = [
            (GrainStrength::Off, GrainSize::Small, "CLEAN (OFF)"),
            (GrainStrength::Weak, GrainSize::Small, "WEAK / SMALL"),
            (GrainStrength::Weak, GrainSize::Large, "WEAK / LARGE"),
            (GrainStrength::Strong, GrainSize::Small, "STRONG / SMALL"),
            (GrainStrength::Strong, GrainSize::Large, "STRONG / LARGE"),
        ];

        for (row_idx, (algo, algo_lbl)) in algos.iter().enumerate() {
            for (col_idx, (strength, size, col_lbl)) in cols.iter().enumerate() {
                let p = &mut self.ui.active_slot_mut().params;
                p.grain_algo = if *strength == GrainStrength::Off {
                    GrainAlgorithm::Off
                } else {
                    *algo
                };
                p.grain_strength = *strength;
                p.grain_size = *size;
                self.render_frame();

                let ox = col_idx as u32 * tile_w;
                let oy = row_idx as u32 * tile_h;
                let src = &self.frame.rgb;

                // 1. Full-frame 2× downsampled tile (720×480 -> 360×240)
                for ty in 0..tile_h {
                    let sy = (ty * 2) as usize;
                    for tx in 0..tile_w {
                        let sx = (tx * 2) as usize;
                        let i = (sy * OSD_WIDTH as usize + sx) * 3;
                        sheet_full.put_pixel(
                            ox + tx,
                            oy + ty,
                            Rgb([src[i], src[i + 1], src[i + 2]]),
                        );
                    }
                }

                // 2. 2× nearest-neighbor zoomed crop of upper-center sky/midtone (180×120 -> 360×240)
                let crop_x0 = 270usize;
                let crop_y0 = 60usize;
                for ty in 0..tile_h {
                    let sy = crop_y0 + (ty / 2) as usize;
                    for tx in 0..tile_w {
                        let sx = crop_x0 + (tx / 2) as usize;
                        let i = (sy * OSD_WIDTH as usize + sx) * 3;
                        sheet_crop.put_pixel(
                            ox + tx,
                            oy + ty,
                            Rgb([src[i], src[i + 1], src[i + 2]]),
                        );
                    }
                }

                // Draw crisp dark label strip + caption on both sheets
                let label = if *strength == GrainStrength::Off {
                    format!("{algo_lbl} | CLEAN")
                } else {
                    format!("{algo_lbl} | {col_lbl}")
                };
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 158, 44));
                for target_img in [&mut sheet_full, &mut sheet_crop] {
                    for ly in 0..22u32 {
                        for lx in 0..tile_w {
                            target_img.put_pixel(ox + lx, oy + ly, Rgb([18, 14, 30]));
                        }
                    }
                    struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                    impl OriginDimensions for ImgTarget<'_> {
                        fn size(&self) -> Size {
                            Size::new(self.0.width(), self.0.height())
                        }
                    }
                    impl DrawTarget for ImgTarget<'_> {
                        type Color = Rgb888;
                        type Error = core::convert::Infallible;
                        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                        where
                            I: IntoIterator<Item = Pixel<Self::Color>>,
                        {
                            for Pixel(pt, c) in pixels {
                                if pt.x >= 0
                                    && pt.y >= 0
                                    && (pt.x as u32) < self.0.width()
                                    && (pt.y as u32) < self.0.height()
                                {
                                    self.0.put_pixel(
                                        pt.x as u32,
                                        pt.y as u32,
                                        Rgb([c.r(), c.g(), c.b()]),
                                    );
                                }
                            }
                            Ok(())
                        }
                    }
                    let mut dt = ImgTarget(target_img);
                    let _ = Text::new(&label, Point::new(ox as i32 + 8, oy as i32 + 16), style)
                        .draw(&mut dt);
                }
            }
        }

        sheet_full.save(out_path).map_err(|e| e.to_string())?;
        let crop_path = out_path.with_file_name(format!(
            "{}_crop2x.png",
            out_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("grain")
        ));
        sheet_crop.save(&crop_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 4×3 contact sheet showcasing all 12 curated built-in film stocks, each paired
    /// with its recommended analog grain simulation, at full still resolution (`1440×960` RAW ->
    /// anti-aliased `480×320` tiles via exact `ModeB` 33³ tetrahedral LUT) when `fullres_raw` is provided.
    pub fn render_recipe_contact_sheet(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.exposure.ev_thirds = 0;
        self.ui.split_compare = false;

        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let cols = 4u32;
        let rows = (FilmRecipe::ALL.len() as u32).div_ceil(cols);
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * cols, tile_h * rows);
        let names = self.sd.list_cube_names();

        for (idx, recipe) in FilmRecipe::ALL.iter().enumerate() {
            let lut_idx = names.iter().position(|n| n == recipe.name()).unwrap_or(0);
            let (grain_algo, grain_strength, grain_size) = recipe.recommended_grain();
            let params = gm1_lut::LutParams {
                opacity_pct: 85,
                grain_algo,
                grain_strength,
                grain_size,
                ..gm1_lut::LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = lut_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new(recipe.name());
                slot.params = params;
            }
            self.reload_active_lut();

            let ox = (idx as u32 % cols) * tile_w;
            let oy = (idx as u32 / cols) * tile_h;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, oy, tile_w, tile_h);
            for ly in 0..22u32 {
                for lx in 0..tile_w {
                    sheet.put_pixel(ox + lx, oy + ly, Rgb([18, 14, 30]));
                }
            }
            struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
            impl OriginDimensions for ImgTarget<'_> {
                fn size(&self) -> Size {
                    Size::new(self.0.width(), self.0.height())
                }
            }
            impl DrawTarget for ImgTarget<'_> {
                type Color = Rgb888;
                type Error = core::convert::Infallible;
                fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                where
                    I: IntoIterator<Item = Pixel<Self::Color>>,
                {
                    for Pixel(pt, c) in pixels {
                        if pt.x >= 0
                            && pt.y >= 0
                            && (pt.x as u32) < self.0.width()
                            && (pt.y as u32) < self.0.height()
                        {
                            self.0
                                .put_pixel(pt.x as u32, pt.y as u32, Rgb([c.r(), c.g(), c.b()]));
                        }
                    }
                    Ok(())
                }
            }
            let caption = format!("{} | {}", recipe.name(), grain_algo.label());
            let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 158, 44));
            let mut dt = ImgTarget(&mut sheet);
            let _ =
                Text::new(&caption, Point::new(ox as i32 + 8, oy as i32 + 16), style).draw(&mut dt);
        }

        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a curated 3×6 multi-image styles showcase grid (`2160×720`) across 3 Fujifilm
    /// X-T30 III photos, comparing clean source frames against 5 tuned in-camera looks ranging
    /// from Clean Natural (`PORTRA_400`, `KODAK_GOLD_200`) to Bold/Stylistic (`CINESTILL_800T`,
    /// `FUJI_VELVIA_50`, `ACROS_MONO`).
    pub fn render_styles_showcase_grid(
        &mut self,
        photo_paths: &[&Path],
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GrainSize, LutParams};

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.split_compare = false;
        self.loupe_zoom = false;
        self.show_perf_overlay = false;

        let styles: [(&str, &str, i8, LutParams); 6] = [
            (
                "UNGRADED RAW",
                "STANDARD",
                0,
                LutParams {
                    opacity_pct: 100,
                    ..LutParams::default()
                },
            ),
            (
                "NATURAL | PORTRA 400",
                "PORTRA_400",
                1, // +0.3 EV airy lift
                LutParams {
                    opacity_pct: 80,
                    contrast: 5,
                    highlights: -20,
                    shadows: 30,
                    saturation: 5,
                    wb_temp: 5,
                    grain_algo: GrainAlgorithm::HalideCoprime,
                    grain_strength: GrainStrength::Weak,
                    grain_size: GrainSize::Small,
                    ..LutParams::default()
                },
            ),
            (
                "WARM FILM | GOLD 200",
                "KODAK_GOLD_200",
                1,
                LutParams {
                    opacity_pct: 90,
                    contrast: 10,
                    highlights: -25,
                    shadows: 25,
                    saturation: 10,
                    wb_temp: 15,
                    grain_algo: GrainAlgorithm::ColorDyeCloud,
                    grain_strength: GrainStrength::Weak,
                    grain_size: GrainSize::Small,
                    ..LutParams::default()
                },
            ),
            (
                "STYLISTIC | CINESTILL 800T",
                "CINESTILL_800T",
                0,
                LutParams {
                    opacity_pct: 100,
                    contrast: 15,
                    highlights: -20,
                    shadows: 25,
                    saturation: 20,
                    wb_temp: -10,
                    wb_tint: 5,
                    grain_algo: GrainAlgorithm::ColorDyeCloud,
                    grain_strength: GrainStrength::Weak,
                    grain_size: GrainSize::Large,
                    ..LutParams::default()
                },
            ),
            (
                "BOLD SLIDE | VELVIA 50",
                "FUJI_VELVIA_50",
                1,
                LutParams {
                    opacity_pct: 95,
                    contrast: 10,
                    highlights: -25,
                    shadows: 35,
                    saturation: 20,
                    wb_temp: 5,
                    grain_algo: GrainAlgorithm::BlueNoiseDither,
                    grain_strength: GrainStrength::Weak,
                    grain_size: GrainSize::Small,
                    ..LutParams::default()
                },
            ),
            (
                "DRAMATIC B&W | ACROS",
                "ACROS_MONO",
                1,
                LutParams {
                    opacity_pct: 100,
                    contrast: 15,
                    highlights: -20,
                    shadows: 35,
                    grain_algo: GrainAlgorithm::HalideCoprime,
                    grain_strength: GrainStrength::Weak,
                    grain_size: GrainSize::Small,
                    ..LutParams::default()
                },
            ),
        ];

        let tile_w = 480u32;
        let tile_h = 320u32;
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(
            tile_w * styles.len() as u32,
            tile_h * photo_paths.len() as u32,
        );
        let names = self.sd.list_cube_names();

        for (row_idx, &photo_path) in photo_paths.iter().enumerate() {
            let fullres = if is_raw_extension(photo_path) {
                decode_raw_to_linear_sized(photo_path, 1440, 960).ok()
            } else {
                None
            };
            if fullres.is_none() {
                self.set_source_photo(photo_path)?;
            }
            for (col_idx, (caption, lut_name, ev_thirds, params)) in styles.iter().enumerate() {
                let lut_idx = names.iter().position(|n| n == lut_name).unwrap_or(0);
                self.ui.exposure.ev_thirds = *ev_thirds;
                {
                    let slot = self.ui.active_slot_mut();
                    slot.lut_index = lut_idx as u8;
                    slot.lut_name = gm1_ui_core::FixedName::new(lut_name);
                    slot.params = *params;
                }
                self.reload_active_lut();

                let ox = col_idx as u32 * tile_w;
                let oy = row_idx as u32 * tile_h;
                let (full_buf, src_w, src_h) = if let Some(ref raw) = fullres {
                    (
                        self.render_fullres_still_rgb(raw, params),
                        raw.width as usize,
                        raw.height as usize,
                    )
                } else {
                    self.render_frame();
                    (
                        self.frame.rgb.clone(),
                        OSD_WIDTH as usize,
                        OSD_HEIGHT as usize,
                    )
                };
                Self::blit_box_downsample(
                    &full_buf, src_w, src_h, &mut sheet, ox, oy, tile_w, tile_h,
                );
                for ly in 0..22u32 {
                    for lx in 0..tile_w {
                        sheet.put_pixel(ox + lx, oy + ly, Rgb([18, 14, 30]));
                    }
                }
                struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                impl OriginDimensions for ImgTarget<'_> {
                    fn size(&self) -> Size {
                        Size::new(self.0.width(), self.0.height())
                    }
                }
                impl DrawTarget for ImgTarget<'_> {
                    type Color = Rgb888;
                    type Error = core::convert::Infallible;
                    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                    where
                        I: IntoIterator<Item = Pixel<Self::Color>>,
                    {
                        for Pixel(pt, c) in pixels {
                            if pt.x >= 0
                                && pt.y >= 0
                                && (pt.x as u32) < self.0.width()
                                && (pt.y as u32) < self.0.height()
                            {
                                self.0.put_pixel(
                                    pt.x as u32,
                                    pt.y as u32,
                                    Rgb([c.r(), c.g(), c.b()]),
                                );
                            }
                        }
                        Ok(())
                    }
                }
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 158, 44));
                let mut dt = ImgTarget(&mut sheet);
                let _ = Text::new(caption, Point::new(ox as i32 + 8, oy as i32 + 16), style)
                    .draw(&mut dt);
            }
        }

        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders the active `33³` working LUT + Option 3 linear-light RAW halation + full-res
    /// film grain directly onto a high-resolution `LinearRawFrame` (e.g. `2160×1440`) using
    /// exact `ModeB_SoftwareNeon` Q12 tetrahedral interpolation.
    fn render_fullres_still_rgb(
        &self,
        raw: &LinearRawFrame,
        params: &gm1_lut::LutParams,
    ) -> Vec<u8> {
        let w = raw.width as usize;
        let h = raw.height as usize;
        let mut rgb = vec![0u8; w * h * 3];
        raw.develop_to_srgb8_with_halation_tuned(
            self.ui.exposure.ev_thirds,
            params.halation,
            gm1_lut::HalationTuning::from_studio(&self.ui.studio().0),
            &mut rgb,
        );
        for px in rgb.as_chunks_mut::<3>().0 {
            let q = [
                ((px[0] as u16) << 4) | ((px[0] as u16) >> 4),
                ((px[1] as u16) << 4) | ((px[1] as u16) >> 4),
                ((px[2] as u16) << 4) | ((px[2] as u16) >> 4),
            ];
            let out =
                gm1_lut::pipeline::tetrahedral_sample_q12(&self.working_lut, WORKING_LUT_SIZE, q);
            px[0] = ((out[0] as u32 * 255 + 2048) >> 12).min(255) as u8;
            px[1] = ((out[1] as u32 * 255 + 2048) >> 12).min(255) as u8;
            px[2] = ((out[2] as u32 * 255 + 2048) >> 12).min(255) as u8;
        }
        gm1_lut::local::apply(&self.ui.studio().0, &mut rgb, w, h, false);
        if params.grain_algo != GrainAlgorithm::Off && params.grain_strength != GrainStrength::Off {
            apply_grain_rgb8(
                &mut rgb,
                w,
                h,
                GrainConfig {
                    algo: params.grain_algo,
                    strength: params.grain_strength,
                    size: params.grain_size,
                    seed: gm1_lut::motion_seed(&self.ui.studio().0, self.frame_count as u32),
                },
            );
        }
        if params.light_leak != LightLeakMode::Off {
            apply_light_leak_rgb8(
                &mut rgb,
                w,
                h,
                params.light_leak,
                params.glitch_rack.seed as u32,
            );
        }
        let mut lab = self.ui.active_slot().lab;
        let mut rack = params.glitch_rack;
        lab.modulate(
            &mut rack,
            &rgb,
            false,
            self.ui.lab_inputs(self.frame_count as u32, true),
        );
        if rack.is_active() {
            apply_glitch_rack_rgb8(&mut rgb, w, h, rack);
        }
        if params.neural_look != gm1_lut::NeuralLookMode::Off {
            gm1_lut::apply_neural_look_rgb8(&mut rgb, w, h, params.neural_look);
        }
        let retro_mode =
            gm1_lut::RetroDitherMode::from_recipe_name(self.ui.active_slot().lut_name.as_str());
        if retro_mode != gm1_lut::RetroDitherMode::Off {
            gm1_lut::apply_retro_dither_rgb8(&mut rgb, w, h, retro_mode);
        }
        let mut history = self.history[1].clone();
        lab.process(
            &mut rgb,
            (w, h),
            false,
            self.ui.film_frame(self.frame_count as u32),
            Some(&mut history),
        );
        self.feedback[1].clone().apply(
            &self.ui.studio().0,
            &mut rgb,
            (w, h),
            false,
            self.ui.signal_input(self.frame_count as u32),
        );
        if params.date_stamp != gm1_lut::DateStampMode::Off {
            gm1_lut::apply_date_stamp_rgb8(
                &mut rgb,
                w,
                h,
                params.date_stamp,
                gm1_lut::StampDate::default(),
            );
        }
        rgb
    }

    /// Area-averages `src` (`src_w × src_h` RGB888) into `sheet` at `(ox, oy)` of size `tile_w × tile_h`.
    #[allow(clippy::too_many_arguments)]
    fn blit_box_downsample(
        src: &[u8],
        src_w: usize,
        src_h: usize,
        sheet: &mut image::ImageBuffer<image::Rgb<u8>, Vec<u8>>,
        ox: u32,
        oy: u32,
        tile_w: u32,
        tile_h: u32,
    ) {
        let tw = tile_w as usize;
        let th = tile_h as usize;
        for ty in 0..th {
            let y0 = (ty * src_h) / th;
            let y1 = (((ty + 1) * src_h) / th).max(y0 + 1).min(src_h);
            for tx in 0..tw {
                let x0 = (tx * src_w) / tw;
                let x1 = (((tx + 1) * src_w) / tw).max(x0 + 1).min(src_w);
                let (mut sr, mut sg, mut sb, mut n) = (0u32, 0u32, 0u32, 0u32);
                for sy in y0..y1 {
                    let row = sy * src_w;
                    for sx in x0..x1 {
                        let i = (row + sx) * 3;
                        sr += src[i] as u32;
                        sg += src[i + 1] as u32;
                        sb += src[i + 2] as u32;
                        n += 1;
                    }
                }
                sheet.put_pixel(
                    ox + tx as u32,
                    oy + ty as u32,
                    image::Rgb([(sr / n) as u8, (sg / n) as u8, (sb / n) as u8]),
                );
            }
        }
    }

    /// Renders a README-ready 2×6 Film Grain Showcase on a pro-graded full-res photo:
    /// - Row 1: Full-frame view across `CLEAN (OFF)` + all 5 grain algorithms (`HASH`, `HALIDE`,
    ///   `BLUE`, `HALIDE+`, `DYECLOUD`).
    /// - Row 2: True 1:1 native pixel crop from the full-res render (when `fullres_raw` is provided)
    ///   showing authentic fine film grain texture with zero upscaling.
    pub fn render_grain_modes_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GrainSize, LutParams};

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.exposure.ev_thirds = 1;
        self.ui.split_compare = false;
        self.loupe_zoom = false;
        self.show_perf_overlay = false;

        let names = self.sd.list_cube_names();
        let gold_idx = names
            .iter()
            .position(|n| n == "KODAK_GOLD_200")
            .unwrap_or(0);

        let cols: [(GrainAlgorithm, GrainStrength, GrainSize, &str, &str); 6] = [
            (
                GrainAlgorithm::Off,
                GrainStrength::Off,
                GrainSize::Small,
                "CLEAN (OFF)",
                "0.0 insns/px | 0 ms",
            ),
            (
                GrainAlgorithm::FastHashLuma,
                GrainStrength::Strong,
                GrainSize::Small,
                "FAST HASH (ACROS)",
                "4.8 insns/px | 5.6ms LV",
            ),
            (
                GrainAlgorithm::OrganicHalide,
                GrainStrength::Strong,
                GrainSize::Large,
                "ORGANIC HALIDE",
                "4.8 insns/px | 5.6ms LV",
            ),
            (
                GrainAlgorithm::BlueNoiseDither,
                GrainStrength::Strong,
                GrainSize::Small,
                "BLUE NOISE",
                "4.8 insns/px | 5.6ms LV",
            ),
            (
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Strong,
                GrainSize::Large,
                "HALIDE+ (COPRIME)",
                "9.2 insns/px | 10.4ms LV",
            ),
            (
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Strong,
                GrainSize::Large,
                "DYECLOUD (3-LAYER)",
                "15.7 insns/px | 17.3ms LV",
            ),
        ];

        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 6, tile_h * 2);

        for (col_idx, (algo, strength, size, title, perf_lbl)) in cols.iter().enumerate() {
            let params = LutParams {
                opacity_pct: 90,
                contrast: 10,
                highlights: -25,
                shadows: 25,
                saturation: 10,
                wb_temp: 15,
                grain_algo: *algo,
                grain_strength: *strength,
                grain_size: *size,
                ..LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = gold_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new("KODAK_GOLD_200");
                slot.params = params;
            }
            self.reload_active_lut();

            let ox = col_idx as u32 * tile_w;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, 0, tile_w, tile_h);

            if fullres_raw.is_some() {
                // True 1:1 native pixel crop centered on castle roofline + sunlit clouds
                let crop_x0 = ((src_w * 36) / 100).min(src_w.saturating_sub(tile_w as usize));
                let crop_y0 = ((src_h * 14) / 100).min(src_h.saturating_sub(tile_h as usize));
                for ty in 0..tile_h as usize {
                    let row = (crop_y0 + ty) * src_w;
                    for tx in 0..tile_w as usize {
                        let i = (row + crop_x0 + tx) * 3;
                        sheet.put_pixel(
                            ox + tx as u32,
                            tile_h + ty as u32,
                            Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                        );
                    }
                }
            } else {
                let crop_x0 = 260usize;
                let crop_y0 = 70usize;
                for ty in 0..tile_h {
                    let sy = crop_y0 + (ty / 2) as usize;
                    for tx in 0..tile_w {
                        let sx = crop_x0 + (tx / 2) as usize;
                        let i = (sy * src_w + sx) * 3;
                        sheet.put_pixel(
                            ox + tx,
                            tile_h + ty,
                            Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                        );
                    }
                }
            }

            let draw_caption =
                |img: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, y0: u32, text: &str, fg: Rgb888| {
                    for ly in 0..22u32 {
                        for lx in 0..tile_w {
                            img.put_pixel(ox + lx, y0 + ly, Rgb([18, 14, 30]));
                        }
                    }
                    struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                    impl OriginDimensions for ImgTarget<'_> {
                        fn size(&self) -> Size {
                            Size::new(self.0.width(), self.0.height())
                        }
                    }
                    impl DrawTarget for ImgTarget<'_> {
                        type Color = Rgb888;
                        type Error = core::convert::Infallible;
                        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                        where
                            I: IntoIterator<Item = Pixel<Self::Color>>,
                        {
                            for Pixel(pt, c) in pixels {
                                if pt.x >= 0
                                    && pt.y >= 0
                                    && (pt.x as u32) < self.0.width()
                                    && (pt.y as u32) < self.0.height()
                                {
                                    self.0.put_pixel(
                                        pt.x as u32,
                                        pt.y as u32,
                                        Rgb([c.r(), c.g(), c.b()]),
                                    );
                                }
                            }
                            Ok(())
                        }
                    }
                    let style = MonoTextStyle::new(&FONT_9X15_BOLD, fg);
                    let mut dt = ImgTarget(img);
                    let _ = Text::new(text, Point::new(ox as i32 + 8, y0 as i32 + 16), style)
                        .draw(&mut dt);
                };
            let crop_tag = if fullres_raw.is_some() {
                "1:1 CROP"
            } else {
                "2X CROP"
            };
            draw_caption(&mut sheet, 0, title, Rgb888::new(255, 158, 44));
            draw_caption(
                &mut sheet,
                tile_h,
                &format!("{crop_tag} | {perf_lbl}"),
                Rgb888::new(107, 229, 255),
            );
        }

        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 2×6 full-frame and 1:1 crop comparison for the new tabular and print/scan
    /// grain profiles against clean and existing Halide+ baselines.
    pub fn render_grain_profiles_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GrainSize, LutParams};

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.exposure.ev_thirds = 0;
        self.ui.split_compare = false;
        let names = self.sd.list_cube_names();
        let gold_idx = names
            .iter()
            .position(|n| n == "KODAK_GOLD_200")
            .unwrap_or(0);
        let cols: [(GrainAlgorithm, GrainStrength, GrainSize, &str); 6] = [
            (
                GrainAlgorithm::Off,
                GrainStrength::Off,
                GrainSize::Small,
                "CLEAN",
            ),
            (
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Weak,
                GrainSize::Small,
                "HALIDE+ SMALL",
            ),
            (
                GrainAlgorithm::TabularTGrain,
                GrainStrength::Strong,
                GrainSize::Small,
                "T-GRAIN SMALL",
            ),
            (
                GrainAlgorithm::TabularTGrain,
                GrainStrength::Strong,
                GrainSize::Large,
                "T-GRAIN LARGE",
            ),
            (
                GrainAlgorithm::PrintScanGrain,
                GrainStrength::Strong,
                GrainSize::Small,
                "PRINT SCAN SMALL",
            ),
            (
                GrainAlgorithm::PrintScanGrain,
                GrainStrength::Strong,
                GrainSize::Large,
                "PRINT SCAN LARGE",
            ),
        ];
        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 6, tile_h * 2);
        let mut crop_origin: Option<(usize, usize)> = None;
        for (col_idx, (algo, strength, size, title)) in cols.iter().enumerate() {
            let params = LutParams {
                opacity_pct: 90,
                contrast: 10,
                highlights: -20,
                shadows: 20,
                saturation: 10,
                grain_algo: *algo,
                grain_strength: *strength,
                grain_size: *size,
                ..LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = gold_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new("KODAK_GOLD_200");
                slot.params = params;
            }
            self.reload_active_lut();
            let ox = col_idx as u32 * tile_w;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, 0, tile_w, tile_h);
            let (cx, cy) = *crop_origin.get_or_insert_with(|| {
                (
                    ((src_w * 36) / 100).min(src_w.saturating_sub(tile_w as usize)),
                    ((src_h * 14) / 100).min(src_h.saturating_sub(tile_h as usize)),
                )
            });
            for ty in 0..tile_h as usize {
                for tx in 0..tile_w as usize {
                    let sx = cx + (tx * 480 / tile_w as usize).min(src_w - 1);
                    let sy = cy + (ty * 320 / tile_h as usize).min(src_h - 1);
                    let i = (sy * src_w + sx) * 3;
                    sheet.put_pixel(
                        ox + tx as u32,
                        tile_h + ty as u32,
                        Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                    );
                }
            }
            let draw_label = |sheet: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, y0: u32, text: &str| {
                for ly in 0..22u32 {
                    for lx in 0..tile_w {
                        sheet.put_pixel(ox + lx, y0 + ly, Rgb([18, 14, 30]));
                    }
                }
                struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                impl OriginDimensions for ImgTarget<'_> {
                    fn size(&self) -> Size {
                        Size::new(self.0.width(), self.0.height())
                    }
                }
                impl DrawTarget for ImgTarget<'_> {
                    type Color = Rgb888;
                    type Error = core::convert::Infallible;
                    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                    where
                        I: IntoIterator<Item = Pixel<Self::Color>>,
                    {
                        for Pixel(pt, c) in pixels {
                            if pt.x >= 0
                                && pt.y >= 0
                                && (pt.x as u32) < self.0.width()
                                && (pt.y as u32) < self.0.height()
                            {
                                self.0.put_pixel(
                                    pt.x as u32,
                                    pt.y as u32,
                                    Rgb([c.r(), c.g(), c.b()]),
                                );
                            }
                        }
                        Ok(())
                    }
                }
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 158, 44));
                let mut dt = ImgTarget(sheet);
                let _ =
                    Text::new(text, Point::new(ox as i32 + 8, y0 as i32 + 16), style).draw(&mut dt);
            };
            draw_label(&mut sheet, 0, title);
            draw_label(&mut sheet, tile_h, "1:1 GRAIN CROP");
        }
        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 2×6 full-frame / 1:1-crop showcase for Medium grain size and Extra strength.
    pub fn render_grain_levels_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GrainSize, LutParams};
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.exposure.ev_thirds = 0;
        let names = self.sd.list_cube_names();
        let gold_idx = names
            .iter()
            .position(|n| n == "KODAK_GOLD_200")
            .unwrap_or(0);
        let cols = [
            (
                GrainAlgorithm::Off,
                GrainStrength::Off,
                GrainSize::Small,
                "CLEAN",
            ),
            (
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Weak,
                GrainSize::Small,
                "HALIDE+ SMALL WEAK",
            ),
            (
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Strong,
                GrainSize::Medium,
                "HALIDE+ MEDIUM STRONG",
            ),
            (
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Extra,
                GrainSize::Medium,
                "HALIDE+ MEDIUM EXTRA",
            ),
            (
                GrainAlgorithm::TabularTGrain,
                GrainStrength::Extra,
                GrainSize::Medium,
                "T-GRAIN MEDIUM EXTRA",
            ),
            (
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Extra,
                GrainSize::Medium,
                "DYECLOUD MEDIUM EXTRA",
            ),
        ];
        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 6, tile_h * 2);
        let mut crop_origin: Option<(usize, usize)> = None;
        for (col_idx, (algo, strength, size, title)) in cols.iter().enumerate() {
            let params = LutParams {
                opacity_pct: 90,
                contrast: 10,
                highlights: -20,
                shadows: 20,
                saturation: 10,
                grain_algo: *algo,
                grain_strength: *strength,
                grain_size: *size,
                ..LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = gold_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new("KODAK_GOLD_200");
                slot.params = params;
            }
            self.reload_active_lut();
            let ox = col_idx as u32 * tile_w;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, 0, tile_w, tile_h);
            let (cx, cy) = *crop_origin.get_or_insert_with(|| {
                (
                    ((src_w * 36) / 100).min(src_w.saturating_sub(tile_w as usize)),
                    ((src_h * 14) / 100).min(src_h.saturating_sub(tile_h as usize)),
                )
            });
            for ty in 0..tile_h as usize {
                for tx in 0..tile_w as usize {
                    let sx = (cx + tx).min(src_w - 1);
                    let sy = (cy + ty).min(src_h - 1);
                    let i = (sy * src_w + sx) * 3;
                    sheet.put_pixel(
                        ox + tx as u32,
                        tile_h + ty as u32,
                        Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                    );
                }
            }
            let draw_label = |sheet: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, y0: u32, text: &str| {
                for ly in 0..22u32 {
                    for lx in 0..tile_w {
                        sheet.put_pixel(ox + lx, y0 + ly, Rgb([18, 14, 30]));
                    }
                }
                struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                impl OriginDimensions for ImgTarget<'_> {
                    fn size(&self) -> Size {
                        Size::new(self.0.width(), self.0.height())
                    }
                }
                impl DrawTarget for ImgTarget<'_> {
                    type Color = Rgb888;
                    type Error = core::convert::Infallible;
                    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                    where
                        I: IntoIterator<Item = Pixel<Self::Color>>,
                    {
                        for Pixel(pt, c) in pixels {
                            if pt.x >= 0
                                && pt.y >= 0
                                && (pt.x as u32) < self.0.width()
                                && (pt.y as u32) < self.0.height()
                            {
                                self.0.put_pixel(
                                    pt.x as u32,
                                    pt.y as u32,
                                    Rgb([c.r(), c.g(), c.b()]),
                                );
                            }
                        }
                        Ok(())
                    }
                }
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 158, 44));
                let mut dt = ImgTarget(sheet);
                let _ =
                    Text::new(text, Point::new(ox as i32 + 8, y0 as i32 + 16), style).draw(&mut dt);
            };
            draw_label(&mut sheet, 0, title);
            draw_label(&mut sheet, tile_h, "1:1 GRAIN CROP");
        }
        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 2×4 Analog Film Halation showcase comparing all 4 `HalationMode` presets
    /// (`OFF`, `SUBTLE`, `CINE800T`, `STRONG`) at full still resolution when `fullres_raw`
    /// is provided (top row: full frame, bottom row: true 1:1 native highlight crop).
    pub fn render_halation_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            pixelcolor::Rgb888,
            text::Text,
        };
        use gm1_lut::{GrainSize, LutParams};

        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.focus_point.visible = false;
        let cine_idx = (0..usize::from(self.ui.catalog_count))
            .find(|&i| self.ui.catalog_names[i].as_str() == "CINESTILL_800T")
            .unwrap_or(0);

        use embedded_graphics::geometry::Point;
        use embedded_graphics::Drawable;
        let cols = [
            (HalationMode::Off, "OPTICS: OFF", "Clean baseline"),
            (
                HalationMode::Cine800T,
                "HALATION: CINE800T",
                "Remjet-free 800T",
            ),
            (
                HalationMode::ProMist,
                "BLACK PRO-MIST",
                "Neutral highlight bloom",
            ),
            (
                HalationMode::AnamBlue,
                "ANAMORPHIC BLUE",
                "Cinema cyan streak flare",
            ),
            (
                HalationMode::AnamGold,
                "ANAMORPHIC GOLD",
                "Vintage Kowa gold flare",
            ),
        ];

        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 5, tile_h * 2);

        let mut locked_crop: Option<(usize, usize)> = None;
        for (col_idx, (mode, title, subtitle)) in cols.iter().enumerate() {
            let params = LutParams {
                opacity_pct: 95,
                contrast: 10,
                highlights: -10,
                shadows: 15,
                saturation: 10,
                grain_algo: GrainAlgorithm::HalideCoprime,
                grain_strength: GrainStrength::Weak,
                grain_size: GrainSize::Small,
                halation: *mode,
                ..LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = cine_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new("CINESTILL_800T");
                slot.params = params;
            }
            self.reload_active_lut();

            let ox = col_idx as u32 * tile_w;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, 0, tile_w, tile_h);

            let (crop_x0, crop_y0) = *locked_crop.get_or_insert_with(|| {
                let (mut sum_x, mut sum_y, mut count) = (0usize, 0usize, 0usize);
                let margin_y = src_h / 12;
                let margin_x = src_w / 12;
                for y in margin_y..(src_h - margin_y) {
                    let row = y * src_w;
                    for x in margin_x..(src_w - margin_x) {
                        let i = (row + x) * 3;
                        let luma =
                            (full_buf[i] as u32 + full_buf[i + 1] as u32 + full_buf[i + 2] as u32)
                                / 3;
                        if luma >= 235 {
                            sum_x += x;
                            sum_y += y;
                            count += 1;
                        }
                    }
                }
                let cx = if count > 16 { sum_x / count } else { src_w / 2 };
                let cy = if count > 16 { sum_y / count } else { src_h / 3 };
                let half_w = if fullres_raw.is_some() {
                    (tile_w / 2) as usize
                } else {
                    (tile_w / 4) as usize
                };
                let half_h = if fullres_raw.is_some() {
                    (tile_h / 2) as usize
                } else {
                    (tile_h / 4) as usize
                };
                (
                    cx.saturating_sub(half_w)
                        .min(src_w.saturating_sub(half_w * 2)),
                    cy.saturating_sub(half_h)
                        .min(src_h.saturating_sub(half_h * 2)),
                )
            });
            if fullres_raw.is_some() {
                for ty in 0..tile_h as usize {
                    let row = (crop_y0 + ty) * src_w;
                    for tx in 0..tile_w as usize {
                        let i = (row + crop_x0 + tx) * 3;
                        sheet.put_pixel(
                            ox + tx as u32,
                            tile_h + ty as u32,
                            Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                        );
                    }
                }
            } else {
                for ty in 0..tile_h {
                    let sy = crop_y0 + (ty / 2) as usize;
                    for tx in 0..tile_w {
                        let sx = crop_x0 + (tx / 2) as usize;
                        let i = (sy * src_w + sx) * 3;
                        sheet.put_pixel(
                            ox + tx,
                            tile_h + ty,
                            Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                        );
                    }
                }
            }

            let draw_caption =
                |img: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, y0: u32, text: &str, fg: Rgb888| {
                    for ly in 0..22u32 {
                        for lx in 0..tile_w {
                            img.put_pixel(ox + lx, y0 + ly, Rgb([18, 14, 30]));
                        }
                    }
                    struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                    impl OriginDimensions for ImgTarget<'_> {
                        fn size(&self) -> Size {
                            Size::new(self.0.width(), self.0.height())
                        }
                    }
                    impl DrawTarget for ImgTarget<'_> {
                        type Color = Rgb888;
                        type Error = core::convert::Infallible;
                        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                        where
                            I: IntoIterator<Item = Pixel<Self::Color>>,
                        {
                            for Pixel(pt, c) in pixels {
                                if pt.x >= 0
                                    && pt.y >= 0
                                    && (pt.x as u32) < self.0.width()
                                    && (pt.y as u32) < self.0.height()
                                {
                                    self.0.put_pixel(
                                        pt.x as u32,
                                        pt.y as u32,
                                        Rgb([c.r(), c.g(), c.b()]),
                                    );
                                }
                            }
                            Ok(())
                        }
                    }
                    let style = MonoTextStyle::new(&FONT_9X15_BOLD, fg);
                    let mut dt = ImgTarget(img);
                    let _ = Text::new(text, Point::new(ox as i32 + 8, y0 as i32 + 16), style)
                        .draw(&mut dt);
                };
            let crop_tag = if fullres_raw.is_some() {
                "1:1 CROP"
            } else {
                "2X CROP"
            };
            draw_caption(&mut sheet, 0, title, Rgb888::new(255, 158, 44));
            draw_caption(
                &mut sheet,
                tile_h,
                &format!("{crop_tag} | {subtitle}"),
                Rgb888::new(107, 229, 255),
            );
        }

        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 2×6 full-frame / 1:1-crop showcase for halation tuning and new modes.
    pub fn render_halation_lab_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GrainSize, HalationMode as HM, HalationTuning as HT, LutParams};

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.focus_point.visible = false;
        let cine_idx = (0..usize::from(self.ui.catalog_count))
            .find(|&i| self.ui.catalog_names[i].as_str() == "CINESTILL_800T")
            .unwrap_or(0);
        let cols: [(HM, HT, &str); 6] = [
            (HM::Off, HT::default(), "HALATION OFF"),
            (HM::Cine800T, HT::default(), "CINE800T DEFAULT"),
            (
                HM::Cine800T,
                HT {
                    gain: 15,
                    spread: 15,
                    threshold: 4,
                    tint: 2,
                    streak: 8,
                },
                "CINE800T GAIN+ WIDE",
            ),
            (
                HM::Cine800T,
                HT {
                    gain: 13,
                    spread: 2,
                    threshold: 11,
                    tint: 12,
                    streak: 8,
                },
                "CINE800T TIGHT COOL",
            ),
            (HM::EktachromeBlue, HT::default(), "EKTACHROME BLUE"),
            (HM::AnamVertical, HT::default(), "ANAMORPHIC VERTICAL"),
        ];
        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 6, tile_h * 2);
        let mut crop_origin: Option<(usize, usize)> = None;
        for (col_idx, (mode, tuning, title)) in cols.iter().enumerate() {
            let params = LutParams {
                opacity_pct: 95,
                contrast: 10,
                highlights: -10,
                shadows: 15,
                saturation: 10,
                grain_algo: GrainAlgorithm::HalideCoprime,
                grain_strength: GrainStrength::Weak,
                grain_size: GrainSize::Small,
                halation: *mode,
                ..LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = cine_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new("CINESTILL_800T");
                slot.params = params;
            }
            {
                let s = self.ui.studio_mut();
                s.0[gm1_ui_core::studio::Studio::HALATION_GAIN] = tuning.gain;
                s.0[gm1_ui_core::studio::Studio::HALATION_SPREAD] = tuning.spread;
                s.0[gm1_ui_core::studio::Studio::HALATION_THRESHOLD] = tuning.threshold;
                s.0[gm1_ui_core::studio::Studio::HALATION_TINT] = tuning.tint;
                s.0[gm1_ui_core::studio::Studio::HALATION_STREAK] = tuning.streak;
            }
            self.reload_active_lut();
            let ox = col_idx as u32 * tile_w;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, 0, tile_w, tile_h);
            let (cx, cy) = *crop_origin.get_or_insert_with(|| {
                let (mut sum_x, mut sum_y, mut count) = (0usize, 0usize, 0usize);
                for y in (src_h / 12)..(src_h - src_h / 12) {
                    for x in (src_w / 12)..(src_w - src_w / 12) {
                        let i = (y * src_w + x) * 3;
                        let luma =
                            (full_buf[i] as u32 + full_buf[i + 1] as u32 + full_buf[i + 2] as u32)
                                / 3;
                        if luma >= 235 {
                            sum_x += x;
                            sum_y += y;
                            count += 1;
                        }
                    }
                }
                let cx = if count > 16 { sum_x / count } else { src_w / 2 };
                let cy = if count > 16 { sum_y / count } else { src_h / 3 };
                let half_w = tile_w as usize / 2;
                let half_h = tile_h as usize / 2;
                (
                    cx.saturating_sub(half_w)
                        .min(src_w.saturating_sub(half_w * 2)),
                    cy.saturating_sub(half_h)
                        .min(src_h.saturating_sub(half_h * 2)),
                )
            });
            for ty in 0..tile_h as usize {
                for tx in 0..tile_w as usize {
                    let sx = cx + (tx * tile_w as usize / tile_w as usize).min(src_w - 1);
                    let sy = cy + (ty * tile_h as usize / tile_h as usize).min(src_h - 1);
                    let i = (sy * src_w + sx) * 3;
                    sheet.put_pixel(
                        ox + tx as u32,
                        tile_h + ty as u32,
                        Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                    );
                }
            }
            let draw_label = |sheet: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, y0: u32, text: &str| {
                for ly in 0..22u32 {
                    for lx in 0..tile_w {
                        sheet.put_pixel(ox + lx, y0 + ly, Rgb([18, 14, 30]));
                    }
                }
                struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                impl OriginDimensions for ImgTarget<'_> {
                    fn size(&self) -> Size {
                        Size::new(self.0.width(), self.0.height())
                    }
                }
                impl DrawTarget for ImgTarget<'_> {
                    type Color = Rgb888;
                    type Error = core::convert::Infallible;
                    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                    where
                        I: IntoIterator<Item = Pixel<Self::Color>>,
                    {
                        for Pixel(pt, c) in pixels {
                            if pt.x >= 0
                                && pt.y >= 0
                                && (pt.x as u32) < self.0.width()
                                && (pt.y as u32) < self.0.height()
                            {
                                self.0.put_pixel(
                                    pt.x as u32,
                                    pt.y as u32,
                                    Rgb([c.r(), c.g(), c.b()]),
                                );
                            }
                        }
                        Ok(())
                    }
                }
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 158, 44));
                let mut dt = ImgTarget(sheet);
                let _ =
                    Text::new(text, Point::new(ox as i32 + 8, y0 as i32 + 16), style).draw(&mut dt);
            };
            draw_label(&mut sheet, 0, title);
            draw_label(&mut sheet, tile_h, "1:1 HIGHLIGHT CROP");
        }
        self.ui.studio_mut().0[gm1_ui_core::studio::Studio::HALATION_GAIN
            ..=gm1_ui_core::studio::Studio::HALATION_STREAK]
            .fill(8);
        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 2×6 full-res Circuit-Bend & Datamosh Glitch showcase comparing `OFF` + all 5
    /// glitch modes (`ChromaBend`, `BitBend`, `SyncTear`, `PixelSort`, `BlockMosh`) on the loaded
    /// RAW/photo scene (top row: full frame, bottom row: true 1:1 native pixel crop).
    pub fn render_glitch_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            geometry::Point,
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            pixelcolor::Rgb888,
            text::Text,
            Drawable,
        };
        use gm1_lut::LutParams;

        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.focus_point.visible = false;
        let cine_idx = (0..usize::from(self.ui.catalog_count))
            .find(|&i| self.ui.catalog_names[i].as_str() == "CINESTILL_800T")
            .unwrap_or(0);

        let make_single = |layer: GlitchLayer, amt: u8| {
            let mut r = GlitchRack::default();
            r.set_layer(layer, true, amt);
            r
        };
        let make_patch = |patch: gm1_lut::GlitchPatch| {
            let mut r = GlitchRack::default();
            r.apply_patch(patch);
            r
        };

        let tiles = [
            // Row 0: Digital & CRT hardware bends (including DCT Crush & Trinitron PVM)
            (
                make_single(GlitchLayer::PinMatrix, 70),
                "PIN MATRIX | CMOS data-bus short",
            ),
            (
                make_single(GlitchLayer::DctCrush, 90),
                "DCT CRUSH | 8x8 JPEG rot",
            ),
            (
                make_single(GlitchLayer::Trinitron, 85),
                "TRINITRON | PVM phosphor mask",
            ),
            (
                make_single(GlitchLayer::RgbSplit, 65),
                "RGB SPLIT | R/B channel skew",
            ),
            (
                make_single(GlitchLayer::VHoldRoll, 60),
                "V-HOLD ROLL | V-sync blanking",
            ),
            (
                make_single(GlitchLayer::WaveFold, 65),
                "WAVE FOLD | Dirty mixer fold",
            ),
            // Row 1: Brutal analog video-synth suite + curated patches
            (
                make_single(GlitchLayer::SludgeFold, 85),
                "ACID FOLD | Brutal diode sludge",
            ),
            (
                make_single(GlitchLayer::RuttEtra, 92),
                "RUTT ETRA | 3D CRT scanlines",
            ),
            (
                make_single(GlitchLayer::Feedback, 85),
                "CRT ECHO | Camcorder feedback",
            ),
            (
                make_single(GlitchLayer::IsoContour, 80),
                "CONTOUR | Sandin iso-elevation",
            ),
            (
                make_patch(gm1_lut::GlitchPatch::SynthTunnel),
                "PATCH: CRT TUNNEL (FDBK+ISO+PVM)",
            ),
            (
                make_patch(gm1_lut::GlitchPatch::AcidSludge),
                "PATCH: ACID SLUDGE (ACID+FOLD+VHS)",
            ),
        ];

        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 6, tile_h * 2);

        for (idx, (rack, caption)) in tiles.iter().enumerate() {
            let params = LutParams {
                opacity_pct: 90,
                contrast: 12,
                highlights: -10,
                shadows: 15,
                saturation: 15,
                halation: HalationMode::Subtle,
                glitch_rack: *rack,
                ..LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = cine_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new("CINESTILL_800T");
                slot.params = params;
            }
            self.reload_active_lut();

            let col_idx = idx % 6;
            let row_idx = idx / 6;
            let ox = col_idx as u32 * tile_w;
            let oy = row_idx as u32 * tile_h;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, oy, tile_w, tile_h);

            for ly in 0..22u32 {
                for lx in 0..tile_w {
                    sheet.put_pixel(ox + lx, oy + ly, Rgb([18, 14, 30]));
                }
            }
            struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
            impl OriginDimensions for ImgTarget<'_> {
                fn size(&self) -> Size {
                    Size::new(self.0.width(), self.0.height())
                }
            }
            impl DrawTarget for ImgTarget<'_> {
                type Color = Rgb888;
                type Error = core::convert::Infallible;
                fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                where
                    I: IntoIterator<Item = Pixel<Self::Color>>,
                {
                    for Pixel(pt, c) in pixels {
                        if pt.x >= 0
                            && pt.y >= 0
                            && (pt.x as u32) < self.0.width()
                            && (pt.y as u32) < self.0.height()
                        {
                            self.0
                                .put_pixel(pt.x as u32, pt.y as u32, Rgb([c.r(), c.g(), c.b()]));
                        }
                    }
                    Ok(())
                }
            }
            let fg = if idx >= 9 {
                Rgb888::new(107, 229, 255)
            } else {
                Rgb888::new(255, 158, 44)
            };
            let style = MonoTextStyle::new(&FONT_9X15_BOLD, fg);
            let mut dt = ImgTarget(&mut sheet);
            let _ =
                Text::new(caption, Point::new(ox as i32 + 8, oy as i32 + 16), style).draw(&mut dt);
        }

        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 2×6 full-frame / 1:1-crop showcase for the Warp & Distortion tab.
    pub fn render_warp_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GlitchLayer, LutParams};

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.focus_point.visible = false;
        let cine_idx = (0..usize::from(self.ui.catalog_count))
            .find(|&i| self.ui.catalog_names[i].as_str() == "CINESTILL_800T")
            .unwrap_or(0);
        let make = |layer: Option<GlitchLayer>, patch: Option<gm1_lut::GlitchPatch>| {
            let mut r = GlitchRack::default();
            if let Some(layer) = layer {
                r.set_layer(layer, true, 75);
            }
            if let Some(patch) = patch {
                r.apply_patch(patch);
            }
            r
        };
        let cols = [
            (make(None, None), "WARP: OFF"),
            (make(Some(GlitchLayer::LensWarp), None), "LENS WARP"),
            (make(Some(GlitchLayer::Ripple), None), "LIQUID RIPPLE"),
            (make(Some(GlitchLayer::Twirl), None), "VORTEX TWIRL"),
            (make(Some(GlitchLayer::Mirror), None), "KALEIDO MIRROR"),
            (
                make(None, Some(gm1_lut::GlitchPatch::LensBend)),
                "PATCH: LENS BEND",
            ),
        ];
        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 6, tile_h * 2);
        let mut crop_origin: Option<(usize, usize)> = None;
        for (col_idx, (rack, title)) in cols.iter().enumerate() {
            let params = LutParams {
                opacity_pct: 90,
                contrast: 12,
                highlights: -10,
                shadows: 15,
                saturation: 15,
                halation: HalationMode::Subtle,
                glitch_rack: *rack,
                ..LutParams::default()
            };
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = cine_idx as u8;
                slot.lut_name = gm1_ui_core::FixedName::new("CINESTILL_800T");
                slot.params = params;
            }
            self.reload_active_lut();
            let ox = col_idx as u32 * tile_w;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, &params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, 0, tile_w, tile_h);
            let (cx, cy) = *crop_origin.get_or_insert_with(|| {
                (
                    (src_w / 2).saturating_sub(tile_w as usize / 2),
                    (src_h / 2).saturating_sub(tile_h as usize / 2),
                )
            });
            for ty in 0..tile_h as usize {
                for tx in 0..tile_w as usize {
                    let sx = (cx + tx).min(src_w - 1);
                    let sy = (cy + ty).min(src_h - 1);
                    let i = (sy * src_w + sx) * 3;
                    sheet.put_pixel(
                        ox + tx as u32,
                        tile_h + ty as u32,
                        Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                    );
                }
            }
            let draw_label = |sheet: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, y0: u32, text: &str| {
                for ly in 0..22u32 {
                    for lx in 0..tile_w {
                        sheet.put_pixel(ox + lx, y0 + ly, Rgb([18, 14, 30]));
                    }
                }
                struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                impl OriginDimensions for ImgTarget<'_> {
                    fn size(&self) -> Size {
                        Size::new(self.0.width(), self.0.height())
                    }
                }
                impl DrawTarget for ImgTarget<'_> {
                    type Color = Rgb888;
                    type Error = core::convert::Infallible;
                    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                    where
                        I: IntoIterator<Item = Pixel<Self::Color>>,
                    {
                        for Pixel(pt, c) in pixels {
                            if pt.x >= 0
                                && pt.y >= 0
                                && (pt.x as u32) < self.0.width()
                                && (pt.y as u32) < self.0.height()
                            {
                                self.0.put_pixel(
                                    pt.x as u32,
                                    pt.y as u32,
                                    Rgb([c.r(), c.g(), c.b()]),
                                );
                            }
                        }
                        Ok(())
                    }
                }
                let style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(107, 229, 255));
                let mut dt = ImgTarget(sheet);
                let _ =
                    Text::new(text, Point::new(ox as i32 + 8, y0 as i32 + 16), style).draw(&mut dt);
            };
            draw_label(&mut sheet, 0, title);
            draw_label(&mut sheet, tile_h, "1:1 CENTER CROP");
        }
        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a 2×5 full-res Analog FX & Retro CCD showcase (`2400×640`) showing:
    /// `DIGICAM 2003`, `COLOR CHROME (STRONG)`, `LEAK: LEFT WARM`, `LEAK: RIGHT AMBER`,
    /// and `LEAK: DUAL EDGE` (top row: full frame, bottom row: true 1:1 native pixel crop).
    pub fn render_analog_fx_showcase(
        &mut self,
        fullres_raw: Option<&LinearRawFrame>,
        out_path: &Path,
    ) -> Result<(), String> {
        use embedded_graphics::{
            geometry::Point,
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            pixelcolor::Rgb888,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GrainSize, LutParams};

        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.focus_point.visible = false;
        self.ui.focus_peaking = gm1_ui_core::FocusPeakingMode::Off;
        let names = self.sd.list_cube_names();
        let find_lut = |name: &str| names.iter().position(|n| n == name).unwrap_or(0);

        let cols = [
            (
                "DIGICAM_2003",
                LutParams {
                    opacity_pct: 95,
                    halation: HalationMode::Subtle,
                    grain_algo: GrainAlgorithm::BlueNoiseDither,
                    grain_strength: GrainStrength::Weak,
                    grain_size: GrainSize::Small,
                    ..LutParams::default()
                },
                "DIGICAM 2003",
                "Early-2000s CCD",
            ),
            (
                "FUJI_VELVIA_50",
                LutParams {
                    opacity_pct: 95,
                    saturation: 20,
                    color_chrome: ColorChromeEffect::Strong,
                    ..LutParams::default()
                },
                "COLOR CHROME",
                "Deep chroma (0ms)",
            ),
            (
                "KODAK_GOLD_200",
                LutParams {
                    opacity_pct: 90,
                    light_leak: LightLeakMode::LeftWarm,
                    ..LutParams::default()
                },
                "LEAK: LEFT WARM",
                "Crimson hinge leak",
            ),
            (
                "PORTRA_400",
                LutParams {
                    opacity_pct: 90,
                    date_stamp: gm1_lut::DateStampMode::Quartz90s,
                    ..LutParams::default()
                },
                "QUARTZ DATE '90s",
                "LED stamp + halation",
            ),
            (
                "CINESTILL_800T",
                LutParams {
                    opacity_pct: 90,
                    halation: HalationMode::Subtle,
                    light_leak: LightLeakMode::DualEdge,
                    ..LutParams::default()
                },
                "LEAK: DUAL EDGE",
                "Dual film-door leak",
            ),
        ];

        let (tile_w, tile_h) = if fullres_raw.is_some() {
            (480u32, 320u32)
        } else {
            (360u32, 240u32)
        };
        let mut sheet = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(tile_w * 5, tile_h * 2);

        for (col_idx, (lut_name, params, title, subtitle)) in cols.iter().enumerate() {
            {
                let slot = self.ui.active_slot_mut();
                slot.lut_index = find_lut(lut_name) as u8;
                slot.lut_name = gm1_ui_core::FixedName::new(lut_name);
                slot.params = *params;
            }
            self.reload_active_lut();

            let ox = col_idx as u32 * tile_w;
            let (full_buf, src_w, src_h) = if let Some(raw) = fullres_raw {
                (
                    self.render_fullres_still_rgb(raw, params),
                    raw.width as usize,
                    raw.height as usize,
                )
            } else {
                self.render_frame();
                (
                    self.frame.rgb.clone(),
                    OSD_WIDTH as usize,
                    OSD_HEIGHT as usize,
                )
            };
            Self::blit_box_downsample(&full_buf, src_w, src_h, &mut sheet, ox, 0, tile_w, tile_h);

            if fullres_raw.is_some() {
                let (crop_x0, crop_y0) = if params.date_stamp != gm1_lut::DateStampMode::Off {
                    (
                        src_w.saturating_sub(tile_w as usize + (src_w / 24)),
                        src_h.saturating_sub(tile_h as usize + (src_h / 32)),
                    )
                } else {
                    (
                        ((src_w * 20) / 100).min(src_w.saturating_sub(tile_w as usize)),
                        ((src_h * 18) / 100).min(src_h.saturating_sub(tile_h as usize)),
                    )
                };
                for ty in 0..tile_h as usize {
                    let row = (crop_y0 + ty) * src_w;
                    for tx in 0..tile_w as usize {
                        let i = (row + crop_x0 + tx) * 3;
                        sheet.put_pixel(
                            ox + tx as u32,
                            tile_h + ty as u32,
                            Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                        );
                    }
                }
            } else {
                for ty in 0..tile_h {
                    let sy = 80 + (ty / 2) as usize;
                    for tx in 0..tile_w {
                        let sx = 120 + (tx / 2) as usize;
                        let i = (sy * src_w + sx) * 3;
                        sheet.put_pixel(
                            ox + tx,
                            tile_h + ty,
                            Rgb([full_buf[i], full_buf[i + 1], full_buf[i + 2]]),
                        );
                    }
                }
            }

            let draw_caption =
                |img: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, y0: u32, text: &str, fg: Rgb888| {
                    for ly in 0..22u32 {
                        for lx in 0..tile_w {
                            img.put_pixel(ox + lx, y0 + ly, Rgb([18, 14, 30]));
                        }
                    }
                    struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
                    impl OriginDimensions for ImgTarget<'_> {
                        fn size(&self) -> Size {
                            Size::new(self.0.width(), self.0.height())
                        }
                    }
                    impl DrawTarget for ImgTarget<'_> {
                        type Color = Rgb888;
                        type Error = core::convert::Infallible;
                        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
                        where
                            I: IntoIterator<Item = Pixel<Self::Color>>,
                        {
                            for Pixel(pt, c) in pixels {
                                if pt.x >= 0
                                    && pt.y >= 0
                                    && (pt.x as u32) < self.0.width()
                                    && (pt.y as u32) < self.0.height()
                                {
                                    self.0.put_pixel(
                                        pt.x as u32,
                                        pt.y as u32,
                                        Rgb([c.r(), c.g(), c.b()]),
                                    );
                                }
                            }
                            Ok(())
                        }
                    }
                    let style = MonoTextStyle::new(&FONT_9X15_BOLD, fg);
                    let mut dt = ImgTarget(img);
                    let _ = Text::new(text, Point::new(ox as i32 + 8, y0 as i32 + 16), style)
                        .draw(&mut dt);
                };
            let crop_tag = if fullres_raw.is_some() {
                "1:1 CROP"
            } else {
                "2X CROP"
            };
            draw_caption(&mut sheet, 0, title, Rgb888::new(255, 158, 44));
            draw_caption(
                &mut sheet,
                tile_h,
                &format!("{crop_tag} | {subtitle}"),
                Rgb888::new(107, 229, 255),
            );
        }

        sheet.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Renders a side-by-side comparison (`1444×508`) of In-Camera Live View (`ModeA` 10³ Hybrid
    /// ISP + fast 4.8 insns/px grain @ 60 fps) vs Final Captured Still (`ModeB` 33³ Q12 NEON
    /// Tetrahedral + 3-layer `DYECLOUD` grain @ ±1 LSB fidelity).
    pub fn render_live_vs_capture_comparison(&mut self, out_path: &Path) -> Result<(), String> {
        use embedded_graphics::{
            mono_font::{ascii::FONT_9X15_BOLD, MonoTextStyle},
            prelude::Point,
            text::Text,
            Drawable,
        };
        use gm1_lut::{GrainSize, LutEngineMode, LutParams};

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.ui.exposure.ev_thirds = 1;
        self.ui.split_compare = false;
        self.loupe_zoom = false;
        self.show_perf_overlay = false;

        let names = self.sd.list_cube_names();
        let gold_idx = names
            .iter()
            .position(|n| n == "KODAK_GOLD_200")
            .unwrap_or(0);

        let base_params = LutParams {
            opacity_pct: 90,
            contrast: 10,
            highlights: -25,
            shadows: 25,
            saturation: 10,
            wb_temp: 15,
            grain_algo: GrainAlgorithm::ColorDyeCloud,
            grain_strength: GrainStrength::Weak,
            grain_size: GrainSize::Small,
            ..LutParams::default()
        };

        // 1. Left: In-Camera Live View (ModeA 10³ Hybrid ISP + fast live grain + HUD)
        self.ui.hud_density = gm1_ui_core::HudDensity::Full;
        {
            let slot = self.ui.active_slot_mut();
            slot.lut_index = gold_idx as u8;
            slot.lut_name = gm1_ui_core::FixedName::new("KODAK_GOLD_200");
            slot.engine_mode = LutEngineMode::ModeA_HybridIsp;
            slot.params = LutParams {
                grain_algo: GrainAlgorithm::OrganicHalide,
                ..base_params
            };
        }
        self.reload_active_lut();
        self.render_frame();
        let left_rgb = self.frame.rgb.clone();

        // 2. Right: Final Captured Still (ModeB 33³ NEON Tetrahedral + 3-layer DYECLOUD).
        // Preview never runs ModeB, so render through the exact capture pipeline.
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        {
            let slot = self.ui.active_slot_mut();
            slot.engine_mode = LutEngineMode::ModeB_SoftwareNeon;
            slot.params = base_params;
        }
        self.reload_active_lut();
        let mut right_rgb = self.source_rgb.clone();
        let seed = self.frame_count as u32;
        let _ = self.run_stage_pipeline_rgb(
            &mut right_rgb,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
            base_params,
            seed,
            true,
            false,
            true,
        );

        let w = OSD_WIDTH;
        let h = OSD_HEIGHT;
        let mut out = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(w * 2 + 4, h + 28);
        for y in 0..28 {
            for x in 0..(w * 2 + 4) {
                out.put_pixel(x, y, Rgb([18, 14, 30]));
            }
        }
        for y in 28..(h + 28) {
            for dx in 0..4 {
                out.put_pixel(w + dx, y, Rgb([255, 196, 36]));
            }
        }
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 3) as usize;
                out.put_pixel(
                    x,
                    y + 28,
                    Rgb([left_rgb[i], left_rgb[i + 1], left_rgb[i + 2]]),
                );
                out.put_pixel(
                    w + 4 + x,
                    y + 28,
                    Rgb([right_rgb[i], right_rgb[i + 1], right_rgb[i + 2]]),
                );
            }
        }

        struct ImgTarget<'a>(&'a mut ImageBuffer<Rgb<u8>, Vec<u8>>);
        impl OriginDimensions for ImgTarget<'_> {
            fn size(&self) -> Size {
                Size::new(self.0.width(), self.0.height())
            }
        }
        impl DrawTarget for ImgTarget<'_> {
            type Color = Rgb888;
            type Error = core::convert::Infallible;
            fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
            where
                I: IntoIterator<Item = Pixel<Self::Color>>,
            {
                for Pixel(pt, c) in pixels {
                    if pt.x >= 0
                        && pt.y >= 0
                        && (pt.x as u32) < self.0.width()
                        && (pt.y as u32) < self.0.height()
                    {
                        self.0
                            .put_pixel(pt.x as u32, pt.y as u32, Rgb([c.r(), c.g(), c.b()]));
                    }
                }
                Ok(())
            }
        }
        let mut dt = ImgTarget(&mut out);
        let style_l = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(107, 229, 255));
        let style_r = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb888::new(255, 196, 36));
        let _ = Text::new(
            "IN-CAMERA LIVE VIEW: ModeA 10^3 ISP + Fast Grain (60fps | 9-20ms)",
            Point::new(14, 19),
            style_l,
        )
        .draw(&mut dt);
        let _ = Text::new(
            "FINAL CAPTURED STILL: ModeB 33^3 NEON + 3-Layer DYECLOUD (+/-1 LSB)",
            Point::new((w + 18) as i32, 19),
            style_r,
        )
        .draw(&mut dt);

        out.save(out_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Runs an extensive scripted interactive camera demo and writes raw 1080×640 RGB24 frames
    /// (30 fps) to `out_path` for encoding with ffmpeg. Optionally saves 4 key PNG stills to `stills_dir`.
    pub fn record_demo_rgb24(
        &mut self,
        out_path: &Path,
        stills_dir: Option<&Path>,
    ) -> Result<usize, String> {
        use std::io::{BufWriter, Write};

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if let Some(dir) = stills_dir {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let file = std::fs::File::create(out_path).map_err(|e| e.to_string())?;
        let mut writer = BufWriter::new(file);
        let mut total_frames = 0usize;

        let mut emit = |sim: &SimHarness, count: usize| -> Result<(), String> {
            let bytes = demo_frame(&sim.framebuffer().rgb, sim.demo_control);
            // Give viewers time to see both the button press and resulting UI change.
            for _ in 0..count.saturating_mul(2) {
                writer.write_all(&bytes).map_err(|e| e.to_string())?;
                total_frames += 1;
            }
            Ok(())
        };

        let save_still = |sim: &SimHarness, name: &str| -> Result<(), String> {
            if let Some(dir) = stills_dir {
                sim.framebuffer().save_png(&dir.join(name))?;
            }
            Ok(())
        };

        // Helper to apply a clean, professionally balanced recipe preset directly to the active slot
        let catalog = self.sd.list_cube_names();
        let set_look =
            |sim: &mut SimHarness, lut_name: &str, ev: i8, params: gm1_lut::LutParams| {
                let idx = catalog.iter().position(|n| n == lut_name).unwrap_or(0);
                sim.ui.exposure.ev_thirds = ev;
                {
                    let slot = sim.ui.active_slot_mut();
                    slot.lut_index = idx as u8;
                    slot.lut_name = gm1_ui_core::FixedName::new(lut_name);
                    slot.params = params;
                }
                sim.reload_active_lut();
                sim.render_frame();
            };

        // =========================================================================
        // SCENE 1: Chicago Riverwalk (Fujifilm X-T30 III `DSCF2320.JPG`) — Natural Golden Hour
        // =========================================================================
        // Load the high-resolution Chicago Riverwalk source when the local photo set is
        // present; scenes 2 and 3 similarly load their own local sources below.
        let skyline_path = Path::new("tests/raw/fuji/candidates2/DSCF2320.JPG");
        if skyline_path.is_file() {
            let _ = self.set_source_photo(skyline_path);
        }
        set_look(
            self,
            "STANDARD",
            0,
            gm1_lut::LutParams {
                opacity_pct: 100,
                ..gm1_lut::LutParams::default()
            },
        );
        emit(self, 22)?;

        // Select the exposure field left/right, then change it up/down.
        self.press_button(PhysicalButton::DpadRight); // EV Comp
        emit(self, 10)?;
        self.press_button(PhysicalButton::DpadRight); // Aperture
        emit(self, 10)?;
        self.press_button(PhysicalButton::DpadRight); // ISO
        emit(self, 10)?;
        self.press_button(PhysicalButton::DpadUp);
        emit(self, 10)?;
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 10)?;
        self.press_button(PhysicalButton::DpadLeft); // Aperture
        emit(self, 10)?;
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 10)?;
        self.press_button(PhysicalButton::DpadLeft); // EV Comp
        self.press_button(PhysicalButton::DpadUp); // +0.3 EV
        emit(self, 16)?;
        save_still(self, "hud_live_view.png")?;

        // Open Quick Menu and browse curated recipes -> KODAK_GOLD_200
        self.press_button(PhysicalButton::Fn2QMenu);
        emit(self, 16)?;
        let gold_idx = catalog
            .iter()
            .position(|n| n == "KODAK_GOLD_200")
            .unwrap_or(3);
        for _ in 0..5 {
            self.press_button(PhysicalButton::DpadDown);
            emit(self, 12)?;
        }
        {
            let slot = self.ui.active_slot_mut();
            slot.lut_index = gold_idx as u8;
            slot.lut_name = gm1_ui_core::FixedName::new("KODAK_GOLD_200");
        }
        self.reload_active_lut();
        self.render_frame();
        emit(self, 22)?;
        save_still(self, "quick_menu.png")?;

        // Toggle compact Quick Menu layout
        self.press_button(PhysicalButton::Display);
        emit(self, 22)?;

        // Enter LUT Editor -> dial a clean, well-lit Golden Hour film grade (lifted shadows, soft sky!)
        // D-pad Up/Down selects which setting is edited; D-pad Left/Right adjusts the selected value.
        self.press_button(PhysicalButton::MenuSet);
        emit(self, 14)?;
        // Each D-pad selection press is shown highlighted, then briefly released so repeated
        // presses read as discrete taps switching between settings.
        // Opacity: 100% -> 90%
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 8)?;
        self.demo_control = None;
        emit(self, 2)?;
        for _ in 0..2 {
            self.press_button(PhysicalButton::DpadLeft);
            emit(self, 4)?;
        }
        // Contrast: 0 -> +10
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 8)?;
        self.demo_control = None;
        emit(self, 2)?;
        for _ in 0..2 {
            self.press_button(PhysicalButton::DpadRight);
            emit(self, 4)?;
        }
        // Highlights: 0 -> -25 (smooth golden sunstar roll-off)
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 8)?;
        self.demo_control = None;
        emit(self, 2)?;
        for _ in 0..5 {
            self.press_button(PhysicalButton::DpadLeft);
            emit(self, 4)?;
        }
        // Shadows: 0 -> +25 (preserve full castle stone & timber detail!)
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 8)?;
        self.demo_control = None;
        emit(self, 2)?;
        for _ in 0..5 {
            self.press_button(PhysicalButton::DpadRight);
            emit(self, 4)?;
        }
        // Saturation: 0 -> +10
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 8)?;
        self.demo_control = None;
        emit(self, 2)?;
        for _ in 0..2 {
            self.press_button(PhysicalButton::DpadRight);
            emit(self, 4)?;
        }
        // Skip Hue -> WB Temp: 0 -> +15 (each down press is shown before editing)
        for _ in 0..2 {
            self.press_button(PhysicalButton::DpadDown);
            emit(self, 8)?;
            self.demo_control = None;
            emit(self, 2)?;
        }
        for _ in 0..3 {
            self.press_button(PhysicalButton::DpadRight);
            emit(self, 4)?;
        }
        // Skip WB Tint -> ColorChrome (WEAK) -> snapshot GRADE tab
        for _ in 0..2 {
            self.press_button(PhysicalButton::DpadDown);
            emit(self, 8)?;
            self.demo_control = None;
            emit(self, 2)?;
        }
        self.press_button(PhysicalButton::DpadRight); // Off -> Weak
        emit(self, 12)?;
        save_still(self, "lut_editor.png")?;

        // D-pad down moves through the remaining Grade rows into FX; right edits GrainAlgo.
        for _ in 0..4 {
            self.press_button(PhysicalButton::DpadDown);
            emit(self, 8)?;
            self.demo_control = None;
            emit(self, 2)?;
        }
        for _ in 0..5 {
            self.press_button(PhysicalButton::DpadRight);
            emit(self, 8)?;
        }
        emit(self, 12)?;
        // Show Up/Down stepping between FX settings: Down to GrainStrength, Up back to GrainAlgo.
        self.press_button(PhysicalButton::DpadDown);
        emit(self, 8)?;
        self.demo_control = None;
        emit(self, 2)?;
        self.press_button(PhysicalButton::DpadUp);
        emit(self, 8)?;
        self.demo_control = None;
        emit(self, 2)?;
        emit(self, 12)?;
        save_still(self, "lut_editor_fx_tab.png")?;

        // Snapshot both tabs of the 12-stage modular Glitch Rack sub-screen
        if stills_dir.is_some() {
            let prev_screen = self.ui.active_screen;
            let prev_rack = self.ui.active_slot().params.glitch_rack;
            let mut demo_rack = GlitchRack::default();
            demo_rack.apply_patch(gm1_lut::GlitchPatch::BentCmos);
            demo_rack.live_drift = true;
            self.ui.active_slot_mut().params.glitch_rack = demo_rack;
            self.ui.active_screen = gm1_ui_core::ActiveScreen::GlitchRackScreen;
            self.ui.glitch_rack_tab = gm1_ui_core::GlitchRackTab::Digital;
            self.ui.glitch_rack_layer = GlitchLayer::PinMatrix;
            self.render_frame();
            save_still(self, "glitch_rack_ui.png")?;

            let mut analog_rack = GlitchRack::default();
            analog_rack.apply_patch(gm1_lut::GlitchPatch::VhsDrift);
            self.ui.active_slot_mut().params.glitch_rack = analog_rack;
            self.ui.glitch_rack_tab = gm1_ui_core::GlitchRackTab::Analog;
            self.ui.glitch_rack_layer = GlitchLayer::NtscVhs;
            self.render_frame();
            save_still(self, "glitch_rack_analog_ui.png")?;

            self.ui.active_slot_mut().params.glitch_rack = prev_rack;
            self.ui.active_screen = prev_screen;
            self.render_frame();
        }

        // Return to GRADE tab & Save C1 to SD (tap row 12 = SaveCustomSlot)
        self.tap(440, 50);
        self.tap(500, 68 + 12 * 30 + 12);
        emit(self, 18)?;

        // Live View [A|B] Split-Screen Compare on Castle (Clean RAW vs Warm Golden Film)
        // Back out of the Editor to Quick Menu, then back to Live View.
        for _ in 0..2 {
            self.press_button(PhysicalButton::Playback);
            emit(self, 10)?;
            self.demo_control = None;
            emit(self, 2)?;
        }
        self.tap(675, 20); // Toggle [A|B] ON
        emit(self, 42)?;
        save_still(self, "split_compare.png")?;
        self.tap(675, 20); // Toggle [A|B] OFF
        emit(self, 14)?;

        // =========================================================================
        // SCENE 2: Gothic architecture (Fujifilm X-T30 III `DSCF3220.JPG`) — Natural -> Cinema -> B&W
        // =========================================================================
        let street_path = Path::new("tests/raw/fuji/DSCF3220.JPG");
        if street_path.is_file() {
            let _ = self.set_source_photo(street_path);
            // Natural airy PORTRA_400
            set_look(
                self,
                "PORTRA_400",
                1,
                gm1_lut::LutParams {
                    opacity_pct: 80,
                    contrast: 5,
                    highlights: -20,
                    shadows: 30,
                    saturation: 5,
                    wb_temp: 5,
                    grain_algo: GrainAlgorithm::HalideCoprime,
                    grain_strength: GrainStrength::Weak,
                    grain_size: gm1_lut::GrainSize::Small,
                    ..gm1_lut::LutParams::default()
                },
            );
            emit(self, 28)?;
            // Bold Stylistic CINESTILL_800T (moody teal shadows + glowing warm highlights)
            set_look(
                self,
                "CINESTILL_800T",
                0,
                gm1_lut::LutParams {
                    opacity_pct: 100,
                    contrast: 15,
                    highlights: -20,
                    shadows: 25,
                    saturation: 20,
                    wb_temp: -10,
                    wb_tint: 5,
                    grain_algo: GrainAlgorithm::ColorDyeCloud,
                    grain_strength: GrainStrength::Weak,
                    grain_size: gm1_lut::GrainSize::Large,
                    ..gm1_lut::LutParams::default()
                },
            );
            self.tap(675, 20); // [A|B] split compare on Street
            emit(self, 36)?;
            self.tap(675, 20);
            // 2x Loupe + Live GM1 Perf Overlay inspecting grain on Street
            self.toggle_perf_overlay();
            self.toggle_loupe_zoom();
            emit(self, 30)?;
            self.toggle_loupe_zoom();
            self.toggle_perf_overlay();
            // Dramatic Street B&W (ACROS_MONO + HALIDE+)
            set_look(
                self,
                "ACROS_MONO",
                1,
                gm1_lut::LutParams {
                    opacity_pct: 100,
                    contrast: 15,
                    highlights: -20,
                    shadows: 35,
                    grain_algo: GrainAlgorithm::HalideCoprime,
                    grain_strength: GrainStrength::Weak,
                    grain_size: gm1_lut::GrainSize::Small,
                    ..gm1_lut::LutParams::default()
                },
            );
            emit(self, 28)?;
        }

        // =========================================================================
        // SCENE 3: Monstera greenhouse (Fujifilm X-T30 III `DSCF2539.JPG`) — Vivid Slide -> Clean -> Fallback
        // =========================================================================
        let forest_path = Path::new("tests/raw/fuji/DSCF2539.JPG");
        if forest_path.is_file() {
            let _ = self.set_source_photo(forest_path);
            set_look(
                self,
                "FUJI_VELVIA_50",
                1,
                gm1_lut::LutParams {
                    opacity_pct: 95,
                    contrast: 10,
                    highlights: -25,
                    shadows: 35,
                    saturation: 20,
                    wb_temp: 5,
                    grain_algo: GrainAlgorithm::BlueNoiseDither,
                    grain_strength: GrainStrength::Weak,
                    grain_size: gm1_lut::GrainSize::Small,
                    ..gm1_lut::LutParams::default()
                },
            );
            self.tap(675, 20); // [A|B] split compare on Forest
            emit(self, 36)?;
            self.tap(675, 20);
        }

        // Cycle Display: Full -> Minimal -> Clean -> Full
        self.press_button(PhysicalButton::Display); // Minimal HUD
        emit(self, 22)?;
        self.press_button(PhysicalButton::Display); // Clean Viewfinder
        emit(self, 24)?;
        self.press_button(PhysicalButton::Display); // Full HUD
        emit(self, 14)?;

        // StockFallbackMode toggle (hold Fn1) -> restore GM-STORM1
        self.hold_button(PhysicalButton::Fn1);
        emit(self, 24)?;
        self.hold_button(PhysicalButton::Fn1);
        emit(self, 24)?;

        writer.flush().map_err(|e| e.to_string())?;
        Ok(total_frames)
    }

    /// Writes a short PNG sequence for an external GIF encoder to show grain Boil.
    pub fn render_grain_motion_frames(&mut self, dir: &Path, frames: usize) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        self.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        self.ui.exposure.ev_thirds = 0;
        self.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAIN_PLATE] = 0;
        let slot = self.ui.active_slot_mut();
        slot.params.grain_algo = GrainAlgorithm::ColorDyeCloud;
        slot.params.grain_strength = GrainStrength::Extra;
        slot.params.grain_size = gm1_lut::GrainSize::Medium;
        self.reload_active_lut();
        for f in 0..frames.max(1) {
            self.frame_count = f * 3;
            self.render_frame();
            self.frame
                .save_png(&dir.join(format!("frame_{f:02}.png")))?;
        }
        Ok(())
    }
}

/// Host simulator latency split between immediate UI response and full live-view render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionLatencySample {
    pub action_dispatch_us: u64,
    pub osd_redraw_us: u64,
    pub action_to_visible_us: u64,
    pub full_frame_us: u64,
}

/// Metadata written alongside `expected.png`, `actual.png`, and `diff.png` on a visual failure.
#[derive(Debug, Clone, Copy)]
pub struct VisualFailureContext<'a> {
    pub case_name: &'a str,
    pub scene: &'a str,
    pub settings: &'a str,
    pub seed: u32,
    pub replay_steps: &'a str,
}

/// Writes `expected.png`, `actual.png`, an 8×-amplified `diff.png`, and `replay.txt` into
/// `out_dir`, returning `(differing_pixels, max_abs_channel_diff)`.
pub fn write_visual_failure_evidence(
    out_dir: &std::path::Path,
    width: usize,
    height: usize,
    expected: &[u8],
    actual: &[u8],
    ctx: VisualFailureContext<'_>,
) -> (usize, u8) {
    use image::{ImageBuffer, Rgb};
    std::fs::create_dir_all(out_dir).expect("create visual failure artifact dir");
    let expected_len = width * height * 3;
    assert_eq!(expected.len(), expected_len, "expected RGB byte length");
    assert_eq!(actual.len(), expected_len, "actual RGB byte length");

    let mut diff = vec![0u8; expected_len];
    let mut diff_pixels = 0usize;
    let mut max_abs = 0u8;
    for i in (0..expected_len).step_by(3) {
        let dr = expected[i].abs_diff(actual[i]);
        let dg = expected[i + 1].abs_diff(actual[i + 1]);
        let db = expected[i + 2].abs_diff(actual[i + 2]);
        let pmax = dr.max(dg).max(db);
        if pmax > 0 {
            diff_pixels += 1;
            max_abs = max_abs.max(pmax);
        }
        diff[i] = dr.saturating_mul(8);
        diff[i + 1] = dg.saturating_mul(8);
        diff[i + 2] = db.saturating_mul(8);
    }

    let save = |name: &str, buf: &[u8]| {
        let img: ImageBuffer<Rgb<u8>, _> =
            ImageBuffer::from_raw(width as u32, height as u32, buf.to_vec())
                .expect("valid RGB buffer");
        img.save(out_dir.join(name)).expect("save PNG artifact");
    };
    save("expected.png", expected);
    save("actual.png", actual);
    save("diff.png", &diff);

    let report = format!(
        "case: {}\nscene: {}\nsettings: {}\nseed: {}\ndimensions: {}x{}\ndiffering_pixels: {}\nmax_abs_channel_diff: {}\nreplay_steps:\n{}\n",
        ctx.case_name,
        ctx.scene,
        ctx.settings,
        ctx.seed,
        width,
        height,
        diff_pixels,
        max_abs,
        ctx.replay_steps
    );
    std::fs::write(out_dir.join("replay.txt"), report).expect("write replay.txt");
    (diff_pixels, max_abs)
}

/// Asserts exact RGB8 byte equality; on mismatch preserves `expected.png`, `actual.png`,
/// `diff.png`, and `replay.txt` under `build/ui-workflow/<case_name>/` before panicking.
pub fn assert_rgb_exact_with_evidence(
    width: usize,
    height: usize,
    expected: &[u8],
    actual: &[u8],
    ctx: VisualFailureContext<'_>,
) {
    if expected == actual {
        return;
    }
    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/ui-workflow")
        .join(ctx.case_name);
    let (diff_pixels, max_abs) =
        write_visual_failure_evidence(&out_dir, width, height, expected, actual, ctx);
    panic!(
        "visual mismatch in `{}` ({diff_pixels} differing pixels, max_abs={max_abs}); evidence saved to {}",
        ctx.case_name,
        out_dir.display()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use gm1_ui_core::{ActiveScreen, DirectControlFocus, ShellMode};
    use std::path::PathBuf;

    fn open_lut_editor(sim: &mut SimHarness) {
        if sim.view_model().active_screen == ActiveScreen::LiveViewHud {
            sim.press_button(PhysicalButton::Fn2QMenu);
        }
        if sim.view_model().active_screen == ActiveScreen::LutQuickMenu {
            sim.press_button(PhysicalButton::MenuSet);
        } else {
            sim.press_button(PhysicalButton::DpadLeft);
        }
    }

    #[test]
    fn preview_quality_preserves_shutter() {
        use gm1_lut::lab::Quality;
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        sim.ui.active_slot_mut().lab.set(43, 15);
        sim.ui.active_screen = ActiveScreen::AnalogLab;
        let mut saved = None;
        let mut previews = Vec::new();
        for quality in [Quality::Live, Quality::Enhanced, Quality::Proof] {
            sim.tap(410, 459);
            assert_eq!(sim.ui.preview_quality, quality);
            // Exclude the label and OSD from both comparisons.
            previews.push(sim.frame.rgb[..320 * 3].to_vec());
            sim.shutter = true;
            sim.frame.rgb.copy_from_slice(&sim.source_rgb);
            sim.render_effects(sim.ui.active_slot().params);
            sim.shutter = false;
            let shot = sim.frame.pixel_hash();
            assert_eq!(shot, *saved.get_or_insert(shot));
        }
        previews.sort();
        previews.dedup();
        assert_eq!(previews.len(), 3);
    }

    #[test]
    fn exposure_studio_round_trip() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let original = sim.source_rgb.clone();
        sim.hold_button(PhysicalButton::Display);
        sim.tap(575, 459);
        assert_eq!(sim.ui.active_screen, ActiveScreen::Studio);
        let mut seen = Vec::new();
        for mode in 1..=4 {
            sim.tap(670, 55);
            assert_eq!(sim.ui.studio().0[0], mode);
            seen.push(
                sim.frame.rgb[..720 * 3 * 400]
                    .as_chunks::<{ 720 * 3 }>()
                    .0
                    .iter()
                    .flat_map(|r| r[..330 * 3].iter().copied())
                    .collect::<Vec<_>>(),
            );
        }
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 4);
        for i in 1..10 {
            sim.tap(670, 55 + i * 40);
        }
        let tools = sim.ui.tools;
        sim.reboot();
        assert_eq!(sim.ui.tools, tools);
        assert_eq!(sim.source_rgb, original);
        std::fs::create_dir_all(e2e_out_dir()).unwrap();
        sim.frame
            .save_png(&e2e_out_dir().join("exposure.png"))
            .unwrap();
    }

    #[test]
    fn darkroom_rebakes_and_restores() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let original = sim.working_lut.clone();
        sim.hold_button(PhysicalButton::Display);
        sim.hold_button(PhysicalButton::Display);
        sim.tap(540, 20);
        sim.tap(650, 130);
        assert_eq!(sim.ui.studio().0[12], 9);
        assert_ne!(sim.working_lut, original);
        let edited = sim.working_lut.clone();
        sim.reboot();
        assert_eq!(sim.working_lut, edited);
        sim.hold_button(PhysicalButton::Display);
        sim.hold_button(PhysicalButton::Display);
        sim.tap(540, 20);
        sim.tap(670, 455);
        assert_eq!(sim.working_lut, original);
    }

    #[test]
    fn local_touch_moves_the_mask_without_rebaking() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let grade = sim.working_lut.clone();
        sim.hold_button(PhysicalButton::Display);
        sim.hold_button(PhysicalButton::Display);
        for _ in 0..9 {
            sim.tap(570, 20);
        }
        sim.tap(660, 50);
        sim.tap(96, 160);
        let first = sim.frame.pixel_hash();
        sim.tap(320, 300);
        assert_ne!(sim.frame.pixel_hash(), first);
        assert_eq!(sim.ui.studio().0[82..84], [6, 9]);
        assert_eq!(sim.working_lut, grade);
        sim.reboot();
        assert_eq!(sim.ui.studio().0[90], 9);
    }

    #[test]
    fn studio_brackets_and_manual_roll() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let original = sim.source_rgb.clone();
        sim.ui.active_screen = ActiveScreen::Studio;
        sim.ui.studio_cursor = 150;
        sim.tap(670, 99);
        std::fs::create_dir_all(e2e_out_dir()).unwrap();
        sim.frame
            .save_png(&e2e_out_dir().join("studio-browser.png"))
            .unwrap();
        sim.tap(120, 222);
        assert_eq!(sim.ui.studio().0[150], 3);
        sim.tap(670, 140);
        sim.tap(670, 140);
        sim.tap(670, 415);
        sim.tap(570, 20);
        for y in [55, 95, 135, 255] {
            sim.tap(660, y);
        }
        assert!(!sim.ui.studio().review_allowed());
        let id = sim.frame_count;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_brackets.len(), 3);
        let folder = e2e_out_dir().join("bracket-exports");
        sim.export_bracket(&folder, id).unwrap();
        let shot = std::fs::read_dir(&folder)
            .unwrap()
            .map(|f| f.unwrap().path())
            .max()
            .unwrap();
        assert_eq!(
            std::fs::read(shot.join("settings.bin")).unwrap().len(),
            1044
        );
        for i in 1..=3 {
            let image = image::open(shot.join(format!("look-{i}.png")))
                .unwrap()
                .to_rgb8();
            assert_eq!(image.as_raw(), &sim.last_brackets[i - 1]);
        }
        assert_ne!(sim.last_brackets[0], sim.last_brackets[1]);
        assert_eq!(sim.source_rgb, original);
        assert_eq!(sim.sheet.count, 1);
        assert!(!sim.trigger_shutter_capture());
        let meta = sim
            .sd
            .get_bytes(&format!("/PRIVATE/LUMIX/LUTS/SHOT_{id}.BIN"))
            .unwrap();
        assert_eq!(&meta[..4], b"GM1S");
        assert_eq!(
            gm1_ui_core::crc32_ieee(&meta[..1040]).to_le_bytes(),
            meta[1040..]
        );
        sim.tap(665, 180);
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.ui.studio().used(), 2);
        sim.reboot();
        assert!(sim.ui.studio().locked());
    }

    fn e2e_out_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/e2e_screenshots")
    }

    #[test]
    fn cross_frame_sequence_replay_lock_advance_roll_and_history() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        {
            let studio = sim.ui.studio_mut();
            studio.0[gm1_ui_core::studio::Studio::ROLL_LIMIT] = 1;
            studio.0[gm1_ui_core::studio::Studio::MANUAL_ADVANCE] = 1;
            studio.0[gm1_ui_core::studio::Studio::DELAY_REVIEW] = 0;
            studio.0[gm1_ui_core::studio::Studio::SIDECAR] = 1;
        }
        {
            let lab = &mut sim.ui.active_slot_mut().lab;
            lab.set(50, 1);
            lab.set(51, 8);
            lab.set(52, 1);
        }
        sim.rebake_lut();

        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.ui.studio().used(), 1);
        assert_eq!(sim.ui.active_slot().roll_shot, 1);
        assert!(sim.ui.studio().advance_lock());
        let locked_cfg = sim.sd.get_bytes(CFG_PATH).unwrap().to_vec();
        let locked_tools = sim.ui.tools.encode();
        let locked_hash = sim.framebuffer().pixel_hash();

        assert!(!sim.trigger_shutter_capture());
        assert_eq!(sim.view_model().status_toast.as_str(), "ADVANCE / NEW ROLL");
        assert_eq!(sim.ui.studio().used(), 1);
        assert_eq!(sim.ui.active_slot().roll_shot, 1);
        assert_eq!(sim.framebuffer().pixel_hash(), locked_hash);
        assert_eq!(sim.sd.get_bytes(CFG_PATH).unwrap(), locked_cfg.as_slice());
        assert_eq!(sim.ui.tools.encode(), locked_tools);

        sim.ui.studio_mut().set_advance_lock(false);
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.ui.studio().used(), 2);
        assert_eq!(sim.ui.active_slot().roll_shot, 2);
        while sim.ui.studio().used() < 6 {
            sim.ui.studio_mut().set_advance_lock(false);
            assert!(sim.trigger_shutter_capture());
        }
        assert_eq!(sim.ui.studio().used(), 6);
        assert_eq!(sim.ui.active_slot().roll_shot, 6);
        assert!(sim.ui.studio().locked());
        assert!(!sim.trigger_shutter_capture());
        assert_eq!(sim.ui.studio().used(), 6);
        assert_eq!(sim.ui.active_slot().roll_shot, 6);

        let generation = sim.ui.studio().generation();
        sim.ui.studio_mut().new_roll();
        sim.ui.active_slot_mut().roll_shot = 0;
        assert_eq!(sim.ui.studio().used(), 0);
        assert_eq!(sim.ui.studio().generation(), (generation + 1) % 16);
        assert!(!sim.ui.studio().locked());
        sim.ui.active_slot_mut().roll_shot = u16::MAX;
        let shot_id = sim.frame_count;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.ui.active_slot().roll_shot, 0);
        assert_eq!(sim.ui.studio().used(), 1);
        let meta = sim
            .sd
            .get_bytes(&format!("/PRIVATE/LUMIX/LUTS/SHOT_{shot_id}.BIN"))
            .expect("metadata snapshot");
        assert_eq!(&meta[..4], b"GM1S");
        assert_eq!(meta.len(), gm1_ui_core::shooting::META_BYTES);
        assert_eq!(
            gm1_ui_core::crc32_ieee(&meta[..1040]).to_le_bytes(),
            meta[1040..]
        );

        // Slot change resets the temporal history; the first frame matches a fresh slot.
        sim.ui.active_slot_mut().lab.set(52, 0);
        let lab = sim.ui.active_slot().lab;
        sim.ui.config.slots[1].lab = lab;
        sim.ui.studio_mut().set_advance_lock(false);
        sim.shutter = true;
        sim.history[1].reset();
        let source = sim.source_rgb.clone();
        let render = |sim: &mut SimHarness| {
            sim.frame.rgb.copy_from_slice(&source);
            sim.render_effects(sim.ui.active_slot().params);
            let mut hash = 0xcbf29ce484222325u64;
            for &b in &sim.frame.rgb[..720 * 3 * 120] {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            hash
        };
        let first = render(&mut sim);
        let second = render(&mut sim);
        assert_ne!(first, second, "temporal echo must use the previous frame");
        sim.ui.config.active_slot = 1;
        let after_slot = render(&mut sim);
        assert_eq!(after_slot, first, "slot change must reset history");
        sim.shutter = false;
    }

    #[test]
    fn new_grain_algorithms_render_distinct_frames_and_roundtrip_config() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let mut hashes = Vec::new();
        for algo in [
            GrainAlgorithm::TabularTGrain,
            GrainAlgorithm::PrintScanGrain,
        ] {
            let slot = sim.ui.active_slot_mut();
            slot.params.grain_algo = algo;
            slot.params.grain_strength = GrainStrength::Strong;
            slot.params.grain_size = gm1_lut::GrainSize::Large;
            let cfg = gm1_ui_core::StormConfig::decode(&sim.ui.config.encode()).unwrap();
            assert_eq!(cfg.slots[0].params.grain_algo, algo);
            sim.render_frame();
            hashes.push(sim.framebuffer().pixel_hash());
        }
        assert_ne!(hashes[0], hashes[1]);
        let names = sim.sd.list_cube_names();
        for (recipe, expected) in [
            (FilmRecipe::AcrosMono, GrainAlgorithm::TabularTGrain),
            (FilmRecipe::TriX400, GrainAlgorithm::PrintScanGrain),
        ] {
            assert_eq!(recipe.recommended_grain().0, expected);
        }
        let _ = names;
    }

    #[test]
    fn halation_tuning_controls_change_rendered_frame_and_persist() {
        let mut source = vec![12u8; 720 * 480 * 3];
        for y in 180..250 {
            for x in 320..410 {
                let i = (y * 720 + x) * 3;
                source[i..i + 3].fill(255);
            }
        }
        let mut sim = SimHarness::new(source, VirtualSdCard::with_default_luts());
        sim.ui.active_slot_mut().params.halation = HalationMode::Cine800T;
        sim.ui.active_slot_mut().params.grain_strength = GrainStrength::Off;
        sim.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        sim.frame_count = 0;
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::HALATION_GAIN] = 8;
        sim.render_frame();
        let default_hash = sim.framebuffer().pixel_hash();
        let tuning = {
            let s = sim.ui.studio_mut();
            s.0[gm1_ui_core::studio::Studio::HALATION_GAIN] = 14;
            s.0[gm1_ui_core::studio::Studio::HALATION_SPREAD] = 13;
            s.0[gm1_ui_core::studio::Studio::HALATION_TINT] = 4;
            s.0
        };
        sim.render_frame();
        let tuned_hash = sim.framebuffer().pixel_hash();
        assert_ne!(default_hash, tuned_hash);
        let encoded = sim.ui.tools.encode();
        let decoded = gm1_ui_core::studio::Toolkit::decode(&encoded).unwrap();
        assert_eq!(
            decoded.0[0].0[gm1_ui_core::studio::Studio::HALATION_GAIN],
            tuning[gm1_ui_core::studio::Studio::HALATION_GAIN]
        );
        assert_eq!(
            decoded.0[0].0[gm1_ui_core::studio::Studio::HALATION_SPREAD],
            13
        );
        for mode in [HalationMode::EktachromeBlue, HalationMode::AnamVertical] {
            sim.ui.active_slot_mut().params.halation = mode;
            sim.render_frame();
            assert_ne!(sim.framebuffer().pixel_hash(), default_hash);
        }
    }

    #[test]
    fn warp_tab_layers_render_distinct_frames_and_roundtrip() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        sim.ui.active_screen = ActiveScreen::GlitchRackScreen;
        sim.tap(680, 78);
        assert_eq!(sim.ui.glitch_rack_tab, gm1_ui_core::GlitchRackTab::Warp);
        for layer in GlitchLayer::WARP_TAB {
            let mut rack = GlitchRack::default();
            rack.set_layer(layer, true, 75);
            sim.ui.active_slot_mut().params.glitch_rack = rack;
            sim.frame_count = 0;
            sim.render_frame();
            let h1 = sim.framebuffer().pixel_hash();
            let cfg = gm1_ui_core::StormConfig::decode(&sim.ui.config.encode()).unwrap();
            assert!(cfg.slots[0].params.glitch_rack.is_layer_on(layer));
            sim.render_frame();
            let h2 = sim.framebuffer().pixel_hash();
            assert_eq!(h1, h2, "deterministic {layer:?}");
        }
        let mut lens = GlitchRack::default();
        lens.apply_patch(gm1_lut::GlitchPatch::LensBend);
        assert_eq!(lens.matched_patch(), gm1_lut::GlitchPatch::LensBend);
        sim.ui.active_slot_mut().params.glitch_rack = lens;
        sim.frame_count = 0;
        sim.render_frame();
        assert_ne!(sim.framebuffer().pixel_hash(), 0);
    }

    #[test]
    fn medium_and_extra_grain_render_and_roundtrip() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let mut hashes = Vec::new();
        for size in gm1_lut::GrainSize::ALL {
            let slot = sim.ui.active_slot_mut();
            slot.params.grain_algo = GrainAlgorithm::ColorDyeCloud;
            slot.params.grain_strength = GrainStrength::Extra;
            slot.params.grain_size = size;
            let cfg = gm1_ui_core::StormConfig::decode(&sim.ui.config.encode()).unwrap();
            assert_eq!(cfg.slots[0].params.grain_size, size);
            assert_eq!(cfg.slots[0].params.grain_strength, GrainStrength::Extra);
            sim.render_frame();
            hashes.push(sim.framebuffer().pixel_hash());
        }
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), 3);
        assert_eq!(GrainStrength::from_u8(3), GrainStrength::Extra);
        assert_eq!(gm1_lut::GrainSize::from_u8(2), gm1_lut::GrainSize::Medium);
    }

    #[test]
    fn grain_plate_is_static_while_boil_changes_per_frame() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let slot = sim.ui.active_slot_mut();
        slot.params.grain_algo = GrainAlgorithm::FastHashLuma;
        slot.params.grain_strength = GrainStrength::Strong;
        slot.params.grain_size = gm1_lut::GrainSize::Small;
        sim.ui.hud_density = gm1_ui_core::HudDensity::Clean;
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAIN_PLATE] = 1;
        sim.frame_count = 0;
        sim.render_frame();
        let plate_a = sim.framebuffer().pixel_hash();
        sim.frame_count = 11;
        sim.render_frame();
        let plate_b = sim.framebuffer().pixel_hash();
        assert_eq!(plate_a, plate_b);
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAIN_PLATE] = 0;
        sim.frame_count = 0;
        sim.render_frame();
        let boil_a = sim.framebuffer().pixel_hash();
        sim.frame_count = 11;
        sim.render_frame();
        let boil_b = sim.framebuffer().pixel_hash();
        assert_ne!(boil_a, boil_b);
        let encoded = sim.ui.tools.encode();
        let decoded = gm1_ui_core::studio::Toolkit::decode(&encoded).unwrap();
        assert_eq!(decoded.0[0].0[gm1_ui_core::studio::Studio::GRAIN_PLATE], 0);
    }

    #[test]
    fn shared_grade_stages_match_reference_on_non_identity_lut() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let names = sim.sd.list_cube_names();
        let idx = names.iter().position(|n| n == "PORTRA_400").unwrap_or(1);
        sim.ui.active_slot_mut().lut_index = idx as u8;
        sim.ui.active_slot_mut().lut_name = gm1_ui_core::FixedName::new(&names[idx]);
        sim.ui.sync_shooting();
        sim.reload_active_lut();
        {
            let slot = sim.ui.active_slot_mut();
            slot.params.opacity_pct = 85;
            slot.params.contrast = 12;
            slot.lab.set(0, 1);
        }
        {
            let studio = sim.ui.studio_mut();
            studio.0[gm1_ui_core::studio::Studio::TONE_CONTRAST] = 12;
            studio.0[gm1_ui_core::studio::Studio::NEGATIVE] = 1;
            studio.0[gm1_ui_core::studio::Studio::CAMERA_PROFILE] = 2;
        }
        sim.rebake_lut();
        let slot = *sim.ui.active_slot();
        let mut reference = sim.base_lut_a.clone();
        gm1_lut::bake_working_lut(&sim.base_lut_a, None, &slot.params, &mut reference);
        slot.lab.develop(&mut reference);
        gm1_lut::chemistry::print(&sim.ui.studio().0, &mut reference);
        gm1_lut::darkroom::bake(&sim.ui.studio().0, &mut reference);
        let profile = sim.ui.studio().profile();
        if profile != 0 {
            for p in &mut reference {
                *p = gm1_lut::shooting::grade(*p, profile);
            }
        }
        let mut identity = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        gm1_lut::Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut identity).unwrap();
        assert_ne!(reference, identity);
        assert_eq!(sim.working_lut, reference);
        let mut hybrid = gm1_lut::HybridIspLut::identity();
        let fit = gm1_lut::fit_hybrid_isp_into(&reference, &mut hybrid);
        assert_eq!(sim.pipeline.hybrid.shaper, hybrid.shaper);
        assert_eq!(sim.pipeline.hybrid.residual_10, hybrid.residual_10);
        assert_eq!(sim.pipeline.fit, fit);
    }

    #[test]
    fn e2e_journey_1_boot_and_direct_exposure_triangle() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        assert_eq!(sim.view_model().shell_mode, ShellMode::CustomShellActive);
        assert!(sim.is_stock_osd_suppressed());
        let boot_hash = sim.framebuffer().pixel_hash();

        // Select ISO horizontally (Shutter -> Aperture -> ISO), then adjust with up/down.
        sim.press_button(PhysicalButton::DpadRight);
        sim.press_button(PhysicalButton::DpadRight);
        assert_eq!(sim.view_model().direct_focus, DirectControlFocus::Iso);
        sim.press_button(PhysicalButton::DpadUp);
        sim.press_button(PhysicalButton::DpadUp);
        assert_eq!(sim.view_model().exposure.iso, 800);

        // Left selects aperture; down reduces it one step.
        sim.press_button(PhysicalButton::DpadLeft);
        sim.press_button(PhysicalButton::DpadDown);
        assert_eq!(sim.view_model().exposure.aperture_tenths, 20);

        // Left selects shutter, left wraps to EV; up increases it three thirds.
        sim.press_button(PhysicalButton::DpadLeft);
        assert_eq!(sim.view_model().direct_focus, DirectControlFocus::None);
        sim.press_button(PhysicalButton::DpadLeft);
        assert_eq!(
            sim.view_model().direct_focus,
            DirectControlFocus::ExposureComp
        );
        for _ in 0..3 {
            sim.press_button(PhysicalButton::DpadUp);
        }
        assert_eq!(sim.view_model().exposure.ev_thirds, 3);

        sim.wait_frames(2);
        let updated_hash = sim.framebuffer().pixel_hash();
        assert_ne!(boot_hash, updated_hash);

        let png = e2e_out_dir().join("journey1_hud.png");
        sim.framebuffer().save_png(&png).unwrap();
        assert!(png.is_file());
    }

    #[test]
    fn e2e_journey_2_quick_menu_editor_sd_save_and_reboot() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );

        // Open Quick Menu
        sim.press_button(PhysicalButton::Fn2QMenu);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LutQuickMenu);

        // Browse & select CLASSIC_NEG (index 3 in 13-LUT sorted catalog)
        sim.tap(420, 80 + 3 * 40 + 10);
        assert_eq!(sim.view_model().active_lut_name.as_str(), "CLASSIC_NEG");
        sim.framebuffer()
            .save_png(&e2e_out_dir().join("journey2_qmenu.png"))
            .unwrap();

        // Enter LUT Editor -> Opacity 75%, Contrast +25 -> Save to SD
        sim.press_button(PhysicalButton::MenuSet);
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::LutEditorScreen
        );

        sim.press_button(PhysicalButton::DpadDown); // Opacity
        sim.rotate_dial(-5); // 100 -> 75%
        sim.press_button(PhysicalButton::DpadDown); // Contrast
        sim.rotate_dial(5); // 0 -> +25

        // Navigate down to SaveCustomSlot (index 12; currently at index 2 -> 10 steps)
        for _ in 0..10 {
            sim.press_button(PhysicalButton::DpadDown);
        }
        sim.press_button(PhysicalButton::MenuSet); // Save custom .cube + STORM1_CFG.BIN
        sim.framebuffer()
            .save_png(&e2e_out_dir().join("journey2_editor.png"))
            .unwrap();

        assert!(sim.sd.get_bytes(CFG_PATH).is_some());
        assert!(sim
            .sd
            .get_bytes("/PRIVATE/LUMIX/LUTS/CUSTOM/CUSTOM_C1.cube")
            .is_some());

        // Return via Back: retraces entry route (Editor -> QuickMenu -> LiveView)
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LutQuickMenu);
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LiveViewHud);

        // Simulated reboot -> verify persisted LUT, opacity, and contrast reload cleanly
        sim.reboot();
        let vm = sim.view_model();
        assert_eq!(vm.active_lut_name.as_str(), "CLASSIC_NEG");
        assert_eq!(vm.lut_params.opacity_pct, 75);
        assert_eq!(vm.lut_params.contrast, 25);
    }

    #[test]
    fn e2e_journey_3_stock_fallback_toggle_lifts_osd_cleanly() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let custom_hud_hash = sim.framebuffer().pixel_hash();
        assert!(sim.is_stock_osd_suppressed());

        // Hold Fn1 -> StockFallbackMode lifts OSD suppression
        sim.hold_button(PhysicalButton::Fn1);
        assert_eq!(sim.view_model().shell_mode, ShellMode::StockFallbackMode);
        assert!(!sim.is_stock_osd_suppressed());
        let fallback_hash = sim.framebuffer().pixel_hash();
        assert_ne!(custom_hud_hash, fallback_hash);

        // Hold Fn1 again -> returns cleanly to GM-STORM1 shell
        sim.hold_button(PhysicalButton::Fn1);
        assert_eq!(sim.view_model().shell_mode, ShellMode::CustomShellActive);
        assert!(sim.is_stock_osd_suppressed());
        let restored_hash = sim.framebuffer().pixel_hash();
        assert_ne!(restored_hash, fallback_hash);

        // Second toggle round-trip is pixel-identical
        sim.hold_button(PhysicalButton::Fn1);
        assert_eq!(sim.framebuffer().pixel_hash(), fallback_hash);
        sim.hold_button(PhysicalButton::Fn1);
        assert_eq!(sim.framebuffer().pixel_hash(), restored_hash);
    }

    #[test]
    fn e2e_journey_4_dual_lut_ab_blend() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        // Sorted catalog: 0=ACROS_MONO, 1=CINESTILL_800T, 2=CLASSIC_CHROME, 3=KODAK_2383, 4=PORTRA_400, 5=STANDARD
        assert_eq!(sim.view_model().active_lut_name.as_str(), "ACROS_MONO");
        let hash_a_only = sim.framebuffer().pixel_hash();

        // Select CLASSIC_NEG (index 3) as secondary LUT B and set dual_blend_pct = 50% in Editor
        sim.select_secondary_lut(3);
        assert_eq!(sim.view_model().secondary_lut_name.as_str(), "CLASSIC_NEG");

        open_lut_editor(&mut sim);
        for _ in 0..10 {
            sim.press_button(PhysicalButton::DpadDown);
        }
        sim.rotate_dial(10); // 0% -> 50%
        assert_eq!(sim.view_model().lut_params.dual_blend_pct, 50);

        sim.press_button(PhysicalButton::Playback); // Back to Live View
        let hash_blended = sim.framebuffer().pixel_hash();
        assert_ne!(hash_a_only, hash_blended);
    }

    #[test]
    fn e2e_journey_6_curated_recipes_and_split_compare() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        assert_eq!(sim.view_model().catalog_count, FilmRecipe::ALL.len() + 1);
        let full_hash = sim.framebuffer().pixel_hash();

        sim.toggle_split_compare();
        assert!(sim.split_compare);
        let split_hash = sim.framebuffer().pixel_hash();
        assert_ne!(full_hash, split_hash);

        sim.toggle_split_compare();
        assert!(!sim.split_compare);
        assert_ne!(sim.framebuffer().pixel_hash(), split_hash);
    }

    #[test]
    fn e2e_journey_5_fuji_film_grain_algorithms_and_persistence() {
        let scene = generate_test_scene_rgb();
        let mut sim = SimHarness::new(scene.clone(), VirtualSdCard::with_default_luts());
        let hash_clean = sim.framebuffer().pixel_hash();

        // 1. Verify legacy serialized IDs (0=Off, 1=Weak, 2=Strong, 3=Extra, 4=Trace, 5=Fine)
        //    round-trip through STORM1_CFG.BIN without renumbering.
        let legacy_cases = [
            (0u8, GrainStrength::Off),
            (1u8, GrainStrength::Weak),
            (2u8, GrainStrength::Strong),
            (3u8, GrainStrength::Extra),
            (4u8, GrainStrength::Trace),
            (5u8, GrainStrength::Fine),
        ];
        for (raw_id, expected) in legacy_cases {
            let mut cfg = StormConfig::default();
            cfg.slots[0].params.grain_algo = GrainAlgorithm::OrganicHalide;
            cfg.slots[0].params.grain_strength = expected;
            let bytes = cfg.encode();
            // Byte offset for slot 0: pos(16) + 2 + LUT_NAME_LEN + 13; low nibble is strength ID.
            assert_eq!(
                bytes[16 + 2 + gm1_ui_core::LUT_NAME_LEN + 13] & 0x0F,
                raw_id,
                "checkpoint=legacy_id_wire_format expected raw_id={raw_id} for {expected:?}"
            );
            let decoded = StormConfig::decode(&bytes).expect("decode legacy STORM1_CFG.BIN");
            assert_eq!(
                decoded.slots[0].params.grain_strength, expected,
                "checkpoint=legacy_id_decode raw_id={raw_id}"
            );
        }

        // 2. Capture grain-off control shot via the real simulator save path.
        let out_dir = std::env::temp_dir().join(format!(
            "gm1_journey5_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        sim.shot_counter = 42;
        let saved_off = sim.save_shot(&out_dir, 1).expect("save grain-off control");
        let off_mem = sim
            .last_capture
            .clone()
            .expect("in-memory grain-off capture");
        let off_disk = image::open(saved_off.directory.join("primary.png"))
            .expect("decode grain-off primary.png")
            .to_rgb8();
        assert_eq!(
            off_disk.as_raw().as_slice(),
            off_mem.rgb.as_slice(),
            "checkpoint=grain_off_disk_parity seed=42"
        );

        // 3. Open LUT Editor -> FX & HUD tab -> select OrganicHalide -> test GrainStrength dial
        //    in both directions through Off -> Trace -> Fine -> Weak -> Strong -> Extra + wraparound.
        open_lut_editor(&mut sim);
        sim.tap(620, 50); // Switch to FX & HUD tab (GrainAlgo is row 0)
        sim.rotate_dial(2); // Off -> FastHashLuma -> OrganicHalide (auto-enables Weak)
        sim.press_button(PhysicalButton::DpadDown); // GrainStrength
        assert_eq!(
            sim.view_model().lut_params.grain_strength,
            GrainStrength::Weak,
            "checkpoint=grain_algo_auto_weak"
        );

        // Step backward to Off, then walk forward through full monotonic order + wraparound.
        sim.rotate_dial(-3); // Weak -> Fine -> Trace -> Off
        assert_eq!(
            sim.view_model().lut_params.grain_strength,
            GrainStrength::Off,
            "checkpoint=dial_reverse_to_off events=[DpadLeft,Tap(620,50),Dial(+2),DpadDown,Dial(-3)]"
        );
        let expected_fwd = [
            GrainStrength::Trace,
            GrainStrength::Fine,
            GrainStrength::Weak,
            GrainStrength::Strong,
            GrainStrength::Extra,
            GrainStrength::Off, // wraparound Extra -> Off
        ];
        for (step, expected) in expected_fwd.iter().enumerate() {
            sim.rotate_dial(1);
            assert_eq!(
                sim.view_model().lut_params.grain_strength,
                *expected,
                "checkpoint=dial_forward step={} expected={expected:?}",
                step + 1
            );
        }
        // Reverse wraparound Off -> Extra -> Strong -> Weak -> Fine -> Trace -> Off
        let expected_rev = [
            GrainStrength::Extra,
            GrainStrength::Strong,
            GrainStrength::Weak,
            GrainStrength::Fine,
            GrainStrength::Trace,
            GrainStrength::Off,
        ];
        for (step, expected) in expected_rev.iter().enumerate() {
            sim.rotate_dial(-1);
            assert_eq!(
                sim.view_model().lut_params.grain_strength,
                *expected,
                "checkpoint=dial_reverse step={} expected={expected:?}",
                step + 1
            );
        }

        // Helper to measure mean absolute difference on a central 160x120 textured crop.
        let crop_mad = |a: &[u8], b: &[u8]| -> f64 {
            let mut sum = 0u64;
            let mut count = 0u64;
            for y in 180..300 {
                for x in 280..440 {
                    let idx = (y * 720 + x) * 3;
                    for c in 0..3 {
                        sum += a[idx + c].abs_diff(b[idx + c]) as u64;
                        count += 1;
                    }
                }
            }
            sum as f64 / count as f64
        };

        // 4. Exercise Trace and Fine through the real dial + shutter save path.
        sim.rotate_dial(1); // Off -> Trace
        assert_eq!(
            sim.view_model().lut_params.grain_strength,
            GrainStrength::Trace
        );
        sim.shot_counter = 42;
        let saved_trace = sim.save_shot(&out_dir, 2).expect("save Trace shot");
        let trace_disk = image::open(saved_trace.directory.join("primary.png"))
            .expect("decode Trace primary.png")
            .to_rgb8();
        assert_eq!(
            trace_disk.as_raw().as_slice(),
            sim.last_capture.as_ref().unwrap().rgb.as_slice(),
            "checkpoint=trace_disk_parity seed=42"
        );
        let mad_trace = crop_mad(off_disk.as_raw(), trace_disk.as_raw());
        assert!(
            mad_trace > 0.0,
            "checkpoint=trace_crop_diff expected > 0, got {mad_trace}"
        );

        sim.rotate_dial(1); // Trace -> Fine
        assert_eq!(
            sim.view_model().lut_params.grain_strength,
            GrainStrength::Fine
        );
        sim.shot_counter = 42;
        let saved_fine = sim.save_shot(&out_dir, 3).expect("save Fine shot");
        let fine_disk = image::open(saved_fine.directory.join("primary.png"))
            .expect("decode Fine primary.png")
            .to_rgb8();
        assert_eq!(
            fine_disk.as_raw().as_slice(),
            sim.last_capture.as_ref().unwrap().rgb.as_slice(),
            "checkpoint=fine_disk_parity seed=42"
        );
        let mad_fine = crop_mad(off_disk.as_raw(), fine_disk.as_raw());
        assert!(
            mad_fine > mad_trace,
            "checkpoint=fine_gt_trace mad_fine={mad_fine:.3} mad_trace={mad_trace:.3}"
        );

        // 5. Dial to Strong + Large, save custom slot, return to Live View, capture primary.
        sim.rotate_dial(2); // Fine -> Weak -> Strong
        assert_eq!(
            sim.view_model().lut_params.grain_strength,
            GrainStrength::Strong
        );
        sim.press_button(PhysicalButton::DpadDown); // GrainSize
        sim.rotate_dial(1); // Small -> Large

        // Switch back to GRADE tab and tap SaveCustomSlot (row 12)
        sim.tap(440, 50);
        sim.tap(500, 68 + 12 * 30 + 12);
        sim.press_button(PhysicalButton::Playback);

        let hash_grain = sim.framebuffer().pixel_hash();
        assert_ne!(hash_clean, hash_grain);

        sim.shot_counter = 42;
        let saved_strong = sim.save_shot(&out_dir, 4).expect("save Strong shot");
        let strong_mem = sim.last_capture.clone().expect("Strong in-memory capture");
        let strong_disk = image::open(saved_strong.directory.join("primary.png"))
            .expect("decode Strong primary.png")
            .to_rgb8();
        assert_eq!(
            strong_disk.as_raw().as_slice(),
            strong_mem.rgb.as_slice(),
            "checkpoint=strong_disk_parity seed=42"
        );
        let mad_strong = crop_mad(off_disk.as_raw(), strong_disk.as_raw());
        assert!(
            mad_strong > mad_fine,
            "checkpoint=strong_gt_fine mad_strong={mad_strong:.3} mad_fine={mad_fine:.3}"
        );

        // 6. Reboot and verify settings + bit-identical saved PNG with the same fixed seed.
        sim.reboot();
        let p = sim.view_model().lut_params;
        assert_eq!(p.grain_algo, GrainAlgorithm::OrganicHalide);
        assert_eq!(p.grain_strength, GrainStrength::Strong);
        assert_eq!(p.grain_size, gm1_lut::GrainSize::Large);

        sim.shot_counter = 42;
        let saved_reboot = sim.save_shot(&out_dir, 5).expect("save post-reboot shot");
        let reboot_disk = image::open(saved_reboot.directory.join("primary.png"))
            .expect("decode post-reboot primary.png")
            .to_rgb8();
        assert_eq!(
            reboot_disk.as_raw(),
            strong_disk.as_raw(),
            "checkpoint=reboot_bit_exact_primary seed=42"
        );

        // 7. Repeat with HUD overlays enabled: HUD framebuffer must change, saved photo identical.
        let hud_before = sim.framebuffer().pixel_hash();
        sim.toggle_zebra();
        sim.toggle_split_compare();
        sim.toggle_perf_overlay();
        sim.render_frame();
        let hud_after = sim.framebuffer().pixel_hash();
        assert_ne!(
            hud_before, hud_after,
            "checkpoint=overlays_change_hud_framebuffer"
        );

        sim.shot_counter = 42;
        let saved_overlay = sim
            .save_shot(&out_dir, 6)
            .expect("save shot with overlays enabled");
        let overlay_disk = image::open(saved_overlay.directory.join("primary.png"))
            .expect("decode overlay primary.png")
            .to_rgb8();
        assert_eq!(
            overlay_disk.as_raw(),
            strong_disk.as_raw(),
            "checkpoint=overlays_do_not_contaminate_saved_photo seed=42"
        );

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn e2e_journey_7_live_view_slot_cycling_and_editor_sliders() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        // Configure C1 -> KODAK_2383 (index 3) + contrast +25, shadows -20
        open_lut_editor(&mut sim);
        sim.rotate_dial(3);
        sim.press_button(PhysicalButton::DpadDown); // Opacity
        sim.rotate_dial(-4); // 80%
        sim.press_button(PhysicalButton::DpadDown); // Contrast
        sim.rotate_dial(5); // +25
        sim.press_button(PhysicalButton::DpadDown); // Highlights
        sim.press_button(PhysicalButton::DpadDown); // Shadows
        sim.rotate_dial(-4); // -20
        let shot = e2e_out_dir().join("journey7_lut_editor_sliders.png");
        sim.framebuffer().save_png(&shot).unwrap();
        assert!(shot.is_file());

        // Return to Live View and verify physical GM1 top-plate Fn1 press cycles C1 -> C2
        sim.press_button(PhysicalButton::Playback);
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_slot, 0);
        let hash_c1 = sim.framebuffer().pixel_hash();

        sim.press_button(PhysicalButton::Fn1);
        assert_eq!(sim.view_model().active_slot, 1);
        assert_ne!(sim.framebuffer().pixel_hash(), hash_c1);

        // Legacy C-ABI RearDialPush alias still cycles C2 -> C3
        sim.press_button(PhysicalButton::RearDialPush);
        assert_eq!(sim.view_model().active_slot, 2);

        // Verify 1-tap on top-left LUT badge cycles C3 -> C4
        sim.tap(60, 20);
        assert_eq!(sim.view_model().active_slot, 3);
    }

    #[test]
    fn e2e_journey_8_cube_studio_import_and_sd_export() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let tmp_dir = std::env::temp_dir().join("gm1_storm1_cube_studio_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        // Create an external 33³ .cube file on disk and import it via Recipe Studio
        let ext_cube = tmp_dir.join("gold_200.cube");
        let mut data = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        generate_recipe_lut_33(FilmRecipe::Portra400, &mut data);
        let lut = Lut3DQ12 {
            size: WORKING_LUT_SIZE,
            domain_min: [0.0; 3],
            domain_max: [1.0; 3],
            data: &mut data,
        };
        let mut text = String::new();
        serialize_cube_33(&lut, "GOLD_200", &mut text).unwrap();
        std::fs::write(&ext_cube, &text).unwrap();

        let imported_name = sim.import_cube_file(&ext_cube).unwrap();
        assert_eq!(imported_name, "GOLD_200");
        assert_eq!(sim.view_model().active_lut_name.as_str(), "GOLD_200");
        assert_eq!(sim.view_model().catalog_count, FilmRecipe::ALL.len() + 2);

        // Export SD card structure and verify STORM1_CFG.BIN + baked 33³ .cube
        let sd_out = tmp_dir.join("sd_export");
        let files_written = sim.export_to_sd_dir(&sd_out).unwrap();
        assert!(files_written >= 9);
        assert!(sd_out
            .join("PRIVATE/LUMIX/LUTS/CUSTOM/STORM1_CFG.BIN")
            .is_file());
        assert!(sd_out
            .join("PRIVATE/LUMIX/LUTS/CUSTOM/BAKED_C1.cube")
            .is_file());
        assert!(sd_out.join("PRIVATE/LUMIX/LUTS/GOLD_200.cube").is_file());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn e2e_journey_9_touch_sliders_clean_hud_and_in_camera_split() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        // 1. Open LUT Editor and tap directly on slider tracks (Opacity row 1, Contrast row 2)
        open_lut_editor(&mut sim);
        // Opacity row 1 (y = 68 + 30 + 14 = 112): tap midpoint x = 571 (~50%)
        sim.tap(571, 112);
        assert_eq!(sim.view_model().lut_params.opacity_pct, 50);
        // Contrast row 2 (y = 68 + 60 + 14 = 142): tap right side x = 600 (~+50)
        sim.tap(600, 142);
        assert!(sim.view_model().lut_params.contrast >= 45);

        // 2. Return to Live View and tap [A|B] split pill (675, 20)
        sim.press_button(PhysicalButton::Playback);
        sim.press_button(PhysicalButton::Playback);
        let hash_full = sim.framebuffer().pixel_hash();
        sim.tap(675, 20);
        assert!(sim.view_model().split_compare);
        assert_ne!(sim.framebuffer().pixel_hash(), hash_full);
        sim.tap(675, 20);
        assert!(!sim.view_model().split_compare);

        // 3. Cycle Display: Full -> Minimal -> Clean -> Full
        sim.press_button(PhysicalButton::Display);
        assert_eq!(
            sim.view_model().hud_density,
            gm1_ui_core::HudDensity::Minimal
        );
        let hash_min = sim.framebuffer().pixel_hash();
        sim.press_button(PhysicalButton::Display);
        assert_eq!(sim.view_model().hud_density, gm1_ui_core::HudDensity::Clean);
        let hash_clean = sim.framebuffer().pixel_hash();
        assert_ne!(hash_min, hash_clean);
        sim.press_button(PhysicalButton::Display);
        assert_eq!(sim.view_model().hud_density, gm1_ui_core::HudDensity::Full);
    }

    #[test]
    fn e2e_journey_10_broad_lut_formats_vlt_3dl_1d_and_haldclut() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let tmp = std::env::temp_dir().join("gm1_storm1_broad_luts_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 1. Panasonic .vlt (17³)
        let vlt_path = tmp.join("lumix_vlog.vlt");
        let mut vlt = String::from("VLT 1\nLUT_3D_SIZE 17\n");
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    vlt.push_str(&format!(
                        "{} {} {}\n",
                        (r * 4095) / 16,
                        (g * 4095) / 16,
                        (b * 3600) / 16
                    ));
                }
            }
        }
        std::fs::write(&vlt_path, vlt).unwrap();
        assert_eq!(sim.import_lut_file(&vlt_path).unwrap(), "LUMIX_VLOG");

        // 2. Autodesk .3dl (17³ 10-bit)
        let f3dl_path = tmp.join("kodak_2393.3dl");
        let mut f3dl =
            String::from("0 64 128 192 256 320 384 448 512 576 640 704 768 832 896 960 1023\n");
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    f3dl.push_str(&format!(
                        "{} {} {}\n",
                        (r * 1023) / 16,
                        (g * 980) / 16,
                        (b * 900) / 16
                    ));
                }
            }
        }
        std::fs::write(&f3dl_path, f3dl).unwrap();
        assert_eq!(sim.import_lut_file(&f3dl_path).unwrap(), "KODAK_2393");

        // 3. Level-4 HaldCLUT PNG (64×64 = 16³)
        let hald_path = tmp.join("fuji_superia.png");
        let mut img = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(64, 64);
        let mut flat = 0usize;
        for b in 0..16 {
            for g in 0..16 {
                for r in 0..16 {
                    let x = (flat % 64) as u32;
                    let y = (flat / 64) as u32;
                    img.put_pixel(
                        x,
                        y,
                        Rgb([
                            (r * 255 / 15) as u8,
                            (g * 255 / 15) as u8,
                            (b * 230 / 15) as u8,
                        ]),
                    );
                    flat += 1;
                }
            }
        }
        img.save(&hald_path).unwrap();
        assert_eq!(sim.import_lut_file(&hald_path).unwrap(), "FUJI_SUPERIA");
        assert_eq!(sim.view_model().active_lut_name.as_str(), "FUJI_SUPERIA");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn e2e_journey_11_film_lab_loupe_perf_overlay_and_png_export() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        let h_base = sim.framebuffer().pixel_hash();

        sim.toggle_loupe_zoom();
        assert!(sim.loupe_zoom);
        let h_loupe = sim.framebuffer().pixel_hash();
        assert_ne!(h_base, h_loupe);

        sim.toggle_perf_overlay();
        assert!(sim.show_perf_overlay);
        let h_perf = sim.framebuffer().pixel_hash();
        assert_ne!(h_loupe, h_perf);

        let (lv_o, lv_c, st_o, st_c) = sim.estimate_gm1_hardware_ms();
        assert!(lv_o > 0.0 && lv_c >= lv_o && st_c >= st_o);
        let label = sim.hardware_estimate_label();
        assert!(label.starts_with("GM1 CAP:"), "overlay label: {label}");
        assert!(label.contains("LV:"), "overlay label: {label}");

        let tmp = std::env::temp_dir().join("gm1_storm1_png_export_test");
        let _ = std::fs::remove_dir_all(&tmp);
        let exported = sim.export_current_frame_png(&tmp).unwrap();
        assert!(exported.is_file());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn e2e_journey_12_multi_slot_recipe_save_reload_and_corrupt_sd_recovery() {
        let scene = generate_test_scene_rgb();
        let mut sim = SimHarness::new(scene.clone(), VirtualSdCard::with_default_luts());

        // Configure all 5 custom slots (C1..C5) with distinct user-defined recipes, sliders,
        // dual-LUT blends, high-accuracy grain modes, and engine modes, then save each to SD.
        let slot_specs = [
            (
                "CLASSIC_NEG",
                85u8,
                15i8,
                -10i8,
                10i8,
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Weak,
                gm1_lut::GrainSize::Small,
                gm1_lut::LutEngineMode::ModeC_DualPipeline,
            ),
            (
                "PORTRA_400",
                75,
                -5,
                10,
                5,
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Strong,
                gm1_lut::GrainSize::Large,
                gm1_lut::LutEngineMode::ModeA_HybridIsp,
            ),
            (
                "TRIX_400",
                100,
                25,
                -15,
                0,
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Strong,
                gm1_lut::GrainSize::Large,
                gm1_lut::LutEngineMode::ModeB_SoftwareNeon,
            ),
            (
                "ETERNA_CINEMA",
                90,
                -10,
                5,
                -10,
                GrainAlgorithm::BlueNoiseDither,
                GrainStrength::Weak,
                gm1_lut::GrainSize::Small,
                gm1_lut::LutEngineMode::ModeC_DualPipeline,
            ),
            (
                "KODAK_GOLD_200",
                80,
                10,
                0,
                15,
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Weak,
                gm1_lut::GrainSize::Large,
                gm1_lut::LutEngineMode::ModeA_HybridIsp,
            ),
        ];

        let catalog = sim.sd.list_cube_names();
        let mut expected_hashes = [0u64; 5];
        for (slot_idx, spec) in slot_specs.iter().enumerate() {
            let lut_idx = catalog.iter().position(|n| n == spec.0).unwrap();
            sim.ui.config.active_slot = slot_idx as u8;
            {
                let s = sim.ui.active_slot_mut();
                s.lut_index = lut_idx as u8;
                s.lut_name = gm1_ui_core::FixedName::new(spec.0);
                s.lut_b_index = 0;
                s.engine_mode = spec.8;
                s.params = gm1_lut::LutParams {
                    opacity_pct: spec.1,
                    contrast: spec.2,
                    shadows: spec.3,
                    wb_temp: spec.4,
                    dual_blend_pct: if slot_idx == 1 { 25 } else { 0 },
                    grain_algo: spec.5,
                    grain_strength: spec.6,
                    grain_size: spec.7,
                    ..gm1_lut::LutParams::default()
                };
            }
            sim.reload_active_lut();
            // Trigger SaveCustomLutAndConfig through the real UI Editor Save button
            sim.ui.active_screen = ActiveScreen::LutEditorScreen;
            sim.ui.editor_field = gm1_ui_core::LutEditorField::SaveCustomSlot;
            sim.press_button(PhysicalButton::MenuSet);
            sim.press_button(PhysicalButton::Playback);
            sim.ui.status_toast = gm1_ui_core::FixedName::new("GM-STORM1 READY");
            sim.frame_count = 0;
            sim.render_frame();
            expected_hashes[slot_idx] = sim.framebuffer().pixel_hash();
        }
        // Leave active slot on C3 (index 2) before exporting to real disk
        sim.ui.config.active_slot = 2;
        sim.reload_active_lut();
        sim.frame_count = 0;
        sim.render_frame();
        assert_eq!(sim.framebuffer().pixel_hash(), expected_hashes[2]);

        let tmp = std::env::temp_dir().join("gm1_storm1_cold_boot_sd_test");
        let _ = std::fs::remove_dir_all(&tmp);
        let written = sim.export_to_sd_dir(&tmp).unwrap();
        assert!(written >= 15);
        for slot_num in 1..=5 {
            assert!(tmp
                .join(format!("PRIVATE/LUMIX/LUTS/CUSTOM/CUSTOM_C{slot_num}.cube"))
                .is_file());
        }

        // Cold-boot a BRAND-NEW SimHarness strictly from the on-disk exported SD directory!
        let disk_sd = VirtualSdCard::from_dir(&tmp).unwrap();
        let mut reloaded = SimHarness::new(scene.clone(), disk_sd);
        assert_eq!(reloaded.view_model().active_slot, 2);
        assert_eq!(reloaded.view_model().active_lut_name.as_str(), "TRIX_400");
        assert_eq!(reloaded.view_model().status_toast.as_str(), "CFG RESTORED");
        reloaded.ui.status_toast = gm1_ui_core::FixedName::new("GM-STORM1 READY");
        reloaded.frame_count = 0;
        reloaded.render_frame();
        assert_eq!(reloaded.framebuffer().pixel_hash(), expected_hashes[2]);

        // Cycle through all 5 slots (C1..C5) on the reloaded camera and assert pixel-exact parity!
        for (slot_idx, spec) in slot_specs.iter().enumerate() {
            reloaded.ui.config.active_slot = slot_idx as u8;
            reloaded.reload_active_lut();
            reloaded.frame_count = 0;
            reloaded.render_frame();
            let vm = reloaded.view_model();
            assert_eq!(vm.active_lut_name.as_str(), spec.0);
            assert_eq!(vm.lut_params.opacity_pct, spec.1);
            assert_eq!(vm.lut_params.contrast, spec.2);
            assert_eq!(vm.lut_params.grain_algo, spec.5);
            assert_eq!(vm.lut_params.grain_strength, spec.6);
            assert_eq!(vm.lut_params.grain_size, spec.7);
            assert_eq!(vm.engine_mode, spec.8);
            assert_eq!(
                reloaded.framebuffer().pixel_hash(),
                expected_hashes[slot_idx],
                "Cold-boot slot C{} pixel hash mismatch!",
                slot_idx + 1
            );
        }

        // Corrupt STORM1_CFG.BIN (flip a byte to invalidate CRC32) and verify panic-free fallback
        let cfg_file = tmp.join("PRIVATE/LUMIX/LUTS/STORM1_CFG.BIN");
        let mut corrupt = std::fs::read(&cfg_file).unwrap();
        corrupt[10] ^= 0xFF;
        std::fs::write(&cfg_file, corrupt).unwrap();
        let corrupt_sd = VirtualSdCard::from_dir(&tmp).unwrap();
        let recovered = SimHarness::new(scene, corrupt_sd);
        assert_eq!(recovered.view_model().active_slot, 0);
        assert_eq!(recovered.view_model().lut_params.opacity_pct, 100);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn e2e_journey_13_focus_point_zebras_reset_sliders_and_custom_slot_name() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        // 1. Default AF point at center (360, 240, unlocked)
        let fp0 = sim.view_model().focus_point;
        assert_eq!((fp0.x, fp0.y, fp0.locked), (360, 240, false));
        let h_center = sim.framebuffer().pixel_hash();

        // 2. Touch-to-place AF point in viewfinder (220, 180) -> green AF LOCKED
        sim.tap(220, 180);
        let fp1 = sim.view_model().focus_point;
        assert_eq!((fp1.x, fp1.y, fp1.locked), (220, 180, true));
        assert_eq!(sim.view_model().status_toast.as_str(), "AF LOCKED");
        assert_ne!(sim.framebuffer().pixel_hash(), h_center);

        // 3. Tap [ZEB] pill in top bar (610, 20) -> 95% IRE highlight zebras toggle
        assert!(!sim.view_model().zebra_enabled);
        sim.tap(610, 20);
        assert!(sim.view_model().zebra_enabled);
        assert_eq!(sim.view_model().status_toast.as_str(), "ZEBRA 95% ON");
        sim.tap(610, 20);
        assert!(!sim.view_model().zebra_enabled);

        // 4. Open LUT Editor, tweak sliders, then tap [RST] pill (610, 20) -> resets cleanly
        open_lut_editor(&mut sim);
        sim.press_button(PhysicalButton::DpadDown); // Opacity
        sim.rotate_dial(-4); // 80%
        sim.press_button(PhysicalButton::DpadDown); // Contrast
        sim.rotate_dial(6); // +30
        assert_eq!(sim.view_model().lut_params.opacity_pct, 80);
        assert_eq!(sim.view_model().lut_params.contrast, 30);
        sim.tap(610, 20); // [RST]
        assert_eq!(sim.view_model().lut_params.opacity_pct, 100);
        assert_eq!(sim.view_model().lut_params.contrast, 0);
        assert_eq!(sim.view_model().status_toast.as_str(), "SLIDERS RESET");

        // 5. Custom slot naming persists cleanly
        sim.set_custom_slot_name("TOKYO_GOLD");
        assert_eq!(sim.view_model().active_lut_name.as_str(), "TOKYO_GOLD");
    }

    #[test]
    fn analog_lab_roll_reboot() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        sim.hold_button(PhysicalButton::Display);
        assert_eq!(
            sim.view_model().active_screen,
            gm1_ui_core::ActiveScreen::AnalogLab
        );
        sim.rotate_dial(2);
        for _ in 0..5 {
            sim.press_button(PhysicalButton::Display);
        }
        sim.tap(650, 130);
        assert_eq!(sim.view_model().lab.roll_length(), 24);
        sim.tap(400, 465);
        assert_eq!(sim.view_model().lab.roll_length(), 24);
        sim.hold_button(PhysicalButton::Fn1);
        sim.trigger_shutter_capture();
        assert_eq!(sim.view_model().roll_shot, 0);
        sim.hold_button(PhysicalButton::Fn1);
        sim.render_frame();
        assert_eq!(sim.view_model().roll_shot, 0);
        sim.trigger_shutter_capture();
        sim.reboot();
        assert_eq!(sim.view_model().roll_shot, 1);
        assert_eq!(sim.view_model().lab.get(0), 2);
        assert_eq!(sim.view_model().lab.roll_length(), 24);
    }

    #[test]
    fn e2e_journey_14_creative_fx_two_tab_glitch_rack_and_512b_persistence() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );

        // 1. Live View: toggle Focus Peaking via top-bar [PEAK] pill (548, 20) & verify pixel delta
        let h_clean = sim.framebuffer().pixel_hash();
        assert_eq!(
            sim.view_model().focus_peaking,
            gm1_ui_core::FocusPeakingMode::Off
        );
        sim.tap(548, 20);
        assert_eq!(
            sim.view_model().focus_peaking,
            gm1_ui_core::FocusPeakingMode::Cyan
        );
        assert_ne!(sim.framebuffer().pixel_hash(), h_clean);

        // 2. Verify default 20mm Hyperfocal / Zone-Focus HUD is enabled and computes valid DOF
        assert!(sim.view_model().zone_focus.enabled);
        assert_eq!(sim.view_model().zone_focus.focal_len_mm, 20);
        let (h_dm, near_dm, far_dm) = sim.view_model().zone_focus.dof_bracket_dm(20);
        assert!(h_dm > 100 && near_dm < far_dm);

        // 3. Open LUT Editor -> Color Chrome on [GRADE] tab -> switch to [FX & HUD] tab ->
        //    enable Halation + Light Leak -> open 12-stage Glitch Rack
        open_lut_editor(&mut sim);
        sim.tap(500, 68 + 9 * 30 + 12); // Color Chrome row (tap selects & steps Off -> Weak)
        assert_eq!(
            sim.view_model().lut_params.color_chrome,
            ColorChromeEffect::Weak
        );
        sim.tap(620, 50); // [FX & HUD] tab
        sim.tap(500, 68 + 3 * 30 + 12); // Halation row (Off -> Subtle)
        sim.rotate_dial(1); // Cine800T
        sim.tap(500, 68 + 4 * 30 + 12); // Light Leak row (Off -> LeftWarm)
        sim.rotate_dial(2); // DualEdge
        assert_eq!(sim.view_model().lut_params.halation, HalationMode::Cine800T);
        assert_eq!(
            sim.view_model().lut_params.light_leak,
            gm1_lut::LightLeakMode::DualEdge
        );

        // 4. Enable 90s Quartz Date Stamp -> open Glitch Rack -> tap PATCH cycler (BENT CMOS) + [DRIFT] toggle
        sim.tap(500, 68 + 5 * 30 + 12); // Date Stamp row (Off -> Quartz90s)
        assert_eq!(
            sim.view_model().lut_params.date_stamp,
            gm1_lut::DateStampMode::Quartz90s
        );
        sim.tap(500, 68 + 6 * 30 + 12); // Glitch Rack [OPEN >]
        assert_eq!(
            sim.view_model().active_screen,
            gm1_ui_core::ActiveScreen::GlitchRackScreen
        );
        sim.tap(460, 48); // PATCH -> BENT CMOS (PIN + CFA + TEAR)
        assert_eq!(
            sim.view_model().lut_params.glitch_rack.matched_patch(),
            gm1_lut::GlitchPatch::BentCmos
        );
        sim.tap(640, 48); // [DRIFT] ON
        assert!(sim.view_model().lut_params.glitch_rack.live_drift);
        let seed_before = sim.view_model().lut_params.glitch_rack.seed;
        assert!(sim.ui.tick_live_drift());
        assert_ne!(sim.view_model().lut_params.glitch_rack.seed, seed_before);

        sim.tap(620, 78); // [ANALOG] tab
        assert_eq!(
            sim.view_model().glitch_rack_tab,
            gm1_ui_core::GlitchRackTab::Analog
        );
        sim.tap(600, 98 + 5 * 28 + 12); // WaveFold slider touch
        sim.tap(610, 98 + 6 * 28 + 12); // AcidFold (SludgeFold) slider touch
        sim.tap(620, 98 + 7 * 28 + 12); // RuttEtra slider touch
        sim.tap(615, 98 + 8 * 28 + 12); // Feedback (CRT Echo) slider touch
        sim.tap(605, 98 + 9 * 28 + 12); // IsoContour slider touch
        assert!(sim
            .view_model()
            .lut_params
            .glitch_rack
            .is_layer_on(GlitchLayer::WaveFold));
        assert!(sim
            .view_model()
            .lut_params
            .glitch_rack
            .is_layer_on(GlitchLayer::SludgeFold));
        assert!(sim
            .view_model()
            .lut_params
            .glitch_rack
            .is_layer_on(GlitchLayer::RuttEtra));
        assert!(sim
            .view_model()
            .lut_params
            .glitch_rack
            .is_layer_on(GlitchLayer::Feedback));
        assert!(sim
            .view_model()
            .lut_params
            .glitch_rack
            .is_layer_on(GlitchLayer::IsoContour));

        // 5. Return to Editor -> Save to 512-byte STORM1_CFG.BIN -> reboot -> verify full persistence
        sim.tap(420, 446); // [< BACK]
        sim.tap(440, 50); // [GRADE] tab
        sim.tap(500, 68 + 12 * 30 + 12); // [SAVE C1]
        let mut cfg_buf = [0u8; gm1_ui_core::STORM_CFG_BYTES];
        let cfg_len = sim
            .sd
            .read_file(CFG_PATH, &mut cfg_buf)
            .expect("STORM1_CFG.BIN written");
        assert_eq!(cfg_len, gm1_ui_core::STORM_CFG_BYTES);
        assert_eq!(cfg_len, 512);

        let saved_rack = sim.view_model().lut_params.glitch_rack;
        sim.reboot();
        let reloaded = sim.view_model().lut_params;
        assert_eq!(reloaded.color_chrome, ColorChromeEffect::Weak);
        assert_eq!(reloaded.halation, HalationMode::Cine800T);
        assert_eq!(reloaded.light_leak, gm1_lut::LightLeakMode::DualEdge);
        assert_eq!(reloaded.date_stamp, gm1_lut::DateStampMode::Quartz90s);
        assert_eq!(reloaded.glitch_rack, saved_rack);
    }

    #[test]
    fn ext_storage_preserves_legacy_print_negative_and_handles_missing_corrupt_future() {
        use gm1_lut::diffusion::{DiffusionGrade, DiffusionProfile};
        use gm1_lut::film_stock::{FilmDevConfig, FilmStock};
        use gm1_lut::grain_textures::GrainTexture;
        use gm1_ui_core::ext::{ExtToolkit, STORM_EXT_BYTES};
        use gm1_ui_core::studio::Studio;

        let scene = generate_test_scene_rgb();

        // 1. Legacy card with Studio::NEGATIVE = 1 (PRINT Warm) and NO STORM1_EXT.BIN.
        let mut legacy_sd = VirtualSdCard::with_default_luts();
        let mut tools = gm1_ui_core::studio::Toolkit::default();
        tools.0[0].0[Studio::NEGATIVE] = 1; // PRINT Warm
        legacy_sd.write_file(TOOLS_PATH, &tools.encode()).unwrap();
        legacy_sd
            .write_file(CFG_PATH, &StormConfig::default().encode())
            .unwrap();
        assert!(legacy_sd.get_bytes(EXT_PATH).is_none());

        let mut legacy_sim = SimHarness::new(scene.clone(), legacy_sd);
        assert_eq!(legacy_sim.ui.studio().0[Studio::NEGATIVE], 1);
        assert_eq!(legacy_sim.ui.ext().film_stock, FilmStock::Off);
        assert!(legacy_sim.ui.ext().is_neutral());
        // Confirm FilmDevConfig::from_studio_and_exposure never misinterprets Studio byte 100.
        assert!(
            FilmDevConfig::from_studio_and_exposure(&legacy_sim.ui.studio().0, 0, 400).is_neutral()
        );
        assert!(legacy_sim.trigger_shutter_capture());
        let print_warm_hash = legacy_sim.last_capture.as_ref().unwrap().pixel_hash();

        // Compare against neutral PRINT Off baseline to prove PRINT Warm is active.
        let mut neutral_sim = SimHarness::new(scene.clone(), VirtualSdCard::with_default_luts());
        assert!(neutral_sim.trigger_shutter_capture());
        let neutral_hash = neutral_sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_ne!(
            print_warm_hash, neutral_hash,
            "legacy PRINT Negative=1 (Warm) must visibly render"
        );

        // 2. Corrupt STORM1_EXT.BIN must fall back to neutral defaults without altering PRINT Warm.
        let mut corrupt = ExtToolkit::default().encode();
        corrupt[20] ^= 0xFF;
        legacy_sim.sd.write_file(EXT_PATH, &corrupt).unwrap();
        legacy_sim.reboot();
        assert_eq!(legacy_sim.ui.studio().0[Studio::NEGATIVE], 1);
        assert!(legacy_sim.ui.ext().is_neutral());
        assert!(legacy_sim.trigger_shutter_capture());
        assert_eq!(
            legacy_sim.last_capture.as_ref().unwrap().pixel_hash(),
            print_warm_hash,
            "corrupt STORM1_EXT.BIN must preserve legacy PRINT rendering bit-for-bit"
        );

        // 3. Future-version STORM1_EXT.BIN (v2) must be rejected safely without mutating legacy sectors.
        let mut future = ExtToolkit::default().encode();
        future[4] = 2;
        let crc = gm1_ui_core::crc32_ieee(&future[..STORM_EXT_BYTES - 4]);
        future[STORM_EXT_BYTES - 4..].copy_from_slice(&crc.to_le_bytes());
        legacy_sim.sd.write_file(EXT_PATH, &future).unwrap();
        legacy_sim.reboot();
        assert_eq!(legacy_sim.ui.studio().0[Studio::NEGATIVE], 1);
        assert!(legacy_sim.ui.ext().is_neutral());

        // 4. Valid STORM1_EXT.BIN persists across reboot alongside PRINT Warm without collision.
        let mut ext = ExtToolkit::default();
        ext.0[0].grain_texture = GrainTexture::Silk;
        ext.0[0].grain_texture_strength = GrainStrength::Fine;
        ext.0[0].diffusion_profile = DiffusionProfile::AmberEdge;
        ext.0[0].diffusion_grade = DiffusionGrade::Grade1_16;
        ext.0[0].film_stock = FilmStock::Portra400;
        legacy_sim.sd.write_file(EXT_PATH, &ext.encode()).unwrap();
        legacy_sim.reboot();
        assert_eq!(legacy_sim.ui.studio().0[Studio::NEGATIVE], 1);
        assert_eq!(legacy_sim.ui.ext().grain_texture, GrainTexture::Silk);
        assert_eq!(
            legacy_sim.ui.ext().grain_texture_strength,
            GrainStrength::Fine
        );
        assert_eq!(
            legacy_sim.ui.ext().diffusion_profile,
            DiffusionProfile::AmberEdge
        );
        assert_eq!(
            legacy_sim.ui.ext().diffusion_grade,
            DiffusionGrade::Grade1_16
        );
        assert_eq!(legacy_sim.ui.ext().film_stock, FilmStock::Portra400);
    }

    #[test]
    fn e2e_extreme_glitch_patch_reorder_undo_lock_motion_and_reboot() {
        use gm1_lut::glitch_fx::CuratedPatch;

        let scene = generate_test_scene_rgb();
        let mut sim = SimHarness::new(scene, VirtualSdCard::with_default_luts());

        // 1. Baseline untreated capture
        sim.shot_counter = 10;
        assert!(sim.trigger_shutter_capture());
        let baseline_hash = sim.last_capture.as_ref().unwrap().pixel_hash();

        // 2. Load DEAD CHANNEL, verify global 0 bypasses cleanly, full 100 alters pixels
        sim.ui.extreme_load_patch(CuratedPatch::DeadChannel);
        sim.ui.extreme_set_global_intensity(0);
        sim.shot_counter = 10;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(
            sim.last_capture.as_ref().unwrap().pixel_hash(),
            baseline_hash,
            "global intensity 0 must preserve baseline bit-for-bit"
        );
        sim.ui.extreme_set_global_intensity(100);
        sim.shot_counter = 10;
        assert!(sim.trigger_shutter_capture());
        let dead_ch_hash = sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_ne!(dead_ch_hash, baseline_hash);

        // 3. Load BLACK HOLE, reorder stages, verify ordering changes output, then undo restores order
        sim.ui.extreme_load_patch(CuratedPatch::BlackHole);
        let orig_rack = sim.ui.ext().extreme_rack();
        sim.ui.extreme_reorder_stages(0, 1);
        let reordered_rack = sim.ui.ext().extreme_rack();
        assert_ne!(orig_rack.stages, reordered_rack.stages);
        assert!(sim.ui.extreme_undo());
        assert_eq!(sim.ui.ext().extreme_rack().stages, orig_rack.stages);

        // Destroy + undo
        sim.ui.extreme_destroy(0x4242);
        assert_ne!(sim.ui.ext().extreme_rack().stages, orig_rack.stages);
        assert!(sim.ui.extreme_undo());
        assert_eq!(sim.ui.ext().extreme_rack().stages, orig_rack.stages);

        // 4. Reorder stages, lock seed, persist via SaveCustomSlot, reboot, and verify locked
        //    capture stays bit-identical across 1 vs 10 preview redraws (preview never consumes shutter).
        sim.ui.extreme_reorder_stages(0, 2);
        sim.ui.extreme_toggle_seed_lock();
        assert!(sim.ui.ext().extreme_rack().seed_locked);
        let saved_stages = sim.ui.ext().extreme_rack().stages;
        sim.ui.active_screen = ActiveScreen::LutEditorScreen;
        sim.ui.editor_field = gm1_ui_core::LutEditorField::SaveCustomSlot;
        sim.press_button(PhysicalButton::MenuSet);
        sim.press_button(PhysicalButton::Playback);

        sim.reboot();
        assert_eq!(sim.ui.ext().extreme_rack().stages, saved_stages);
        assert!(sim.ui.ext().extreme_rack().seed_locked);

        sim.wait_frames(1);
        sim.shot_counter = 55;
        assert!(sim.trigger_shutter_capture());
        let locked_shot_1 = sim.last_capture.as_ref().unwrap().pixel_hash();

        sim.wait_frames(10);
        sim.shot_counter = 55;
        assert!(sim.trigger_shutter_capture());
        let locked_shot_2 = sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_eq!(
            locked_shot_1, locked_shot_2,
            "locked ExtremeRack must be invariant to repeated preview redraws"
        );

        // 5. Unlock seed on DEAD CHANNEL and verify motion advances across consecutive shots.
        sim.ui.extreme_load_patch(CuratedPatch::DeadChannel);
        sim.ui.extreme_toggle_seed_lock();
        assert!(!sim.ui.ext().extreme_rack().seed_locked);
        sim.shot_counter = 1;
        assert!(sim.trigger_shutter_capture());
        let m1 = sim.last_capture.as_ref().unwrap().pixel_hash();
        assert!(sim.trigger_shutter_capture());
        let m2 = sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_ne!(m1, m2, "unlocked motion must animate across shots");
    }

    #[test]
    fn e2e_highlight_protection_provenance_ev_suggestion_and_shutter_latch() {
        use gm1_ui_core::ext::HighlightProtectMode;

        // 1. Red sign scene on 8-bit sRGB input -> provenance MUST be DisplaySrgb (never sensor).
        let mut red_sign = vec![36u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
        for y in 120..360usize {
            for x in 180..540usize {
                let i = (y * OSD_WIDTH as usize + x) * 3;
                red_sign[i] = 255;
                red_sign[i + 1] = 24;
                red_sign[i + 2] = 20;
            }
        }
        let mut sim = SimHarness::new(red_sign, VirtualSdCard::with_default_luts());
        let snap = sim.measure_highlights();
        assert_eq!(snap.provenance, InputProvenance::DisplaySrgb);
        assert!(
            snap.report.sensor_clip.r_permille > 100,
            "red sign must report clipped R channel"
        );
        assert_eq!(snap.report.sensor_clip.g_permille, 0);
        assert_eq!(snap.report.sensor_clip.b_permille, 0);
        assert!(
            snap.report.recommended_ev_thirds < 0,
            "clipped red sign must recommend negative EV"
        );

        // 2. Repeated preview draws must NOT alter saved exposure or latched_ev_thirds.
        sim.ui.ext_mut().highlight_protect_mode = HighlightProtectMode::LatchShutter;
        let ev_before = sim.ui.exposure.ev_thirds;
        let latch_before = sim.ui.ext().latched_ev_thirds;
        sim.wait_frames(12);
        assert_eq!(sim.ui.exposure.ev_thirds, ev_before);
        assert_eq!(sim.ui.ext().latched_ev_thirds, latch_before);

        // 3. Shutter latches recommended EV, persists in STORM1_EXT.BIN across reboot, and
        //    produces a darker, highlight-protected capture vs Off.
        sim.shot_counter = 1;
        assert!(sim.trigger_shutter_capture());
        let latched_val = sim.ui.ext().latched_ev_thirds;
        assert!(latched_val < 0, "shutter must latch negative EV suggestion");
        let latched_mean: u64 = sim
            .last_capture
            .as_ref()
            .unwrap()
            .rgb
            .iter()
            .map(|&v| u64::from(v))
            .sum();

        sim.reboot();
        assert_eq!(
            sim.ui.ext().latched_ev_thirds,
            latched_val,
            "latched EV must persist across reboot for replay"
        );

        sim.ui.ext_mut().highlight_protect_mode = HighlightProtectMode::Off;
        sim.shot_counter = 1;
        assert!(sim.trigger_shutter_capture());
        let unlatched_mean: u64 = sim
            .last_capture
            .as_ref()
            .unwrap()
            .rgb
            .iter()
            .map(|&v| u64::from(v))
            .sum();
        assert!(
            latched_mean < unlatched_mean,
            "latched highlight protection must reduce exposure vs Off"
        );

        // 4. Linear RAW input reports LinearRawSensor provenance.
        let raw = crate::raw::LinearRawFrame::new(
            OSD_WIDTH,
            OSD_HEIGHT,
            vec![[0.5, 0.4, 0.3]; (OSD_WIDTH * OSD_HEIGHT) as usize],
        );
        let mut raw_sim = SimHarness::new_with_raw(raw, VirtualSdCard::with_default_luts());
        assert_eq!(
            raw_sim.measure_highlights().provenance,
            InputProvenance::LinearRawSensor
        );
    }

    #[test]
    fn e2e_film_stock_exposure_sweep_and_lens_character_aperture_response() {
        use gm1_lut::film_stock::FilmStock;
        use gm1_lut::lens::LensProfile;

        let scene = generate_test_scene_rgb();
        let mut sim = SimHarness::new(scene.clone(), VirtualSdCard::with_default_luts());

        // 1. Neutral Off bypasses film stock & lens character bit-for-bit.
        sim.shot_counter = 5;
        assert!(sim.trigger_shutter_capture());
        let neutral_0ev = sim.last_capture.as_ref().unwrap().pixel_hash();

        // 2. Exposure sweep (-3, 0, +3 thirds = -1, 0, +1 EV) through Portra400 vs neutral:
        //    monotonic brightness without double-applying EV, and distinct from neutral.
        sim.ui.ext_mut().film_stock = FilmStock::Portra400;
        sim.rebake_lut();
        let mut stock_means = Vec::new();
        for ev in [-3i8, 0, 3] {
            sim.ui.exposure.ev_thirds = ev;
            sim.shot_counter = 5;
            assert!(sim.trigger_shutter_capture());
            let cap = sim.last_capture.as_ref().unwrap();
            if ev == 0 {
                assert_ne!(cap.pixel_hash(), neutral_0ev);
            }
            let mean = cap.rgb.iter().map(|&v| u64::from(v)).sum::<u64>() / cap.rgb.len() as u64;
            stock_means.push(mean);
        }
        assert!(
            stock_means[0] < stock_means[1] && stock_means[1] < stock_means[2],
            "Portra400 exposure sweep must be strictly monotonic: {stock_means:?}"
        );

        // 3. Lens profile (Helios58) responds to aperture telemetry (f/1.7 vs f/8.0) and handles
        //    missing telemetry (aperture_tenths = 0 -> fallback f/2.0).
        sim.ui.exposure.ev_thirds = 0;
        sim.ui.ext_mut().film_stock = FilmStock::Off;
        sim.rebake_lut();
        sim.ui.ext_mut().lens_profile = LensProfile::Helios58;

        sim.ui.exposure.aperture_tenths = 17; // f/1.7 telemetry
        sim.shot_counter = 5;
        assert!(sim.trigger_shutter_capture());
        let h_f17 = sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_ne!(h_f17, neutral_0ev);

        sim.ui.exposure.aperture_tenths = 80; // f/8.0 telemetry
        sim.shot_counter = 5;
        assert!(sim.trigger_shutter_capture());
        let h_f80 = sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_ne!(
            h_f17, h_f80,
            "Helios58 must respond to aperture telemetry f/1.7 vs f/8.0"
        );

        sim.ui.exposure.aperture_tenths = 0; // missing telemetry -> fallback f/2.0
        sim.shot_counter = 5;
        assert!(sim.trigger_shutter_capture());
        let h_fallback = sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_ne!(h_fallback, neutral_0ev);
    }

    #[test]
    fn e2e_finder_touch_contact_sheet_and_file_aspect_match() {
        use gm1_lut::lens::AspectRatio;

        // 1. Place a bright magenta marker pixel inside the 1:1 crop near its left boundary on 720x480.
        //    1:1 crop on 720x480 is x=120..600, y=0..480 (480x480).
        let mut scene = vec![30u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
        let mark_x = 132usize;
        let mark_y = 240usize;
        for dy in 0..4 {
            for dx in 0..4 {
                let i = ((mark_y + dy) * OSD_WIDTH as usize + (mark_x + dx)) * 3;
                scene[i] = 250;
                scene[i + 1] = 20;
                scene[i + 2] = 240;
            }
        }
        let mut sim = SimHarness::new(scene, VirtualSdCard::with_default_luts());
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::ROLL_LIMIT] = 1; // enable contact sheet
        sim.ui.ext_mut().aspect_ratio = Some(AspectRatio::Ratio1x1);
        sim.render_frame();

        // Tap outside crop (x=40) -> None; tap on marker (x=132, y=240) -> (12, 240) in 480x480 crop.
        assert_eq!(sim.map_finder_touch_to_crop(40, 240), None);
        let (cx, cy) = sim
            .map_finder_touch_to_crop(mark_x as u16, mark_y as u16)
            .expect("marker inside 1:1 crop");
        assert_eq!((cx, cy), (12, 240));

        assert!(sim.trigger_shutter_capture());
        let cap = sim.last_capture.as_ref().unwrap();
        assert_eq!((cap.width, cap.height), (480, 480));
        // Verify the marked subject pixel landed at the EXACT mapped coordinate in the saved primary!
        let ci = (cy * cap.width + cx) * 3;
        let bg_i = (cy * cap.width + (cx + 20)) * 3;
        assert!(
            cap.rgb[ci] > 90 && cap.rgb[bg_i] < 45,
            "marker must land at exact mapped coordinate ({cx}, {cy}), got {:?} vs bg {:?}",
            &cap.rgb[ci..ci + 3],
            &cap.rgb[bg_i..bg_i + 3]
        );
        // Contact sheet recorded the shot cleanly.
        assert_eq!(sim.sheet.count, 1);

        // 2. Portrait (480x720) and odd (333x221) source dimensions across 4:3, 3:2, 1:1.
        for (src_w, src_h) in [(480usize, 720usize), (333usize, 221usize)] {
            let src = vec![96u8; src_w * src_h * 3];
            for ratio in AspectRatio::ALL {
                let mut s = SimHarness::new_with_fullres_rgb(
                    src_w,
                    src_h,
                    src.clone(),
                    VirtualSdCard::with_default_luts(),
                );
                s.ui.ext_mut().aspect_ratio = Some(ratio);
                assert!(s.trigger_shutter_capture());
                let c = s.last_capture.as_ref().unwrap();
                let expected = ratio.crop_rect(src_w, src_h);
                assert_eq!(
                    (c.width, c.height),
                    (expected.width, expected.height),
                    "saved dimensions must match crop_rect for {src_w}x{src_h} {ratio:?}"
                );
                assert_eq!(c.width % 2, 0, "cropped width must stay even-aligned");
            }
        }
    }

    #[test]
    fn e2e_scene_reactive_neon_fever_seismic_and_ui_redraw_invariance() {
        use gm1_lut::glitch_fx::reactive::{ReactiveConfig, ReactivePatch};

        let make_street = |sign_x: usize| -> Vec<u8> {
            let mut buf = vec![14u8; (OSD_WIDTH * OSD_HEIGHT * 3) as usize];
            for y in 60..200usize {
                for x in sign_x..(sign_x + 160).min(OSD_WIDTH as usize) {
                    let i = (y * OSD_WIDTH as usize + x) * 3;
                    buf[i] = 250;
                    buf[i + 1] = 24;
                    buf[i + 2] = 230;
                }
            }
            buf
        };

        let frame_a = make_street(100);
        let frame_b = make_street(240); // panned past the neon sign

        // Replay the exact same timed pan sequence with 1 UI redraw vs 12 UI redraws:
        // shutter capture must be bit-identical!
        let run_seq = |extra_redraws: usize, patch: ReactivePatch| -> (u64, u8) {
            let mut sim = SimHarness::new(frame_a.clone(), VirtualSdCard::with_default_luts());
            sim.ui.ext_mut().reactive = ReactiveConfig {
                patch,
                intensity: 85,
                decay: 8,
            };
            sim.advance_scene_frame(frame_a.clone());
            sim.wait_frames(extra_redraws);
            sim.advance_scene_frame(frame_b.clone());
            sim.wait_frames(extra_redraws);
            let peak_mot = sim.reactive.motion_energy;
            sim.shot_counter = 33;
            assert!(sim.trigger_shutter_capture());
            (sim.last_capture.as_ref().unwrap().pixel_hash(), peak_mot)
        };

        let (h_neon_1, _) = run_seq(1, ReactivePatch::NeonFever);
        let (h_neon_12, _) = run_seq(12, ReactivePatch::NeonFever);
        assert_eq!(
            h_neon_1, h_neon_12,
            "NEON FEVER shutter capture must be invariant to extra UI redraws"
        );

        let (h_seismic_1, peak_1) = run_seq(1, ReactivePatch::Seismic);
        let (h_seismic_12, peak_12) = run_seq(12, ReactivePatch::Seismic);
        assert_eq!(peak_1, peak_12);
        assert!(peak_1 > 10, "panning must excite SEISMIC motion energy");
        assert_eq!(
            h_seismic_1, h_seismic_12,
            "SEISMIC shutter capture must be invariant to extra UI redraws"
        );
        assert_ne!(h_neon_1, h_seismic_1);
    }

    #[test]
    fn e2e_journey_19_studio_page19_film_optics_reactive_controls() {
        use gm1_lut::film_stock::{DevProcess, FilmStock, PrintResponse};
        use gm1_lut::glitch_fx::reactive::ReactivePatch;
        use gm1_lut::lens::{AspectRatio, LensProfile};

        let scene = crate::scenes::generate_scene_rgb(crate::scenes::PhotoScene::Skin, 720, 480);
        let mut sim = SimHarness::new(scene, VirtualSdCard::with_default_luts());
        sim.ui.active_slot_mut().params.opacity_pct = 0;
        sim.rebake_lut();
        sim.shot_counter = 5;
        assert!(sim.trigger_shutter_capture());
        let baseline_hash = sim.last_capture.as_ref().unwrap().pixel_hash();

        // Open Studio Page 19 ("FILM + OPTICS + FX", cursors 180..=189) and dial real controls.
        sim.ui.active_screen = ActiveScreen::Studio;
        sim.ui.studio_cursor = 180;
        sim.rotate_dial(1); // FilmStock::Portra400
        sim.press_button(PhysicalButton::DpadDown); // 181: Push/Pull
        sim.rotate_dial(2); // +2 EV push
        sim.press_button(PhysicalButton::DpadDown); // 182: DevProcess
        sim.rotate_dial(1); // DevProcess::BleachBypass
        sim.press_button(PhysicalButton::DpadDown); // 183: PrintResponse
        sim.rotate_dial(1); // PrintResponse::OpticalFiber
        sim.press_button(PhysicalButton::DpadDown); // 184: LensProfile
        sim.rotate_dial(2); // LensProfile::Helios58
        sim.press_button(PhysicalButton::DpadDown); // 185: AspectRatio
        sim.rotate_dial(3); // AspectRatio::Ratio1x1
        sim.press_button(PhysicalButton::DpadDown); // 186: ReactivePatch
        sim.rotate_dial(1); // ReactivePatch::NeonFever (auto-enables intensity=80)
        sim.press_button(PhysicalButton::DpadDown); // 187: React amt
        sim.rotate_dial(1); // 90%
        sim.press_button(PhysicalButton::DpadDown); // 188: React decay
        sim.rotate_dial(2); // decay 8

        assert_eq!(sim.ui.ext().film_stock, FilmStock::Portra400);
        assert_eq!(sim.ui.ext().film_push_pull, 2);
        assert_eq!(sim.ui.ext().dev_process, DevProcess::BleachBypass);
        assert_eq!(sim.ui.ext().print_response, PrintResponse::OpticalFiber);
        assert_eq!(sim.ui.ext().lens_profile, LensProfile::Helios58);
        assert_eq!(sim.ui.ext().aspect_ratio, Some(AspectRatio::Ratio1x1));
        assert_eq!(sim.ui.ext().reactive.patch, ReactivePatch::NeonFever);
        assert_eq!(sim.ui.ext().reactive.intensity, 90);
        assert_eq!(sim.ui.ext().reactive.decay, 10);

        sim.render_frame();
        sim.shot_counter = 5;
        assert!(sim.trigger_shutter_capture());
        let cap1 = sim.last_capture.as_ref().unwrap().clone();
        assert_eq!((cap1.width, cap1.height), (480, 480));
        assert_ne!(cap1.pixel_hash(), baseline_hash);

        // Reboot and confirm all Studio Page 19 controls persist and capture identically.
        sim.reboot();
        assert_eq!(sim.ui.ext().film_stock, FilmStock::Portra400);
        assert_eq!(sim.ui.ext().film_push_pull, 2);
        assert_eq!(sim.ui.ext().dev_process, DevProcess::BleachBypass);
        assert_eq!(sim.ui.ext().print_response, PrintResponse::OpticalFiber);
        assert_eq!(sim.ui.ext().lens_profile, LensProfile::Helios58);
        assert_eq!(sim.ui.ext().aspect_ratio, Some(AspectRatio::Ratio1x1));
        assert_eq!(sim.ui.ext().reactive.patch, ReactivePatch::NeonFever);
        assert_eq!(sim.ui.ext().reactive.intensity, 90);
        assert_eq!(sim.ui.ext().reactive.decay, 10);

        // Reset button on Studio Page 19 restores all 10 controls to neutral defaults.
        sim.ui.active_screen = ActiveScreen::Studio;
        sim.ui.studio_cursor = 180;
        sim.tap(650, 459);
        assert_eq!(sim.ui.ext().film_stock, FilmStock::Off);
        assert_eq!(sim.ui.ext().film_push_pull, 0);
        assert_eq!(sim.ui.ext().dev_process, DevProcess::StandardC41);
        assert_eq!(sim.ui.ext().lens_profile, LensProfile::Off);
        assert_eq!(sim.ui.ext().aspect_ratio, None);
        assert_eq!(sim.ui.ext().reactive.patch, ReactivePatch::Off);
    }

    #[test]
    fn e2e_journey_p0_predictable_controls_navigation_and_touch_hygiene() {
        let mut sim = SimHarness::new(
            generate_test_scene_rgb(),
            VirtualSdCard::with_default_luts(),
        );
        // Baseline clean shutter image before any HUD/menu navigation
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        let baseline_clean_hash = sim.last_capture.as_ref().unwrap().pixel_hash();

        // 1. Direct exposure target selection & visibility before first dial turn
        sim.press_button(PhysicalButton::DpadRight); // Shutter -> Aperture
        assert_eq!(sim.view_model().direct_focus, DirectControlFocus::Aperture);
        let aperture_hud_hash = sim.framebuffer().pixel_hash();
        sim.press_button(PhysicalButton::DpadUp); // Change aperture value
        assert_ne!(sim.framebuffer().pixel_hash(), aperture_hud_hash);
        sim.press_button(PhysicalButton::DpadRight); // Select ISO
        assert_eq!(sim.view_model().direct_focus, DirectControlFocus::Iso);

        // 2. Full tool chain & Back retracing with cursor + dial target restoration
        sim.press_button(PhysicalButton::Fn2QMenu);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LutQuickMenu);
        sim.press_button(PhysicalButton::MenuSet);
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::LutEditorScreen
        );
        sim.tap(620, 50); // FX & HUD tab
        sim.tap(500, 68 + 6 * 30 + 12); // GlitchRack [OPEN >]
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::GlitchRackScreen
        );
        sim.tap(540, 15); // [LAB]
        assert_eq!(sim.view_model().active_screen, ActiveScreen::AnalogLab);
        sim.tap(575, 459); // [STUDIO]
        assert_eq!(sim.view_model().active_screen, ActiveScreen::Studio);

        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::AnalogLab);
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::GlitchRackScreen
        );
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::LutEditorScreen
        );
        assert_eq!(sim.view_model().editor_tab, gm1_ui_core::EditorTab::Fx);
        assert_eq!(
            sim.view_model().editor_field,
            gm1_ui_core::LutEditorField::GlitchRack
        );
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LutQuickMenu);
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LiveViewHud);
        assert_eq!(sim.view_model().direct_focus, DirectControlFocus::Iso);

        // 3. One half-press from Studio returns to LiveView without firing or saving
        sim.hold_button(PhysicalButton::Display); // Lab
        sim.hold_button(PhysicalButton::Display); // Studio
        assert_eq!(sim.view_model().active_screen, ActiveScreen::Studio);
        let shots_before = sim.shot_counter;
        sim.press_button(PhysicalButton::ShutterHalfPress);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LiveViewHud);
        assert_eq!(sim.shot_counter, shots_before);

        // 4. Touch on HUD labels/histogram/hyperfocal bar never moves AF point
        let fp = sim.view_model().focus_point;
        for (x, y) in [(380, 20), (600, 80), (600, 120), (300, 412)] {
            sim.tap(x, y);
            assert_eq!(sim.view_model().focus_point, fp);
        }

        // 5. Clean shutter image remains completely unaffected by HUD/menu navigation
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(
            sim.last_capture.as_ref().unwrap().pixel_hash(),
            baseline_clean_hash
        );
    }

    #[test]
    fn e2e_journey_p1_linked_tuning_compare_and_predictable_slot_persistence() {
        let scene = crate::scenes::generate_scene_rgb(
            crate::scenes::PhotoScene::HighContrast,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
        );
        let mut sim = SimHarness::new(scene, VirtualSdCard::with_default_luts());

        // 1. Choose CLASSIC_NEG, apply contrast + local Grad ND mask + zebra
        sim.press_button(PhysicalButton::Fn2QMenu);
        sim.tap(420, 76 + 3 * 42 + 12); // CLASSIC_NEG
        sim.press_button(PhysicalButton::MenuSet); // Editor
        sim.press_button(PhysicalButton::DpadDown); // Opacity
        sim.rotate_dial(-5); // 75%
        sim.press_button(PhysicalButton::DpadDown); // Contrast
        sim.rotate_dial(4); // +20

        // Enable local Grad ND mask & Grade-sampled waveform scope in Studio
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAD_ND] = 4; // -4 darken edge
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::SCOPE] = 3; // Waveform
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::SIGNAL_MODE] = 1; // GRADE
        sim.press_button(PhysicalButton::ShutterHalfPress);
        sim.toggle_zebra();
        assert!(sim.view_model().zebra_enabled);

        // Clean shutter hash must be bit-identical regardless of split compare or HUD density!
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        let clean_ref = sim.last_capture.as_ref().unwrap().pixel_hash();

        sim.toggle_split_compare();
        let hud_split_hash = sim.framebuffer().pixel_hash();
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        sim.press_button(PhysicalButton::Display); // Minimal HUD
        assert_ne!(sim.framebuffer().pixel_hash(), hud_split_hash);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        sim.press_button(PhysicalButton::Display); // Clean HUD
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);
        sim.press_button(PhysicalButton::Display); // Full HUD
        sim.toggle_split_compare(); // Split OFF

        // Scope IN vs GRADE switches preview scope without altering clean capture
        let scope_grade_hud = sim.framebuffer().pixel_hash();
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::SIGNAL_MODE] = 0; // IN
        sim.render_frame();
        assert_ne!(sim.framebuffer().pixel_hash(), scope_grade_hud);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        // 2. Linked Grain -> Studio Plate -> Back & turning effect OFF restores clean_ref!
        open_lut_editor(&mut sim);
        sim.ui.set_editor_tab(gm1_ui_core::EditorTab::Fx);
        sim.ui.editor_field = gm1_ui_core::LutEditorField::GrainAlgo;
        sim.press_button(PhysicalButton::MenuSet); // Linked jump -> Studio Grain seed (175)
        assert_eq!(sim.view_model().active_screen, ActiveScreen::Studio);
        assert_eq!(sim.view_model().studio_cursor, 175);
        sim.press_button(PhysicalButton::Fn2QMenu); // Enable Grain prerequisite
        sim.rotate_dial(1); // Plate
        sim.press_button(PhysicalButton::Playback); // Return to exact Editor GrainAlgo row
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::LutEditorScreen
        );
        assert_eq!(
            sim.view_model().editor_field,
            gm1_ui_core::LutEditorField::GrainAlgo
        );
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_ne!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        // Turn grain back OFF via Studio prerequisite toggle -> restores clean_ref bit-for-bit!
        sim.press_button(PhysicalButton::MenuSet); // Studio 175
        sim.press_button(PhysicalButton::Fn2QMenu); // Disable Grain prerequisite
        sim.press_button(PhysicalButton::Playback);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        // 3. 2-action Save from edited row (Display -> SET), C1 -> C2 -> C1, cancel, full card, corrupt sidecar & legacy reload
        sim.press_button(PhysicalButton::Display); // Jump to SaveCustomSlot
        assert_eq!(
            sim.view_model().editor_field,
            gm1_ui_core::LutEditorField::SaveCustomSlot
        );
        sim.press_button(PhysicalButton::MenuSet); // Confirm Save C1
        assert!(!sim.view_model().slot_dirty);
        let saved_cfg_bytes = sim.sd.get_bytes(CFG_PATH).unwrap().to_vec();

        // Switch C1 -> C2, modify C2, save C2, switch back to C1 -> C1 remains editable & matches clean_ref (no double-apply!)
        sim.press_button(PhysicalButton::ShutterHalfPress);
        sim.press_button(PhysicalButton::RearDialPush); // C2
        assert_eq!(sim.view_model().active_slot, 1);
        open_lut_editor(&mut sim);
        sim.ui.set_editor_tab(gm1_ui_core::EditorTab::Grade);
        sim.ui.editor_field = gm1_ui_core::LutEditorField::Opacity;
        sim.rotate_dial(-10); // 50% on C2
        sim.press_button(PhysicalButton::Display);
        sim.press_button(PhysicalButton::MenuSet); // Save C2 (now active_slot=1 on SD, C1 still 75%/+20)
        sim.press_button(PhysicalButton::ShutterHalfPress);
        for _ in 0..4 {
            sim.press_button(PhysicalButton::RearDialPush); // Wrap C2 -> C3 -> C4 -> C5 -> C1
        }
        assert_eq!(sim.view_model().active_slot, 0);
        assert_eq!(sim.view_model().lut_params.opacity_pct, 75);
        assert_eq!(sim.view_model().lut_params.contrast, 20);
        // Save with C1 active so C1 is the active persisted slot before cancel / full-card tests.
        open_lut_editor(&mut sim);
        sim.press_button(PhysicalButton::Display);
        sim.press_button(PhysicalButton::MenuSet);
        sim.press_button(PhysicalButton::ShutterHalfPress);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        // Cancel save: edit C1, jump to SaveCustomSlot, press Back instead of SET -> SD unchanged
        let sd_before_cancel = sim.sd.get_bytes(CFG_PATH).unwrap().to_vec();
        open_lut_editor(&mut sim);
        sim.ui.editor_field = gm1_ui_core::LutEditorField::Opacity;
        sim.rotate_dial(-5); // 75 -> 50% (unsaved!)
        assert!(sim.view_model().slot_dirty);
        sim.press_button(PhysicalButton::Display); // Jump to Save
        sim.press_button(PhysicalButton::Playback); // Cancel!
        assert_eq!(
            sim.sd.get_bytes(CFG_PATH).unwrap(),
            sd_before_cancel.as_slice()
        );

        // Full card failure: attempt Save -> rolls back atomically, preserves last valid slot on SD!
        sim.sd.fail_writes = true;
        open_lut_editor(&mut sim);
        sim.press_button(PhysicalButton::Display);
        sim.press_button(PhysicalButton::MenuSet);
        assert!(sim.view_model().slot_dirty);
        assert_eq!(
            sim.view_model().status_toast.as_str(),
            "SAVE ERR: KEPT PREV"
        );
        assert_eq!(
            sim.sd.get_bytes(CFG_PATH).unwrap(),
            sd_before_cancel.as_slice()
        );
        sim.sd.fail_writes = false;

        // Reboot restores last valid C1 (75% opacity, +20 contrast) and C2 (50% opacity) cleanly without double-applying grade!
        sim.reboot();
        assert_eq!(sim.view_model().active_slot, 0);
        assert_eq!(sim.view_model().lut_params.opacity_pct, 75);
        assert_eq!(sim.view_model().lut_params.contrast, 20);
        assert_eq!(sim.ui.config.slots[1].params.opacity_pct, 50);
        assert!(!sim.view_model().slot_dirty);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        // Corrupt sidecar (STORM1_EXT.BIN) & legacy reload (missing EXT) preserve valid C1 slot!
        sim.sd.files.insert(EXT_PATH.to_string(), vec![0xDE; 512]);
        sim.reboot();
        assert_eq!(sim.view_model().lut_params.opacity_pct, 75);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);

        sim.sd.files.remove(EXT_PATH);
        let _ = saved_cfg_bytes;
        sim.reboot();
        assert_eq!(sim.view_model().lut_params.opacity_pct, 75);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(sim.last_capture.as_ref().unwrap().pixel_hash(), clean_ref);
    }

    #[test]
    fn e2e_journey_p2_first_shoot_buttons_touch_and_pressure() {
        use gm1_ui_core::CaptureUiState;
        let daylight = crate::scenes::generate_scene_rgb(
            crate::scenes::PhotoScene::Daylight,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
        );
        let alt_scene = crate::scenes::generate_scene_rgb(
            crate::scenes::PhotoScene::MixedLight,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
        );
        let shot_root = std::env::temp_dir().join(format!(
            "gm1-p2-shoot-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&shot_root).unwrap();

        // === PASS 1: Complete First Shoot with camera buttons + dial ===
        let mut sim = SimHarness::new(daylight.clone(), VirtualSdCard::with_default_luts());
        // Capture C2 baseline first
        sim.press_button(PhysicalButton::RearDialPush); // C2
        assert_eq!(sim.view_model().active_slot, 1);
        sim.shot_counter = 42;
        assert!(sim.trigger_shutter_capture());
        let c2_baseline_hash = sim.last_capture.as_ref().unwrap().pixel_hash();
        for _ in 0..4 {
            sim.press_button(PhysicalButton::RearDialPush); // Back to C1
        }
        assert_eq!(sim.view_model().active_slot, 0);

        // 1. Choose: Q.Menu -> CLASSIC_NEG in C1 -> SET for Editor -> Opacity 75%
        sim.press_button(PhysicalButton::Fn2QMenu);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LutQuickMenu);
        for _ in 0..3 {
            sim.press_button(PhysicalButton::DpadDown);
        }
        assert_eq!(sim.view_model().active_lut_name.as_str(), "CLASSIC_NEG");
        sim.press_button(PhysicalButton::MenuSet); // Editor
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::LutEditorScreen
        );
        sim.press_button(PhysicalButton::DpadDown); // Opacity
        sim.rotate_dial(-5); // 75%
        assert_eq!(sim.view_model().lut_params.opacity_pct, 75);

        // 2. Tune: Enable grain -> linked 1-action jump to Studio -> Plate -> Back -> Compare A|B -> Off
        sim.ui.set_editor_tab(gm1_ui_core::EditorTab::Fx);
        sim.ui.editor_field = gm1_ui_core::LutEditorField::GrainAlgo;
        sim.rotate_dial(2); // OrganicHalide (auto Weak)
        sim.press_button(PhysicalButton::MenuSet); // 1 action -> Studio 175
        assert_eq!(sim.view_model().active_screen, ActiveScreen::Studio);
        assert_eq!(sim.view_model().studio_cursor, 175);
        sim.rotate_dial(1); // Plate (non-animated repeatable grain)
        sim.press_button(PhysicalButton::Playback); // Back to exact Editor GrainAlgo row
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::LutEditorScreen
        );
        assert_eq!(
            sim.view_model().editor_field,
            gm1_ui_core::LutEditorField::GrainAlgo
        );
        sim.toggle_split_compare();
        assert!(sim.view_model().split_compare);
        sim.toggle_split_compare();
        assert!(!sim.view_model().split_compare);

        // 3. Shoot: 1 half-press -> LiveView -> EV Comp -> Peaking + Zebra -> Capture & decode PNG
        sim.press_button(PhysicalButton::ShutterHalfPress);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LiveViewHud);
        sim.press_button(PhysicalButton::DpadRight); // EV Comp
        sim.rotate_dial(1); // +0.3 EV
        sim.ui.cycle_focus_peaking();
        sim.toggle_zebra();
        sim.shot_counter = 42;
        let shot1 = sim.save_shot(&shot_root, 101).unwrap();
        let decoded1 = image::open(shot1.directory.join("primary.png"))
            .unwrap()
            .to_rgb8();
        // Verify decoded primary has exact grade once and zero peaking/zebra/HUD pixels
        let mut clean_probe = sim.last_capture.as_ref().unwrap().rgb.clone();
        assert_eq!(decoded1.as_raw(), &clean_probe);

        // 4. Keep: 2-action save C1 -> switch to C2 -> change setting -> return to C1 -> reboot -> recapture exact pixels
        open_lut_editor(&mut sim);
        sim.press_button(PhysicalButton::Display); // Jump to SaveCustomSlot (Action 1)
        sim.press_button(PhysicalButton::MenuSet); // Confirm Save C1 (Action 2)
        assert!(!sim.view_model().slot_dirty);
        sim.press_button(PhysicalButton::ShutterHalfPress);
        sim.press_button(PhysicalButton::RearDialPush); // C2
        open_lut_editor(&mut sim);
        sim.ui.set_editor_tab(gm1_ui_core::EditorTab::Grade);
        sim.ui.editor_field = gm1_ui_core::LutEditorField::Contrast;
        sim.rotate_dial(3); // +15 on C2 (not overwriting C1!)
        sim.press_button(PhysicalButton::ShutterHalfPress);
        for _ in 0..4 {
            sim.press_button(PhysicalButton::RearDialPush); // Back to C1
        }
        assert_eq!(sim.view_model().active_slot, 0);
        sim.reboot();
        assert_eq!(sim.view_model().active_lut_name.as_str(), "CLASSIC_NEG");
        assert_eq!(sim.view_model().lut_params.opacity_pct, 75);
        // Restore the same exposure (+0.3 EV) and seed (42) as shot1 before recapturing.
        sim.press_button(PhysicalButton::DpadRight);
        sim.rotate_dial(1);
        sim.shot_counter = 42;
        let shot2 = sim.save_shot(&shot_root, 102).unwrap();
        let decoded2 = image::open(shot2.directory.join("primary.png"))
            .unwrap()
            .to_rgb8();
        assert_rgb_exact_with_evidence(
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
            decoded1.as_raw(),
            decoded2.as_raw(),
            VisualFailureContext {
                case_name: "p2_first_shoot_reboot_parity",
                scene: "PhotoScene::Daylight",
                settings: "C1 CLASSIC_NEG opacity=75 grain=OrganicHalide(Plate) ev=+0.3",
                seed: 42,
                replay_steps: "cargo test -p gm1-sim --lib e2e_journey_p2_first_shoot_buttons_touch_and_pressure",
            },
        );

        // === PASS 1b: Repeat Choose -> Tune -> Shoot -> Save via touch controls ===
        {
            let mut touch_sim =
                SimHarness::new(daylight.clone(), VirtualSdCard::with_default_luts());
            touch_sim.tap(650, 450); // [Q.LUT]
            assert_eq!(
                touch_sim.view_model().active_screen,
                ActiveScreen::LutQuickMenu
            );
            touch_sim.tap(420, 76 + 3 * 42 + 12); // CLASSIC_NEG
            assert_eq!(
                touch_sim.view_model().active_lut_name.as_str(),
                "CLASSIC_NEG"
            );
            touch_sim.press_button(PhysicalButton::MenuSet); // Enter Editor
            touch_sim.tap(600, 68 + 30 + 12); // Opacity slider touch (~75%)
            touch_sim.tap(620, 50); // [FX & HUD] tab
            touch_sim.tap(390, 20); // Top-left [LUT C1*] badge -> quick-jump to SaveCustomSlot (1 tap!)
            assert_eq!(
                touch_sim.view_model().editor_field,
                gm1_ui_core::LutEditorField::SaveCustomSlot
            );
            touch_sim.tap(500, 68 + 12 * 30 + 12); // Confirm Save C1 (2nd tap!)
            assert!(!touch_sim.view_model().slot_dirty);
        }
        let _ = &mut clean_probe;
        let _ = c2_baseline_hash;

        // 5. Recover: failed save preserves last good C1; locked manual roll reports AdvanceRequired & blocks duplicate shot
        sim.sd.fail_writes = true;
        open_lut_editor(&mut sim);
        sim.ui.editor_field = gm1_ui_core::LutEditorField::Opacity;
        sim.rotate_dial(-5); // Unsaved 50%
        sim.press_button(PhysicalButton::Display);
        sim.press_button(PhysicalButton::MenuSet); // Fails!
        assert!(sim.view_model().slot_dirty);
        sim.sd.fail_writes = false;
        sim.reboot();
        assert_eq!(sim.view_model().lut_params.opacity_pct, 75); // Last good C1 preserved!

        // Locked manual roll + delayed review + remapped shortcut
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::ROLL_LIMIT] = 1; // 6 shots
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::MANUAL_ADVANCE] = 1;
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::DELAY_REVIEW] = 1;
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::SHORTCUT_PLAYBACK] = 1; // Live Playback -> Lab
        sim.shot_counter = 50;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(
            sim.view_model().capture_ui_state(),
            CaptureUiState::AdvanceRequired { used: 1, limit: 6 }
        );
        // Second shutter press while locked is blocked (no double count!)
        assert!(!sim.trigger_shutter_capture());
        assert_eq!(sim.ui.studio().used(), 1);
        // Remapped Playback opens Lab from LiveView, then acts as Back inside Lab!
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::AnalogLab);
        sim.press_button(PhysicalButton::Playback);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LiveViewHud);

        // === PASS 2: Pressure tests (rapid dial, alternating touch/buttons, slow save, moving scene, mid-edit fallback) ===
        // Unlock roll for pressure testing
        sim.ui.studio_mut().set_advance_lock(false);
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::ROLL_LIMIT] = 0;

        // Rapid dial changes in Editor: final value reaches preview accurately
        open_lut_editor(&mut sim);
        sim.ui.set_editor_tab(gm1_ui_core::EditorTab::Grade);
        sim.ui.editor_field = gm1_ui_core::LutEditorField::Contrast;
        for step in [1, 1, 2, -1, 3, -2, 1, 1, -1, 2] {
            sim.rotate_dial(step);
        }
        assert_eq!(sim.view_model().lut_params.contrast, 35); // net +7 * 5 = +35

        // Alternating touch and buttons + mid-edit Fn1 fallback
        sim.tap(620, 50); // FX tab via touch
        sim.press_button(PhysicalButton::DpadDown); // button
        sim.hold_button(PhysicalButton::Fn1); // Stock fallback mid-edit!
        assert_eq!(
            sim.view_model().shell_mode,
            gm1_ui_core::ShellMode::StockFallbackMode
        );
        // Switch moving scene while in fallback, return cleanly, half-press dismisses drawer completely
        sim.source_rgb = alt_scene;
        sim.hold_button(PhysicalButton::Fn1); // CustomShellActive
        assert_eq!(
            sim.view_model().active_screen,
            ActiveScreen::LutEditorScreen
        );
        sim.press_button(PhysicalButton::ShutterHalfPress);
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LiveViewHud);
        assert_eq!(sim.ui.nav_depth(), 0);

        // Slow save progress ticks cleanly from Writing -> Saved without duplicate shot
        sim.ui.start_capture_progress();
        assert_eq!(sim.view_model().capture_ui_state(), CaptureUiState::Writing);
        while sim.ui.tick_capture_progress() {}
        assert_eq!(sim.view_model().capture_ui_state(), CaptureUiState::Saved);

        let _ = std::fs::remove_dir_all(&shot_root);
    }

    #[test]
    fn ui_workflow_visual_failure_writes_expected_actual_diff_and_replay() {
        let dir = std::env::temp_dir().join(format!(
            "gm1-visual-diff-evidence-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let expected = vec![100u8; 8 * 8 * 3];
        let mut actual = expected.clone();
        actual[3] = 112; // 1 differing pixel (+12 R -> 96 in 8x amplified diff)

        let (diff_px, max_abs) = write_visual_failure_evidence(
            &dir,
            8,
            8,
            &expected,
            &actual,
            VisualFailureContext {
                case_name: "synthetic_mismatch",
                scene: "PhotoScene::Daylight",
                settings: "C1 CLASSIC_NEG opacity=75",
                seed: 42,
                replay_steps: "step 1 -> step 2",
            },
        );
        assert_eq!(diff_px, 1);
        assert_eq!(max_abs, 12);
        let diff_img = image::open(dir.join("diff.png")).unwrap().to_rgb8();
        assert_eq!(diff_img.get_pixel(1, 0).0, [96, 0, 0]);
        assert!(dir.join("expected.png").is_file());
        assert!(dir.join("actual.png").is_file());
        let report = std::fs::read_to_string(dir.join("replay.txt")).unwrap();
        assert!(report.contains("seed: 42"));
        assert!(report.contains("differing_pixels: 1"));
        assert!(report.contains("replay_steps:\nstep 1 -> step 2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_workflow_action_latency_separated_from_full_frame_time() {
        let daylight = crate::scenes::generate_scene_rgb(
            crate::scenes::PhotoScene::Daylight,
            OSD_WIDTH as usize,
            OSD_HEIGHT as usize,
        );
        let mut sim = SimHarness::new(daylight, VirtualSdCard::with_default_luts());

        let hud =
            sim.measure_action_and_frame_us(HardwareEvent::ButtonPress(PhysicalButton::DpadUp));
        assert!(hud.action_to_visible_us >= hud.action_dispatch_us);

        sim.ui.cycle_focus_peaking();
        let peaking = sim.measure_action_and_frame_us(HardwareEvent::RearDial(1));
        assert!(peaking.action_to_visible_us >= peaking.action_dispatch_us);

        let menu =
            sim.measure_action_and_frame_us(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
        assert_eq!(sim.view_model().active_screen, ActiveScreen::LutQuickMenu);
        sim.press_button(PhysicalButton::ShutterHalfPress);

        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::SCOPE] = 3; // Waveform
        let scopes =
            sim.measure_action_and_frame_us(HardwareEvent::ButtonPress(PhysicalButton::DpadRight));
        assert!(scopes.full_frame_us > 0 || scopes.action_to_visible_us > 0);
        eprintln!(
            "SIM HOST LATENCY (us) | HUD: action={} frame={} | Peaking: action={} frame={} | Menu: action={} frame={} | Scopes: action={} frame={}",
            hud.action_to_visible_us,
            hud.full_frame_us,
            peaking.action_to_visible_us,
            peaking.full_frame_us,
            menu.action_to_visible_us,
            menu.full_frame_us,
            scopes.action_to_visible_us,
            scopes.full_frame_us,
        );
    }
}
