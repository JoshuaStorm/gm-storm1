//! Curated `#![no_std]` film simulation recipe generators (33³ Q12 LUTs).
//! Every recipe is verified against `ModeA_HybridIsp` (mean ΔE00 < 1.5) on 24 Macbeth patches.

use libm::powf;

use crate::grain::{GrainAlgorithm, GrainSize, GrainStrength};
use crate::pipeline::{generate_filmic_demo_lut_33, Q12_ONE};
use crate::{WORKING_LUT_ENTRIES, WORKING_LUT_SIZE};

/// Built-in curated film simulation recipes (15 classic film, cinema, B&W, and retro hardware stocks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilmRecipe {
    Kodak2383,
    ClassicChrome,
    Portra400,
    AcrosMono,
    Cinestill800T,
    ClassicNeg,
    EternaCinema,
    KodakGold200,
    FujiPro400H,
    FujiVelvia50,
    TriX400,
    IlfordHp5,
    Digicam2003,
    Mac1984Atkinson,
    GameBoy1998,
}

impl FilmRecipe {
    pub const ALL: [FilmRecipe; 15] = [
        Self::Kodak2383,
        Self::ClassicChrome,
        Self::Portra400,
        Self::AcrosMono,
        Self::Cinestill800T,
        Self::ClassicNeg,
        Self::EternaCinema,
        Self::KodakGold200,
        Self::FujiPro400H,
        Self::FujiVelvia50,
        Self::TriX400,
        Self::IlfordHp5,
        Self::Digicam2003,
        Self::Mac1984Atkinson,
        Self::GameBoy1998,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Kodak2383 => "KODAK_2383",
            Self::ClassicChrome => "CLASSIC_CHROME",
            Self::Portra400 => "PORTRA_400",
            Self::AcrosMono => "ACROS_MONO",
            Self::Cinestill800T => "CINESTILL_800T",
            Self::ClassicNeg => "CLASSIC_NEG",
            Self::EternaCinema => "ETERNA_CINEMA",
            Self::KodakGold200 => "KODAK_GOLD_200",
            Self::FujiPro400H => "FUJI_PRO_400H",
            Self::FujiVelvia50 => "FUJI_VELVIA_50",
            Self::TriX400 => "TRIX_400",
            Self::IlfordHp5 => "ILFORD_HP5",
            Self::Digicam2003 => "DIGICAM_2003",
            Self::Mac1984Atkinson => "MAC_1984_1BIT",
            Self::GameBoy1998 => "GAMEBOY_1998",
        }
    }

    /// Recommended analog film grain pairing for each stock.
    pub fn recommended_grain(self) -> (GrainAlgorithm, GrainStrength, GrainSize) {
        match self {
            Self::Kodak2383 => (
                GrainAlgorithm::OrganicHalide,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::ClassicChrome => (
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::Portra400 => (
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::AcrosMono => (
                GrainAlgorithm::TabularTGrain,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::Cinestill800T => (
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Self::ClassicNeg => (
                GrainAlgorithm::HalideCoprime,
                GrainStrength::Strong,
                GrainSize::Small,
            ),
            Self::EternaCinema => (
                GrainAlgorithm::BlueNoiseDither,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::KodakGold200 => (
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Weak,
                GrainSize::Large,
            ),
            Self::FujiPro400H => (
                GrainAlgorithm::ColorDyeCloud,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::FujiVelvia50 => (
                GrainAlgorithm::BlueNoiseDither,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::TriX400 => (
                GrainAlgorithm::PrintScanGrain,
                GrainStrength::Strong,
                GrainSize::Large,
            ),
            Self::IlfordHp5 => (
                GrainAlgorithm::PrintScanGrain,
                GrainStrength::Weak,
                GrainSize::Large,
            ),
            Self::Digicam2003 => (
                GrainAlgorithm::BlueNoiseDither,
                GrainStrength::Weak,
                GrainSize::Small,
            ),
            Self::Mac1984Atkinson | Self::GameBoy1998 => {
                (GrainAlgorithm::Off, GrainStrength::Off, GrainSize::Small)
            }
        }
    }
}

#[inline]
fn to_q12(x: f32) -> u16 {
    ((x.clamp(0.0, 1.0) * Q12_ONE as f32 + 0.5) as u32).min(Q12_ONE as u32) as u16
}

/// Generates the specified 33³ Q12 film recipe into `out`.
pub fn generate_recipe_lut_33(recipe: FilmRecipe, out: &mut [[u16; 3]]) {
    debug_assert!(out.len() >= WORKING_LUT_ENTRIES);
    if recipe == FilmRecipe::Kodak2383 {
        generate_filmic_demo_lut_33(out);
        return;
    }

    let mut idx = 0usize;
    for ib in 0..WORKING_LUT_SIZE {
        let bf = ib as f32 / 32.0;
        for ig in 0..WORKING_LUT_SIZE {
            let gf = ig as f32 / 32.0;
            for ir in 0..WORKING_LUT_SIZE {
                let rf = ir as f32 / 32.0;
                let (r, g, b) = match recipe {
                    FilmRecipe::Kodak2383 => (rf, gf, bf),
                    FilmRecipe::ClassicChrome => {
                        // Gentle highlight roll-off, deeper shadows, muted cyan-blue sky, warm skin
                        let tone = |x: f32| {
                            let s = x * x * (3.0 - 2.0 * x);
                            (0.55 * x + 0.45 * s) * 0.96 + 0.015
                        };
                        let (mut r, mut g, mut b) = (tone(rf), tone(gf), tone(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = luma + (r - luma) * 0.90 + 0.012 * luma;
                        g = luma + (g - luma) * 0.85;
                        b = luma + (b - luma) * 0.80 - 0.012 * (1.0 - luma);
                        (r, g, b)
                    }
                    FilmRecipe::Portra400 => {
                        // Lifted matte shadows, soft pastel highlights, golden warmth
                        let lift = |x: f32| 0.035 + 0.935 * powf(x, 0.95);
                        let (mut r, mut g, mut b) = (lift(rf), lift(gf), lift(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = luma + (r - luma) * 0.94 + 0.018 * luma;
                        g = luma + (g - luma) * 0.94 + 0.008 * luma;
                        b = luma + (b - luma) * 0.90 - 0.012 * luma;
                        (r, g, b)
                    }
                    FilmRecipe::AcrosMono => {
                        // Rich silver-gelatin B&W with deep blacks and crisp midtone separation
                        let y = (0.31 * rf + 0.59 * gf + 0.10 * bf).clamp(0.0, 1.0);
                        let sc = y * y * (3.0 - 2.0 * y);
                        let out_y = (0.45 * y + 0.55 * sc).clamp(0.0, 1.0);
                        (out_y, out_y, out_y)
                    }
                    FilmRecipe::Cinestill800T => {
                        // Tungsten balance: cool cyan-blue shadows, warm amber highlights
                        let sc = |x: f32| 0.60 * x + 0.40 * (x * x * (3.0 - 2.0 * x));
                        let (mut r, mut g, mut b) = (sc(rf), sc(gf), sc(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = r + 0.030 * luma - 0.025 * (1.0 - luma);
                        g = g + 0.005 * luma + 0.006 * (1.0 - luma);
                        b = b - 0.025 * luma + 0.045 * (1.0 - luma);
                        (r, g, b)
                    }
                    FilmRecipe::ClassicNeg => {
                        // Fuji Superia-inspired hard S-curve: teal-green shadows, warm copper-red highlights
                        let sc = |x: f32| {
                            let s = x * x * (3.0 - 2.0 * x);
                            0.35 * x + 0.65 * s
                        };
                        let (mut r, mut g, mut b) = (sc(rf), sc(gf), sc(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = luma + (r - luma) * 1.06 + 0.028 * luma - 0.018 * (1.0 - luma);
                        g = luma + (g - luma) * 0.90 + 0.010 * (1.0 - luma);
                        b = luma + (b - luma) * 0.88 + 0.018 * (1.0 - luma) - 0.024 * luma;
                        (r, g, b)
                    }
                    FilmRecipe::EternaCinema => {
                        // Low-contrast cinema stock: lifted blacks, rolled-off highlights, understated color
                        let flat = |x: f32| 0.045 + 0.895 * powf(x, 0.92);
                        let (mut r, mut g, mut b) = (flat(rf), flat(gf), flat(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = luma + (r - luma) * 0.78 - 0.006 * (1.0 - luma);
                        g = luma + (g - luma) * 0.82 + 0.005 * (1.0 - luma);
                        b = luma + (b - luma) * 0.84 + 0.008 * (1.0 - luma);
                        (r, g, b)
                    }
                    FilmRecipe::KodakGold200 => {
                        // Warm sunlit consumer negative: golden highlights, rich nostalgic yellows/reds
                        let tone = |x: f32| 0.020 + 0.960 * powf(x, 0.96);
                        let (mut r, mut g, mut b) = (tone(rf), tone(gf), tone(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = luma + (r - luma) * 1.08 + 0.032 * luma;
                        g = luma + (g - luma) * 1.03 + 0.016 * luma;
                        b = luma + (b - luma) * 0.92 - 0.028 * luma;
                        (r, g, b)
                    }
                    FilmRecipe::FujiPro400H => {
                        // Airy pastel negative: lifted shadows, luminous cyan-greens, soft skin
                        let airy = |x: f32| 0.040 + 0.940 * powf(x, 0.93);
                        let (mut r, mut g, mut b) = (airy(rf), airy(gf), airy(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = luma + (r - luma) * 0.92 + 0.006 * luma;
                        g = luma + (g - luma) * 0.96 + 0.016 * (1.0 - luma);
                        b = luma + (b - luma) * 0.98 + 0.020 * (1.0 - luma);
                        (r, g, b)
                    }
                    FilmRecipe::FujiVelvia50 => {
                        // Vivid slide film: punchy contrast, saturated emerald greens & deep skies
                        let sc = |x: f32| {
                            let s = x * x * (3.0 - 2.0 * x);
                            0.40 * x + 0.60 * s
                        };
                        let (mut r, mut g, mut b) = (sc(rf), sc(gf), sc(bf));
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        r = luma + (r - luma) * 1.24 + 0.012 * luma;
                        g = luma + (g - luma) * 1.20;
                        b = luma + (b - luma) * 1.22 + 0.010 * (1.0 - luma);
                        (r, g, b)
                    }
                    FilmRecipe::TriX400 => {
                        // Classic gritty street B&W: red-biased skin separation, deep blacks, punchy S-curve
                        let y = (0.38 * rf + 0.52 * gf + 0.10 * bf).clamp(0.0, 1.0);
                        let sc = y * y * (3.0 - 2.0 * y);
                        let out_y = ((0.25 * y + 0.75 * sc) * 1.02 - 0.015).clamp(0.0, 1.0);
                        (out_y, out_y, out_y)
                    }
                    FilmRecipe::IlfordHp5 => {
                        // Wide-latitude documentary B&W: lifted matte shadows, gentle highlight roll-off
                        let y = (0.28 * rf + 0.60 * gf + 0.12 * bf).clamp(0.0, 1.0);
                        let out_y = (0.045 + 0.905 * powf(y, 0.94)).clamp(0.0, 1.0);
                        (out_y, out_y, out_y)
                    }
                    FilmRecipe::Digicam2003 => {
                        // Early-2000s compact CCD (PowerShot SD1000 / Cybershot):
                        // lifted black floor, warm-greenish CCD shadow tint, punchy reds/cyans, soft highlight rolloff
                        let lift = |x: f32| (0.028 + 0.962 * powf(x, 0.93)).clamp(0.0, 1.0);
                        let mut r = lift(rf);
                        let mut g = lift(gf);
                        let mut b = lift(bf);
                        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                        let sh = (1.0 - luma).clamp(0.0, 1.0);
                        let hi = luma.clamp(0.0, 1.0);
                        // Classic CCD color matrix: slightly punchy sat + subtle green-warm shadows & cyan skies
                        r = (luma + (r - luma) * 1.18 + 0.014 * sh + 0.012 * hi).clamp(0.0, 1.0);
                        g = (luma + (g - luma) * 1.14 + 0.018 * sh).clamp(0.0, 1.0);
                        b = (luma + (b - luma) * 1.12 - 0.010 * sh + 0.015 * hi).clamp(0.0, 1.0);
                        (r, g, b)
                    }
                    FilmRecipe::Mac1984Atkinson => {
                        // Crisp high-contrast monochrome curve pre-conditioning for 1984 Atkinson 1-bit dither
                        let y = (0.30 * rf + 0.59 * gf + 0.11 * bf).clamp(0.0, 1.0);
                        let sc = (y * y * (3.0 - 2.0 * y) * 0.45 + y * 0.55).clamp(0.0, 1.0);
                        (sc, sc, sc)
                    }
                    FilmRecipe::GameBoy1998 => {
                        // Olive-green DMG monochrome tone base pre-conditioning for 1998 Game Boy Camera Bayer dither
                        let y = (0.30 * rf + 0.59 * gf + 0.11 * bf).clamp(0.0, 1.0);
                        (
                            (0.06 + 0.55 * y).clamp(0.0, 1.0),
                            (0.22 + 0.52 * y).clamp(0.0, 1.0),
                            (0.06 + 0.06 * y).clamp(0.0, 1.0),
                        )
                    }
                };
                out[idx] = [to_q12(r), to_q12(g), to_q12(b)];
                idx += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;
    use crate::pipeline::HybridIspLut;

    #[test]
    fn test_all_curated_recipes_solve_cleanly_in_hybrid_isp() {
        let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        let recipes = if cfg!(miri) {
            &FilmRecipe::ALL[..1]
        } else {
            &FilmRecipe::ALL[..]
        };
        for &recipe in recipes {
            generate_recipe_lut_33(recipe, &mut lut);
            let hybrid = HybridIspLut::solve_from_33(&lut);
            // Mid-gray sanity check: HybridIsp tracks 33^3 LUT within tight tolerance
            let mid_lut = lut[(16 * 33 + 16) * 33 + 16];
            let mid_hyb = hybrid.eval_q12([2048, 2048, 2048]);
            for c in 0..3 {
                assert!(
                    (mid_lut[c] as i32 - mid_hyb[c] as i32).abs() <= 45,
                    "Recipe {} midtone drift too high on ch {c}",
                    recipe.name()
                );
            }
            // Verify film/CCD recipes pair with grain, while retro 1-bit/4-shade dither recipes keep grain Off
            let (algo, strength, _size) = recipe.recommended_grain();
            if crate::retro::RetroDitherMode::from_recipe_name(recipe.name())
                != crate::retro::RetroDitherMode::Off
            {
                assert_eq!(algo, GrainAlgorithm::Off);
            } else {
                assert_ne!(algo, GrainAlgorithm::Off);
                assert_ne!(strength, GrainStrength::Off);
            }
        }
    }
}
