//! Host renderer for tools/film_lab.py. Input and output are packed RGB8 except
//! for the candidate cube (33³ little-endian RGB16, red varying fastest).
#[path = "film_lab/media.rs"]
mod media;
use gm1_lut::{
    apply_grain_rgb8,
    diffusion::{apply_diffusion_rgb8, DiffusionGrade, DiffusionProfile},
    film_stock::{apply_film_stock_lut33, FilmDevConfig, FilmStock},
    generate_recipe_lut_33,
    halation::{apply_halation_rgb8, HalationMode},
    pipeline::{apply_mode_b_rgb8, HybridIspLut},
    FilmRecipe, GrainAlgorithm, GrainConfig, GrainSize, GrainStrength, WORKING_LUT_ENTRIES,
};
use gm1_sim::calibration::{apply_f64_ref_rgb8, apply_hybrid_isp_rgb8, identity_lut_33};
use std::io::{Read, Write};

fn cube(bytes: &[u8]) -> Vec<[u16; 3]> {
    assert_eq!(bytes.len(), WORKING_LUT_ENTRIES * 6);
    bytes
        .as_chunks::<6>()
        .0
        .iter()
        .map(|p| {
            std::array::from_fn(|i| {
                let v = u16::from_le_bytes([p[2 * i], p[2 * i + 1]]);
                ((u32::from(v) * 4095 + 32767) / 65535) as u16
            })
        })
        .collect()
}

fn render(rgb: &mut [u8], w: usize, h: usize, args: &[String]) {
    assert_eq!(rgb.len(), w * h * 3);
    match args[0].as_str() {
        "grain" => apply_grain_rgb8(
            rgb,
            w,
            h,
            GrainConfig {
                algo: GrainAlgorithm::FujiXTrans,
                strength: match args[1].as_str() {
                    "off" => GrainStrength::Off,
                    "weak" => GrainStrength::Weak,
                    "strong" => GrainStrength::Strong,
                    _ => panic!("strength"),
                },
                size: match args[2].as_str() {
                    "small" => GrainSize::Small,
                    "large" => GrainSize::Large,
                    _ => panic!("size"),
                },
                seed: args[3].parse().unwrap(),
            },
        ),
        "effects" => {
            let grade = if args[1] == "on" {
                DiffusionGrade::Grade1_2
            } else {
                DiffusionGrade::Off
            };
            let mode = if args[2] == "on" {
                HalationMode::Cine800T
            } else {
                HalationMode::Off
            };
            apply_diffusion_rgb8(rgb, w, h, DiffusionProfile::CleanCinema, grade);
            apply_halation_rgb8(rgb, w, h, mode);
        }
        "color" => {
            let lut = match args[1].as_str() {
                "portra" | "gold" | "cine800t" | "velvia50" | "trix" => {
                    let stock = match args[1].as_str() {
                        "portra" => FilmStock::Portra400,
                        "cine800t" => FilmStock::Cinestill800T,
                        "gold" => FilmStock::Gold200,
                        "velvia50" => FilmStock::Velvia50,
                        _ => FilmStock::TriX400,
                    };
                    // Preserve the Dec 19 baseline for the other stock experiments.
                    let iso_speed = if stock == FilmStock::Cinestill800T {
                        stock.box_iso()
                    } else {
                        FilmDevConfig::default().iso_speed
                    };
                    let mut lut = identity_lut_33();
                    apply_film_stock_lut33(
                        FilmDevConfig {
                            stock,
                            iso_speed,
                            ..Default::default()
                        },
                        &mut lut,
                    );
                    lut
                }
                "classic-chrome" => {
                    let mut lut = identity_lut_33();
                    generate_recipe_lut_33(FilmRecipe::ClassicChrome, &mut lut);
                    lut
                }
                file => cube(&std::fs::read(file).unwrap()),
            };
            match args[2].as_str() {
                "a" => apply_hybrid_isp_rgb8(&HybridIspLut::solve_from_33(&lut), rgb),
                "b" => apply_mode_b_rgb8(&lut, rgb),
                "full" => apply_f64_ref_rgb8(&lut, rgb),
                _ => panic!("mode"),
            }
        }
        _ => panic!("operation"),
    }
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args[0] == "media" {
        return media::generate(std::path::Path::new(&args[1]));
    }
    // Preserve the final twelve bits for the offline quantizer screen.
    if args[0] == "ramp" {
        let lut = cube(&std::fs::read(&args[1]).unwrap());
        let isp = HybridIspLut::solve_from_33(&lut);
        let mut output = std::io::stdout().lock();
        for level in 0..=255u32 {
            let q = ((level * 4095 + 127) / 255) as u16;
            for value in isp.eval_q12([q; 3]) {
                output.write_all(&value.to_le_bytes()).unwrap();
            }
        }
        return;
    }
    let mut rgb = Vec::new();
    std::io::stdin().read_to_end(&mut rgb).unwrap();
    render(
        &mut rgb,
        args[0].parse().unwrap(),
        args[1].parse().unwrap(),
        &args[2..],
    );
    std::io::stdout().write_all(&rgb).unwrap();
}

#[test]
fn cube_order_and_range() {
    let mut bytes = vec![0; 6 * WORKING_LUT_ENTRIES];
    bytes[6..12].copy_from_slice(&[255, 255, 0, 128, 0, 0]);
    assert_eq!(cube(&bytes)[1], [4095, 2048, 0]);
}
#[test]
fn grain_and_effects_off_are_exact() {
    for command in ["grain off small 42", "effects off off"] {
        let mut rgb = vec![123; 32 * 32 * 3];
        let args: Vec<_> = command.split_whitespace().map(String::from).collect();
        render(&mut rgb, 32, 32, &args);
        assert_eq!(rgb, vec![123; 32 * 32 * 3]);
    }
}

#[test]
fn host_stock_selectors_match_their_reference_settings() {
    for (name, stock, iso_speed) in [
        ("velvia50", FilmStock::Velvia50, 200),
        ("cine800t", FilmStock::Cinestill800T, 800),
    ] {
        let mut rgb: Vec<_> = (0..=255u8).flat_map(|v| [v; 3]).collect();
        let mut expected = rgb.clone();
        let mut lut = identity_lut_33();
        apply_film_stock_lut33(
            FilmDevConfig {
                stock,
                iso_speed,
                ..Default::default()
            },
            &mut lut,
        );
        apply_hybrid_isp_rgb8(&HybridIspLut::solve_from_33(&lut), &mut expected);
        render(&mut rgb, 256, 1, &["color".into(), name.into(), "a".into()]);
        assert_eq!(rgb, expected, "{name}");
    }
}

#[test]
fn classic_chrome_matches_catalog_lut() {
    let mut lut = identity_lut_33();
    generate_recipe_lut_33(FilmRecipe::ClassicChrome, &mut lut);
    let mut input = [20, 40, 80, 224, 140, 90, 100, 128, 150];
    let mut expected = input;
    apply_f64_ref_rgb8(&lut, &mut expected);
    assert_ne!(input, expected);
    render(
        &mut input,
        3,
        1,
        &["color".into(), "classic-chrome".into(), "full".into()],
    );
    assert_eq!(input, expected);
}
