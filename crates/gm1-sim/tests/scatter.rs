//! Cross-path geometry and energy checks, independent of the UI and tone curve.
use gm1_lut::{apply_halation_linear_rgb, apply_halation_rgb8, apply_halation_yuyv, HalationMode};
use gm1_sim::scenes::{generate_scene_rgb, rgb8_to_yuyv, PhotoScene};

#[derive(Debug)]
struct Glow {
    x: f64,
    y: f64,
    radius: f64,
    energy: f64,
}

fn measure(w: usize, delta: impl Iterator<Item = f64>) -> Glow {
    let (mut x, mut y, mut square, mut energy) = (0., 0., 0., 0.);
    for (i, d) in delta.enumerate() {
        if d <= 0. {
            continue;
        }
        let (u, v) = ((i % w) as f64, (i / w) as f64);
        x += d * u;
        y += d * v;
        square += d * (u * u + v * v);
        energy += d;
    }
    assert!(energy > 0.);
    x /= energy;
    y /= energy;
    Glow {
        x,
        y,
        radius: (square / energy - x * x - y * y).sqrt(),
        energy,
    }
}

fn scatter(src: &[u8], w: usize, h: usize) -> [Glow; 3] {
    let mode = HalationMode::Strong;
    let mut rgb = src.to_vec();
    apply_halation_rgb8(&mut rgb, w, h, mode);
    let red = measure(
        w,
        rgb.iter()
            .zip(src)
            .step_by(3)
            .map(|(&a, &b)| f64::from(a.saturating_sub(b))),
    );
    let packed = rgb8_to_yuyv(src, w, h);
    let mut dst = packed.clone();
    apply_halation_yuyv(&mut dst, w, h, mode);
    let luma = measure(
        w,
        dst.iter()
            .zip(&packed)
            .step_by(2)
            .map(|(&a, &b)| f64::from(a.saturating_sub(b))),
    );
    drop(dst);
    drop(packed);
    drop(rgb);
    let light = |p: u8| if p == 255 { 2. } else { f32::from(p) / 600. };
    let mut linear: Vec<f32> = src.iter().copied().map(light).collect();
    apply_halation_linear_rgb(&mut linear, w, h, mode);
    let hdr = measure(
        w,
        linear.iter().zip(src).step_by(3).map(|(&a, &b)| {
            if b == 255 {
                0.
            } else {
                f64::from(a - light(b))
            }
        }),
    );
    [red, luma, hdr]
}

#[test]
fn backlight_streetlight_and_sky() {
    let (w, h) = (720, 480);
    // Reference RMS radii and integrated increments in each output's
    // own units (8-bit red, 8-bit luma, floating point linear red).
    for (scene, cx, cy, rx, ry, radius, energy) in [
        (
            PhotoScene::Skin,
            282,
            145,
            30,
            64,
            [68., 64., 68.],
            [397798., 176876., 8782.],
        ),
        (
            PhotoScene::LowLight,
            202,
            173,
            4,
            4,
            [12.4, 11., 24.3],
            [7254., 3985., 271.],
        ),
        (
            PhotoScene::Daylight,
            360,
            80,
            320,
            64,
            [228., 225., 227.],
            [2065574., 690643., 33864.],
        ),
    ] {
        // Keep every background below all three knees, then add a controlled
        // backlight, streetlamp or sky. Measure only light outside the source.
        let mut src = generate_scene_rgb(scene, w, h);
        for (i, p) in src.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            if (i % w).abs_diff(cx) < rx && (i / w).abs_diff(cy) < ry {
                p.fill(255);
            } else {
                for c in p {
                    *c = (*c).min(145);
                }
            }
        }
        let paths = scatter(&src, w, h);
        eprintln!("{scene:?} {paths:?}");
        for (k, g) in paths.iter().enumerate() {
            // Extended sources clip asymmetrically against the frame and
            // background. A small isolated lamp should remain centered.
            let tolerance = if scene == PhotoScene::LowLight {
                1.
            } else {
                0.15 * g.radius
            };
            assert!((g.x - cx as f64).hypot(g.y - cy as f64) < tolerance);
            assert!((0.90..1.10).contains(&(g.radius / radius[k])));
            assert!((0.90..1.10).contains(&(g.energy / energy[k])));
        }
    }
}

#[test]
fn single_pixel_motion() {
    let (w, h) = if std::env::var_os("GM1_FULL_SCATTER").is_some() {
        (4592, 3448)
    } else {
        (720, 480)
    };
    let mut src = vec![0; w * h * 3];
    for (x, y) in [
        (w / 2, h / 2),
        (1, 1),
        (w - 2, 1),
        (1, h - 2),
        (w - 2, h - 2),
    ] {
        let mut previous: Option<[Glow; 3]> = None;
        for dx in 0..=2 {
            let px = x + dx - 1;
            let i = (y * w + px) * 3;
            src[i..i + 3].fill(255);
            let paths = scatter(&src, w, h);
            src[i..i + 3].fill(0);
            for (k, g) in paths.iter().enumerate() {
                let bound = if x == w / 2 { 1. } else { 4. };
                assert!(
                    (g.x - px as f64).abs() <= bound * w as f64 / 180.
                        && (g.y - y as f64).abs() <= bound * h as f64 / 120.,
                    "{px},{y} {paths:?}"
                );
                if let Some(old) = &previous {
                    assert!(
                        (0.8..1.25).contains(&(g.energy / old[k].energy)),
                        "{px},{y} {paths:?}"
                    );
                }
            }
            previous = Some(paths);
        }
    }
}
