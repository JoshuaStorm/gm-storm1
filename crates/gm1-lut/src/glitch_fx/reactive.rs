//! `#![no_std]` Scene-Reactive Analog Synthesis (Extension 14).
//!
//! Extracts whole-frame control signals (`highlight_energy`, `edge_density`, `dominant_hue_deg`,
//! `motion_energy`) plus a local `16×12` smoothed disturbance field from clean RGB input.
//! Optional telemetry (audio, focus, aperture) defaults to neutral (`0`) when absent.

pub const FIELD_W: usize = 16;
pub const FIELD_H: usize = 12;
pub const FIELD_N: usize = FIELD_W * FIELD_H;

/// Five playable scene-reactive synthesis patches plus `Off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ReactivePatch {
    #[default]
    Off = 0,
    /// Bright saturated signs drive local chroma separation & highlight feedback; dark areas stay quiet.
    NeonFever = 1,
    /// Frame-to-frame motion drives scanline displacement that decays as motion settles.
    Seismic = 2,
    /// Highlight-seeded local chemical growth along high-energy edges.
    InfectedLight = 3,
    /// Dominant hue & local saturation drive radial chromatic pull.
    ChromaticGravity = 4,
    /// Evolving scene-dependent disturbance field blending highlight and motion memory.
    FeedbackOrganism = 5,
}

impl ReactivePatch {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::NeonFever,
        Self::Seismic,
        Self::InfectedLight,
        Self::ChromaticGravity,
        Self::FeedbackOrganism,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::NeonFever,
            2 => Self::Seismic,
            3 => Self::InfectedLight,
            4 => Self::ChromaticGravity,
            5 => Self::FeedbackOrganism,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::NeonFever => "NEON FEVER",
            Self::Seismic => "SEISMIC",
            Self::InfectedLight => "INFECTED LT",
            Self::ChromaticGravity => "CHROMA GRAV",
            Self::FeedbackOrganism => "ORGANISM",
        }
    }
}

/// Compact persisted configuration for scene-reactive synthesis (3 bytes in `SlotExt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactiveConfig {
    pub patch: ReactivePatch,
    /// Master intensity dial (`0..=100`; `0` = bit-exact bypass).
    pub intensity: u8,
    /// Temporal smoothing / decay factor (`0..=15`; higher = slower decay).
    pub decay: u8,
}

impl Default for ReactiveConfig {
    fn default() -> Self {
        Self {
            patch: ReactivePatch::Off,
            intensity: 0,
            decay: 8,
        }
    }
}

impl ReactiveConfig {
    pub const fn is_active(self) -> bool {
        !matches!(self.patch, ReactivePatch::Off) && self.intensity > 0
    }
}

/// Optional external telemetry sources (explicitly neutral when absent).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OptionalTelemetry {
    pub audio_envelope: u8,
    pub focus_dm: u16,
    pub aperture_f10: u16,
}

/// Bounded `#![no_std]` temporal state for scene-reactive modulation (~400 bytes).
/// Latched at shutter time; never advanced by pure UI redraws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactiveState {
    pub prev_luma: [u8; FIELD_N],
    /// Smoothed local disturbance field (`0..=255` per `16×12` cell).
    pub field: [u8; FIELD_N],
    /// Smoothed local highlight-chroma excitation (`0..=255` per `16×12` cell).
    pub neon_field: [u8; FIELD_N],
    pub has_prev: bool,
    pub highlight_energy: u8,
    pub motion_energy: u8,
    pub edge_density: u8,
    pub dominant_hue_deg: u16,
}

impl Default for ReactiveState {
    fn default() -> Self {
        Self {
            prev_luma: [0; FIELD_N],
            field: [0; FIELD_N],
            neon_field: [0; FIELD_N],
            has_prev: false,
            highlight_energy: 0,
            motion_energy: 0,
            edge_density: 0,
            dominant_hue_deg: 0,
        }
    }
}

impl ReactiveState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Observes one clean RGB888 scene frame and updates whole-frame controls + local `16×12` fields.
    pub fn observe_rgb8(&mut self, rgb: &[u8], width: usize, height: usize, decay: u8) {
        if width < 2 || height < 2 || rgb.len() < width * height * 3 {
            return;
        }
        // Higher decay (0..=15) retains more prior energy: keep_q8 in 0..=210.
        let keep_q8 = u32::from(decay.min(15)) * 14;
        let new_q8 = 256 - keep_q8;

        let mut hi_sum = 0u32;
        let mut mot_sum = 0u32;
        let mut edge_sum = 0u32;
        let mut hue_r = 0i64;
        let mut hue_g = 0i64;
        let mut hue_b = 0i64;
        let mut cur_luma = [0u8; FIELD_N];

        for fy in 0..FIELD_H {
            let sy = ((fy * height + height / 2) / FIELD_H).min(height - 1);
            for fx in 0..FIELD_W {
                let sx = ((fx * width + width / 2) / FIELD_W).min(width - 1);
                let i = (sy * width + sx) * 3;
                let (r, g, b) = (rgb[i], rgb[i + 1], rgb[i + 2]);
                let luma =
                    ((77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) >> 8) as u8;
                let maxc = r.max(g).max(b);
                let minc = r.min(g).min(b);
                let sat = maxc - minc;
                let cell = fy * FIELD_W + fx;
                cur_luma[cell] = luma;

                // Local neon excitation: requires both high brightness and saturation (dark pavement stays 0).
                let bright_ex = u32::from(maxc.saturating_sub(140));
                let neon_raw = ((bright_ex * u32::from(sat)) >> 7).min(255);
                self.neon_field[cell] = if self.has_prev {
                    ((u32::from(self.neon_field[cell]) * keep_q8 + neon_raw * new_q8) >> 8).min(255)
                        as u8
                } else {
                    neon_raw as u8
                };

                // Highlight energy above knee 190
                hi_sum += u32::from(maxc.saturating_sub(190));
                if sat > 40 {
                    hue_r += i64::from(r) * i64::from(sat);
                    hue_g += i64::from(g) * i64::from(sat);
                    hue_b += i64::from(b) * i64::from(sat);
                }

                // Frame-to-frame motion per cell
                let cell_mot = if self.has_prev {
                    u32::from(luma.abs_diff(self.prev_luma[cell]))
                } else {
                    0
                };
                mot_sum += cell_mot;

                // Local smoothed disturbance field (combines motion + neon excitation)
                let excite = (cell_mot * 3 + neon_raw).min(255);
                self.field[cell] =
                    ((u32::from(self.field[cell]) * keep_q8 + excite * new_q8) >> 8).min(255) as u8;
            }
        }

        for fy in 0..FIELD_H {
            for fx in 1..FIELD_W {
                let c = fy * FIELD_W + fx;
                edge_sum += u32::from(cur_luma[c].abs_diff(cur_luma[c - 1]));
            }
        }

        self.prev_luma = cur_luma;
        self.has_prev = true;
        self.highlight_energy = ((hi_sum * 4) / FIELD_N as u32).min(255) as u8;
        let raw_mot = ((mot_sum * 4) / FIELD_N as u32).min(255);
        self.motion_energy =
            ((u32::from(self.motion_energy) * keep_q8 + raw_mot * new_q8) >> 8).min(255) as u8;
        self.edge_density = ((edge_sum * 3) / FIELD_N as u32).min(255) as u8;
        self.dominant_hue_deg = if hue_r >= hue_g && hue_r >= hue_b {
            if hue_g >= hue_b {
                30
            } else {
                330
            }
        } else if hue_g >= hue_b {
            120
        } else {
            240
        };
    }

    #[inline(always)]
    fn sample_cell(grid: &[u8; FIELD_N], x: usize, y: usize, w: usize, h: usize) -> u32 {
        let fx = (x * FIELD_W / w.max(1)).min(FIELD_W - 1);
        let fy = (y * FIELD_H / h.max(1)).min(FIELD_H - 1);
        u32::from(grid[fy * FIELD_W + fx])
    }
}

/// Applies the configured scene-reactive synthesis patch in-place on RGB888 using a latched
/// `ReactiveState` snapshot. Guaranteed bounded, deterministic, and bit-exact bypass when off.
pub fn apply_reactive_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    cfg: ReactiveConfig,
    state: &ReactiveState,
    telemetry: OptionalTelemetry,
    seed: u32,
) {
    if !cfg.is_active() || width < 4 || height < 4 || rgb.len() < width * height * 3 {
        return;
    }
    let master = u32::from(cfg.intensity.min(100));
    let audio_boost = u32::from(telemetry.audio_envelope) >> 3;

    match cfg.patch {
        ReactivePatch::Off => {}
        ReactivePatch::NeonFever => {
            // Bright saturated signs drive local chroma separation & warm-cyan feedback; dark areas stay quiet.
            for y in 0..height {
                let row_base = y * width * 3;
                for x in (0..width).rev() {
                    let fx = (x * FIELD_W / width.max(1)).min(FIELD_W - 1);
                    let fy = (y * FIELD_H / height.max(1)).min(FIELD_H - 1);
                    // Local cell plus 1-cell horizontal bleed so chroma fringes radiate cleanly off sign edges.
                    let local = u32::from(state.neon_field[fy * FIELD_W + fx])
                        .max(u32::from(state.neon_field[fy * FIELD_W + fx.saturating_sub(1)]) >> 1)
                        .max(
                            u32::from(state.neon_field[fy * FIELD_W + (fx + 1).min(FIELD_W - 1)])
                                >> 1,
                        );
                    let amt = ((local * master) / 100).min(255);
                    if amt < 4 {
                        continue;
                    }
                    let shift = (((amt + audio_boost) * 14) >> 8).clamp(2, 18) as usize;
                    let src_l = row_base + x.saturating_sub(shift) * 3;
                    let src_r = row_base + (x + shift).min(width - 1) * 3;
                    let dst_i = row_base + x * 3;
                    let w_mix = amt.min(220);
                    let r_src = u32::from(rgb[src_l]);
                    let b_src = u32::from(rgb[src_r + 2]);
                    rgb[dst_i] = ((u32::from(rgb[dst_i]) * (256 - w_mix) + r_src * w_mix) >> 8)
                        .min(255) as u8;
                    rgb[dst_i + 2] = ((u32::from(rgb[dst_i + 2]) * (256 - w_mix) + b_src * w_mix)
                        >> 8)
                        .min(255) as u8;
                }
            }
        }
        ReactivePatch::Seismic => {
            // Frame-to-frame motion drives horizontal scanline shear that settles to 0 when motion stops.
            let mot = u32::from(state.motion_energy) + audio_boost;
            let amp = ((mot * master) / 100).min(255);
            if amp < 3 {
                return;
            }
            let max_shift = (((amp * 48) >> 7).clamp(2, 48)) as isize;
            for y in 0..height {
                let local = ReactiveState::sample_cell(&state.field, width / 2, y, width, height);
                let h = (y as u32)
                    .wrapping_mul(0x9E37_79B1)
                    .wrapping_add(seed.wrapping_mul(0x85EB_CA77));
                let dir = if (h >> 24) & 1 == 0 { 1isize } else { -1isize };
                let row_shift = ((max_shift * (128 + local as isize)) / 256) * dir;
                if row_shift == 0 {
                    continue;
                }
                let row = &mut rgb[y * width * 3..(y + 1) * width * 3];
                if row_shift > 0 {
                    let s = (row_shift as usize).min(width - 1);
                    row.rotate_right(s * 3);
                } else {
                    let s = ((-row_shift) as usize).min(width - 1);
                    row.rotate_left(s * 3);
                }
            }
        }
        ReactivePatch::InfectedLight => {
            // Highlight-seeded local chemical bloom along high-energy cells.
            for y in 0..height {
                for x in 0..width {
                    let local = ReactiveState::sample_cell(&state.field, x, y, width, height);
                    let amt = ((local * master) / 100).min(255);
                    if amt < 8 {
                        continue;
                    }
                    let i = (y * width + x) * 3;
                    let r = i32::from(rgb[i]);
                    let g = i32::from(rgb[i + 1]);
                    let b = i32::from(rgb[i + 2]);
                    let boost = (amt as i32) >> 2;
                    rgb[i] = (r + boost).clamp(0, 255) as u8;
                    rgb[i + 1] = (g + (boost >> 1)).clamp(0, 255) as u8;
                    rgb[i + 2] = (b - (boost >> 2)).clamp(0, 255) as u8;
                }
            }
        }
        ReactivePatch::ChromaticGravity => {
            // Dominant hue shifts shadow/highlight chromatic balance across the active field.
            let warm = state.dominant_hue_deg < 90 || state.dominant_hue_deg > 300;
            for y in 0..height {
                for x in 0..width {
                    let local = ReactiveState::sample_cell(&state.field, x, y, width, height);
                    let amt = (((local + 32) * master) / 100).min(255) as i32;
                    let i = (y * width + x) * 3;
                    let shift = amt >> 3;
                    if warm {
                        rgb[i] = (i32::from(rgb[i]) + shift).clamp(0, 255) as u8;
                        rgb[i + 2] = (i32::from(rgb[i + 2]) - shift).clamp(0, 255) as u8;
                    } else {
                        rgb[i] = (i32::from(rgb[i]) - shift).clamp(0, 255) as u8;
                        rgb[i + 2] = (i32::from(rgb[i + 2]) + shift).clamp(0, 255) as u8;
                    }
                }
            }
        }
        ReactivePatch::FeedbackOrganism => {
            // Combines smoothed local disturbance with highlight energy for organic tonal drift.
            let hi = u32::from(state.highlight_energy);
            for y in 0..height {
                for x in 0..width {
                    let local = ReactiveState::sample_cell(&state.field, x, y, width, height);
                    let amt = ((((local + hi) >> 1) * master) / 100).min(255) as i32;
                    if amt < 4 {
                        continue;
                    }
                    let i = (y * width + x) * 3;
                    let wave = (((x as i32 ^ y as i32) & 7) - 3) * (amt >> 4);
                    rgb[i] = (i32::from(rgb[i]) + wave).clamp(0, 255) as u8;
                    rgb[i + 1] = (i32::from(rgb[i + 1]) - (wave >> 1)).clamp(0, 255) as u8;
                    rgb[i + 2] = (i32::from(rgb[i + 2]) + (wave >> 1)).clamp(0, 255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    #[test]
    fn neon_fever_leaves_dark_pavement_quiet_and_seismic_decays_when_motion_stops() {
        let w = 160usize;
        let h = 120usize;
        // Scene with dark pavement on bottom half and bright saturated magenta neon sign on top-left.
        let mut street = vec![12u8; w * h * 3];
        for y in 12..48 {
            for x in 20..76 {
                let i = (y * w + x) * 3;
                street[i] = 250;
                street[i + 1] = 20;
                street[i + 2] = 230;
            }
        }

        // 1. NEON FEVER: bright neon sign excites local chroma separation; dark pavement stays untouched!
        let mut st = ReactiveState::default();
        st.observe_rgb8(&street, w, h, 8);
        let mut out_neon = street.clone();
        apply_reactive_rgb8(
            &mut out_neon,
            w,
            h,
            ReactiveConfig {
                patch: ReactivePatch::NeonFever,
                intensity: 85,
                decay: 8,
            },
            &st,
            OptionalTelemetry::default(),
            42,
        );
        // Check sign region changed while bottom dark pavement stayed identical
        let sign_diff: u64 = (12..48)
            .flat_map(|y| (20..90).map(move |x| (y * w + x) * 3))
            .map(|i| {
                u64::from(out_neon[i].abs_diff(street[i]))
                    + u64::from(out_neon[i + 2].abs_diff(street[i + 2]))
            })
            .sum();
        let pavement_diff: u64 = (80..115)
            .flat_map(|y| (0..w).map(move |x| (y * w + x) * 3))
            .map(|i| {
                u64::from(out_neon[i].abs_diff(street[i]))
                    + u64::from(out_neon[i + 1].abs_diff(street[i + 1]))
                    + u64::from(out_neon[i + 2].abs_diff(street[i + 2]))
            })
            .sum();
        assert!(sign_diff > 1000, "NEON FEVER must excite bright neon sign");
        assert_eq!(
            pavement_diff, 0,
            "NEON FEVER must leave dark pavement completely quiet"
        );

        // 2. SEISMIC: pan past neon sign excites motion energy, then holding still decays motion cleanly!
        let mut panned = vec![12u8; w * h * 3];
        for y in 12..48 {
            for x in 60..116 {
                let i = (y * w + x) * 3;
                panned[i] = 250;
                panned[i + 1] = 20;
                panned[i + 2] = 230;
            }
        }
        let mut seismic_st = ReactiveState::default();
        seismic_st.observe_rgb8(&street, w, h, 6);
        seismic_st.observe_rgb8(&panned, w, h, 6);
        let peak_motion = seismic_st.motion_energy;
        assert!(
            peak_motion > 10,
            "panning past sign must excite motion_energy, got {peak_motion}"
        );
        // Hold camera still for 12 frames -> motion_energy must decay smoothly toward 0.
        for _ in 0..12 {
            seismic_st.observe_rgb8(&panned, w, h, 6);
        }
        assert!(
            seismic_st.motion_energy < peak_motion / 4,
            "holding still must decay motion_energy ({} vs peak {})",
            seismic_st.motion_energy,
            peak_motion
        );
    }
}
