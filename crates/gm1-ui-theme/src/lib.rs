#![no_std]

//! Pluggable `#![no_std]` visual theme renderer (`embedded-graphics`) decoupled from `gm1-ui-core`.

pub mod splash;

use core::fmt::Write;

use embedded_graphics::{
    mono_font::ascii::FONT_9X18_BOLD, pixelcolor::Rgb888, prelude::*, primitives::Rectangle,
};
use gm1_lut::{GrainAlgorithm, GrainStrength, LutEngineMode};
use gm1_ui_core::{
    ActiveScreen, CaptureUiState, DirectControlFocus, EditorTab, FocusPeakingMode, HudDensity,
    LutEditorField, QuickMenuMode, ShellMode, UiPalette, UiViewModel,
};

pub const OSD_WIDTH: u32 = 720;
pub const OSD_HEIGHT: u32 = 480;

/// Overlays real-time Sobel edge-detect manual focus peaking onto an RGB888 live-view frame
/// (strictly a Live View shooting aid — never baked into saved stills).
pub fn apply_focus_peaking_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: FocusPeakingMode,
) {
    if mode == FocusPeakingMode::Off || width < 4 || height < 4 || rgb.len() < width * height * 3 {
        return;
    }
    let (pr, pg, pb) = match mode {
        FocusPeakingMode::Off => return,
        FocusPeakingMode::Cyan => (64u8, 235u8, 255u8),
        FocusPeakingMode::Amber => (255u8, 170u8, 32u8),
        FocusPeakingMode::Red => (255u8, 56u8, 56u8),
    };
    let row_bytes = width * 3;
    // Fast horizontal + vertical gradient (|L(x+1)-L(x-1)| + |L(y+1)-L(y-1)|) with 0 heap alloc.
    // Scan bottom-up, right-to-left? No — just compute edge from luma using a 1-row rolling check
    // or in-place forward/backward? Better: keep a small 720-byte prev-row luma buffer on stack!
    let mut prev_luma = [0u8; OSD_WIDTH as usize];
    let mut cur_luma = [0u8; OSD_WIDTH as usize];
    let w_clamped = width.min(OSD_WIDTH as usize);

    for (x, slot) in prev_luma.iter_mut().enumerate().take(w_clamped) {
        let p = x * 3;
        *slot =
            ((77 * rgb[p] as u32 + 150 * rgb[p + 1] as u32 + 29 * rgb[p + 2] as u32) >> 8) as u8;
    }
    for y in 1..(height - 1) {
        let row_off = y * row_bytes;
        let next_off = (y + 1) * row_bytes;
        for (x, slot) in cur_luma.iter_mut().enumerate().take(w_clamped) {
            let p = row_off + x * 3;
            *slot = ((77 * rgb[p] as u32 + 150 * rgb[p + 1] as u32 + 29 * rgb[p + 2] as u32) >> 8)
                as u8;
        }
        for x in 1..(w_clamped - 1) {
            let gx = cur_luma[x + 1].abs_diff(cur_luma[x - 1]) as u16;
            let np = next_off + x * 3;
            let nl = ((77 * rgb[np] as u32 + 150 * rgb[np + 1] as u32 + 29 * rgb[np + 2] as u32)
                >> 8) as u8;
            let gy = nl.abs_diff(prev_luma[x]) as u16;
            if gx + gy >= 84 {
                let dp = row_off + x * 3;
                rgb[dp] = pr;
                rgb[dp + 1] = pg;
                rgb[dp + 2] = pb;
            }
        }
        prev_luma[..w_clamped].copy_from_slice(&cur_luma[..w_clamped]);
    }
}

/// Overlays 45-degree diagonal 95% IRE highlight zebra stripes onto an RGB888 live-view frame
/// wherever pixel luminance meets or exceeds `threshold` (e.g., `242` for 95% IRE).
pub fn apply_zebra_overlay_rgb8(rgb: &mut [u8], width: usize, height: usize, threshold: u8) {
    let row_bytes = width * 3;
    for (y, row) in rgb.chunks_exact_mut(row_bytes).take(height).enumerate() {
        for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let luma = ((px[0] as u16 * 54 + px[1] as u16 * 183 + px[2] as u16 * 19) >> 8) as u8;
            if luma >= threshold && ((x + y) & 7) < 3 {
                px[0] = 28;
                px[1] = 22;
                px[2] = 16;
            }
        }
    }
}

/// Pluggable visual renderer trait decoupled from UI state.
pub trait ThemeRenderer {
    fn render<D>(&self, vm: &UiViewModel, target: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb888>;
}

/// Fixed-capacity `#![no_std]` formatting buffer for HUD strings.
struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackStr<N> {
    fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Write for StackStr<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let take = bytes.len().min(N.saturating_sub(self.len));
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        Ok(())
    }
}

/// Resolved HUD color palette for `MinimalHighContrastTheme`.
#[derive(Debug, Clone, Copy)]
struct ThemeColors {
    bg_bar: Rgb888,
    panel_bg: Rgb888,
    border: Rgb888,
    accent_amber: Rgb888,
    accent_cyan: Rgb888,
    text_white: Rgb888,
    text_muted: Rgb888,
    clip_red: Rgb888,
    clip_blue: Rgb888,
    af_lock_green: Rgb888,
}

impl ThemeColors {
    const fn for_palette(palette: UiPalette) -> Self {
        match palette {
            // Default twilight/sage/amber palette matching the 16-bit GM-STORM1 splash
            UiPalette::StormTwilight => Self {
                bg_bar: Rgb888::new(18, 14, 30),   // #120e1e deep twilight night
                panel_bg: Rgb888::new(30, 24, 54), // #1e1836 twilight indigo
                border: Rgb888::new(118, 72, 116), // #764874 user dusty plum
                accent_amber: Rgb888::new(255, 158, 44), // #ff9e2c warm amber (paired w/ #c96600)
                accent_cyan: Rgb888::new(107, 229, 255), // #6be5ff storm electric cyan
                text_white: Rgb888::new(244, 251, 255), // #f4fbff crisp white
                text_muted: Rgb888::new(115, 150, 112), // #739670 user sage green
                clip_red: Rgb888::new(240, 80, 64), // highlight clip warning
                clip_blue: Rgb888::new(38, 120, 184), // #2678b8 storm blue
                af_lock_green: Rgb888::new(115, 150, 112), // #739670 user sage green
            },
            // Alternate Classic studio high-contrast charcoal/gold/cyan palette
            UiPalette::ClassicHighContrast => Self {
                bg_bar: Rgb888::new(14, 16, 20),
                panel_bg: Rgb888::new(20, 24, 30),
                border: Rgb888::new(72, 80, 96),
                accent_amber: Rgb888::new(255, 196, 36),
                accent_cyan: Rgb888::new(64, 224, 240),
                text_white: Rgb888::new(245, 248, 252),
                text_muted: Rgb888::new(150, 162, 180),
                clip_red: Rgb888::new(240, 64, 64),
                clip_blue: Rgb888::new(72, 148, 255),
                af_lock_green: Rgb888::new(64, 232, 120),
            },
        }
    }

    fn draw_box<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        fill: Rgb888,
        stroke: Option<Rgb888>,
    ) -> Result<(), D::Error> {
        if let Some(c) = stroke {
            // Two contiguous `fill_solid` rectangles hit the 8-pixel NEON row-fill fast path
            // instead of falling back to per-pixel `draw_iter` for stroked borders.
            target.fill_solid(&Rectangle::new(Point::new(x, y), Size::new(w, h)), c)?;
            if w > 4 && h > 4 {
                target.fill_solid(
                    &Rectangle::new(Point::new(x + 2, y + 2), Size::new(w - 4, h - 4)),
                    fill,
                )?;
            }
            Ok(())
        } else {
            target.fill_solid(&Rectangle::new(Point::new(x, y), Size::new(w, h)), fill)
        }
    }

    /// Fast bit-exact `FONT_9X18_BOLD` transparent text blitter matching `embedded_graphics::text::Text`
    /// pixel-for-pixel while skipping empty glyph rows/bits via `leading_zeros()`.
    fn draw_text<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        y: i32,
        color: Rgb888,
        text: &str,
    ) -> Result<(), D::Error> {
        const FONT_9X18_RAW: &[u8; 1944] = include_bytes!("font_9x18_bold.raw");
        const GLYPH_W: usize = 9;
        const GLYPH_H: usize = 18;
        const CHARS_PER_ROW: usize = 16;
        const STRIDE_BYTES: usize = (CHARS_PER_ROW * GLYPH_W) / 8; // 18 bytes/row (144 px)
        let top_y = y - FONT_9X18_BOLD.baseline as i32;

        struct GlyphFgIter {
            data: &'static [u8; 1944],
            byte_x: usize,
            bit_shift: u32,
            img_y: usize,
            row: usize,
            bits: u16,
            cx: i32,
            top_y: i32,
            fg: Rgb888,
        }

        impl Iterator for GlyphFgIter {
            type Item = Pixel<Rgb888>;
            #[inline(always)]
            fn next(&mut self) -> Option<Pixel<Rgb888>> {
                loop {
                    if self.bits != 0 {
                        let col = self.bits.leading_zeros();
                        self.bits &= !(0x8000u16 >> col);
                        return Some(Pixel(
                            Point::new(self.cx + col as i32, self.top_y + (self.row - 1) as i32),
                            self.fg,
                        ));
                    }
                    if self.row >= GLYPH_H {
                        return None;
                    }
                    let off = (self.img_y + self.row) * STRIDE_BYTES + self.byte_x;
                    let w = u16::from_be_bytes([self.data[off], self.data[off + 1]]);
                    self.bits = (w << self.bit_shift) & 0xFF80;
                    self.row += 1;
                }
            }
        }

        let mut cx = x;
        for ch in text.chars() {
            let code = ch as u32;
            let idx = if (0x20..=0x7E).contains(&code) {
                (code - 0x20) as usize
            } else {
                (b'?' - 0x20) as usize
            };
            let gx_px = (idx & (CHARS_PER_ROW - 1)) * GLYPH_W;
            let gy_px = (idx / CHARS_PER_ROW) * GLYPH_H;
            target.draw_iter(GlyphFgIter {
                data: FONT_9X18_RAW,
                byte_x: gx_px >> 3,
                bit_shift: (gx_px & 7) as u32,
                img_y: gy_px,
                row: 0,
                bits: 0,
                cx,
                top_y,
                fg: color,
            })?;
            cx += GLYPH_W as i32;
        }
        Ok(())
    }

    /// Fast bit-exact `FONT_9X18_BOLD` opaque text blitter matching `embedded_graphics::text::Text`
    /// pixel-for-pixel while bypassing `SubImage`/`BinaryColor` per-pixel iterator overhead.
    fn draw_text_bg<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        y: i32,
        color: Rgb888,
        bg: Rgb888,
        text: &str,
    ) -> Result<(), D::Error> {
        const FONT_9X18_RAW: &[u8; 1944] = include_bytes!("font_9x18_bold.raw");
        const GLYPH_W: usize = 9;
        const GLYPH_H: usize = 18;
        const CHARS_PER_ROW: usize = 16;
        const STRIDE_BYTES: usize = (CHARS_PER_ROW * GLYPH_W) / 8; // 18 bytes/row (144 px)
        let top_y = y - FONT_9X18_BOLD.baseline as i32;

        struct GlyphRowIter {
            data: &'static [u8; 1944],
            byte_x: usize,
            bit_shift: u32,
            img_y: usize,
            row: usize,
            bits: u16,
            col: usize,
            fg: Rgb888,
            bg: Rgb888,
        }

        impl Iterator for GlyphRowIter {
            type Item = Rgb888;
            #[inline(always)]
            fn next(&mut self) -> Option<Rgb888> {
                if self.row >= GLYPH_H {
                    return None;
                }
                if self.col == 0 {
                    let off = (self.img_y + self.row) * STRIDE_BYTES + self.byte_x;
                    let w = u16::from_be_bytes([self.data[off], self.data[off + 1]]);
                    self.bits = w << self.bit_shift;
                }
                let px = if (self.bits & 0x8000) != 0 {
                    self.fg
                } else {
                    self.bg
                };
                self.bits <<= 1;
                self.col += 1;
                if self.col == GLYPH_W {
                    self.col = 0;
                    self.row += 1;
                }
                Some(px)
            }
        }

        let mut cx = x;
        for ch in text.chars() {
            let code = ch as u32;
            let idx = if (0x20..=0x7E).contains(&code) {
                (code - 0x20) as usize
            } else {
                (b'?' - 0x20) as usize
            };
            let gx_px = (idx & (CHARS_PER_ROW - 1)) * GLYPH_W;
            let gy_px = (idx / CHARS_PER_ROW) * GLYPH_H;
            let iter = GlyphRowIter {
                data: FONT_9X18_RAW,
                byte_x: gx_px >> 3,
                bit_shift: (gx_px & 7) as u32,
                img_y: gy_px,
                row: 0,
                bits: 0,
                col: 0,
                fg: color,
                bg,
            };
            target.fill_contiguous(
                &Rectangle::new(
                    Point::new(cx, top_y),
                    Size::new(GLYPH_W as u32, GLYPH_H as u32),
                ),
                iter,
            )?;
            cx += GLYPH_W as i32;
        }
        Ok(())
    }

    fn truncate_ascii(s: &str, max_len: usize) -> &str {
        if s.len() <= max_len {
            return s;
        }
        let mut end = max_len;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }

    fn draw_row_highlight<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    ) -> Result<(), D::Error> {
        Self::draw_box(target, x, y, w, h, self.bg_bar, Some(self.accent_amber))?;
        if h > 6 {
            Self::draw_box(target, x + 2, y + 2, 4, h - 4, self.accent_amber, None)?;
        }
        Ok(())
    }

    fn draw_pill<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        x: i32,
        w: u32,
        text_x: i32,
        active: bool,
        label: &str,
    ) -> Result<(), D::Error> {
        let border = if active {
            self.accent_amber
        } else {
            self.border
        };
        let fg = if active {
            self.accent_amber
        } else {
            self.text_white
        };
        Self::draw_box(target, x, 430, w, 42, self.panel_bg, Some(border))?;
        if active {
            Self::draw_box(target, x + 2, 432, 4, 38, self.accent_amber, None)?;
            let mut marked = StackStr::<20>::new();
            let _ = write!(marked, ">{}", label);
            Self::draw_text_bg(
                target,
                (text_x - 6).max(x + 8),
                457,
                fg,
                self.panel_bg,
                marked.as_str(),
            )
        } else {
            Self::draw_text_bg(target, text_x, 457, fg, self.panel_bg, label)
        }
    }

    fn draw_split_badges<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
    ) -> Result<(), D::Error> {
        Self::draw_box(target, 296, 48, 56, 22, self.bg_bar, Some(self.border))?;
        Self::draw_text_bg(target, 306, 64, self.text_white, self.bg_bar, "ORIG")?;
        Self::draw_box(
            target,
            368,
            48,
            66,
            22,
            self.bg_bar,
            Some(self.accent_amber),
        )?;
        Self::draw_text_bg(target, 378, 64, self.accent_amber, self.bg_bar, "GRADE")
    }

    fn draw_split_pill<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        active: bool,
    ) -> Result<(), D::Error> {
        let color = if active {
            self.accent_amber
        } else {
            self.accent_cyan
        };
        Self::draw_box(target, 646, 6, 62, 28, self.panel_bg, Some(color))?;
        Self::draw_text_bg(target, 660, 25, color, self.panel_bg, "A|B")
    }

    fn draw_header_pill<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        x: i32,
        w: u32,
        active: bool,
        label: &str,
    ) -> Result<(), D::Error> {
        let color = if active {
            self.accent_amber
        } else {
            self.text_muted
        };
        Self::draw_box(target, x, 6, w, 28, self.panel_bg, Some(color))?;
        Self::draw_text_bg(target, x + 10, 25, color, self.panel_bg, label)
    }

    /// Draws a camera-authentic corner-bracket AF focus reticle (`48×48` px, NEON `fill_solid`
    /// bars) at `(fp.x, fp.y)`: emerald green when AF is locked, cyan when searching/ready.
    fn draw_focus_reticle<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        fp: gm1_ui_core::FocusPoint,
    ) -> Result<(), D::Error> {
        if !fp.visible {
            return Ok(());
        }
        let color = if fp.locked {
            self.af_lock_green
        } else {
            self.accent_cyan
        };
        let half = 24i32;
        let leg = 12u32;
        let t = 2u32;
        let x0 = (fp.x as i32 - half).clamp(4, OSD_WIDTH as i32 - 52);
        let y0 = (fp.y as i32 - half).clamp(46, OSD_HEIGHT as i32 - 96);
        let x1 = x0 + half * 2;
        let y1 = y0 + half * 2;
        // 4 corner L-brackets (horizontal + vertical legs)
        Self::draw_box(target, x0, y0, leg, t, color, None)?;
        Self::draw_box(target, x0, y0, t, leg, color, None)?;
        Self::draw_box(target, x1 - leg as i32, y0, leg, t, color, None)?;
        Self::draw_box(target, x1 - t as i32, y0, t, leg, color, None)?;
        Self::draw_box(target, x0, y1 - t as i32, leg, t, color, None)?;
        Self::draw_box(target, x0, y1 - leg as i32, t, leg, color, None)?;
        Self::draw_box(target, x1 - leg as i32, y1 - t as i32, leg, t, color, None)?;
        Self::draw_box(target, x1 - t as i32, y1 - leg as i32, t, leg, color, None)?;
        // Center crosshair dot
        Self::draw_box(target, x0 + half - 1, y0 + half - 1, 3, 3, color, None)
    }

    fn format_top_badge(vm: &UiViewModel) -> StackStr<64> {
        let mut badge = StackStr::<64>::new();
        let mode_tag = match vm.resolved_engine_mode {
            LutEngineMode::ModeA_HybridIsp | LutEngineMode::AutoHybrid => "ISP",
            LutEngineMode::ModeB17_L1Cache => "17^3",
            LutEngineMode::ModeC_DualPipeline => "33^3",
            LutEngineMode::ModeB_SoftwareNeon => "SW33",
        };
        let grain_tag = if vm.lut_params.grain_algo != GrainAlgorithm::Off
            && vm.lut_params.grain_strength != GrainStrength::Off
        {
            match vm.lut_params.grain_algo {
                GrainAlgorithm::FastHashLuma => " G:HASH",
                GrainAlgorithm::OrganicHalide => " G:HALIDE",
                GrainAlgorithm::BlueNoiseDither => " G:BLUE",
                GrainAlgorithm::HalideCoprime => " G:HALIDE+",
                GrainAlgorithm::ColorDyeCloud => " G:DYE",
                GrainAlgorithm::TabularTGrain => " G:T-GRAIN",
                GrainAlgorithm::PrintScanGrain => " G:PRINT",
                GrainAlgorithm::FujiXTrans => " G:FUJI-X",
                GrainAlgorithm::PoissonBoolean => " G:POISSON",
                GrainAlgorithm::AnisoGabor => " G:GABOR",
                GrainAlgorithm::TripackCmy => " G:TRIPACK",
                GrainAlgorithm::Off => "",
            }
        } else {
            ""
        };
        let max_name = if grain_tag.is_empty() { 14 } else { 10 };
        let name = Self::truncate_ascii(vm.active_lut_name.as_str(), max_name);
        let dirty = if vm.slot_dirty { "*" } else { "" };
        let _ = write!(
            badge,
            "C{}{} | {} [{}] {}%{}",
            vm.active_slot + 1,
            dirty,
            name,
            mode_tag,
            vm.lut_params.opacity_pct,
            grain_tag
        );
        badge
    }

    fn render_live_view<D: DrawTarget<Color = Rgb888>>(
        &self,
        vm: &UiViewModel,
        target: &mut D,
    ) -> Result<(), D::Error> {
        if vm.hud_density == HudDensity::Clean {
            // Pure unobstructed viewfinder
            return Ok(());
        }

        let badge = Self::format_top_badge(vm);
        if vm.hud_density == HudDensity::Minimal {
            // Minimal corner-only HUD: compact top-left recipe badge + bottom-left exposure strip
            self.draw_focus_reticle(target, vm.focus_point)?;
            Self::draw_box(target, 10, 8, 360, 28, self.bg_bar, Some(self.border))?;
            Self::draw_text(
                target,
                18,
                27,
                self.accent_amber,
                Self::truncate_ascii(badge.as_str(), 38),
            )?;
            if vm.split_compare {
                self.draw_split_pill(target, true)?;
                self.draw_split_badges(target)?;
            }
            self.draw_capture_state_banner(target, vm)?;
            Self::draw_box(target, 10, 442, 376, 28, self.bg_bar, Some(self.border))?;
            let mut exp = StackStr::<44>::new();
            let s_mark = if vm.direct_focus == DirectControlFocus::None {
                ">"
            } else {
                ""
            };
            let a_mark = if vm.direct_focus == DirectControlFocus::Aperture {
                ">"
            } else {
                ""
            };
            let i_mark = if vm.direct_focus == DirectControlFocus::Iso {
                ">"
            } else {
                ""
            };
            let e_mark = if vm.direct_focus == DirectControlFocus::ExposureComp {
                ">"
            } else {
                ""
            };
            let ev_sign = if vm.exposure.ev_thirds < 0 { "-" } else { "+" };
            let ev_abs = vm.exposure.ev_thirds.unsigned_abs();
            let _ = write!(
                exp,
                "{}1/{} {}F{}.{} {}ISO{} {}EV{}{}.{}",
                s_mark,
                vm.exposure.shutter_denom,
                a_mark,
                vm.exposure.aperture_tenths / 10,
                vm.exposure.aperture_tenths % 10,
                i_mark,
                vm.exposure.iso,
                e_mark,
                ev_sign,
                ev_abs / 3,
                (ev_abs % 3) * 3
            );
            Self::draw_text(target, 18, 461, self.text_white, exp.as_str())?;
            return Ok(());
        }

        // Top status bar: Slot badge, Active LUT, Engine Mode, Grain indicator, Status Toast, [ZEB] & [A|B] pills
        Self::draw_box(target, 0, 0, OSD_WIDTH, 42, self.bg_bar, None)?;
        Self::draw_text_bg(
            target,
            14,
            27,
            self.accent_amber,
            self.bg_bar,
            badge.as_str(),
        )?;
        let mut status_buf = StackStr::<22>::new();
        let chem_len = vm.lab.roll_length();
        let status_color = match vm.capture_ui_state() {
            CaptureUiState::RollComplete { used, limit } => {
                if chem_len > 0 {
                    let _ = write!(
                        status_buf,
                        "FULL {}/{} C:{}/{}",
                        used,
                        limit,
                        vm.roll_shot % chem_len + 1,
                        chem_len
                    );
                } else {
                    let _ = write!(status_buf, "FULL {}/{}", used, limit);
                }
                self.clip_red
            }
            CaptureUiState::AdvanceRequired { used, limit } => {
                if chem_len > 0 {
                    let _ = write!(
                        status_buf,
                        "ADV {}/{} C:{}/{}",
                        used,
                        limit,
                        vm.roll_shot % chem_len + 1,
                        chem_len
                    );
                } else {
                    let _ = write!(status_buf, "ADVANCE {}/{}", used, limit);
                }
                self.accent_amber
            }
            CaptureUiState::Writing => {
                let _ = write!(status_buf, "WRITING...");
                self.accent_amber
            }
            CaptureUiState::Saved | CaptureUiState::Ready => {
                if vm.studio.limit() > 0 && chem_len > 0 {
                    let _ = write!(
                        status_buf,
                        "LIM {}/{} CHM {}/{}",
                        vm.studio.used(),
                        vm.studio.limit(),
                        vm.roll_shot % chem_len + 1,
                        chem_len
                    );
                    self.accent_cyan
                } else if vm.studio.limit() > 0 {
                    let _ = write!(
                        status_buf,
                        "ROLL {}/{}",
                        vm.studio.used(),
                        vm.studio.limit()
                    );
                    self.text_muted
                } else if chem_len > 0 {
                    let _ = write!(
                        status_buf,
                        "CHEM {:02}/{}",
                        vm.roll_shot % chem_len + 1,
                        chem_len
                    );
                    self.accent_cyan
                } else {
                    let _ = write!(
                        status_buf,
                        "{}",
                        Self::truncate_ascii(vm.status_toast.as_str(), 15)
                    );
                    self.text_muted
                }
            }
        };
        Self::draw_text_bg(
            target,
            378,
            27,
            status_color,
            self.bg_bar,
            status_buf.as_str(),
        )?;
        self.draw_header_pill(
            target,
            520,
            58,
            vm.focus_peaking != FocusPeakingMode::Off,
            "PEAK",
        )?;
        self.draw_header_pill(target, 584, 56, vm.zebra_enabled, "ZEB")?;
        self.draw_split_pill(target, vm.split_compare)?;
        if vm.split_compare {
            self.draw_split_badges(target)?;
        }
        self.draw_focus_reticle(target, vm.focus_point)?;

        // Electronic Level (Horizon Gauge) centered on Live View
        if vm.level_enabled {
            self.draw_electronic_level(target, vm.roll_tenths_deg)?;
        }

        // Sleek Hyperfocal / Zone-Focus distance bar just above the bottom exposure strip
        if vm.zone_focus.enabled {
            self.draw_hyperfocal_bar(target, vm)?;
        }

        // Actionable shutter-blocked or non-blocking post-shot "SAVING STILL..." banner
        self.draw_capture_state_banner(target, vm)?;

        // Live 16-bin histogram in top-right below status bar (hidden when unhooked / all-zero)
        let hx = 560;
        let hy = 54;
        if vm.histogram_bins.iter().any(|&b| b > 0) {
            Self::draw_box(target, hx, hy, 146, 54, self.bg_bar, Some(self.border))?;
            for (i, &bin) in vm.histogram_bins.iter().enumerate() {
                let bh = ((bin as u32) * 44 / 64).clamp(2, 44);
                let bar_color = if i == 0 && vm.shadow_clipping {
                    self.clip_blue
                } else if i == 15 && vm.highlight_clipping {
                    self.clip_red
                } else {
                    self.text_white
                };
                Self::draw_box(
                    target,
                    hx + 8 + (i as i32) * 8,
                    hy + 48 - bh as i32,
                    6,
                    bh,
                    bar_color,
                    None,
                )?;
            }
        }

        // Compact Battery % + Remaining Shots strip (hidden when unhooked / both 0)
        if vm.battery_pct > 0 || vm.remaining_shots > 0 {
            self.draw_battery_strip(target, hx, hy + 58, vm.battery_pct, vm.remaining_shots)?;
        }

        // Bottom exposure triangle bar (1-button direct controls)
        Self::draw_box(target, 0, 422, OSD_WIDTH, 58, self.bg_bar, None)?;

        let mut s_shutter = StackStr::<16>::new();
        let _ = write!(s_shutter, "1/{}", vm.exposure.shutter_denom);
        self.draw_pill(
            target,
            10,
            102,
            24,
            vm.direct_focus == DirectControlFocus::None,
            s_shutter.as_str(),
        )?;

        let mut s_ap = StackStr::<16>::new();
        let _ = write!(
            s_ap,
            "F{}.{}",
            vm.exposure.aperture_tenths / 10,
            vm.exposure.aperture_tenths % 10
        );
        self.draw_pill(
            target,
            120,
            124,
            148,
            vm.direct_focus == DirectControlFocus::Aperture,
            s_ap.as_str(),
        )?;

        let mut s_iso = StackStr::<16>::new();
        let _ = write!(s_iso, "ISO {}", vm.exposure.iso);
        self.draw_pill(
            target,
            260,
            148,
            278,
            vm.direct_focus == DirectControlFocus::Iso,
            s_iso.as_str(),
        )?;

        // Leica/Fuji-style EV pill with analog -3..0..+3 meter scale
        let ev_active = vm.direct_focus == DirectControlFocus::ExposureComp;
        let ev_border = if ev_active {
            self.accent_amber
        } else {
            self.border
        };
        let ev_fg = if ev_active {
            self.accent_amber
        } else {
            self.text_white
        };
        Self::draw_box(target, 424, 430, 148, 42, self.panel_bg, Some(ev_border))?;
        if ev_active {
            Self::draw_box(target, 426, 432, 4, 38, self.accent_amber, None)?;
        }
        let mut s_ev = StackStr::<16>::new();
        let sign = if vm.exposure.ev_thirds < 0 { "-" } else { "+" };
        let abs_ev = vm.exposure.ev_thirds.unsigned_abs();
        let _ = write!(
            s_ev,
            "{}EV {}{}.{}",
            if ev_active { ">" } else { "" },
            sign,
            abs_ev / 3,
            (abs_ev % 3) * 3
        );
        Self::draw_text_bg(
            target,
            if ev_active { 446 } else { 456 },
            449,
            ev_fg,
            self.panel_bg,
            s_ev.as_str(),
        )?;
        // Analog scale ticks (-3..+3 EV = 7 major ticks across x = 440..556)
        let scale_y = 459;
        Self::draw_box(target, 440, scale_y + 2, 116, 2, self.border, None)?;
        for t in 0..=6 {
            let tx = 440 + t * 19;
            let th = if t == 3 { 8 } else { 5 };
            let ty = if t == 3 { scale_y - 1 } else { scale_y };
            Self::draw_box(target, tx, ty, 2, th, self.text_muted, None)?;
        }
        // Needle position for ev_thirds in -9..=+9
        let clamped_ev = (vm.exposure.ev_thirds as i32).clamp(-9, 9);
        let needle_x = 497 + (clamped_ev * 57) / 9;
        Self::draw_box(
            target,
            needle_x - 2,
            scale_y - 2,
            4,
            9,
            self.accent_amber,
            None,
        )?;

        // Quick Menu touch trigger
        Self::draw_box(
            target,
            590,
            430,
            118,
            42,
            self.panel_bg,
            Some(self.accent_cyan),
        )?;
        Self::draw_text_bg(target, 608, 457, self.accent_cyan, self.panel_bg, "Q.LUT")?;
        Ok(())
    }

    fn render_quick_menu<D: DrawTarget<Color = Rgb888>>(
        &self,
        vm: &UiViewModel,
        target: &mut D,
    ) -> Result<(), D::Error> {
        match vm.quick_menu_mode {
            QuickMenuMode::Mode1SplitPreviewGrid => {
                // Leave left 380×480 clear for live LUT preview; draw right 340×480 Quick Menu panel.
                Self::draw_box(
                    target,
                    380,
                    0,
                    340,
                    OSD_HEIGHT,
                    self.panel_bg,
                    Some(self.border),
                )?;
                let mut hdr = StackStr::<32>::new();
                let _ = write!(hdr, "QUICK MENU  C{}", vm.active_slot + 1);
                Self::draw_text_bg(
                    target,
                    398,
                    32,
                    self.accent_amber,
                    self.panel_bg,
                    hdr.as_str(),
                )?;
                Self::draw_text(
                    target,
                    398,
                    56,
                    self.text_muted,
                    "DIAL:LUT L/R:SLOT SET:EDIT",
                )?;

                let total = vm.catalog_count;
                let visible = total.min(8);
                let scroll = if vm.active_lut_index >= visible {
                    (vm.active_lut_index + 1 - visible).min(total.saturating_sub(visible))
                } else {
                    0
                };
                for row in 0..visible {
                    let i = scroll + row;
                    let y = 76 + (row as i32) * 42;
                    let selected = i == vm.active_lut_index;
                    if selected {
                        self.draw_row_highlight(target, 396, y, 308, 36)?;
                    } else {
                        Self::draw_box(target, 396, y, 308, 36, self.panel_bg, Some(self.border))?;
                    }
                    let mut row_txt = StackStr::<32>::new();
                    let name = Self::truncate_ascii(vm.catalog_names[i].as_str(), 28);
                    let _ = write!(row_txt, "{}{}", if selected { "> " } else { "  " }, name);
                    Self::draw_text(
                        target,
                        406,
                        y + 24,
                        if selected {
                            self.accent_amber
                        } else {
                            self.text_white
                        },
                        row_txt.as_str(),
                    )?;
                }

                // Bottom parameter summary card inside split Quick Menu panel
                Self::draw_box(target, 396, 418, 308, 48, self.bg_bar, Some(self.border))?;
                let mut sum = StackStr::<40>::new();
                let _ = write!(
                    sum,
                    "OPAC:{}%  CON:{:+}  B:{}%",
                    vm.lut_params.opacity_pct, vm.lut_params.contrast, vm.lut_params.dual_blend_pct
                );
                Self::draw_text(target, 408, 448, self.accent_cyan, sum.as_str())?;
            }
            QuickMenuMode::Mode2CompactTopBar => {
                // Compact top bar (720×92) leaving live view unobstructed below.
                Self::draw_box(
                    target,
                    0,
                    0,
                    OSD_WIDTH,
                    92,
                    self.panel_bg,
                    Some(self.border),
                )?;
                let mut line1 = StackStr::<64>::new();
                let _ = write!(
                    line1,
                    "Q.MENU M2 | C{} | > {} | OPAC:{}%",
                    vm.active_slot + 1,
                    Self::truncate_ascii(vm.active_lut_name.as_str(), 18),
                    vm.lut_params.opacity_pct
                );
                Self::draw_text(target, 16, 34, self.accent_amber, line1.as_str())?;
                let mut line2 = StackStr::<64>::new();
                let _ = write!(
                    line2,
                    "CON:{:+} SAT:{:+} WB:{:+} | DIAL:LUT SET:EDIT",
                    vm.lut_params.contrast, vm.lut_params.saturation, vm.lut_params.wb_temp,
                );
                Self::draw_text(target, 16, 70, self.text_white, line2.as_str())?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_bar<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        range: (i32, i32, i32, bool),
        selected: bool,
    ) -> Result<(), D::Error> {
        let (val, min, max, bipolar) = range;
        Self::draw_box(target, x, y, w, h, self.border, None)?;
        let fill_color = if selected {
            self.accent_amber
        } else {
            self.accent_cyan
        };
        let span = (max - min).max(1);
        let clamped = val.clamp(min, max);
        if bipolar {
            let mid = x + (w / 2) as i32;
            let half_w = (w / 2) as i32;
            let max_abs = max.abs().max(min.abs()).max(1);
            let mag = ((clamped.abs() * half_w) / max_abs) as u32;
            if clamped > 0 && mag > 0 {
                Self::draw_box(target, mid, y, mag, h, fill_color, None)?;
            } else if clamped < 0 && mag > 0 {
                Self::draw_box(target, mid - mag as i32, y, mag, h, fill_color, None)?;
            }
            // Center zero tick
            Self::draw_box(target, mid - 1, y - 2, 2, h + 4, self.text_white, None)?;
        } else {
            let fill_w = (((clamped - min) * w as i32) / span) as u32;
            if fill_w > 0 {
                Self::draw_box(target, x, y, fill_w, h, fill_color, None)?;
            }
        }
        Ok(())
    }

    fn render_lut_editor<D: DrawTarget<Color = Rgb888>>(
        &self,
        vm: &UiViewModel,
        target: &mut D,
    ) -> Result<(), D::Error> {
        // Right 360×480 editor drawer; left half shows live graded image.
        Self::draw_box(
            target,
            360,
            0,
            360,
            OSD_HEIGHT,
            self.panel_bg,
            Some(self.border),
        )?;
        let mut hdr = StackStr::<16>::new();
        let _ = write!(
            hdr,
            "LUT C{}{}",
            vm.active_slot + 1,
            if vm.slot_dirty { "*" } else { " " }
        );
        Self::draw_text_bg(
            target,
            370,
            26,
            self.accent_cyan,
            self.panel_bg,
            hdr.as_str(),
        )?;

        // 16 MP CPU processing targets: Street <250 ms, Film <1 s, Darkroom otherwise.
        let ms = vm.estimated_shot_ms;
        let lat_color = if ms < 250 {
            self.af_lock_green
        } else if ms < 1000 {
            self.accent_amber
        } else {
            self.clip_red
        };
        let mut lat = StackStr::<12>::new();
        if ms < 1000 {
            let _ = write!(lat, "{ms}ms");
        } else {
            let _ = write!(lat, "{}.{}s", ms / 1000, (ms % 1000) / 100);
        }
        Self::draw_box(target, 434, 6, 80, 28, self.bg_bar, Some(lat_color))?;
        Self::draw_text_bg(target, 448, 25, lat_color, self.bg_bar, lat.as_str())?;

        self.draw_header_pill(target, 522, 56, false, "CLN")?;
        self.draw_header_pill(target, 584, 56, false, "RST")?;
        self.draw_split_pill(target, vm.split_compare)?;

        // Two-tab selector bar: [GRADE] | [FX]
        let grade_active = vm.editor_tab == EditorTab::Grade;
        Self::draw_box(
            target,
            370,
            36,
            166,
            26,
            if grade_active {
                self.bg_bar
            } else {
                self.panel_bg
            },
            Some(if grade_active {
                self.accent_cyan
            } else {
                self.border
            }),
        )?;
        Self::draw_text(
            target,
            418,
            54,
            if grade_active {
                self.accent_cyan
            } else {
                self.text_muted
            },
            "GRADE",
        )?;
        Self::draw_box(
            target,
            544,
            36,
            166,
            26,
            if !grade_active {
                self.bg_bar
            } else {
                self.panel_bg
            },
            Some(if !grade_active {
                self.accent_amber
            } else {
                self.border
            }),
        )?;
        Self::draw_text(
            target,
            584,
            54,
            if !grade_active {
                self.accent_amber
            } else {
                self.text_muted
            },
            "FX & HUD",
        )?;

        for (i, &field) in LutEditorField::fields_for_tab(vm.editor_tab)
            .iter()
            .enumerate()
        {
            let y = 68 + (i as i32) * 30;
            let selected = field == vm.editor_field;
            if selected {
                self.draw_row_highlight(target, 370, y, 340, 27)?;
            } else {
                Self::draw_box(target, 370, y, 340, 27, self.panel_bg, None)?;
            }
            let color = if selected {
                self.accent_amber
            } else {
                self.text_white
            };
            let mut lbl = StackStr::<20>::new();
            let _ = write!(lbl, "{}{}", if selected { ">" } else { " " }, field.label());
            Self::draw_text(target, 376, y + 19, color, lbl.as_str())?;

            let mut val = StackStr::<24>::new();
            let mut slider: Option<(i32, i32, i32, bool)> = None;
            let mut is_action_row = false;
            match field {
                LutEditorField::BaseLut => {
                    let _ = write!(
                        val,
                        "{}",
                        Self::truncate_ascii(vm.active_lut_name.as_str(), 18)
                    );
                }
                LutEditorField::Opacity => {
                    let _ = write!(val, "{}%", vm.lut_params.opacity_pct);
                    slider = Some((vm.lut_params.opacity_pct as i32, 0, 100, false));
                }
                LutEditorField::Contrast => {
                    let _ = write!(val, "{:+}", vm.lut_params.contrast);
                    slider = Some((vm.lut_params.contrast as i32, -100, 100, true));
                }
                LutEditorField::Highlights => {
                    let _ = write!(val, "{:+}", vm.lut_params.highlights);
                    slider = Some((vm.lut_params.highlights as i32, -100, 100, true));
                }
                LutEditorField::Shadows => {
                    let _ = write!(val, "{:+}", vm.lut_params.shadows);
                    slider = Some((vm.lut_params.shadows as i32, -100, 100, true));
                }
                LutEditorField::Saturation => {
                    let _ = write!(val, "{:+}", vm.lut_params.saturation);
                    slider = Some((vm.lut_params.saturation as i32, -100, 100, true));
                }
                LutEditorField::HueShift => {
                    let _ = write!(val, "{:+}d", vm.lut_params.hue_shift_deg);
                    slider = Some((vm.lut_params.hue_shift_deg as i32, -180, 180, true));
                }
                LutEditorField::WbTemp => {
                    let _ = write!(val, "{:+}", vm.lut_params.wb_temp);
                    slider = Some((vm.lut_params.wb_temp as i32, -100, 100, true));
                }
                LutEditorField::WbTint => {
                    let _ = write!(val, "{:+}", vm.lut_params.wb_tint);
                    slider = Some((vm.lut_params.wb_tint as i32, -100, 100, true));
                }
                LutEditorField::ColorChrome => {
                    let _ = write!(val, "{}", vm.lut_params.color_chrome.label());
                }
                LutEditorField::DualBlend => {
                    let _ = write!(val, "{}%", vm.lut_params.dual_blend_pct);
                    slider = Some((vm.lut_params.dual_blend_pct as i32, 0, 100, false));
                }
                LutEditorField::GrainAlgo => {
                    let _ = write!(val, "{}", vm.lut_params.grain_algo.label());
                }
                LutEditorField::GrainStrength => {
                    let _ = write!(val, "{}", vm.lut_params.grain_strength.label());
                }
                LutEditorField::GrainSize => {
                    let _ = write!(val, "{}", vm.lut_params.grain_size.label());
                }
                LutEditorField::EngineMode => {
                    let tag = match (vm.engine_mode, vm.resolved_engine_mode) {
                        (LutEngineMode::AutoHybrid, LutEngineMode::ModeB17_L1Cache) => {
                            "AUTO (17^3)"
                        }
                        (LutEngineMode::AutoHybrid, _) => "AUTO (ISP)",
                        (LutEngineMode::ModeA_HybridIsp, _) => "MODE A (ISP)",
                        (LutEngineMode::ModeB17_L1Cache, _) => "17^3 L1-FAST",
                        (LutEngineMode::ModeC_DualPipeline, _) => "33^3 DUAL HQ",
                        (LutEngineMode::ModeB_SoftwareNeon, _) => "33^3 SW FULL",
                    };
                    let _ = write!(val, "{}", tag);
                }
                LutEditorField::SaveCustomSlot => {
                    is_action_row = true;
                    let _ = write!(
                        val,
                        "[SET:SAVE C{}{}]",
                        vm.active_slot + 1,
                        if vm.slot_dirty { "*" } else { "" }
                    );
                }
                LutEditorField::UiPalette => {
                    let _ = write!(val, "{}", vm.ui_palette.label());
                }
                LutEditorField::Halation => {
                    let _ = write!(val, "{}", vm.lut_params.halation.label());
                }
                LutEditorField::LightLeak => {
                    let _ = write!(val, "{}", vm.lut_params.light_leak.label());
                }
                LutEditorField::DateStamp => {
                    let _ = write!(val, "{}", vm.lut_params.date_stamp.label());
                }
                LutEditorField::GlitchRack => {
                    is_action_row = true;
                    let n = vm.lut_params.glitch_rack.active_count();
                    if n == 0 {
                        let _ = write!(val, "OFF [SET:OPEN]");
                    } else {
                        let _ = write!(val, "{} ON [SET:OPEN]", n);
                    }
                }
                LutEditorField::NeuralLook => {
                    let _ = write!(val, "{}", vm.lut_params.neural_look.label());
                }
                LutEditorField::FocusPeaking => {
                    let _ = write!(val, "{}", vm.focus_peaking.label());
                }
                LutEditorField::ZoneFocus => {
                    if !vm.zone_focus.enabled {
                        let _ = write!(val, "OFF");
                    } else if vm.zone_focus.focus_dist_dm == 0 {
                        let _ = write!(val, "INF");
                    } else {
                        let _ = write!(
                            val,
                            "{}.{}m",
                            vm.zone_focus.focus_dist_dm / 10,
                            vm.zone_focus.focus_dist_dm % 10
                        );
                    }
                }
                LutEditorField::LensFocalMm => {
                    let _ = write!(val, "{}mm", vm.zone_focus.focal_len_mm);
                }
                LutEditorField::LevelGauge => {
                    let _ = write!(val, "{}", if vm.level_enabled { "ON" } else { "OFF" });
                }
            }
            if let Some(range) = slider {
                self.draw_slider_bar(target, 514, y + 10, 114, 7, range, selected)?;
                Self::draw_text(target, 638, y + 19, color, val.as_str())?;
            } else if selected && !is_action_row {
                let mut wrapped = StackStr::<24>::new();
                let _ = write!(wrapped, "< {} >", Self::truncate_ascii(val.as_str(), 16));
                Self::draw_text(target, 510, y + 19, color, wrapped.as_str())?;
            } else {
                Self::draw_text(target, 514, y + 19, color, val.as_str())?;
            }
        }
        // Bottom action hint bar clarifying linked Studio jumps, Save destination, and RST scope
        let footer = match vm.editor_field {
            LutEditorField::SaveCustomSlot => "SET:SAVE SLOT+CUBE  DIAL:SLOT",
            LutEditorField::GlitchRack => "SET:OPEN RACK  DISP:SAVE  BACK",
            LutEditorField::GrainAlgo
            | LutEditorField::GrainStrength
            | LutEditorField::GrainSize => "SET:GRAIN STUDIO  DISP:SAVE",
            LutEditorField::Halation => "SET:HALO STUDIO   DISP:SAVE",
            _ => "DIAL:<->  DISP:SAVE  RST:SLOT",
        };
        Self::draw_text(target, 374, 474, self.accent_cyan, footer)?;
        Ok(())
    }

    fn draw_capture_state_banner<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        vm: &UiViewModel,
    ) -> Result<(), D::Error> {
        match vm.capture_ui_state() {
            CaptureUiState::RollComplete { used, limit } => {
                Self::draw_box(target, 180, 52, 360, 38, self.panel_bg, Some(self.clip_red))?;
                let mut lbl = StackStr::<38>::new();
                let _ = write!(lbl, "ROLL FULL ({}/{}): NEW ROLL", used, limit);
                Self::draw_text(target, 196, 76, self.clip_red, lbl.as_str())?;
            }
            CaptureUiState::AdvanceRequired { used, limit } => {
                Self::draw_box(
                    target,
                    180,
                    52,
                    360,
                    38,
                    self.panel_bg,
                    Some(self.accent_amber),
                )?;
                let mut lbl = StackStr::<38>::new();
                let _ = write!(lbl, "ADVANCE REQUIRED ({}/{})", used, limit);
                Self::draw_text(target, 206, 76, self.accent_amber, lbl.as_str())?;
            }
            CaptureUiState::Writing => {
                let done = vm
                    .capture_total_frames
                    .saturating_sub(vm.capture_busy_frames) as u32;
                let total = vm.capture_total_frames as u32;
                let bar_w = ((done * 212) / total.max(1)).min(212);
                Self::draw_box(
                    target,
                    240,
                    52,
                    240,
                    38,
                    self.panel_bg,
                    Some(self.accent_amber),
                )?;
                let mut lbl = StackStr::<28>::new();
                let s_whole = vm.estimated_shot_ms / 1000;
                let s_tenth = (vm.estimated_shot_ms % 1000) / 100;
                let _ = write!(lbl, "WRITING STILL ~{}.{}s", s_whole, s_tenth);
                Self::draw_text(target, 250, 70, self.accent_amber, lbl.as_str())?;
                Self::draw_box(target, 254, 78, 212, 6, self.border, None)?;
                if bar_w > 0 {
                    Self::draw_box(target, 254, 78, bar_w, 6, self.accent_cyan, None)?;
                }
            }
            CaptureUiState::Ready | CaptureUiState::Saved => {}
        }
        Ok(())
    }

    fn draw_battery_strip<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        x: i32,
        y: i32,
        battery_pct: u8,
        remaining_shots: u16,
    ) -> Result<(), D::Error> {
        let pct = battery_pct.min(100);
        let fill_c = if pct <= 10 {
            self.clip_red
        } else if pct <= 20 {
            self.accent_amber
        } else {
            self.af_lock_green
        };
        Self::draw_box(target, x, y, 146, 22, self.bg_bar, Some(self.border))?;
        // Battery icon body + positive terminal nub
        Self::draw_box(target, x + 6, y + 5, 22, 12, self.panel_bg, Some(fill_c))?;
        Self::draw_box(target, x + 28, y + 8, 2, 6, fill_c, None)?;
        let fill_w = ((pct as u32 * 18) / 100).max(u32::from(pct > 0));
        if fill_w > 0 {
            Self::draw_box(target, x + 8, y + 7, fill_w, 8, fill_c, None)?;
        }
        let mut txt = StackStr::<16>::new();
        let _ = write!(txt, "{:>3}% [{}]", pct, remaining_shots.min(9999));
        Self::draw_text_bg(
            target,
            x + 34,
            y + 17,
            self.text_white,
            self.bg_bar,
            txt.as_str(),
        )?;
        Ok(())
    }

    /// Minimal Ricoh GR / Fuji-style center roll horizon bar (`roll_tenths_deg` in `-450..=+450`).
    /// Snaps green when level within `±1.0°` (`|roll| <= 10`).
    fn draw_electronic_level<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        roll_tenths_deg: i16,
    ) -> Result<(), D::Error> {
        let cx = 360i32;
        let cy = 240i32;
        let clamped = (roll_tenths_deg as i32).clamp(-450, 450);
        let is_level = clamped.abs() <= 10;
        let bar_c = if is_level {
            self.af_lock_green
        } else {
            self.accent_amber
        };
        // Outer fixed horizon reference ticks (left & right of center)
        Self::draw_box(target, cx - 72, cy - 1, 14, 2, self.text_muted, None)?;
        Self::draw_box(target, cx + 58, cy - 1, 14, 2, self.text_muted, None)?;

        // Tilted center bar rendered in 8px segments (low pixel count for fast ARM OSD budget).
        // Within the green "level" snap band (±1.0°), always draw a crisp 1-pixel horizontal line
        // so live sensor jitter of 0.1–0.9° cannot make the centered bar look 2px tall on silicon.
        // Out-of-level segments stay 2px high so the slope remains visible without stair-stepping.
        // slope ≈ tan(deg) ≈ roll_tenths * (pi / 1800) ≈ (roll_tenths * 29) >> 14
        let slope_q14 = clamped * 29;
        let mut dx = -48i32;
        while dx < 48 {
            if is_level {
                Self::draw_box(target, cx + dx, cy, 8, 1, bar_c, None)?;
            } else {
                let mid = dx + 4;
                let dy = (mid * slope_q14) >> 14;
                Self::draw_box(target, cx + dx, cy + dy - 1, 8, 2, bar_c, None)?;
            }
            dx += 8;
        }
        Ok(())
    }

    fn draw_hyperfocal_bar<D: DrawTarget<Color = Rgb888>>(
        &self,
        target: &mut D,
        vm: &UiViewModel,
    ) -> Result<(), D::Error> {
        let (h_dm, near_dm, far_dm) = vm.zone_focus.dof_bracket_dm(vm.exposure.aperture_tenths);
        Self::draw_box(target, 10, 402, 700, 22, self.bg_bar, Some(self.border))?;

        let mut txt = StackStr::<40>::new();
        if far_dm == 0 {
            let _ = write!(
                txt,
                "{}mm DOF {}.{}m-INF (H:{}.{}m)",
                vm.zone_focus.focal_len_mm,
                near_dm / 10,
                near_dm % 10,
                h_dm / 10,
                h_dm % 10
            );
        } else {
            let _ = write!(
                txt,
                "{}mm DOF {}.{}-{}.{}m (H:{}.{}m)",
                vm.zone_focus.focal_len_mm,
                near_dm / 10,
                near_dm % 10,
                far_dm / 10,
                far_dm % 10,
                h_dm / 10,
                h_dm % 10
            );
        }
        Self::draw_text_bg(
            target,
            18,
            418,
            self.af_lock_green,
            self.bg_bar,
            txt.as_str(),
        )?;

        // Visual logarithmic-feel distance track (x = 390..696, w = 306px, 0.5m..INF)
        let track_x = 390i32;
        let track_w = 306i32;
        let dm_to_x = |dm: u16| -> i32 {
            if dm == 0 {
                return track_x + track_w;
            }
            // Map 5..=100 dm smoothly onto 0..=track_w
            let clamped = (dm as i32).clamp(5, 100);
            track_x + ((clamped - 5) * track_w) / 95
        };
        Self::draw_box(target, track_x, 411, track_w as u32, 4, self.border, None)?;
        let nx = dm_to_x(near_dm);
        let fx = dm_to_x(far_dm).max(nx + 4);
        Self::draw_box(
            target,
            nx,
            409,
            (fx - nx).max(4) as u32,
            8,
            self.accent_cyan,
            None,
        )?;
        let foc_x = dm_to_x(vm.zone_focus.focus_dist_dm);
        Self::draw_box(target, foc_x - 2, 407, 4, 12, self.accent_amber, None)?;
        Ok(())
    }

    fn render_studio<D: DrawTarget<Color = Rgb888>>(
        &self,
        vm: &UiViewModel,
        target: &mut D,
    ) -> Result<(), D::Error> {
        use gm1_ui_core::studio::{Studio, LABELS, PAGES};
        let page = vm.studio_cursor / 10;
        Self::draw_box(target, 360, 0, 360, 480, self.panel_bg, Some(self.border))?;
        self.draw_header_pill(target, 370, 76, false, "BACK")?;
        let mut title = StackStr::<32>::new();
        let _ = write!(title, "{} {}/{} >", PAGES[page], page + 1, PAGES.len());
        Self::draw_text(target, 460, 26, self.accent_cyan, title.as_str())?;
        for (row, label) in LABELS[page].iter().enumerate() {
            let cursor = page * 10 + row;
            let y = 40 + 40 * row as i32;
            let selected = cursor == vm.studio_cursor;
            let color = if selected {
                self.accent_amber
            } else {
                self.text_muted
            };
            if selected {
                self.draw_row_highlight(target, 366, y, 348, 38)?;
            } else {
                Self::draw_box(target, 366, y, 348, 38, self.panel_bg, None)?;
            }
            let mut row_lbl = StackStr::<22>::new();
            let _ = write!(row_lbl, "{}{}", if selected { ">" } else { " " }, label);
            let mut val_buf = StackStr::<24>::new();
            let mut is_action = false;
            if (176..=179).contains(&cursor) {
                let val_str = match cursor {
                    176 => vm.ext.grain_texture.label(),
                    177 => vm.ext.grain_texture_strength.label(),
                    178 => vm.ext.diffusion_profile.label(),
                    179 => vm.ext.diffusion_grade.label(),
                    _ => "",
                };
                let _ = write!(val_buf, "{}", val_str);
            } else if (180..=189).contains(&cursor) {
                match cursor {
                    180 => {
                        let _ = write!(val_buf, "{}", vm.ext.film_stock.label());
                    }
                    181 => {
                        let _ = write!(val_buf, "{:+} EV", vm.ext.film_push_pull);
                    }
                    182 => {
                        let _ = write!(val_buf, "{}", vm.ext.dev_process.label());
                    }
                    183 => {
                        let _ = write!(val_buf, "{}", vm.ext.print_response.label());
                    }
                    184 => {
                        let _ = write!(val_buf, "{}", vm.ext.lens_profile.label());
                    }
                    185 => {
                        let s = match vm.ext.aspect_ratio {
                            None => "OFF",
                            Some(ar) => ar.label(),
                        };
                        let _ = write!(val_buf, "{}", s);
                    }
                    186 => {
                        let _ = write!(val_buf, "{}", vm.ext.reactive.patch.label());
                    }
                    187 => {
                        let _ = write!(val_buf, "{}%", vm.ext.reactive.intensity);
                    }
                    188 => {
                        let _ = write!(val_buf, "{}", vm.ext.reactive.decay);
                    }
                    189 => {
                        let rack = vm.ext.extreme_rack();
                        let s = if !rack.is_active() {
                            "OFF"
                        } else {
                            gm1_lut::glitch_fx::CuratedPatch::ALL
                                .iter()
                                .find(|&&p| {
                                    let mut probe = gm1_lut::glitch_fx::ExtremeRack::default();
                                    probe.load_patch(p);
                                    probe.stages == rack.stages
                                })
                                .map(|p| p.label())
                                .unwrap_or("CUSTOM")
                        };
                        let _ = write!(val_buf, "{}", s);
                    }
                    _ => {}
                }
            } else if let Some(i) = Studio::setting_index(cursor) {
                if i == 158 {
                    is_action = true;
                    let _ = write!(val_buf, "[SET:RAND]");
                } else if i == 163 {
                    is_action = true;
                    let _ = write!(val_buf, "[SET:ADV]");
                } else if i == 164 {
                    is_action = true;
                    let _ = write!(val_buf, "[SET:NEW]");
                } else {
                    let v = vm.studio.0[i];
                    if let Some(name) = Studio::choices(i).get(v as usize) {
                        let _ = write!(val_buf, "{}", name);
                    } else if gm1_lut::darkroom::centered(i)
                        || (Studio::HALATION_GAIN..=Studio::HALATION_STREAK).contains(&i)
                    {
                        let _ = write!(val_buf, "{:+}", i16::from(v) - 8);
                    } else {
                        let _ = write!(val_buf, "{}", v);
                    }
                }
            } else {
                continue;
            }
            Self::draw_text(target, 372, y + 24, color, row_lbl.as_str())?;
            if selected && !is_action {
                let mut wrapped = StackStr::<24>::new();
                let _ = write!(
                    wrapped,
                    "< {} >",
                    Self::truncate_ascii(val_buf.as_str(), 12)
                );
                Self::draw_text(target, 558, y + 24, color, wrapped.as_str())?;
            } else {
                Self::draw_text(target, 566, y + 24, color, val_buf.as_str())?;
            }
        }
        let mut hint_buf = StackStr::<32>::new();
        let hint_color = if (170..=174).contains(&vm.studio_cursor) {
            if vm.lut_params.halation == gm1_lut::HalationMode::Off {
                let _ = write!(hint_buf, "HALO:OFF [Q/TAP:ON]");
                self.accent_amber
            } else {
                let _ = write!(
                    hint_buf,
                    "HALO:{} [Q:OFF]",
                    Self::truncate_ascii(vm.lut_params.halation.label(), 8)
                );
                self.af_lock_green
            }
        } else if (175..=177).contains(&vm.studio_cursor) {
            let grain_on = vm.lut_params.grain_algo != GrainAlgorithm::Off
                && vm.lut_params.grain_strength != GrainStrength::Off;
            if !grain_on {
                let _ = write!(hint_buf, "GRAIN:OFF [Q/TAP:ON]");
                self.accent_amber
            } else {
                let _ = write!(
                    hint_buf,
                    "GRAIN:{} [Q:OFF]",
                    Self::truncate_ascii(vm.lut_params.grain_algo.label(), 8)
                );
                self.af_lock_green
            }
        } else if page == 15 && vm.studio.0[Studio::BRACKET] > 0 {
            let _ = write!(hint_buf, "BRACKET:ISOLATED LOOKS");
            self.accent_amber
        } else {
            let s = match Studio::setting_index(vm.studio_cursor) {
                Some(158) => "SET:RANDOM  DISP:PG",
                Some(163) => "SET:ADVANCE DISP:PG",
                Some(164) => "SET:NEW ROLL DISP:PG",
                _ => "SET:RST VAL DISP:PG",
            };
            let _ = write!(hint_buf, "{}", s);
            self.accent_cyan
        };
        Self::draw_text(target, 374, 466, hint_color, hint_buf.as_str())?;
        Self::draw_box(target, 632, 446, 80, 28, self.bg_bar, Some(self.border))?;
        Self::draw_text_bg(target, 642, 466, self.accent_amber, self.bg_bar, "RST PG")
    }

    fn render_lab<D: DrawTarget<Color = Rgb888>>(
        &self,
        vm: &UiViewModel,
        target: &mut D,
    ) -> Result<(), D::Error> {
        use gm1_lut::lab::{Lab, LABELS, PAGES};
        let page = vm.lab_cursor / 10;
        Self::draw_box(target, 360, 0, 360, 480, self.panel_bg, Some(self.border))?;
        self.draw_header_pill(target, 370, 76, false, "BACK")?;
        let mut heading = StackStr::<32>::new();
        let _ = write!(heading, "{}  {}/{} >", PAGES[page], page + 1, PAGES.len());
        Self::draw_text(target, 460, 26, self.accent_cyan, heading.as_str())?;
        for (row, label) in LABELS[page].iter().enumerate() {
            let i = page * 10 + row;
            let y = 40 + 40 * row as i32;
            let selected = i == vm.lab_cursor;
            let v = vm.lab.get(i);
            let color = if selected {
                self.accent_amber
            } else {
                self.text_muted
            };
            if selected {
                self.draw_row_highlight(target, 366, y, 348, 38)?;
            } else {
                Self::draw_box(target, 366, y, 348, 38, self.panel_bg, None)?;
            }
            let mut row_lbl = StackStr::<22>::new();
            let _ = write!(row_lbl, "{}{}", if selected { ">" } else { " " }, label);
            Self::draw_text(target, 372, y + 24, color, row_lbl.as_str())?;
            let mut value = StackStr::<20>::new();
            if i == 52 && vm.lab.roll_length() != 0 {
                let len = vm.lab.roll_length();
                let _ = write!(value, "{:02}/{}", vm.roll_shot % len + 1, len);
            } else if let Some(name) = Lab::choices(i).get(v as usize) {
                let _ = write!(value, "{}", name);
            } else {
                let _ = write!(value, "{:02}", v);
            }
            if selected {
                let mut wrapped = StackStr::<22>::new();
                let _ = write!(wrapped, "< {} >", Self::truncate_ascii(value.as_str(), 12));
                Self::draw_text(target, 558, y + 24, color, wrapped.as_str())?;
            } else {
                Self::draw_text(target, 565, y + 24, color, value.as_str())?;
            }
        }
        let q_lbl = match vm.preview_quality {
            gm1_lut::lab::Quality::Live => "LIVE:BASE",
            gm1_lut::lab::Quality::Enhanced => "ENH:180P",
            gm1_lut::lab::Quality::Proof => "PROOF:FULL",
        };
        Self::draw_text(target, 372, 466, self.accent_cyan, q_lbl)?;
        Self::draw_text(target, 534, 466, self.text_white, "STUDIO")?;
        Self::draw_box(target, 632, 446, 80, 28, self.bg_bar, Some(self.border))?;
        Self::draw_text_bg(target, 638, 466, self.accent_amber, self.bg_bar, "RST LAB")?;
        Ok(())
    }

    fn render_glitch_rack<D: DrawTarget<Color = Rgb888>>(
        &self,
        vm: &UiViewModel,
        target: &mut D,
    ) -> Result<(), D::Error> {
        use gm1_lut::GlitchLayer;
        use gm1_ui_core::GlitchRackTab;

        // Right 360×480 two-tab 12-stage modular Glitch Rack drawer; left half shows live preview.
        Self::draw_box(
            target,
            360,
            0,
            360,
            OSD_HEIGHT,
            self.panel_bg,
            Some(self.border),
        )?;

        // Header: title + [CLR] + [A|B]
        Self::draw_text_bg(
            target,
            374,
            26,
            self.accent_cyan,
            self.panel_bg,
            "GLITCH RACK",
        )?;
        self.draw_header_pill(target, 508, 70, false, "LAB")?;
        self.draw_header_pill(target, 584, 56, false, "CLR")?;
        self.draw_split_pill(target, vm.split_compare)?;

        let rack = vm.lut_params.glitch_rack;

        // Instrument Bar (y = 36..62): 1-tap PATCH cycler + [DRIFT] live-mutate toggle
        let patch = rack.matched_patch();
        Self::draw_box(
            target,
            370,
            36,
            228,
            26,
            self.bg_bar,
            Some(if rack.is_active() {
                self.accent_amber
            } else {
                self.border
            }),
        )?;
        let mut patch_lbl = StackStr::<24>::new();
        let _ = write!(patch_lbl, "PATCH: {}", patch.label());
        Self::draw_text_bg(
            target,
            378,
            54,
            if rack.is_active() {
                self.accent_amber
            } else {
                self.text_muted
            },
            self.bg_bar,
            patch_lbl.as_str(),
        )?;

        let drift_c = if rack.live_drift {
            self.accent_amber
        } else {
            self.text_muted
        };
        Self::draw_box(
            target,
            604,
            36,
            106,
            26,
            self.bg_bar,
            Some(if rack.live_drift {
                self.accent_amber
            } else {
                self.border
            }),
        )?;
        Self::draw_text_bg(
            target,
            614,
            54,
            drift_c,
            self.bg_bar,
            if rack.live_drift { "DRIFT ON" } else { "DRIFT" },
        )?;

        // Two-Tab Bar (y = 66..92): [DIGITAL] | [ANALOG]
        let tabs = [
            (GlitchRackTab::Digital, 370u32, 100u32, "DIGITAL"),
            (GlitchRackTab::Analog, 478, 160, "ANALOG"),
            (GlitchRackTab::Warp, 646, 64, "WARP"),
        ];
        for (tab, tx, tw, label) in tabs {
            let active = vm.glitch_rack_tab == tab;
            Self::draw_box(
                target,
                tx as i32,
                66,
                tw,
                26,
                if active { self.bg_bar } else { self.panel_bg },
                Some(if active {
                    self.accent_cyan
                } else {
                    self.border
                }),
            )?;
            Self::draw_text_bg(
                target,
                tx as i32 + if tw > 80 { 22 } else { 12 },
                84,
                if active {
                    self.accent_cyan
                } else {
                    self.text_muted
                },
                if active { self.bg_bar } else { self.panel_bg },
                label,
            )?;
        }

        // Rack cards for the active tab (Digital: 8 × 36px, Analog: 10 × 28px; both end <= 386)
        let row_step = vm.glitch_rack_tab.row_step() as i32;
        let (card_h, dot_dy, dot_h, text_dy, slider_dy): (u32, i32, u32, i32, i32) =
            if row_step >= 34 {
                (33, 10, 12, 23, 13)
            } else {
                (26, 7, 12, 19, 9)
            };
        for (i, &layer) in vm.glitch_rack_tab.layers().iter().enumerate() {
            let y = 98 + (i as i32) * row_step;
            let selected = layer == vm.glitch_rack_layer;
            let active = rack.is_layer_on(layer);
            let amt = rack.amounts[layer.index()];

            let border_c = if selected {
                self.accent_amber
            } else if active {
                self.accent_cyan
            } else {
                self.border
            };
            Self::draw_box(target, 370, y, 340, card_h, self.bg_bar, Some(border_c))?;
            if selected {
                Self::draw_box(target, 372, y + 2, 4, card_h - 4, self.accent_amber, None)?;
            }

            // ON/OFF indicator dot
            Self::draw_box(
                target,
                380,
                y + dot_dy,
                10,
                dot_h,
                if active {
                    self.accent_cyan
                } else {
                    self.border
                },
                None,
            )?;

            let title_c = if selected {
                self.accent_amber
            } else if active {
                self.text_white
            } else {
                self.text_muted
            };
            let mut layer_lbl = StackStr::<16>::new();
            let _ = write!(
                layer_lbl,
                "{}{}",
                if selected { ">" } else { " " },
                layer.label()
            );
            Self::draw_text_bg(
                target,
                394,
                y + text_dy,
                title_c,
                self.bg_bar,
                layer_lbl.as_str(),
            )?;

            self.draw_slider_bar(
                target,
                528,
                y + slider_dy,
                132,
                8,
                (amt as i32, 0, 100, false),
                selected || active,
            )?;

            let mut pct = StackStr::<8>::new();
            let _ = write!(pct, "{:>3}%", amt);
            Self::draw_text_bg(target, 666, y + text_dy, title_c, self.bg_bar, pct.as_str())?;
        }

        // Active signal-chain summary bar (y = 390..418)
        let mut chain = StackStr::<36>::new();
        let mut first = true;
        for layer in GlitchLayer::ALL {
            if rack.is_layer_on(layer) {
                if !first {
                    let _ = write!(chain, "+");
                }
                let _ = write!(chain, "{}", layer.short_tag());
                first = false;
            }
        }
        if first {
            let _ = write!(chain, "BYPASS (TAP STAGE OR PATCH)");
        }
        Self::draw_box(target, 370, 390, 340, 26, self.bg_bar, Some(self.border))?;
        Self::draw_text_bg(
            target,
            378,
            408,
            if rack.is_active() {
                self.af_lock_green
            } else {
                self.text_muted
            },
            self.bg_bar,
            chain.as_str(),
        )?;

        // Footer bar (y = 426..466): [< BACK] + #SEED + [REROLL SEED]
        Self::draw_box(target, 370, 426, 104, 40, self.bg_bar, Some(self.border))?;
        Self::draw_text_bg(target, 384, 452, self.text_white, self.bg_bar, "< BACK")?;

        let mut seed_lbl = StackStr::<16>::new();
        let _ = write!(seed_lbl, "#{:04X}", rack.seed);
        Self::draw_text_bg(
            target,
            486,
            452,
            self.text_muted,
            self.panel_bg,
            seed_lbl.as_str(),
        )?;

        Self::draw_box(
            target,
            552,
            426,
            158,
            40,
            self.bg_bar,
            Some(self.accent_amber),
        )?;
        Self::draw_text_bg(
            target,
            574,
            452,
            self.accent_amber,
            self.bg_bar,
            "REROLL SEED",
        )?;
        Ok(())
    }
}

/// Pluggable HUD & Startup-Splash Theme (`720×480` OSD), styled by `vm.ui_palette`.
#[derive(Debug, Clone, Copy, Default)]
pub struct MinimalHighContrastTheme;

impl ThemeRenderer for MinimalHighContrastTheme {
    fn render<D>(&self, vm: &UiViewModel, target: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb888>,
    {
        if vm.shell_mode == ShellMode::StockFallbackMode {
            // OSD suppression lifted; draw nothing over native Panasonic menus.
            return Ok(());
        }
        let colors = ThemeColors::for_palette(vm.ui_palette);
        match vm.active_screen {
            ActiveScreen::StartupSplash => {
                splash::render_startup_splash(vm.splash_frame, vm.ui_palette, target)
            }
            ActiveScreen::LiveViewHud => colors.render_live_view(vm, target),
            ActiveScreen::LutQuickMenu => colors.render_quick_menu(vm, target),
            ActiveScreen::LutEditorScreen => colors.render_lut_editor(vm, target),
            ActiveScreen::GlitchRackScreen => colors.render_glitch_rack(vm, target),
            ActiveScreen::AnalogLab => colors.render_lab(vm, target),
            ActiveScreen::Studio => colors.render_studio(vm, target),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;
    use gm1_ui_core::{HardwareEvent, PhysicalButton, UiController};

    struct TestOsdBuffer {
        pixels: Vec<Rgb888>,
        drawn_pixels: usize,
    }

    impl TestOsdBuffer {
        fn new() -> Self {
            Self {
                pixels: vec![Rgb888::BLACK; (OSD_WIDTH * OSD_HEIGHT) as usize],
                drawn_pixels: 0,
            }
        }
    }

    impl OriginDimensions for TestOsdBuffer {
        fn size(&self) -> Size {
            Size::new(OSD_WIDTH, OSD_HEIGHT)
        }
    }

    impl DrawTarget for TestOsdBuffer {
        type Color = Rgb888;
        type Error = core::convert::Infallible;

        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Pixel<Self::Color>>,
        {
            for Pixel(pt, color) in pixels {
                if pt.x >= 0 && pt.y >= 0 && (pt.x as u32) < OSD_WIDTH && (pt.y as u32) < OSD_HEIGHT
                {
                    let idx = (pt.y as u32 * OSD_WIDTH + pt.x as u32) as usize;
                    self.pixels[idx] = color;
                    self.drawn_pixels += 1;
                }
            }
            Ok(())
        }
    }

    #[test]
    fn test_theme_renders_all_screens_and_respects_stock_fallback() {
        let theme = MinimalHighContrastTheme;
        let mut ui = UiController::default();
        ui.set_catalog(&["STANDARD", "KODAK_2383"]);

        // 1. LiveViewHud draws telemetry
        let mut buf = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf).unwrap();
        assert!(buf.drawn_pixels > 50_000);

        // 2. LutQuickMenu Mode 1
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Fn2QMenu));
        let mut buf_q1 = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_q1).unwrap();
        assert!(buf_q1.drawn_pixels > 100_000);

        // 3. LutQuickMenu Mode 2
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::Display));
        let mut buf_q2 = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_q2).unwrap();
        assert!(buf_q2.drawn_pixels > 50_000);
        assert_ne!(buf_q1.pixels, buf_q2.pixels);

        // 4. LutEditorScreen
        ui.handle_event(HardwareEvent::ButtonPress(PhysicalButton::MenuSet));
        let mut buf_ed = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_ed).unwrap();
        assert!(buf_ed.drawn_pixels > 100_000);

        // 5. StartupSplash 16-bit pixel-art animation renders full 720x480 and animates across frames
        ui.start_splash();
        let mut buf_s0 = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_s0).unwrap();
        assert_eq!(buf_s0.drawn_pixels, (OSD_WIDTH * OSD_HEIGHT) as usize);
        for _ in 0..16 {
            ui.tick_splash();
        }
        let mut buf_s6 = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_s6).unwrap();
        assert_ne!(buf_s0.pixels, buf_s6.pixels);

        // Switching UiPalette changes both StartupSplash and LiveViewHud colors
        ui.cycle_ui_palette();
        assert_eq!(ui.view_model().ui_palette, UiPalette::ClassicHighContrast);
        let mut buf_s6_classic = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_s6_classic).unwrap();
        assert_ne!(buf_s6.pixels, buf_s6_classic.pixels);

        // 6. StockFallbackMode draws 0 pixels
        ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Fn1));
        let mut buf_fb = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_fb).unwrap();
        assert_eq!(buf_fb.drawn_pixels, 0);
    }

    #[test]
    fn test_fast_draw_text_bg_bit_exact_parity_with_embedded_graphics() {
        let fg = Rgb888::new(255, 196, 36);
        let bg = Rgb888::new(18, 14, 30);
        // Verify all 95 printable ASCII characters (0x20..=0x7E) pixel-for-pixel
        let mut all_ascii = [0u8; 95];
        for (i, b) in all_ascii.iter_mut().enumerate() {
            *b = 0x20u8 + i as u8;
        }
        for chunk in all_ascii.chunks(32) {
            let s = core::str::from_utf8(chunk).unwrap();
            let mut fast_buf = TestOsdBuffer::new();
            let mut ref_buf = TestOsdBuffer::new();
            ThemeColors::draw_text_bg(&mut fast_buf, 16, 40, fg, bg, s).unwrap();
            let style = embedded_graphics::mono_font::MonoTextStyleBuilder::new()
                .font(&FONT_9X18_BOLD)
                .text_color(fg)
                .background_color(bg)
                .build();
            embedded_graphics::text::Text::new(s, Point::new(16, 40), style)
                .draw(&mut ref_buf)
                .unwrap();
            assert_eq!(
                fast_buf.pixels, ref_buf.pixels,
                "fast draw_text_bg diverged from FONT_9X18_BOLD on '{s}'"
            );
        }
    }

    #[test]
    fn test_fast_draw_text_fg_bit_exact_parity_with_embedded_graphics() {
        let fg = Rgb888::new(255, 196, 36);
        let mut all_ascii = [0u8; 95];
        for (i, b) in all_ascii.iter_mut().enumerate() {
            *b = 0x20u8 + i as u8;
        }
        for chunk in all_ascii.chunks(32) {
            let s = core::str::from_utf8(chunk).unwrap();
            let mut fast_buf = TestOsdBuffer::new();
            let mut ref_buf = TestOsdBuffer::new();
            // Pre-fill with a non-zero pattern to prove transparent pixels are untouched.
            fast_buf.pixels.fill(Rgb888::new(0x11, 0x22, 0x33));
            ref_buf.pixels.fill(Rgb888::new(0x11, 0x22, 0x33));
            ThemeColors::draw_text(&mut fast_buf, 16, 40, fg, s).unwrap();
            let style = embedded_graphics::mono_font::MonoTextStyleBuilder::new()
                .font(&FONT_9X18_BOLD)
                .text_color(fg)
                .build();
            embedded_graphics::text::Text::new(s, Point::new(16, 40), style)
                .draw(&mut ref_buf)
                .unwrap();
            assert_eq!(
                fast_buf.pixels, ref_buf.pixels,
                "fast draw_text diverged from FONT_9X18_BOLD on '{s}'"
            );
        }
    }

    #[test]
    fn p0_both_palettes_hud_densities_long_names_and_first_last_rows_render_cleanly() {
        let mut ui = UiController::default();
        ui.set_catalog(&[
            "TWENTY_FOUR_CHAR_LUTNAME",
            "CLASSIC_NEG_LONG_VARIANT",
            "PORTRA_400_WARM_STUDIO_1",
        ]);
        ui.set_custom_slot_name("TWENTY_FOUR_CHAR_LUTNAME");

        for palette in [UiPalette::StormTwilight, UiPalette::ClassicHighContrast] {
            ui.config.ui_palette = palette;
            ui.active_screen = ActiveScreen::LiveViewHud;
            // LiveView: Full, Minimal, Clean + each direct_focus target
            for density in [HudDensity::Full, HudDensity::Minimal, HudDensity::Clean] {
                ui.hud_density = density;
                for focus in [
                    DirectControlFocus::None,
                    DirectControlFocus::Aperture,
                    DirectControlFocus::Iso,
                    DirectControlFocus::ExposureComp,
                ] {
                    ui.direct_focus = focus;
                    let mut buf = TestOsdBuffer::new();
                    MinimalHighContrastTheme
                        .render(&ui.view_model(), &mut buf)
                        .unwrap();
                    if density == HudDensity::Clean {
                        assert_eq!(buf.drawn_pixels, 0, "Clean HUD must draw 0 pixels");
                    } else {
                        assert!(buf.drawn_pixels > 0);
                    }
                }
            }
            ui.hud_density = HudDensity::Full;

            // Quick Menu Mode 1 & Mode 2
            ui.active_screen = ActiveScreen::LutQuickMenu;
            for mode in [
                QuickMenuMode::Mode1SplitPreviewGrid,
                QuickMenuMode::Mode2CompactTopBar,
            ] {
                ui.config.quick_menu_mode = mode;
                let mut buf = TestOsdBuffer::new();
                MinimalHighContrastTheme
                    .render(&ui.view_model(), &mut buf)
                    .unwrap();
                assert!(buf.drawn_pixels > 0);
            }

            // Editor first and last rows on both tabs
            ui.active_screen = ActiveScreen::LutEditorScreen;
            for (tab, field) in [
                (EditorTab::Grade, LutEditorField::BaseLut),
                (EditorTab::Grade, LutEditorField::SaveCustomSlot),
                (EditorTab::Fx, LutEditorField::GrainAlgo),
                (EditorTab::Fx, LutEditorField::UiPalette),
            ] {
                ui.editor_tab = tab;
                ui.editor_field = field;
                let mut buf = TestOsdBuffer::new();
                MinimalHighContrastTheme
                    .render(&ui.view_model(), &mut buf)
                    .unwrap();
                assert!(buf.drawn_pixels > 0);
            }

            // Studio first row, action rows (Randomize/Advance/New roll), and last row
            ui.active_screen = ActiveScreen::Studio;
            for cursor in [0u8, 158, 163, 164, 189] {
                ui.studio_cursor = cursor;
                let mut buf = TestOsdBuffer::new();
                MinimalHighContrastTheme
                    .render(&ui.view_model(), &mut buf)
                    .unwrap();
                assert!(buf.drawn_pixels > 0);
            }

            // Analog Lab first and last rows
            ui.active_screen = ActiveScreen::AnalogLab;
            for cursor in [0u8, 59] {
                ui.lab_cursor = cursor;
                let mut buf = TestOsdBuffer::new();
                MinimalHighContrastTheme
                    .render(&ui.view_model(), &mut buf)
                    .unwrap();
                assert!(buf.drawn_pixels > 0);
            }

            // Stock fallback always yields 0 custom overlay pixels
            ui.shell_mode = ShellMode::StockFallbackMode;
            let mut fb = TestOsdBuffer::new();
            MinimalHighContrastTheme
                .render(&ui.view_model(), &mut fb)
                .unwrap();
            assert_eq!(fb.drawn_pixels, 0);
            ui.shell_mode = ShellMode::CustomShellActive;
        }
    }
}

/// Height in pixels of the non-intrusive live GM-STORM1 HUD top banner.
pub const LIVE_HUD_BANNER_HEIGHT: usize = 32;

/// Renders a crisp 32-pixel-tall GM-STORM1 live HUD top bar directly onto a validated camera
/// OSD framebuffer (either 32-bit ARGB8888 `bpp == 4` or 16-bit `bpp == 2`), using the live
/// width/height/stride reported by Panasonic's `AVIO_PLANE_SetGfxDisplaySource` (`0x7bce16a7`).
///
/// # Safety
/// `fb_ptr` must point to at least `h.min(LIVE_HUD_BANNER_HEIGHT) * stride` writable bytes,
/// with `stride >= w * bpp` and `bpp` in `{2, 4}`.
#[inline(never)]
pub unsafe fn render_live_hud_banner(
    fb_ptr: *mut u8,
    w: usize,
    h: usize,
    stride: usize,
    bpp: usize,
    style_label: &str,
    recipe_label: &str,
) -> u32 {
    const FONT_9X18_RAW: &[u8; 1944] = include_bytes!("font_9x18_bold.raw");
    const GLYPH_W: usize = 9;
    const GLYPH_H: usize = 18;
    const CHARS_PER_ROW: usize = 16;
    const STRIDE_BYTES: usize = (CHARS_PER_ROW * GLYPH_W) / 8;

    let bar_h = h.min(LIVE_HUD_BANNER_HEIGHT);
    if fb_ptr.is_null() || w == 0 || bar_h == 0 || (bpp != 2 && bpp != 4) || stride < w * bpp {
        return 0;
    }

    let put_px = |x: usize, y: usize, argb: u32, px16: u16| {
        if x < w && y < bar_h {
            let off = y * stride + x * bpp;
            if bpp == 4 {
                core::ptr::write_unaligned(fb_ptr.add(off).cast::<u32>(), argb);
            } else {
                core::ptr::write_unaligned(fb_ptr.add(off).cast::<u16>(), px16);
            }
        }
    };

    // 1. Fill top bar with translucent charcoal and a 2-pixel bright amber bottom accent line.
    for y in 0..bar_h {
        let is_accent = y + 2 >= bar_h;
        let argb = if is_accent { 0xFFFF_B000 } else { 0xE81C_1C24 };
        let px16 = if is_accent { 0xFFB0 } else { 0xF223 };
        for x in 0..w {
            put_px(x, y, argb, px16);
        }
    }

    // 2. Blit bold 9x18 ASCII text using the already-embedded `FONT_9X18_RAW`.
    let draw_str = |start_x: usize, top_y: usize, text: &str, argb: u32, px16: u16| -> usize {
        let mut cx = start_x;
        for b in text.bytes() {
            if cx + GLYPH_W > w {
                break;
            }
            let idx = if (0x20..=0x7E).contains(&b) {
                (b - 0x20) as usize
            } else {
                (b'?' - 0x20) as usize
            };
            let gx_px = (idx & (CHARS_PER_ROW - 1)) * GLYPH_W;
            let gy_px = (idx / CHARS_PER_ROW) * GLYPH_H;
            let byte_x = gx_px >> 3;
            let bit_shift = (gx_px & 7) as u32;
            for row in 0..GLYPH_H {
                let py = top_y + row;
                if py >= bar_h {
                    break;
                }
                let off = (gy_px + row) * STRIDE_BYTES + byte_x;
                let mut bits = (u16::from_be_bytes([FONT_9X18_RAW[off], FONT_9X18_RAW[off + 1]])
                    << bit_shift)
                    & 0xFF80;
                while bits != 0 {
                    let col = bits.leading_zeros() as usize;
                    bits &= !(0x8000u16 >> col);
                    put_px(cx + col, py, argb, px16);
                }
            }
            cx += GLYPH_W;
        }
        cx
    };

    let text_y = bar_h.saturating_sub(GLYPH_H + 2) / 2;
    let x1 = draw_str(12, text_y, "GM-STORM1", 0xFFFF_B000, 0xFFB0);
    let x2 = draw_str(x1 + 14, text_y, style_label, 0xFFFF_FFFF, 0xFFFF);
    let x3 = draw_str(x2, text_y, ": ", 0xFFB0_B0B8, 0xFCCC);
    draw_str(x3, text_y, recipe_label, 0xFFFF_FFFF, 0xFFFF);
    (w * bar_h) as u32
}

/// Clears Panasonic's live LCD OSD framebuffer to fully transparent
/// (`0x0000_0080` silicon-verified 32-bit transparent word, or `0x0000` in 16-bit)
/// when exiting the GM-STORM1 interactive shell so Live View returns cleanly.
///
/// # Safety
/// `fb_ptr` must point to at least `h * stride` writable bytes with `stride >= w * bpp`.
#[inline(never)]
pub unsafe fn clear_live_plane_transparent(
    fb_ptr: *mut u8,
    w: usize,
    h: usize,
    stride: usize,
    bpp: usize,
) {
    if fb_ptr.is_null() || w == 0 || h == 0 || (bpp != 2 && bpp != 4) || stride < w * bpp {
        return;
    }
    if bpp == 4 {
        // VG_sRGBA_8888 (0xRRGGBBAA): alpha=0x00 (0x0000_0000) is 100% undimmed transparent
        // Live View (0x0000_0080 was 50% translucent black from Panasonic's bottom exposure bar).
        let aligned4 = (fb_ptr as usize & 3) == 0 && (stride & 3) == 0;
        for y in 0..h {
            let row = fb_ptr.add(y * stride);
            if aligned4 {
                core::slice::from_raw_parts_mut(row.cast::<u32>(), w).fill(0x0000_0000);
            } else {
                for x in 0..w {
                    core::ptr::write_unaligned(row.add(x * 4).cast::<u32>(), 0x0000_0000);
                }
            }
        }
    } else {
        let row_bytes = w * bpp;
        for y in 0..h {
            fb_ptr.add(y * stride).write_bytes(0, row_bytes);
        }
    }
}

/// Renders a compact 28px-tall top-left `VG_sRGBA_8888` hardware key-code diagnostic strip
/// (`0x0000_0000`..`440×28`) for pass-through button/dial probing on physical DMC-GM1 silicon.
///
/// # Safety
/// `fb_ptr` must point to at least `28 * stride` writable bytes with `stride >= w * bpp`.
#[inline(never)]
pub unsafe fn render_key_probe_strip(
    fb_ptr: *mut u8,
    w: usize,
    h: usize,
    stride: usize,
    bpp: usize,
    text: &str,
) -> u32 {
    if fb_ptr.is_null() || w < 160 || h < 28 || (bpp != 2 && bpp != 4) || stride < w * bpp {
        return 0;
    }
    const FONT_9X18_RAW: &[u8; 1944] = include_bytes!("font_9x18_bold.raw");
    const GLYPH_W: usize = 9;
    const GLYPH_H: usize = 18;
    const CHARS_PER_ROW: usize = 16;
    const STRIDE_BYTES: usize = (CHARS_PER_ROW * GLYPH_W) / 8;
    let strip_w = w.min(460);
    let strip_h = 28usize;
    let aligned4 = (fb_ptr as usize & 3) == 0 && (stride & 3) == 0;
    for y in 0..strip_h {
        let row = fb_ptr.add(y * stride);
        let is_accent = y + 2 >= strip_h;
        if bpp == 4 {
            let rgba = if is_accent { 0xFFB0_00FF } else { 0x1E18_36F0 };
            if aligned4 {
                core::slice::from_raw_parts_mut(row.cast::<u32>(), w)[..strip_w].fill(rgba);
            } else {
                for x in 0..strip_w {
                    core::ptr::write_unaligned(row.add(x * 4).cast::<u32>(), rgba);
                }
            }
        } else {
            let px16 = if is_accent { 0xFFB0u16 } else { 0xE8E0u16 };
            for x in 0..strip_w {
                core::ptr::write_unaligned(row.add(x * 2).cast::<u16>(), px16);
            }
        }
    }
    let mut cx = 8usize;
    let top_y = 4usize;
    for b in text.bytes() {
        if cx + GLYPH_W > strip_w {
            break;
        }
        let idx = if (0x20..=0x7E).contains(&b) {
            (b - 0x20) as usize
        } else {
            (b'?' - 0x20) as usize
        };
        let gx_px = (idx & (CHARS_PER_ROW - 1)) * GLYPH_W;
        let gy_px = (idx / CHARS_PER_ROW) * GLYPH_H;
        let byte_x = gx_px >> 3;
        let bit_shift = (gx_px & 7) as u32;
        for row in 0..GLYPH_H {
            let py = top_y + row;
            let off = (gy_px + row) * STRIDE_BYTES + byte_x;
            let mut bits = (u16::from_be_bytes([FONT_9X18_RAW[off], FONT_9X18_RAW[off + 1]])
                << bit_shift)
                & 0xFF80;
            while bits != 0 {
                let col = bits.leading_zeros() as usize;
                bits &= !(0x8000u16 >> col);
                let px_ptr = fb_ptr.add(py * stride + (cx + col) * bpp);
                if bpp == 4 {
                    core::ptr::write_unaligned(px_ptr.cast::<u32>(), 0xFFFF_FFFF);
                } else {
                    core::ptr::write_unaligned(px_ptr.cast::<u16>(), 0xFFFF);
                }
            }
        }
        cx += GLYPH_W;
    }
    (strip_w * strip_h) as u32
}

pub mod scopes;
pub mod sheets;
