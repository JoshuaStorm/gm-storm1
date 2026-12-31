//! Pure, host-testable policy for the Stage 6 `DISP.` Live View HUD (`shell_active == 2`).
//!
//! Kept separate from the MMIO/IPC plumbing in `stage6_poll_step()` so the stock-firmware
//! coupling lives in one place and can be deleted once GM-STORM1 owns Live View outright.
use gm1_ui_core::{DirectControlFocus, HudDensity};

/// Whether `DISP.` past `Clean` hands Live View back to Panasonic's stock overlays.
///
/// Disabled (`false`): `DISP.` cycles `Full -> Minimal -> Clean -> Full` entirely inside
/// GM-STORM1 (Playback and MENU/SET still yield to stock when needed).
pub const DISP_EXITS_TO_STOCK: bool = false;

/// Next HUD density for one `DISP.` press, or `None` to return to stock Live View.
pub fn disp_next_density(density: HudDensity) -> Option<HudDensity> {
    match density {
        HudDensity::Full => Some(HudDensity::Minimal),
        HudDensity::Minimal => Some(HudDensity::Clean),
        HudDensity::Clean if DISP_EXITS_TO_STOCK => None,
        HudDensity::Clean => Some(HudDensity::Full),
    }
}

/// Panasonic APEX values are 1/256 stop; the UI steps in thirds (`256 / 3 = 85.333...`).
/// Using `(raw * 3 + 128) / 256` avoids cumulative drift at high shutter speeds / apertures.
fn third_stop_index(raw: i32) -> i32 {
    (raw * 3 + 128) / 256
}

/// Shutter denominators in 1/3 stops from 1 s (TV = 0) to 1/16000 (TV = 14 stops), using
/// Panasonic's display labels (`1/1300`, `1/13000`). Sub-1/4 s entries are rounded denominators.
const SHUTTER_DENOMS: [u16; 43] = [
    1, 1, 2, 2, 3, 3, 4, 5, 6, 8, 10, 13, 15, 20, 25, 30, 40, 50, 60, 80, 100, 125, 160, 200, 250,
    320, 400, 500, 640, 800, 1000, 1300, 1600, 2000, 2500, 3200, 4000, 5000, 6400, 8000, 10000,
    13000, 16000,
];

/// Aperture in tenths of an f-stop, 1/3 stops from f/1.0 (AV = 0) to f/22.
const APERTURE_TENTHS: [u16; 28] = [
    10, 11, 12, 14, 16, 18, 20, 22, 25, 28, 32, 35, 40, 45, 50, 56, 63, 71, 80, 90, 100, 110, 130,
    140, 160, 180, 200, 220,
];

/// ISO in 1/3 stops from ISO 100 (SV index 10 in Panasonic's scale) to ISO 25600.
const ISO_VALUES: [u16; 25] = [
    100, 125, 160, 200, 250, 320, 400, 500, 640, 800, 1000, 1250, 1600, 2000, 2500, 3200, 4000,
    5000, 6400, 8000, 10000, 12800, 16000, 20000, 25600,
];
const ISO_SV_INDEX_OFFSET: i32 = 10;

fn lookup(table: &[u16], idx: i32) -> u16 {
    table[idx.clamp(0, table.len() as i32 - 1) as usize]
}

/// Decodes MN103 live TV (1/256 stop, `0x70267f84`) to a `1/N` shutter denominator.
pub fn shutter_denom(tv_raw: i32) -> Option<u16> {
    (tv_raw > 0 && tv_raw < 4096).then(|| lookup(&SHUTTER_DENOMS, third_stop_index(tv_raw)))
}

/// Decodes MN103 live AV (1/256 stop) to aperture tenths (`56` = f/5.6).
pub fn aperture_tenths(av_raw: i32) -> Option<u16> {
    (av_raw > 0 && av_raw < 3072).then(|| lookup(&APERTURE_TENTHS, third_stop_index(av_raw)))
}

/// Decodes MN103 live SV (1/256 stop) to ISO.
pub fn iso(sv_raw: i32) -> Option<u16> {
    (sv_raw > 0 && sv_raw < 4096)
        .then(|| lookup(&ISO_VALUES, third_stop_index(sv_raw) - ISO_SV_INDEX_OFFSET))
}

/// Decodes MN103 live ISO word (`0xB31FEC6C` low 16 bits): accepts either Panasonic's direct
/// integer ISO (`0x700FC724`, `100..=25600`, `0xFFFF` = invalid) or legacy APEX-256 `SV`.
pub fn iso_from_live(sv_word: u32) -> Option<u16> {
    let raw = (sv_word & 0xFFFF) as u16;
    if raw == 0 || raw == 0xFFFF {
        return None;
    }
    if ISO_VALUES.contains(&raw) {
        return Some(raw);
    }
    iso(raw as i16 as i32)
}

/// Decodes MN103 live EV Comp (`*(u8*)(0x70102afa) + 1`, in low byte of `0xB31FEC74`, where
/// `16` = 0.0 EV, `0` = uninitialized) to signed 1/3-stop EV steps (`-15..=+15`).
pub fn ev_thirds(ev_meta: u32) -> Option<i8> {
    let ev_raw = ev_meta & 0xFF;
    (1..=31)
        .contains(&ev_raw)
        .then(|| (ev_raw as i32 - 16) as i8)
}

/// Maps Panasonic GM1 `*(u8*)(0x70102b1c)` ISO option-list ID to an index into `ISO_VALUES`.
/// Option-list IDs skip `25` and `27` (0=AUTO, 1=iISO, 6=125 ... 24=8000, 26=10000,
/// 28=12800, 29=16000, 30=20000, 31=25600). Returns `None` for AUTO/iISO/unknown IDs so the
/// HUD falls back to live AE `SV`.
fn iso_position_from_idx(idx: u32) -> Option<i32> {
    match idx {
        6 => Some(1),
        7 => Some(2),
        8 => Some(3),
        9 => Some(4),
        10 => Some(5),
        11 => Some(6),
        12 => Some(7),
        13 => Some(8),
        14 => Some(9),
        15 => Some(10),
        16 => Some(11),
        17 => Some(12),
        18 => Some(13),
        19 => Some(14),
        20 => Some(15),
        21 => Some(16),
        22 => Some(17),
        23 => Some(18),
        24 => Some(19),
        25 | 26 => Some(20),
        27 | 28 => Some(21),
        29 => Some(22),
        30 => Some(23),
        31 => Some(24),
        _ => None,
    }
}

/// Decodes Panasonic GM1 `*(u8*)(0x70102b1c)` ISO index (`0x708f3a68` option table) to ISO.
/// Returns `None` for `0` (AUTO) and `1` (iISO) so the HUD falls back to live AE `SV`.
pub fn iso_from_idx(idx: u32) -> Option<u16> {
    iso_position_from_idx(idx).and_then(|p| ISO_VALUES.get(p as usize).copied())
}

/// Panasonic APEX `SV` raw value for a manual ISO option ID (`256` raw units = 1 stop,
/// ISO 100 at `10*256/3` due to Panasonic's 1/3-stop option index offset).
fn iso_sv_raw_from_idx(idx: u32) -> Option<i32> {
    let pos = iso_position_from_idx(idx)?;
    Some(((pos + ISO_SV_INDEX_OFFSET) * 256 + 1) / 3)
}

/// Resolves the 4 HUD exposure readouts `(shutter_denom, aperture_tenths, iso, ev_thirds)` from
/// MN103's `0xB31FEC68..0xB31FEC7B` telemetry block:
/// - In `S` (`17`) or `M` (`18`) mode, prefers manual `0x70102ce2` TV over live AE TV.
/// - In `A` (`16`) or `M` (`18`) mode, prefers manual `0x70102ce0` AV over live AE/lens AV.
/// - When `iso_idx >= 6` (manual ISO at `0x70102b1c`), prefers manual ISO over live AE `SV`.
pub fn resolve_hud_exposure(
    ae_tv_av: u32,
    ae_sv: u32,
    ae_lens_av: u32,
    ae_meta: u32,
    ae_manual_tv_av: u32,
) -> (Option<u16>, Option<u16>, Option<u16>, Option<i8>) {
    let mode = (ae_meta >> 16) & 0xFF;
    let iso_idx = (ae_meta >> 8) & 0xFF;
    let manual_tv = (ae_manual_tv_av & 0xFFFF) as i16 as i32;
    let manual_av = ((ae_manual_tv_av >> 16) & 0xFFFF) as i16 as i32;
    let live_tv = (ae_tv_av & 0xFFFF) as i16 as i32;
    let live_av = ((ae_tv_av >> 16) & 0xFFFF) as i16 as i32;

    let tv_raw = if (mode == 17 || mode == 18) && manual_tv > 0 {
        manual_tv
    } else {
        live_tv
    };
    let av_raw = if (mode == 16 || mode == 18) && manual_av > 0 {
        manual_av
    } else if live_av > 0 {
        live_av
    } else {
        (ae_lens_av & 0xFFFF) as i16 as i32
    };
    let iso_out = iso_from_idx(iso_idx).or_else(|| iso_from_live(ae_sv));
    (
        shutter_denom(tv_raw),
        aperture_tenths(av_raw),
        iso_out,
        ev_thirds(ae_meta),
    )
}

/// Decodes MN103 electronic level sensor telemetry (`0xB31FEC77` ready flag in top byte of
/// `ae_meta`, `0xB31FEC7C` = `roll_i16 | (pitch_i16 << 16)` from `0x7092DAA0` in tenths of a
/// degree, `-1800..=+1800`).
///
/// Normalizes roll modulo 90° into `[-450, +450]` so both landscape (`0°`) and portrait (`±90°`)
/// shooting show a live horizon bar centered at `0°`. Returns `None` if the sensor is not ready
/// (`ready == 0`) or out of range.
pub fn decode_level_roll_tenths(ae_meta: u32, level_word: u32) -> Option<i16> {
    if ((ae_meta >> 24) & 0xFF) == 0 {
        return None;
    }
    let raw = (level_word & 0xFFFF) as i16;
    if !(-1800..=1800).contains(&raw) {
        return None;
    }
    let norm = if raw > 1350 {
        raw - 1800
    } else if raw > 450 {
        raw - 900
    } else if raw < -1350 {
        raw + 1800
    } else if raw < -450 {
        raw + 900
    } else {
        raw
    };
    Some(norm)
}

/// Returns `true` when the level angle changed enough to warrant redrawing the horizon bar
/// (`>= 0.5°` delta or crossing the `±1.0°` green/amber snap threshold).
pub const fn level_redraw_needed(prev_tenths: i16, next_tenths: i16) -> bool {
    let delta = (next_tenths as i32 - prev_tenths as i32).abs();
    let prev_level = prev_tenths.abs() <= 10;
    let next_level = next_tenths.abs() <= 10;
    delta >= 5 || prev_level != next_level
}

/// Encodes GM-STORM1's active HUD focus for MN103 (`mbox[12]` at `0xB31FECF0`):
/// `0` = Shutter (TV), `1` = Aperture (AV), `2` = ISO (SV), `3` = EV Comp.
pub const fn focus_to_mbox(focus: DirectControlFocus) -> u32 {
    match focus {
        DirectControlFocus::None => 0,
        DirectControlFocus::Aperture => 1,
        DirectControlFocus::Iso => 2,
        DirectControlFocus::ExposureComp => 3,
    }
}

/// Approximate visual preview exposure compensation (`VG_sRGBA_8888`, `0xRRGGBBAA`) for M mode
/// when stock Panasonic "Constant Preview" is OFF and the Live View feed stays at its auto-metered
/// brightness. Returns `0` when no tint is needed, `0x000000AA` (translucent black) when the manual
/// exposure is darker than the preview feed, or `0xFFFFFFAA` (translucent white) when brighter.
///
/// Primary source (real hardware): signed 1/3-stop M-mode exposure meter delta mirrored from
/// `0x700FC718` (`0x70101261`) into the upper 16 bits of `ae_sv` (`0xB31FEC6E`). Works with
/// manual ISO, Auto ISO, manual lenses, electronic lenses, and slow shutters >= 1 s.
/// Fallback (when upper 16 bits are 0): APEX-256 delta `(manual_SV - manual_TV - manual_AV) -
/// (live_SV - live_TV - live_AV)`.
pub fn m_mode_preview_tint(ae_tv_av: u32, ae_sv: u32, ae_meta: u32, ae_manual_tv_av: u32) -> u32 {
    let mode = (ae_meta >> 16) & 0xFF;
    if mode != 18 {
        return 0;
    }
    let meter_thirds = ((ae_sv >> 16) as i16) as i32;
    if meter_thirds != 0 && (-18..=18).contains(&meter_thirds) {
        let k = meter_thirds.unsigned_abs().clamp(0, 18) as usize;
        // ±1/3-stop deadband around 0 EV prevents live AE metering noise from flickering the tint.
        if k <= 1 {
            return 0;
        }
        let alpha = if meter_thirds < 0 {
            PREVIEW_TINT_ALPHA_DARK[k] as u32
        } else {
            PREVIEW_TINT_ALPHA_BRIGHT[k] as u32
        };
        return if meter_thirds < 0 {
            alpha
        } else {
            0xFFFF_FF00 | alpha
        };
    }
    let live_sv = (ae_sv & 0xFFFF) as i16 as i32;
    if live_sv <= 0 || live_sv >= 4096 {
        return 0;
    }
    let iso_idx = (ae_meta >> 8) & 0xFF;
    let manual_sv = iso_sv_raw_from_idx(iso_idx).unwrap_or(live_sv);
    let live_tv = (ae_tv_av & 0xFFFF) as i16 as i32;
    let live_av = ((ae_tv_av >> 16) & 0xFFFF) as i16 as i32;
    let manual_tv = (ae_manual_tv_av & 0xFFFF) as i16 as i32;
    let manual_av = ((ae_manual_tv_av >> 16) & 0xFFFF) as i16 as i32;
    if live_av <= 0
        || manual_av <= 0
        || live_tv < -1536
        || manual_tv < -1536
        || (live_tv == 0 && manual_tv == 0)
    {
        return 0;
    }
    let delta = (manual_sv - manual_tv - manual_av) - (live_sv - live_tv - live_av);
    let k = ((delta.abs() * 3 + 128) / 256).clamp(0, 18) as usize;
    if k <= 1 {
        return 0;
    }
    if delta < 0 {
        PREVIEW_TINT_ALPHA_DARK[k] as u32 // R=0 G=0 B=0 A=alpha -> translucent black (darken)
    } else {
        0xFFFF_FF00 | (PREVIEW_TINT_ALPHA_BRIGHT[k] as u32) // gentle translucent white (lift)
    }
}

/// Hysteresis for preview-tint updates between user edits: ignore <~0.6 stop jitter so the live AE
/// meter cannot cause constant full-screen redraws, while still updating on larger scene changes.
pub fn preview_tint_changed(old_argb: u32, new_argb: u32) -> bool {
    if old_argb == new_argb {
        return false;
    }
    if new_argb == 0 {
        return true;
    }
    if old_argb == 0 {
        return (new_argb & 0xFF) >= 24;
    }
    if (old_argb & 0xFFFF_FF00) != (new_argb & 0xFFFF_FF00) {
        return true;
    }
    let old_a = (old_argb & 0xFF).abs_diff(new_argb & 0xFF);
    let threshold = if (new_argb & 0xFFFF_FF00) == 0xFFFF_FF00 {
        20
    } else {
        48
    };
    old_a >= threshold
}

/// Translucent black alpha per 1/3-stop underexposure (`round(255 * (1 - 2^(-k/3)))`, capped at
/// `215` so composition stays visible even at -5/-6 EV).
const PREVIEW_TINT_ALPHA_DARK: [u8; 19] = [
    0, 53, 94, 128, 154, 175, 191, 204, 210, 215, 215, 215, 215, 215, 215, 215, 215, 215, 215,
];

/// Gentle translucent white alpha per 1/3-stop overexposure (capped at `116` / ~45% so bright
/// highlights lift visibly without milky whiteout washing out shadow detail).
const PREVIEW_TINT_ALPHA_BRIGHT: [u8; 19] = [
    0, 16, 26, 36, 46, 56, 64, 72, 80, 88, 94, 99, 104, 108, 111, 113, 115, 116, 116,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disp_cycle_visits_every_density_and_wraps_to_full() {
        let mut d = HudDensity::Full;
        let mut seen = [d; 3];
        for slot in seen.iter_mut().skip(1) {
            d = disp_next_density(d).expect("density step");
            *slot = d;
        }
        assert_eq!(
            seen,
            [HudDensity::Full, HudDensity::Minimal, HudDensity::Clean]
        );
        assert_eq!(disp_next_density(HudDensity::Clean), Some(HudDensity::Full));
    }

    #[test]
    fn shutter_full_stops_land_on_standard_labels() {
        // 1/256-stop APEX: TV = stops * 256.
        let at = |stops: i32| shutter_denom(stops * 256).unwrap();
        assert_eq!(at(1), 2);
        assert_eq!(at(2), 4);
        assert_eq!(at(3), 8);
        assert_eq!(at(6), 60);
        assert_eq!(at(7), 125);
        assert_eq!(at(8), 250);
        assert_eq!(at(10), 1000);
        assert_eq!(at(12), 4000);
        assert_eq!(at(13), 8000);
        assert_eq!(at(14), 16000);
        // Thirds between 1/60 and 1/125.
        assert_eq!(shutter_denom(6 * 256 + 85), Some(80));
        assert_eq!(shutter_denom(6 * 256 + 171), Some(100));
        assert_eq!(shutter_denom(0), None);
    }

    #[test]
    fn aperture_and_iso_full_stops() {
        let av = |stops: i32| aperture_tenths(stops * 256).unwrap();
        assert_eq!(av(1), 14);
        assert_eq!(av(2), 20);
        assert_eq!(av(3), 28);
        assert_eq!(av(5), 56);
        assert_eq!(av(6), 80);
        assert_eq!(av(8), 160);
        assert_eq!(iso(10 * 85 + 1), Some(100));
        assert_eq!(iso(13 * 85 + 1), Some(200));
        assert_eq!(iso(-1), None);
    }

    #[test]
    fn ev_thirds_and_focus_encoding_match_mn103_contract() {
        assert_eq!(ev_thirds(0), None);
        assert_eq!(ev_thirds(1), Some(-15));
        assert_eq!(ev_thirds(16), Some(0));
        assert_eq!(ev_thirds(19), Some(3));
        assert_eq!(ev_thirds(31), Some(15));
        assert_eq!(ev_thirds(32), None);
        assert_eq!(focus_to_mbox(DirectControlFocus::None), 0);
        assert_eq!(focus_to_mbox(DirectControlFocus::Aperture), 1);
        assert_eq!(focus_to_mbox(DirectControlFocus::Iso), 2);
        assert_eq!(focus_to_mbox(DirectControlFocus::ExposureComp), 3);
        // Packed ae_meta (ev | iso_idx<<8 | mode<<16) + manual TV/AV resolution
        assert_eq!(iso_from_idx(0), None);
        assert_eq!(iso_from_idx(1), None);
        assert_eq!(iso_from_idx(6), Some(125));
        assert_eq!(iso_from_idx(11), Some(400));
        assert_eq!(iso_from_idx(12), Some(500));
        assert_eq!(iso_from_idx(24), Some(8000));
        assert_eq!(iso_from_idx(26), Some(10000));
        assert_eq!(iso_from_idx(28), Some(12800));
        assert_eq!(iso_from_idx(29), Some(16000));
        assert_eq!(iso_from_idx(30), Some(20000));
        assert_eq!(iso_from_idx(31), Some(25600));
        let meta_m = 16u32 | (12u32 << 8) | (18u32 << 16); // M mode, ISO 500, 0.0 EV
        let manual = 1878u32 | (1110u32 << 16); // 1/160, f/4.5
        let live_tv_av = 1536u32 | (768u32 << 16); // live AE 1/60, f/2.8
        let (ss, ap, iso_v, ev) = resolve_hud_exposure(live_tv_av, 13 * 85 + 1, 0, meta_m, manual);
        assert_eq!(
            (ss, ap, iso_v, ev),
            (Some(160), Some(45), Some(500), Some(0))
        );
        // P mode (11) with AUTO ISO (0) uses live AE TV/AV/SV + user EV (+0.3 EV = 17)
        let meta_p = 17u32 | (11u32 << 16);
        let (ss_p, ap_p, iso_p, ev_p) =
            resolve_hud_exposure(live_tv_av, 13 * 85 + 1, 0, meta_p, manual);
        assert_eq!(
            (ss_p, ap_p, iso_p, ev_p),
            (Some(60), Some(28), Some(200), Some(1))
        );
    }

    #[test]
    fn electronic_level_decoding_and_hysteresis() {
        let ready = 1u32 << 24;
        // Not ready -> None even for 0.0 deg
        assert_eq!(decode_level_roll_tenths(0, 0), None);
        // Out of range sentinel -> None
        assert_eq!(decode_level_roll_tenths(ready, 0x7FFF), None);
        // Landscape angles
        assert_eq!(decode_level_roll_tenths(ready, 0), Some(0));
        assert_eq!(decode_level_roll_tenths(ready, 150), Some(150));
        assert_eq!(
            decode_level_roll_tenths(ready, (-225i16 as u16) as u32),
            Some(-225)
        );
        // Portrait (+90° = 900, -90° = -900) normalizes to 0° horizon
        assert_eq!(decode_level_roll_tenths(ready, 900), Some(0));
        assert_eq!(decode_level_roll_tenths(ready, 885), Some(-15));
        assert_eq!(
            decode_level_roll_tenths(ready, (-900i16 as u16) as u32),
            Some(0)
        );
        // Upside-down (+180° = 1800, -180° = -1800) normalizes to 0°
        assert_eq!(decode_level_roll_tenths(ready, 1800), Some(0));
        assert_eq!(
            decode_level_roll_tenths(ready, (-1780i16 as u16) as u32),
            Some(20)
        );
        // Hysteresis: <0.5° inside same level band does not trigger redraw
        assert!(!level_redraw_needed(0, 4));
        assert!(level_redraw_needed(0, 5));
        // Crossing ±1.0° green/amber snap threshold always triggers redraw
        assert!(level_redraw_needed(9, 11));
        assert!(level_redraw_needed(-11, -10));
    }

    #[test]
    fn tables_are_strictly_ordered_thirds() {
        assert_eq!(SHUTTER_DENOMS.len(), 14 * 3 + 1);
        assert!(SHUTTER_DENOMS.windows(2).all(|w| w[0] <= w[1]));
        assert!(APERTURE_TENTHS.windows(2).all(|w| w[0] < w[1]));
        assert!(ISO_VALUES.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn m_mode_preview_tint_darkens_fast_manual_exposure_and_clears_when_matched() {
        // M mode, manual ISO 400 (idx 11), manual 1/4000 (TV=12*256=3072), f/4.0 (AV=1024)
        let meta_m = 16u32 | (11u32 << 8) | (18u32 << 16);
        let manual = 3072u32 | (1024u32 << 16);
        // Live preview metered bright at 1/60 (TV=1536), f/2.8 (AV=768), ISO 400 (SV≈1365)
        let tint = m_mode_preview_tint(1536 | (768 << 16), 1365, meta_m, manual);
        assert_ne!(
            tint & 0xFFFF_FF00,
            0xFFFF_FF00,
            "fast shutter must darken (black tint)"
        );
        assert!(
            tint & 0xFF >= 128,
            "several stops darker must be strong tint"
        );

        // Matched manual exposure -> no tint
        assert_eq!(
            m_mode_preview_tint(1536 | (768 << 16), 1365, meta_m, 1536 | (768 << 16)),
            0
        );
        // P/A/S modes never tint
        let meta_p = 16u32 | (11u32 << 8) | (11u32 << 16);
        assert_eq!(
            m_mode_preview_tint(1536 | (768 << 16), 1365, meta_p, manual),
            0
        );
        // Brighter manual exposure -> white tint
        let bright = m_mode_preview_tint(3072 | (1024 << 16), 1365, meta_m, 1536 | (768 << 16));
        assert_eq!(bright & 0xFFFF_FF00, 0xFFFF_FF00);
        assert!(bright & 0xFF > 0);

        // Hysteresis ignores small jitter but updates on large changes or clear
        assert!(!preview_tint_changed(215, 204));
        assert!(!preview_tint_changed(215, 175));
        assert!(preview_tint_changed(215, 154));
        assert!(preview_tint_changed(215, 0));
        assert!(preview_tint_changed(0, 128));
        assert!(preview_tint_changed(0x0000_00D7, 0xFFFF_FFD7));
    }

    #[test]
    fn m_mode_preview_tint_uses_real_0x700fc718_meter_thirds_and_direct_iso() {
        // Real hardware 0x700FC718 M-mode exposure meter delta in upper 16 bits of ae_sv
        // works even with AUTO ISO (iso_idx = 0) or manual lens (live_av = 0).
        let meta_m_auto_iso = 16u32 | (18u32 << 16);
        let dark_meter = 400u32 | (((-9i16) as u16 as u32) << 16); // -3.0 EV underexposed
        let dark_tint = m_mode_preview_tint(0, dark_meter, meta_m_auto_iso, 0);
        assert_eq!(dark_tint & 0xFFFF_FF00, 0, "negative meter must darken");
        assert_eq!(dark_tint & 0xFF, PREVIEW_TINT_ALPHA_DARK[9] as u32);

        let bright_meter = 400u32 | (((6i16) as u16 as u32) << 16); // +2.0 EV overexposed
        let bright_tint = m_mode_preview_tint(0, bright_meter, meta_m_auto_iso, 0);
        assert_eq!(
            bright_tint & 0xFFFF_FF00,
            0xFFFF_FF00,
            "positive meter must brighten"
        );
        assert_eq!(bright_tint & 0xFF, PREVIEW_TINT_ALPHA_BRIGHT[6] as u32);

        // ±1/3-stop deadband returns 0 so live metering jitter around 0 EV never flickers
        let jitter_neg = 400u32 | (((-1i16) as u16 as u32) << 16);
        let jitter_pos = 400u32 | ((1u16 as u32) << 16);
        assert_eq!(m_mode_preview_tint(0, jitter_neg, meta_m_auto_iso, 0), 0);
        assert_eq!(m_mode_preview_tint(0, jitter_pos, meta_m_auto_iso, 0), 0);
        assert!(!preview_tint_changed(0, 16));
        assert!(preview_tint_changed(0, 94));

        // Direct integer ISO from 0x700FC724 and 0xFFFF invalid sentinel
        assert_eq!(iso_from_live(400), Some(400));
        assert_eq!(iso_from_live(3200), Some(3200));
        assert_eq!(iso_from_live(0xFFFF), None);
        assert_eq!(iso_from_live(1365), Some(400)); // legacy APEX-256 fallback
    }
}
