#![no_std]

//! Pluggable `#![no_std]` visual theme renderer (`embedded-graphics`) decoupled from `gm1-ui-core`.

pub mod splash;

use core::fmt::Write;

use embedded_graphics::{
    mono_font::{ascii::FONT_9X18_BOLD, MonoTextStyleBuilder},
    pixelcolor::Rgb888,
    prelude::*,
    primitives::Rectangle,
    text::Text,
};
use gm1_lut::{GrainAlgorithm, GrainStrength, LutEngineMode};
use gm1_ui_core::{
    ActiveScreen, DirectControlFocus, HudDensity, LutEditorField, QuickMenuMode, ShellMode,
    UiViewModel,
};

pub const OSD_WIDTH: u32 = 720;
pub const OSD_HEIGHT: u32 = 480;

/// Overlays 45-degree diagonal 95% IRE highlight zebra stripes onto an RGB888 live-view frame
/// wherever pixel luminance meets or exceeds `threshold` (e.g., `242` for 95% IRE).
pub fn apply_zebra_overlay_rgb8(rgb: &mut [u8], width: usize, height: usize, threshold: u8) {
    let row_bytes = width * 3;
    for (y, row) in rgb.chunks_exact_mut(row_bytes).take(height).enumerate() {
        for (x, px) in row.chunks_exact_mut(3).enumerate() {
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

/// v1 Minimalist High-Contrast HUD Theme (`720×480` OSD).
#[derive(Debug, Clone, Copy, Default)]
pub struct MinimalHighContrastTheme;

impl MinimalHighContrastTheme {
    const BG_BAR: Rgb888 = Rgb888::new(14, 16, 20);
    const PANEL_BG: Rgb888 = Rgb888::new(20, 24, 30);
    const BORDER: Rgb888 = Rgb888::new(72, 80, 96);
    const ACCENT_AMBER: Rgb888 = Rgb888::new(255, 196, 36);
    const ACCENT_CYAN: Rgb888 = Rgb888::new(64, 224, 240);
    const TEXT_WHITE: Rgb888 = Rgb888::new(245, 248, 252);
    const TEXT_MUTED: Rgb888 = Rgb888::new(150, 162, 180);
    const CLIP_RED: Rgb888 = Rgb888::new(240, 64, 64);
    const CLIP_BLUE: Rgb888 = Rgb888::new(72, 148, 255);
    const AF_LOCK_GREEN: Rgb888 = Rgb888::new(64, 232, 120);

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

    fn draw_text<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        y: i32,
        color: Rgb888,
        text: &str,
    ) -> Result<(), D::Error> {
        let style = MonoTextStyleBuilder::new()
            .font(&FONT_9X18_BOLD)
            .text_color(color)
            .build();
        Text::new(text, Point::new(x, y), style).draw(target)?;
        Ok(())
    }

    /// Fast opaque text blit matching the underlying HUD bar/panel fill color, enabling
    /// `embedded_graphics` to use `DrawTarget::fill_contiguous` instead of per-pixel `draw_iter`.
    fn draw_text_bg<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        y: i32,
        color: Rgb888,
        bg: Rgb888,
        text: &str,
    ) -> Result<(), D::Error> {
        let style = MonoTextStyleBuilder::new()
            .font(&FONT_9X18_BOLD)
            .text_color(color)
            .background_color(bg)
            .build();
        Text::new(text, Point::new(x, y), style).draw(target)?;
        Ok(())
    }

    fn draw_pill<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        w: u32,
        text_x: i32,
        active: bool,
        label: &str,
    ) -> Result<(), D::Error> {
        let border = if active {
            Self::ACCENT_AMBER
        } else {
            Self::BORDER
        };
        let fg = if active {
            Self::ACCENT_AMBER
        } else {
            Self::TEXT_WHITE
        };
        Self::draw_box(target, x, 430, w, 42, Self::PANEL_BG, Some(border))?;
        Self::draw_text_bg(target, text_x, 457, fg, Self::PANEL_BG, label)
    }

    fn draw_split_pill<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        active: bool,
    ) -> Result<(), D::Error> {
        let color = if active {
            Self::ACCENT_AMBER
        } else {
            Self::ACCENT_CYAN
        };
        Self::draw_box(target, 646, 6, 62, 28, Self::PANEL_BG, Some(color))?;
        Self::draw_text_bg(target, 660, 25, color, Self::PANEL_BG, "A|B")
    }

    fn draw_header_pill<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        w: u32,
        active: bool,
        label: &str,
    ) -> Result<(), D::Error> {
        let color = if active {
            Self::ACCENT_AMBER
        } else {
            Self::TEXT_MUTED
        };
        Self::draw_box(target, x, 6, w, 28, Self::PANEL_BG, Some(color))?;
        Self::draw_text_bg(target, x + 10, 25, color, Self::PANEL_BG, label)
    }

    /// Draws a camera-authentic corner-bracket AF focus reticle (`48×48` px, NEON `fill_solid`
    /// bars) at `(fp.x, fp.y)`: emerald green when AF is locked, cyan when searching/ready.
    fn draw_focus_reticle<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        fp: gm1_ui_core::FocusPoint,
    ) -> Result<(), D::Error> {
        if !fp.visible {
            return Ok(());
        }
        let color = if fp.locked {
            Self::AF_LOCK_GREEN
        } else {
            Self::ACCENT_CYAN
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
        let mode_tag = match vm.engine_mode {
            LutEngineMode::ModeA_HybridIsp => "ISP",
            LutEngineMode::ModeB_SoftwareNeon => "NEON",
            LutEngineMode::ModeC_DualPipeline => "DUAL",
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
                GrainAlgorithm::Off => "",
            }
        } else {
            ""
        };
        let _ = write!(
            badge,
            "C{} | {} [{}] {}%{}",
            vm.active_slot + 1,
            vm.active_lut_name.as_str(),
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
            Self::draw_focus_reticle(target, vm.focus_point)?;
            Self::draw_box(target, 10, 8, 360, 28, Self::BG_BAR, Some(Self::BORDER))?;
            Self::draw_text(target, 18, 27, Self::ACCENT_AMBER, badge.as_str())?;
            if vm.split_compare {
                Self::draw_split_pill(target, true)?;
            }
            Self::draw_box(target, 10, 442, 290, 28, Self::BG_BAR, Some(Self::BORDER))?;
            let mut exp = StackStr::<32>::new();
            let _ = write!(
                exp,
                "1/{}  F{}.{}  ISO {}",
                vm.exposure.shutter_denom,
                vm.exposure.aperture_tenths / 10,
                vm.exposure.aperture_tenths % 10,
                vm.exposure.iso
            );
            Self::draw_text(target, 20, 461, Self::TEXT_WHITE, exp.as_str())?;
            return Ok(());
        }

        // Top status bar: Slot badge, Active LUT, Engine Mode, Grain indicator, Status Toast, [ZEB] & [A|B] pills
        Self::draw_box(target, 0, 0, OSD_WIDTH, 42, Self::BG_BAR, None)?;
        Self::draw_text_bg(
            target,
            14,
            27,
            Self::ACCENT_AMBER,
            Self::BG_BAR,
            badge.as_str(),
        )?;
        Self::draw_text_bg(
            target,
            420,
            27,
            Self::TEXT_MUTED,
            Self::BG_BAR,
            vm.status_toast.as_str(),
        )?;
        Self::draw_header_pill(target, 584, 56, vm.zebra_enabled, "ZEB")?;
        Self::draw_split_pill(target, vm.split_compare)?;
        Self::draw_focus_reticle(target, vm.focus_point)?;

        // Live 16-bin histogram in top-right below status bar
        let hx = 560;
        let hy = 54;
        Self::draw_box(target, hx, hy, 146, 54, Self::BG_BAR, Some(Self::BORDER))?;
        for (i, &bin) in vm.histogram_bins.iter().enumerate() {
            let bh = ((bin as u32) * 44 / 64).clamp(2, 44);
            let bar_color = if i == 0 && vm.shadow_clipping {
                Self::CLIP_BLUE
            } else if i == 15 && vm.highlight_clipping {
                Self::CLIP_RED
            } else {
                Self::TEXT_WHITE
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

        // Bottom exposure triangle bar (1-button direct controls)
        Self::draw_box(target, 0, 422, OSD_WIDTH, 58, Self::BG_BAR, None)?;

        let mut s_shutter = StackStr::<16>::new();
        let _ = write!(s_shutter, "1/{}", vm.exposure.shutter_denom);
        Self::draw_text(target, 16, 457, Self::TEXT_WHITE, s_shutter.as_str())?;

        let mut s_ap = StackStr::<16>::new();
        let _ = write!(
            s_ap,
            "F{}.{}",
            vm.exposure.aperture_tenths / 10,
            vm.exposure.aperture_tenths % 10
        );
        Self::draw_pill(
            target,
            120,
            124,
            148,
            vm.direct_focus == DirectControlFocus::Aperture,
            s_ap.as_str(),
        )?;

        let mut s_iso = StackStr::<16>::new();
        let _ = write!(s_iso, "ISO {}", vm.exposure.iso);
        Self::draw_pill(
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
            Self::ACCENT_AMBER
        } else {
            Self::BORDER
        };
        let ev_fg = if ev_active {
            Self::ACCENT_AMBER
        } else {
            Self::TEXT_WHITE
        };
        Self::draw_box(target, 424, 430, 148, 42, Self::PANEL_BG, Some(ev_border))?;
        let mut s_ev = StackStr::<16>::new();
        let sign = if vm.exposure.ev_thirds < 0 { "-" } else { "+" };
        let abs_ev = vm.exposure.ev_thirds.unsigned_abs();
        let _ = write!(s_ev, "EV {}{}.{}", sign, abs_ev / 3, (abs_ev % 3) * 3);
        Self::draw_text(target, 456, 449, ev_fg, s_ev.as_str())?;
        // Analog scale ticks (-3..+3 EV = 7 major ticks across x = 440..556)
        let scale_y = 459;
        Self::draw_box(target, 440, scale_y + 2, 116, 2, Self::BORDER, None)?;
        for t in 0..=6 {
            let tx = 440 + t * 19;
            let th = if t == 3 { 8 } else { 5 };
            let ty = if t == 3 { scale_y - 1 } else { scale_y };
            Self::draw_box(target, tx, ty, 2, th, Self::TEXT_MUTED, None)?;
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
            Self::ACCENT_AMBER,
            None,
        )?;

        // Quick Menu touch trigger
        Self::draw_box(
            target,
            590,
            430,
            118,
            42,
            Self::PANEL_BG,
            Some(Self::ACCENT_CYAN),
        )?;
        Self::draw_text(target, 608, 457, Self::ACCENT_CYAN, "Q.LUT")?;
        Ok(())
    }

    fn render_quick_menu<D: DrawTarget<Color = Rgb888>>(
        &self,
        vm: &UiViewModel,
        target: &mut D,
    ) -> Result<(), D::Error> {
        match vm.quick_menu_mode {
            QuickMenuMode::Mode1SplitPreviewGrid => {
                // Leave left 380×480 clear for live LUT preview; draw right 340×480 L10 panel.
                Self::draw_box(
                    target,
                    380,
                    0,
                    340,
                    OSD_HEIGHT,
                    Self::PANEL_BG,
                    Some(Self::BORDER),
                )?;
                let mut hdr = StackStr::<32>::new();
                let _ = write!(hdr, "L10 QUICK MENU  C{}", vm.active_slot + 1);
                Self::draw_text(target, 398, 32, Self::ACCENT_AMBER, hdr.as_str())?;
                Self::draw_text(target, 398, 56, Self::TEXT_MUTED, "DIAL:LUT  SET:EDIT")?;

                let visible = vm.catalog_count.min(8);
                for i in 0..visible {
                    let y = 76 + (i as i32) * 42;
                    let selected = i == vm.active_lut_index;
                    Self::draw_box(
                        target,
                        396,
                        y,
                        308,
                        36,
                        if selected {
                            Self::BG_BAR
                        } else {
                            Self::PANEL_BG
                        },
                        Some(if selected {
                            Self::ACCENT_AMBER
                        } else {
                            Self::BORDER
                        }),
                    )?;
                    Self::draw_text(
                        target,
                        410,
                        y + 24,
                        if selected {
                            Self::ACCENT_AMBER
                        } else {
                            Self::TEXT_WHITE
                        },
                        vm.catalog_names[i].as_str(),
                    )?;
                }

                // Bottom parameter summary card inside L10 Mode 1 panel
                Self::draw_box(target, 396, 418, 308, 48, Self::BG_BAR, Some(Self::BORDER))?;
                let mut sum = StackStr::<40>::new();
                let _ = write!(
                    sum,
                    "OPAC:{}%  CON:{:+}  B:{}%",
                    vm.lut_params.opacity_pct, vm.lut_params.contrast, vm.lut_params.dual_blend_pct
                );
                Self::draw_text(target, 408, 448, Self::ACCENT_CYAN, sum.as_str())?;
            }
            QuickMenuMode::Mode2CompactTopBar => {
                // Compact top bar (720×92) leaving live view unobstructed below.
                Self::draw_box(
                    target,
                    0,
                    0,
                    OSD_WIDTH,
                    92,
                    Self::PANEL_BG,
                    Some(Self::BORDER),
                )?;
                let mut line1 = StackStr::<64>::new();
                let _ = write!(
                    line1,
                    "Q.MENU M2 | C{} | LUT: {} | OPAC: {}%",
                    vm.active_slot + 1,
                    vm.active_lut_name.as_str(),
                    vm.lut_params.opacity_pct
                );
                Self::draw_text(target, 16, 34, Self::ACCENT_AMBER, line1.as_str())?;
                let mut line2 = StackStr::<64>::new();
                let _ = write!(
                    line2,
                    "CON:{:+}  SAT:{:+}  WB:{:+}  DUAL:{}%",
                    vm.lut_params.contrast,
                    vm.lut_params.saturation,
                    vm.lut_params.wb_temp,
                    vm.lut_params.dual_blend_pct
                );
                Self::draw_text(target, 16, 70, Self::TEXT_WHITE, line2.as_str())?;
            }
        }
        Ok(())
    }

    fn draw_slider_bar<D: DrawTarget<Color = Rgb888>>(
        target: &mut D,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        range: (i32, i32, i32, bool),
        selected: bool,
    ) -> Result<(), D::Error> {
        let (val, min, max, bipolar) = range;
        Self::draw_box(target, x, y, w, h, Self::BORDER, None)?;
        let fill_color = if selected {
            Self::ACCENT_AMBER
        } else {
            Self::ACCENT_CYAN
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
            Self::draw_box(target, mid - 1, y - 2, 2, h + 4, Self::TEXT_WHITE, None)?;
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
            Self::PANEL_BG,
            Some(Self::BORDER),
        )?;
        let mut hdr = StackStr::<32>::new();
        let _ = write!(hdr, "LUT EDITOR C{}", vm.active_slot + 1);
        Self::draw_text(target, 376, 28, Self::ACCENT_CYAN, hdr.as_str())?;
        Self::draw_header_pill(target, 584, 56, false, "RST")?;
        Self::draw_split_pill(target, vm.split_compare)?;

        for (i, &field) in LutEditorField::ALL.iter().enumerate() {
            let y = 38 + (i as i32) * 29;
            let selected = field == vm.editor_field;
            if selected {
                Self::draw_box(
                    target,
                    370,
                    y,
                    340,
                    27,
                    Self::BG_BAR,
                    Some(Self::ACCENT_AMBER),
                )?;
            }
            let color = if selected {
                Self::ACCENT_AMBER
            } else {
                Self::TEXT_WHITE
            };
            Self::draw_text(target, 380, y + 20, color, field.label())?;

            let mut val = StackStr::<20>::new();
            let mut slider: Option<(i32, i32, i32, bool)> = None;
            match field {
                LutEditorField::BaseLut => {
                    let _ = write!(val, "{}", vm.active_lut_name.as_str());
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
                    let tag = match vm.engine_mode {
                        LutEngineMode::ModeA_HybridIsp => "MODE A",
                        LutEngineMode::ModeB_SoftwareNeon => "MODE B",
                        LutEngineMode::ModeC_DualPipeline => "MODE C",
                    };
                    let _ = write!(val, "{}", tag);
                }
                LutEditorField::SaveCustomSlot => {
                    let _ = write!(val, "[SAVE C{}]", vm.active_slot + 1);
                }
            }
            if let Some(range) = slider {
                Self::draw_slider_bar(target, 514, y + 10, 114, 7, range, selected)?;
                Self::draw_text(target, 638, y + 20, color, val.as_str())?;
            } else {
                Self::draw_text(target, 514, y + 20, color, val.as_str())?;
            }
        }
        Ok(())
    }
}

impl ThemeRenderer for MinimalHighContrastTheme {
    fn render<D>(&self, vm: &UiViewModel, target: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb888>,
    {
        if vm.shell_mode == ShellMode::StockFallbackMode {
            // OSD suppression lifted; draw nothing over native Panasonic menus.
            return Ok(());
        }
        match vm.active_screen {
            ActiveScreen::StartupSplash => splash::render_startup_splash(vm.splash_frame, target),
            ActiveScreen::LiveViewHud => self.render_live_view(vm, target),
            ActiveScreen::LutQuickMenu => self.render_quick_menu(vm, target),
            ActiveScreen::LutEditorScreen => self.render_lut_editor(vm, target),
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

        // 6. StockFallbackMode draws 0 pixels
        ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Fn1));
        let mut buf_fb = TestOsdBuffer::new();
        theme.render(&ui.view_model(), &mut buf_fb).unwrap();
        assert_eq!(buf_fb.drawn_pixels, 0);
    }
}
