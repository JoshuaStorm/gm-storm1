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

/// Panasonic APEX values are 1/256 stop; the UI steps in thirds (85.33 raw units).
fn third_stop_index(raw: i32) -> i32 {
    (raw + 42) / 85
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

/// Decodes MN103 live SV (1/256 stop, `0x70267f88`) to ISO.
pub fn iso(sv_raw: i32) -> Option<u16> {
    (sv_raw > 0 && sv_raw < 4096)
        .then(|| lookup(&ISO_VALUES, third_stop_index(sv_raw) - ISO_SV_INDEX_OFFSET))
}

/// Decodes MN103 live EV Comp (`*(u8*)(0x70102afa) + 1`, where `16` = 0.0 EV, `0` = uninitialized)
/// to signed 1/3-stop EV steps (`-15..=+15`, i.e., `-5.0..=+5.0 EV`).
pub fn ev_thirds(ev_raw: u32) -> Option<i8> {
    (1..=31)
        .contains(&ev_raw)
        .then(|| (ev_raw as i32 - 16) as i8)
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
    }

    #[test]
    fn tables_are_strictly_ordered_thirds() {
        assert_eq!(SHUTTER_DENOMS.len(), 14 * 3 + 1);
        assert!(SHUTTER_DENOMS.windows(2).all(|w| w[0] <= w[1]));
        assert!(APERTURE_TENTHS.windows(2).all(|w| w[0] < w[1]));
        assert!(ISO_VALUES.windows(2).all(|w| w[0] < w[1]));
    }
}
