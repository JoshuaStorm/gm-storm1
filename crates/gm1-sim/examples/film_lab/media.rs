//! Render the public examples with the same pipeline as the reference checks.
use std::path::Path;

fn expose(code: u8, stops: i32) -> u8 {
    let v = f64::from(code) / 255.0;
    let linear = if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    };
    let scaled = (linear * 2.0_f64.powi(stops)).min(1.0);
    let encoded = if scaled <= 0.0031308 {
        scaled * 12.92
    } else {
        1.055 * scaled.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

pub(super) fn generate(data: &Path) {
    let out = Path::new("docs/media/film-references");
    std::fs::create_dir_all(out).unwrap();
    // Only these public-domain and CC0 sample inputs belong in the gallery.
    for (file, looks) in [
        ("coffee.png", &["gold", "velvia50", "classic-chrome"][..]),
        ("astronaut.png", &["portra", "trix"]),
        ("chelsea.png", &["gold", "portra", "trix"]),
        ("rocket.jpg", &["velvia50", "cine800t", "classic-chrome"]),
    ] {
        let name = file.split_once('.').unwrap().0;
        let input = image::open(data.join(file)).unwrap().into_rgb8();
        input.save(out.join(format!("{name}.png"))).unwrap();
        let save = |selector: &str, stops: i32| {
            let mut pixels = input.clone();
            if stops != 0 {
                let map: [u8; 256] = std::array::from_fn(|i| expose(i as u8, stops));
                for v in pixels.as_mut() {
                    *v = map[*v as usize];
                }
            }
            let (w, h) = pixels.dimensions();
            let args = ["color".into(), selector.into(), "a".into()];
            super::render(&mut pixels, w as usize, h as usize, &args);
            let suffix = if stops == 0 {
                String::new()
            } else {
                format!("_{stops:+}ev")
            };
            pixels
                .save(out.join(format!("{name}-{selector}{suffix}.png")))
                .unwrap();
        };
        for &look in looks {
            save(look, 0);
            let bracket = match (name, look) {
                ("astronaut", "portra" | "trix") => 2,
                ("rocket", "cine800t") => 1,
                _ => continue,
            };
            save(look, -bracket);
            save(look, bracket);
        }
    }
}

#[test]
fn exposure_bracket_keeps_zero_ev_and_clips_highlights() {
    for code in 0..=255 {
        assert_eq!(expose(code, 0), code);
        assert!(expose(code, 1) >= code);
        assert!(expose(code, -1) <= code);
    }
    assert_eq!(expose(118, 1), 162);
    assert_eq!(expose(118, -1), 85);
    assert_eq!(expose(200, 1), 255);
}
