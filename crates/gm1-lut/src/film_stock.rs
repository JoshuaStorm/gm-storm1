//! `#![no_std]` zero-allocation film negative/reversal stock, push/pull development,
//! color crossover, paper contrast, CMY filtration, and scan response (Phase 22, Package 07).
//!
//! All controls default to `Off` / neutral (`0`), preserving every existing recipe bit-for-bit.

/// Distinctive film stocks with separate negative/reversal characteristic curves,
/// color crossover, and paper/scan pairings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum FilmStock {
    #[default]
    Off = 0,
    /// Warm natural skin tones, gentle highlight roll-off, clean shadow neutrality.
    Portra400 = 1,
    /// Tungsten-balanced negative with cool cyan-blue shadows and warm amber highlights.
    Cinestill800T = 2,
    /// High-contrast reversal slide with deep shadow density and vivid green/magenta separation.
    Velvia50 = 3,
    /// Warm golden midtones, amber highlights, and mild green-shadow crossover.
    Gold200 = 4,
    /// Classic panchromatic silver monochrome with steep midtone bite and open shoulder.
    TriX400 = 5,
}

impl FilmStock {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Portra400,
        Self::Cinestill800T,
        Self::Velvia50,
        Self::Gold200,
        Self::TriX400,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Portra400,
            2 => Self::Cinestill800T,
            3 => Self::Velvia50,
            4 => Self::Gold200,
            5 => Self::TriX400,
            _ => Self::Off,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Portra400 => "PORTRA 400",
            Self::Cinestill800T => "800T",
            Self::Velvia50 => "VELVIA 50",
            Self::Gold200 => "GOLD 200",
            Self::TriX400 => "TRI-X 400",
        }
    }

    /// Nominal box speed (ISO) for each stock.
    pub const fn box_iso(self) -> u16 {
        match self {
            Self::Off => 200,
            Self::Portra400 => 400,
            Self::Cinestill800T => 800,
            Self::Velvia50 => 50,
            Self::Gold200 => 200,
            Self::TriX400 => 400,
        }
    }
}

/// Chemical development process controlling contrast, silver retention, and dye crossover.
/// Note: RGB-domain emulsion modeling approximates B/G/R layer sensitivity and yellow-filter
/// attenuation without full narrowband spectral radiance; metameric lighting cannot be separated
/// beyond the input camera's RGB primaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum DevProcess {
    #[default]
    StandardC41 = 0,
    /// Silver retention: higher contrast, deeper blacks, desaturated highlights/midtones.
    BleachBypass = 1,
    /// E-6 slide stock in C-41 chemistry: cyan/green shadow shift, warm highlights, steeper S-curve.
    CrossProcessE6 = 2,
    /// Exhausted chemistry: compressed D-max, lifted shadows, muted midtone separation.
    ExhaustedDev = 3,
    /// High-temperature push bath: aggressive shoulder roll-off, warm highlight bias, stronger clumping.
    HighTempPush = 4,
}

impl DevProcess {
    pub const ALL: [Self; 5] = [
        Self::StandardC41,
        Self::BleachBypass,
        Self::CrossProcessE6,
        Self::ExhaustedDev,
        Self::HighTempPush,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::BleachBypass,
            2 => Self::CrossProcessE6,
            3 => Self::ExhaustedDev,
            4 => Self::HighTempPush,
            _ => Self::StandardC41,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::StandardC41 => "STD C-41",
            Self::BleachBypass => "BLEACH BYP",
            Self::CrossProcessE6 => "CROSS E-6",
            Self::ExhaustedDev => "EXHAUSTED",
            Self::HighTempPush => "HI-TEMP",
        }
    }
}

/// Output print / scan tone-mapping stage paired with the developed negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum PrintResponse {
    #[default]
    ScanNeutral = 0,
    /// Warm fiber-base optical print: gentle paper toe, creamy paper white.
    OpticalFiber = 1,
    /// Glossy RC optical print: crisp D-max and snappier highlight separation.
    OpticalGlossy = 2,
}

impl PrintResponse {
    pub const ALL: [Self; 3] = [Self::ScanNeutral, Self::OpticalFiber, Self::OpticalGlossy];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::OpticalFiber,
            2 => Self::OpticalGlossy,
            _ => Self::ScanNeutral,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ScanNeutral => "SCAN",
            Self::OpticalFiber => "FIBER",
            Self::OpticalGlossy => "GLOSSY",
        }
    }
}

/// Complete film development, print, filtration, and scan configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilmDevConfig {
    pub stock: FilmStock,
    /// Exposure compensation in 1/3 EV steps (`-9..=+9`).
    pub exposure_ev_thirds: i8,
    /// Camera shooting ISO (`50..=25600`); compared against `stock.box_iso()`.
    pub iso_speed: u16,
    /// Push (+) / Pull (-) development stops (`-2..=+3`).
    pub push_pull_stops: i8,
    /// Shadow/highlight color crossover strength (`0..=15`).
    pub crossover: u8,
    /// Darkroom paper contrast grade (`-2..=+2`; `0` = Grade 2 neutral).
    pub paper_grade: i8,
    /// Enlarger CMY color head filtration (`-8..=+8` each).
    pub cmy_filtration: [i8; 3],
    /// Scanner output gamma / density offset (`-4..=+4`).
    pub scan_gamma: i8,
    /// Optical bloom / halation pairing hint (`0..=15`).
    pub bloom: u8,
    /// Chemical development process (`StandardC41`, `BleachBypass`, `CrossProcessE6`, etc.).
    pub process: DevProcess,
    /// Optical print vs neutral scanner response.
    pub print_response: PrintResponse,
    /// Simulated yellow filter layer attenuation (`0..=15`, reduces blue bleed into green/red layers).
    pub yellow_filter: u8,
}

impl Default for FilmDevConfig {
    fn default() -> Self {
        Self {
            stock: FilmStock::Off,
            exposure_ev_thirds: 0,
            iso_speed: 200,
            push_pull_stops: 0,
            crossover: 0,
            paper_grade: 0,
            cmy_filtration: [0; 3],
            scan_gamma: 0,
            bloom: 0,
            process: DevProcess::StandardC41,
            print_response: PrintResponse::ScanNeutral,
            yellow_filter: 0,
        }
    }
}

impl FilmDevConfig {
    /// Returns true when every parameter is at its neutral default (bit-exact bypass).
    pub const fn is_neutral(self) -> bool {
        matches!(self.stock, FilmStock::Off)
            && self.exposure_ev_thirds == 0
            && self.push_pull_stops == 0
            && self.crossover == 0
            && self.paper_grade == 0
            && self.cmy_filtration[0] == 0
            && self.cmy_filtration[1] == 0
            && self.cmy_filtration[2] == 0
            && self.scan_gamma == 0
            && matches!(self.process, DevProcess::StandardC41)
            && matches!(self.print_response, PrintResponse::ScanNeutral)
            && self.yellow_filter == 0
    }

    /// Modulates a `GrainTextureConfig` so push/pull development and chemical processes
    /// alter grain clumping, spatial density variation, and dye variation even at the same
    /// photographer-selected grain strength.
    pub fn modulate_grain_config(
        self,
        mut cfg: crate::grain_textures::GrainTextureConfig,
    ) -> crate::grain_textures::GrainTextureConfig {
        if self.is_neutral() || cfg.strength == crate::GrainStrength::Off {
            return cfg;
        }
        let push = self.push_pull_stops.clamp(-2, 3);
        if push >= 2 || matches!(self.process, DevProcess::HighTempPush) {
            cfg.size = match cfg.size {
                crate::GrainSize::Small => crate::GrainSize::Medium,
                crate::GrainSize::Medium | crate::GrainSize::Large => crate::GrainSize::Large,
            };
            cfg.spatial_var_pct = cfg.spatial_var_pct.saturating_add(20).min(100);
            cfg.chroma_pct = cfg.chroma_pct.saturating_add(15).min(100);
        } else if push == 1 {
            cfg.spatial_var_pct = cfg.spatial_var_pct.saturating_add(10).min(100);
        } else if push < 0 {
            cfg.spatial_var_pct = cfg.spatial_var_pct.saturating_sub(10);
        }
        if matches!(self.process, DevProcess::BleachBypass) {
            // Silver retention: stronger luma edge clumping, restrained color dye clouds
            cfg.chroma_pct /= 2;
            cfg.edge_integrate_pct = cfg.edge_integrate_pct.saturating_add(20).min(100);
        }
        cfg
    }

    /// Legacy compatibility shim: Studio byte 100 (`Studio::NEGATIVE`) belongs exclusively to
    /// PRINT Negative (`0=Off, 1=Warm, ...`) and must never activate a calibrated `FilmStock`.
    /// Callers must construct `FilmDevConfig` from `SlotExt::film_dev_config` (`STORM1_EXT.BIN`).
    pub fn from_studio_and_exposure(_v: &[u8; 180], _ev_thirds: i8, _iso_speed: u16) -> Self {
        Self::default()
    }
}

struct StockParams {
    /// Contrast slope in Q8 (`256` = 1.0).
    contrast_q8: i32,
    /// Toe softness (`0..=64`, larger = softer shadow lift).
    toe: i32,
    /// Shoulder roll-off (`0..=96`, larger = gentler highlight compression).
    shoulder: i32,
    /// Shadow tint shift in Q12 `[R, G, B]`.
    shadow_tint: [i32; 3],
    /// Highlight tint shift in Q12 `[R, G, B]`.
    highlight_tint: [i32; 3],
    /// Saturation multiplier in Q8 (`256` = 1.0, `0` = monochrome).
    sat_q8: i32,
    /// Base fog floor in Q12 (`0..=320`).
    fog: i32,
    /// Intrinsic inter-layer color crossover (`0..=16`).
    base_crossover: i32,
}

const fn stock_params(stock: FilmStock) -> StockParams {
    match stock {
        FilmStock::Off => StockParams {
            contrast_q8: 256,
            toe: 0,
            shoulder: 0,
            shadow_tint: [0, 0, 0],
            highlight_tint: [0, 0, 0],
            sat_q8: 256,
            fog: 0,
            base_crossover: 0,
        },
        FilmStock::Portra400 => StockParams {
            contrast_q8: 242,
            toe: 22,
            shoulder: 68,
            shadow_tint: [24, 10, -18],
            highlight_tint: [52, 24, -36],
            sat_q8: 244,
            fog: 36,
            base_crossover: 3,
        },
        FilmStock::Cinestill800T => StockParams {
            contrast_q8: 274,
            toe: 18,
            shoulder: 58,
            shadow_tint: [-88, 16, 112],
            highlight_tint: [96, 26, -64],
            sat_q8: 270,
            fog: 48,
            base_crossover: 6,
        },
        FilmStock::Velvia50 => StockParams {
            contrast_q8: 318,
            toe: 8,
            shoulder: 28,
            shadow_tint: [-22, -16, 42],
            highlight_tint: [28, -14, 20],
            sat_q8: 332,
            fog: 0,
            base_crossover: 5,
        },
        FilmStock::Gold200 => StockParams {
            contrast_q8: 262,
            toe: 20,
            shoulder: 52,
            shadow_tint: [-18, 28, -32],
            highlight_tint: [110, 56, -92],
            sat_q8: 276,
            fog: 32,
            base_crossover: 4,
        },
        FilmStock::TriX400 => StockParams {
            contrast_q8: 296,
            toe: 24,
            shoulder: 62,
            shadow_tint: [0, 0, 0],
            highlight_tint: [0, 0, 0],
            sat_q8: 0,
            fog: 44,
            base_crossover: 0,
        },
    }
}

/// Smooth Q12 film characteristic curve with toe lift and highlight shoulder roll-off.
#[inline]
fn hd_curve(x: i32, toe: i32, shoulder: i32) -> i32 {
    let mut v = x.clamp(0, 4096);
    if v < 1024 && toe > 0 {
        // Gentle toe compression lifting deep shadows smoothly
        v += (1024 - v) * v * toe / 262_144;
    }
    if v > 2816 && shoulder > 0 {
        // Smooth C1-continuous highlight shoulder: slope 1 at 2816, gently rolling off upper
        // highlights while preserving luminous film-paper whites (~244-253/255 instead of gray).
        // Strictly monotonic for all shoulder in 0..=96 (min slope 1 - 2*96/512 = 0.625 > 0).
        let excess = v - 2816;
        let compress = ((excess * excess) >> 10) * shoulder / 640;
        v = 2816 + excess - compress;
    }
    v.clamp(0, 4096)
}

/// Bakes `cfg` into a Q12 3D LUT in-place (`0..=4096`). Neutral configs are a bit-exact no-op.
pub fn apply_film_stock_lut33(cfg: FilmDevConfig, lut: &mut [[u16; 3]]) {
    if cfg.is_neutral() {
        return;
    }
    let sp = stock_params(cfg.stock);
    let push = i32::from(cfg.push_pull_stops.clamp(-2, 3));
    let paper = i32::from(cfg.paper_grade.clamp(-2, 2));
    let ev = i32::from(cfg.exposure_ev_thirds.clamp(-9, 9));
    let scan = i32::from(cfg.scan_gamma.clamp(-4, 4));

    // ISO ratio relative to stock box speed adds subtle push/pull grain/contrast pressure
    let box_iso = sp_iso_log2(cfg.stock.box_iso());
    let cur_iso = sp_iso_log2(cfg.iso_speed.max(50));
    let iso_delta = (cur_iso - box_iso).clamp(-2, 3);

    // Multiplicative push/pull sensitivity gain in Q8 (256 = 1.0x) so a 2-stop under + 2-stop push
    // recovers midtones cleanly while revealing pushed shadow texture, fog, and steeper highlight roll-off.
    let push_gain_q8: i32 = match push {
        -2 => 64,
        -1 => 128,
        0 => 256,
        1 => 512,
        2 => 1024,
        _ => 2048,
    };
    let exp_shift = ev * 140;
    // Process & print response adjustments
    let (proc_slope, proc_sat, proc_sh_tint, proc_hi_tint, proc_fog) = match cfg.process {
        DevProcess::StandardC41 => (0, 0, [0, 0, 0], [0, 0, 0], 0),
        DevProcess::BleachBypass => (72, -108, [-18, -10, 14], [12, 6, -12], -12),
        DevProcess::CrossProcessE6 => (52, 44, [-42, 36, 48], [46, -12, -44], 18),
        DevProcess::ExhaustedDev => (-44, -48, [16, 12, -14], [-18, -12, -8], 84),
        DevProcess::HighTempPush => (48, 20, [24, -10, -28], [38, 16, -24], 42),
    };
    let (print_slope, print_toe, print_hi_warm) = match cfg.print_response {
        PrintResponse::ScanNeutral => (0, 0, 0),
        PrintResponse::OpticalFiber => (-14, 18, 22),
        PrintResponse::OpticalGlossy => (26, -8, 0),
    };
    let yf = i32::from(cfg.yellow_filter.min(15));
    // Effective contrast slope in Q8: stock + push/pull + paper grade + process + print + ISO pressure
    let slope_q8 =
        (sp.contrast_q8 + push * 28 + paper * 26 + iso_delta * 10 + proc_slope + print_slope)
            .clamp(130, 440);
    // Shoulder softens on pull, tightens slightly on push
    let shoulder = (sp.shoulder - push * 6).clamp(8, 110);
    let toe = (sp.toe + if push < 0 { (-push) * 6 } else { 0 } + print_toe).clamp(0, 84);
    let fog = (sp.fog + push.max(0) * 18 + proc_fog).clamp(0, 380);
    let cross = (sp.base_crossover + i32::from(cfg.crossover.min(15))).clamp(0, 24);
    let sat_q8 = if sp.sat_q8 == 0 {
        0
    } else {
        (sp.sat_q8 + push * 14 + paper * 8 + proc_sat).clamp(32, 420)
    };
    let cmy = [
        i32::from(cfg.cmy_filtration[0].clamp(-8, 8)) * 28,
        i32::from(cfg.cmy_filtration[1].clamp(-8, 8)) * 28,
        i32::from(cfg.cmy_filtration[2].clamp(-8, 8)) * 28,
    ];

    for px in lut.iter_mut() {
        // Simulated yellow filter layer attenuates blue bleed into green/red emulsion layers.
        let raw_b = i32::from(px[2].min(4096));
        let layer_in = [
            i32::from(px[0].min(4096)),
            i32::from(px[1].min(4096)),
            (raw_b - (raw_b * yf) / 64).clamp(0, 4096),
        ];
        let mut ch = [0i32; 3];
        for (c, &x0) in layer_in.iter().enumerate() {
            // 1. Push/pull speed gain + exposure + contrast around 18% middle grey (~1880 in sRGB Q12)
            let x_pushed = (x0 * push_gain_q8) >> 8;
            let mut x = (x_pushed + exp_shift - 1880) * slope_q8 / 256 + 1880;
            // 2. Characteristic H&D toe + shoulder curve
            x = hd_curve(x, toe, shoulder);
            // 3. Shadow / highlight color crossover (stock + process + print paper warmth)
            let hi_w = x.clamp(0, 4096);
            let sh_w = 4096 - hi_w;
            let sh_t = sp.shadow_tint[c] + proc_sh_tint[c];
            let hi_t = sp.highlight_tint[c]
                + proc_hi_tint[c]
                + if c == 0 {
                    print_hi_warm
                } else if c == 2 {
                    -print_hi_warm
                } else {
                    0
                };
            let tint = (sh_t * sh_w + hi_t * hi_w) / 4096;
            x += tint * (16 + cross) / 16;
            // 4. Enlarger CMY filtration (subtractive: C removes R, M removes G, Y removes B)
            x -= cmy[c];
            // 5. Base fog floor & scanner density gamma
            x = fog + x.clamp(0, 4096) * (4096 - fog) / 4096;
            if scan != 0 {
                let mid_curve = x * (4096 - x) / 4096;
                x += mid_curve * scan / 16;
            }
            ch[c] = x.clamp(0, 4096);
        }

        // 6. Monochrome / saturation & inter-layer dye crossover
        let luma = (77 * ch[0] + 150 * ch[1] + 29 * ch[2]) / 256;
        for c in 0..3 {
            let mixed = ch[c] + (ch[(c + 1) % 3] - ch[c]) * cross / 128;
            let out = luma + (mixed - luma) * sat_q8 / 256;
            px[c] = out.clamp(0, 4096) as u16;
        }
    }
}

/// Approximate integer log2(iso / 50) for ISO speed scaling (`50->0, 100->1, 200->2, 400->3, ...`).
fn sp_iso_log2(iso: u16) -> i32 {
    let ratio = iso / 50;
    if ratio <= 1 {
        0
    } else {
        (15 - ratio.leading_zeros() as i32).clamp(0, 9)
    }
}

/// Summary metrics for one step of a film exposure sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExposureSweepPoint {
    pub ev_thirds: i8,
    pub mean_luma: u8,
    pub shadow_p05: u8,
    pub highlight_p95: u8,
    pub clipped_highlights: u32,
    pub mean_chroma: u8,
}

/// Evaluates a single RGB888 buffer through a baked `FilmDevConfig` LUT at `ev_thirds`.
pub fn evaluate_exposure_point(
    mut cfg: FilmDevConfig,
    ev_thirds: i8,
    rgb: &[u8],
    lut_buf: &mut [[u16; 3]],
) -> ExposureSweepPoint {
    cfg.exposure_ev_thirds = ev_thirds;
    let _ = crate::Lut3DQ12::init_identity(crate::WORKING_LUT_SIZE, lut_buf);
    apply_film_stock_lut33(cfg, lut_buf);

    let mut hist = [0u32; 256];
    let mut luma_sum = 0u64;
    let mut chroma_sum = 0u64;
    let mut clipped = 0u32;
    let mut count = 0u64;

    for px in rgb.as_chunks::<3>().0 {
        let q = [
            ((px[0] as u16) << 4) | ((px[0] as u16) >> 4),
            ((px[1] as u16) << 4) | ((px[1] as u16) >> 4),
            ((px[2] as u16) << 4) | ((px[2] as u16) >> 4),
        ];
        let out = crate::pipeline::tetrahedral_sample_q12(lut_buf, crate::WORKING_LUT_SIZE, q);
        let r = ((out[0] as u32 * 255 + 2048) >> 12).min(255) as u8;
        let g = ((out[1] as u32 * 255 + 2048) >> 12).min(255) as u8;
        let b = ((out[2] as u32 * 255 + 2048) >> 12).min(255) as u8;
        let luma = ((77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) >> 8) as u8;
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        hist[luma as usize] += 1;
        luma_sum += u64::from(luma);
        chroma_sum += u64::from(chroma);
        if r >= 253 || g >= 253 || b >= 253 {
            clipped += 1;
        }
        count += 1;
    }

    let total = count.max(1) as u32;
    let p05_target = total / 20;
    let p95_target = (total * 19) / 20;
    let (mut acc, mut p05, mut p95) = (0u32, 0u8, 255u8);
    let mut found_p05 = false;
    for (bin, &c) in hist.iter().enumerate() {
        acc += c;
        if !found_p05 && acc >= p05_target {
            p05 = bin as u8;
            found_p05 = true;
        }
        if acc >= p95_target {
            p95 = bin as u8;
            break;
        }
    }

    ExposureSweepPoint {
        ev_thirds,
        mean_luma: (luma_sum / count.max(1)) as u8,
        shadow_p05: p05,
        highlight_p95: p95,
        clipped_highlights: clipped,
        mean_chroma: (chroma_sum / count.max(1)) as u8,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    #[test]
    fn neutral_default_preserves_existing_recipes_bit_for_bit() {
        let mut lut = vec![[0u16; 3]; crate::WORKING_LUT_ENTRIES];
        crate::generate_recipe_lut_33(crate::FilmRecipe::Portra400, &mut lut);
        let original = lut.clone();
        apply_film_stock_lut33(FilmDevConfig::default(), &mut lut);
        assert_eq!(lut, original);
    }

    #[test]
    fn all_stocks_are_bounded_distinct_and_pass_exposure_sweep() {
        let mut lut = vec![[0u16; 3]; crate::WORKING_LUT_ENTRIES];
        // Synthetic ramp + skin + highlight test strip
        let mut strip = vec![0u8; 64 * 16 * 3];
        for y in 0..16 {
            for x in 0..64 {
                let i = (y * 64 + x) * 3;
                let v = (x * 4).min(255) as u8;
                strip[i] = v;
                strip[i + 1] = ((u16::from(v) * 210) >> 8) as u8;
                strip[i + 2] = ((u16::from(v) * 175) >> 8) as u8;
            }
        }

        let mut mid_samples = vec![];
        for stock in FilmStock::ALL {
            if stock == FilmStock::Off {
                continue;
            }
            let cfg = FilmDevConfig {
                stock,
                iso_speed: stock.box_iso(),
                ..Default::default()
            };
            let under = evaluate_exposure_point(cfg, -6, &strip, &mut lut);
            let nominal = evaluate_exposure_point(cfg, 0, &strip, &mut lut);
            let over = evaluate_exposure_point(cfg, 6, &strip, &mut lut);
            assert!(lut.iter().flatten().all(|&v| v <= 4096));
            assert!(
                under.mean_luma < nominal.mean_luma && nominal.mean_luma < over.mean_luma,
                "{}: exposure sweep must be monotonic ({}, {}, {})",
                stock.label(),
                under.mean_luma,
                nominal.mean_luma,
                over.mean_luma
            );
            if stock == FilmStock::TriX400 {
                assert_eq!(nominal.mean_chroma, 0);
            }
            mid_samples.push(lut[(16 * 33 + 16) * 33 + 16]);
        }
        // Every color stock produces a distinct midtone signature
        for i in 0..mid_samples.len() {
            for j in (i + 1)..mid_samples.len() {
                assert_ne!(mid_samples[i], mid_samples[j]);
            }
        }
    }

    #[test]
    fn push_pull_and_filtration_modify_contrast_and_balance() {
        let mut lut = vec![[0u16; 3]; crate::WORKING_LUT_ENTRIES];
        let base = FilmDevConfig {
            stock: FilmStock::Portra400,
            iso_speed: 400,
            ..Default::default()
        };
        let pushed = FilmDevConfig {
            push_pull_stops: 2,
            cmy_filtration: [4, -2, 0],
            ..base
        };
        let _ = crate::Lut3DQ12::init_identity(crate::WORKING_LUT_SIZE, &mut lut);
        apply_film_stock_lut33(base, &mut lut);
        let base_mid = lut[(16 * 33 + 16) * 33 + 16];

        let _ = crate::Lut3DQ12::init_identity(crate::WORKING_LUT_SIZE, &mut lut);
        apply_film_stock_lut33(pushed, &mut lut);
        let pushed_mid = lut[(16 * 33 + 16) * 33 + 16];
        assert_ne!(base_mid, pushed_mid);
        // Cyan filtration (+4) reduces Red relative to Green
        assert!(pushed_mid[0] < pushed_mid[1]);
    }

    #[test]
    fn shoulder_is_strictly_monotonic_and_preserves_luminous_whites() {
        for shoulder in [28, 52, 58, 62, 68, 96] {
            let mut prev = hd_curve(2816, 20, shoulder);
            for x in (2848..=4096).step_by(32) {
                let cur = hd_curve(x, 20, shoulder);
                assert!(
                    cur > prev,
                    "shoulder={shoulder} lost monotonicity at x={x}: prev={prev} cur={cur}"
                );
                prev = cur;
            }
            assert!(
                prev >= 3800,
                "shoulder={shoulder} crushed pure white too low: {prev}"
            );
        }
        let mut lut = vec![[0u16; 3]; crate::WORKING_LUT_ENTRIES];
        for stock in [
            FilmStock::Portra400,
            FilmStock::Cinestill800T,
            FilmStock::Velvia50,
            FilmStock::Gold200,
            FilmStock::TriX400,
        ] {
            let _ = crate::Lut3DQ12::init_identity(crate::WORKING_LUT_SIZE, &mut lut);
            apply_film_stock_lut33(
                FilmDevConfig {
                    stock,
                    ..Default::default()
                },
                &mut lut,
            );
            let white = lut[crate::WORKING_LUT_ENTRIES - 1];
            let luma = (white[0] as u32 + white[1] as u32 + white[2] as u32) / 3;
            assert!(
                luma >= 3700,
                "stock {:?} crushed white point to gray: {:?}",
                stock,
                white
            );
        }
    }
}
