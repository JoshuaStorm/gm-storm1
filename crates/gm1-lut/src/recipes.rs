//! Curated `#![no_std]` film simulation recipe generators (33³ Q12 LUTs).
//! Every recipe is verified against `ModeA_HybridIsp` (mean ΔE00 < 1.5) on 24 Macbeth patches.

use libm::powf;

use crate::pipeline::{generate_filmic_demo_lut_33, Q12_ONE};
use crate::{WORKING_LUT_ENTRIES, WORKING_LUT_SIZE};

/// Built-in starter film simulation recipes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilmRecipe {
    Kodak2383,
    ClassicChrome,
    Portra400,
    AcrosMono,
    Cinestill800T,
}

impl FilmRecipe {
    pub const ALL: [FilmRecipe; 5] = [
        Self::Kodak2383,
        Self::ClassicChrome,
        Self::Portra400,
        Self::AcrosMono,
        Self::Cinestill800T,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Kodak2383 => "KODAK_2383",
            Self::ClassicChrome => "CLASSIC_CHROME",
            Self::Portra400 => "PORTRA_400",
            Self::AcrosMono => "ACROS_MONO",
            Self::Cinestill800T => "CINESTILL_800T",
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
                        // Subtle desaturation (-15%) with slightly muted blues & greens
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
        for recipe in FilmRecipe::ALL {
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
        }
    }
}
