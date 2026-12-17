//! Synthetic photographic fixtures and display-referred metrics.
use super::*;
use std::vec::Vec;
const W: usize = 96;
const H: usize = 48;

fn fixture(scene: usize, frame: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(W * H * 3);
    for y in 0..H {
        for x in 0..W {
            let ramp = (255 * x / (W - 1)) as u8;
            let dx = x as f64 - 48.;
            let dy = y as f64 - 24.;
            let p = match scene {
                0 => [75 + ramp / 3, 125 + ramp / 3, 170 + ramp / 3],
                1 => [ramp, (ramp as u16 * 3 / 4) as u8, ramp / 2],
                2 => {
                    if x < 48 {
                        [255, 0, ramp]
                    } else {
                        [ramp, 0, 255]
                    }
                }
                3 => {
                    if (x + y) % 2 == 0 {
                        [38, 112, 60]
                    } else {
                        [83, 148, 45]
                    }
                }
                4 => {
                    if (x + 3 * y) % 97 == 0 {
                        [255, 203, 145]
                    } else {
                        [ramp / 20; 3]
                    }
                }
                5 => {
                    if dx * dx + dy * dy < 260. {
                        [95, 65, 53]
                    } else {
                        [225 + ramp / 9; 3]
                    }
                }
                6 => {
                    if (dy.atan2(dx) * 24.).sin() > 0. {
                        [255; 3]
                    } else {
                        [0; 3]
                    }
                }
                7 => {
                    if x < 32 + frame {
                        [0; 3]
                    } else {
                        [255; 3]
                    }
                }
                8 => {
                    MACBETH_24_SRGB[x / 4].map(|c| ((c as usize * (y / 16 + 1)) / 2).min(255) as u8)
                }
                _ => [if y < 24 { 0 } else { 128 }; 3],
            };
            pixels.extend_from_slice(&p);
        }
    }
    pixels
}

fn metrics(reference: &[u8], image: &[u8]) -> [f64; 6] {
    let n = image.len() as f64;
    let mut de = Vec::new();
    for (a, b) in reference
        .as_chunks::<3>()
        .0
        .iter()
        .zip(image.as_chunks::<3>().0.iter())
    {
        let lab = |p: &[u8]| srgb_to_lab([p[0], p[1], p[2]].map(|v| v as f64 / 255.));
        de.push(delta_e_2000(lab(a), lab(b)));
    }
    de.sort_by(f64::total_cmp);
    let mean = |p: &[u8]| p.iter().map(|&v| v as f64).sum::<f64>() / n;
    let (u, v) = (mean(reference), mean(image));
    let (mut err, mut cov, mut variance, mut clips) = (0., 0., 0., 0.);
    for (&x, &y) in reference.iter().zip(image) {
        if (y == 0 || y == 255) && x != 0 && x != 255 {
            clips += 1.;
        }
        let (a, b) = (x as f64, y as f64);
        err += (a - b).powi(2);
        cov += (a - u) * (b - v);
        variance += (a - u).powi(2) + (b - v).powi(2);
    }
    let ssim = (2. * u * v + 6.5025) * (2. * cov / n + 58.5225)
        / ((u * u + v * v + 6.5025) * (variance / n + 58.5225));
    [
        de.iter().sum::<f64>() / de.len() as f64,
        de[de.len() * 95 / 100],
        *de.last().unwrap(),
        10. * (255. * 255. * n / err.max(1e-10)).log10(),
        ssim,
        clips / n,
    ]
}

#[test]
fn photographic_fidelity() {
    let mut lut = vec![[0; 3]; WORKING_LUT_ENTRIES];
    generate_filmic_demo_lut_33(&mut lut);
    let pipe = LutPipeline::from_working_33(LutEngineMode::ModeC_DualPipeline, &lut);
    for (i, name) in [
        "sky",
        "skin",
        "led",
        "fabric",
        "night",
        "backlight",
        "star",
        "motion",
        "chart",
        "flat",
    ]
    .iter()
    .enumerate()
    {
        let src = fixture(i, 0);
        let mut fixed = src.clone();
        let mut preview = src.clone();
        let mut reference = Vec::new();
        for px in src.as_chunks::<3>().0 {
            let q = [px[0], px[1], px[2]].map(|c| u8_to_q12(c) as f64 / 4096.);
            reference.extend(tetrahedral_sample_f64(&lut, 33, q).map(|c| (c * 255.).round() as u8));
        }
        pipe.process_live_preview_rgb8(&lut, &mut preview);
        apply_mode_b_rgb8(&lut, &mut fixed);
        let a = metrics(&reference, &fixed);
        let b = metrics(&fixed, &preview);
        std::println!("{name}: fixed {a:.4?}, preview {b:.4?}");
        assert!(a[2] < 1.5 && a[3] > 45. && a[4] > 0.999);
        assert!(b[0] < 2. && b[1] < 4. && b[2] < 7. && b[4] > 0.98 && b[5] < 0.1);
        if i < 2 {
            for row in preview.as_chunks::<{ W * 3 }>().0 {
                for x in 3..row.len() {
                    assert!(row[x] >= row[x - 3]);
                }
            }
        }
    }
}

#[test]
fn packed_arm_reference() {
    let mut lut = vec![[0; 3]; WORKING_LUT_ENTRIES];
    Lut3DQ12::init_identity(33, &mut lut).unwrap();
    let pipe = LutPipeline::from_working_33(LutEngineMode::ModeB_SoftwareNeon, &lut);
    let mut file = Vec::new();
    for scene in 0..10 {
        let src = fixture(scene, 0);
        let mut packed = Vec::new();
        for pair in src.as_chunks::<6>().0 {
            let yuv = |p: &[u8]| rgb_q12_to_yuv8([p[0], p[1], p[2]].map(u8_to_q12));
            let (a, b) = (yuv(pair), yuv(&pair[3..]));
            packed.extend([a[0], a[1].midpoint(b[1]), b[0], a[2].midpoint(b[2])]);
        }
        file.extend_from_slice(&packed);
        let original = packed.clone();
        pipe.process_still_capture_yuyv(&lut, &mut packed);
        for (a, b) in original
            .as_chunks::<4>()
            .0
            .iter()
            .zip(packed.as_chunks::<4>().0.iter())
        {
            if a[1] == 128 && a[3] == 128 {
                assert!(a[0].abs_diff(b[0]) <= 1 && a[2].abs_diff(b[2]) <= 1);
            }
        }
        file.extend_from_slice(&packed);
    }
    if let Some(path) = std::env::var_os("GM1_ARM_FIXTURES") {
        std::fs::write(path, file).unwrap();
    }
}

#[test]
fn moving_edge_and_grain_spectrum() {
    use crate::lab::{Frame, History, Lab};
    let mut lab = Lab::default();
    lab.set(50, 1);
    let mut history = History::default();
    for t in 0..8 {
        let mut image = fixture(7, t * 2);
        lab.process(
            &mut image,
            (W, H),
            false,
            Frame {
                seed: t as u32,
                slot: 0,
                shot: 0,
            },
            Some(&mut history),
        );
        for row in image.as_chunks::<{ W * 3 }>().0 {
            assert!(row[..30 * 3].iter().all(|&x| x == 0));
            assert!(row[50 * 3..].iter().all(|&x| x == 255));
            if t > 0 {
                assert!(row[32 * 3..48 * 3].iter().any(|&v| v > 0 && v < 255));
            }
        }
    }
    let mut img = vec![128; W * H * 3];
    crate::apply_grain_rgb8(
        &mut img,
        W,
        H,
        crate::GrainConfig {
            algo: GrainAlgorithm::BlueNoiseDither,
            strength: GrainStrength::Strong,
            size: GrainSize::Small,
            seed: 42,
        },
    );
    let mut bands = [0.; 3];
    for row in img.as_chunks::<{ W * 3 }>().0 {
        for k in 1..=W / 2 {
            let mut c = 0.;
            let mut s = 0.;
            for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
                let phase = core::f64::consts::TAU * (k * x) as f64 / W as f64;
                c += (p[0] as f64 - 128.) * phase.cos();
                s += (p[0] as f64 - 128.) * phase.sin();
            }
            bands[(k - 1) / 16] += c * c + s * s;
        }
    }
    std::println!("Grain power by band {bands:?}");
    assert!(bands[0] > 0. && bands[2] > bands[0]);
}

#[test]
fn invalid_identity_dimensions_are_rejected_before_sizing() {
    for n in [0, 1, 66, usize::MAX] {
        assert!(matches!(
            Lut3DQ12::init_identity(n, &mut []),
            Err(LutError::UnsupportedSize(_))
        ));
    }
}
