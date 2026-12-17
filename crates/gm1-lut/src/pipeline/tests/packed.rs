//! Host-only reference for the packed 9³ table. The packer samples the
//! composed grade. Applying the shaper again would double-grade the result.
//! RGB order, full range and tetrahedral interpolation are hypotheses until
//! matched against the camera. No claim of an actual hardware upload.
use super::*;
use crate::{generate_recipe_lut_33, FilmRecipe};
use std::vec::Vec;

fn unpack(hybrid: &HybridIspLut) -> Vec<[u16; 3]> {
    let mut bytes = [0; GM1_ISP_9X9X9_BYTES];
    hybrid.pack_gm1_isp_9x9x9(&mut bytes);
    let (checksum, data) = bytes.split_last().unwrap();
    assert_eq!(*checksum, data.iter().copied().fold(0u8, u8::wrapping_add));
    assert!(data.iter().all(|&v| v <= 63));
    let (triples, tail) = data.as_chunks::<3>();
    assert!(tail.is_empty());
    assert_eq!(triples.len(), 729);
    triples
        .iter()
        .map(|rgb| rgb.map(|v| ((u32::from(v) * 4096 + 31) / 63) as u16))
        .collect()
}

/// Candidate for a host-side packer. All 9³ knots coincide with 33³
/// vertices. Jointly round RGB at these knots to minimize perceptual error.
/// Validation samples (including the ColorChecker) never enter the fit.
fn joint_fit(lut: &[[u16; 3]]) -> Vec<[u16; 3]> {
    let mut result = Vec::with_capacity(729);
    for i in 0..729 {
        let index = ((i / 81 * 4 * 33 + i / 9 % 9 * 4) * 33) + i % 9 * 4;
        let target = lut[index];
        let lab = srgb_to_lab(target.map(|v| f64::from(v) / 4096.));
        let mut best = (f64::INFINITY, [0; 3]);
        for mask in 0..8 {
            let candidate = core::array::from_fn(|c| {
                let scaled = u32::from(target[c]) * 63;
                let code = if mask & (1 << c) == 0 {
                    scaled / 4096
                } else {
                    scaled.div_ceil(4096)
                };
                ((code * 4096 + 31) / 63) as u16
            });
            let delta = delta_e_2000(lab, srgb_to_lab(candidate.map(|v| f64::from(v) / 4096.)));
            if delta < best.0 {
                best = (delta, candidate);
            }
        }
        result.push(best.1);
    }
    result
}

#[test]
fn packed_identity_preserves_channel_order_and_range() {
    let mut lut = vec![[0; 3]; WORKING_LUT_ENTRIES];
    Lut3DQ12::init_identity(33, &mut lut).unwrap();
    let packed = unpack(&HybridIspLut::solve_from_33(&lut));
    for (i, rgb) in packed.iter().enumerate() {
        let expected = [i % 9, i / 9 % 9, i / 81].map(|v| (v * 512) as u16);
        for (&actual, target) in rgb.iter().zip(expected) {
            assert!(actual.abs_diff(target) <= 33, "knot {i}: {rgb:?}");
        }
    }
    assert_eq!(packed[0], [0; 3]);
    assert_eq!(packed[728], [4096; 3]);
}

fn report(name: &str, lut: &[[u16; 3]]) {
    let hybrid = HybridIspLut::solve_from_33(lut);
    let packed = unpack(&hybrid);
    let joint = joint_fit(lut);
    let output_dir = std::env::var_os("GM1_ISP_STRIPS");
    let mut strips = Vec::new();
    let neutral: Vec<_> = (0..=255).map(|v| [v; 3]).collect();
    // Six contiguous ramps around the hue wheel make discontinuities visible.
    let saturated: Vec<_> = (0..6)
        .flat_map(|edge| {
            (0..=255).step_by(5).map(move |v| {
                [
                    [255, v, 0],
                    [255 - v, 255, 0],
                    [0, 255, v],
                    [0, 255 - v, 255],
                    [v, 0, 255],
                    [255, 0, 255 - v],
                ][edge]
            })
        })
        .collect();
    for (scene, samples) in [
        ("chart", &MACBETH_24_SRGB[..]),
        ("skin", &MACBETH_24_SRGB[..2]),
        ("neutral", &neutral),
        ("shadows", &neutral[..32]),
        ("highlights", &neutral[224..]),
        ("saturated", &saturated),
    ] {
        let mut rows: [Vec<u8>; 4] = core::array::from_fn(|_| Vec::new());
        let mut errors: [Vec<_>; 4] = core::array::from_fn(|_| Vec::new());
        for &pixel in samples {
            let q = pixel.map(u8_to_q12);
            let normalized = |v: u16| f64::from(v) / 4096.;
            let input = q.map(normalized);
            let stages = [
                tetrahedral_sample_f64(lut, 33, input),
                hybrid.eval_q12(q).map(normalized),
                tetrahedral_sample_f64(&packed, 9, input),
                tetrahedral_sample_f64(&joint, 9, input),
            ];
            if output_dir.is_some() {
                for (row, color) in rows.iter_mut().zip(stages) {
                    row.extend(color.map(|v| (v * 255.).round() as u8));
                }
            }
            let [reference, fit, output, candidate] = stages.map(srgb_to_lab);
            for (group, (a, b)) in errors.iter_mut().zip([
                (reference, fit),
                (fit, output),
                (reference, output),
                (reference, candidate),
            ]) {
                let delta = delta_e_2000(a, b);
                assert!(delta.is_finite());
                group.push((delta, pixel));
            }
        }
        if output_dir.is_some() {
            for row in rows {
                let scaled: Vec<u8> = (0..1024)
                    .flat_map(|x| {
                        let i = 3 * (x * samples.len() / 1024);
                        row[i..i + 3].iter().copied()
                    })
                    .collect();
                strips.extend(scaled.repeat(24));
            }
        }
        for (stage, mut values) in ["fit", "packing", "total", "joint"].into_iter().zip(errors) {
            values.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mean = values.iter().map(|v| v.0).sum::<f64>() / values.len() as f64;
            let p95 = values[(95 * values.len()).div_ceil(100) - 1].0;
            let (worst, [r, g, b]) = *values.last().unwrap();
            // Current built-ins top out at 0.677 mean and 2.559 peak on the chart.
            if scene == "chart" && stage == "total" && name != "CUSTOM" {
                assert!(mean < 0.8 && worst < 3.0, "{name}: mean={mean} max={worst}");
            }
            if scene == "chart" && stage == "joint" && name != "CUSTOM" {
                assert!(
                    mean < 0.65 && worst < 2.1,
                    "{name}: mean={mean} max={worst}"
                );
            }
            std::println!("{name},{scene},{stage},{mean:.4},{p95:.4},{worst:.4},{r},{g},{b}");
        }
    }
    if let Some(dir) = output_dir {
        let path = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&path).unwrap();
        let mut bytes = std::format!("P6\n1024 {}\n255\n", strips.len() / 3072).into_bytes();
        bytes.extend(strips);
        std::fs::write(path.join(std::format!("{name}.ppm")), bytes).unwrap();
    }
}

#[test]
fn packed_recipe_report() {
    std::println!("look,scene,stage,mean_de00,p95_de00,max_de00,worst_r,worst_g,worst_b");
    let mut lut = vec![[0; 3]; WORKING_LUT_ENTRIES];
    for recipe in FilmRecipe::ALL {
        generate_recipe_lut_33(recipe, &mut lut);
        report(recipe.name(), &lut);
    }
    let cube = "LUT_3D_SIZE 2\n0.04 0.02 0.06\n1 0.02 0\n0.1 0.95 0.04\n1 1 0.05\n0 0.1 0.9\n0.95 0.08 1\n0.1 1 0.9\n1 0.98 0.95\n";
    parse_cube_into_33(cube, &mut lut).unwrap();
    report("IMPORTED_CROSSOVER", &lut);
    if let Some(path) = std::env::var_os("GM1_REFERENCE_CUBE") {
        let contents = std::fs::read_to_string(path).unwrap();
        parse_cube_into_33(&contents, &mut lut).unwrap();
        report("CUSTOM", &lut);
    }
}
