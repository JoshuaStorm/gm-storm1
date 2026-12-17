//! Desktop feasibility probe for RAW re-development. Uses the simulator's 3:2 ROI.
use gm1_lut::{
    apply_grain_rgb8, generate_recipe_lut_33, pipeline::apply_mode_b_rgb8, FilmRecipe, GrainConfig,
    HalationMode, WORKING_LUT_ENTRIES,
};
use gm1_sim::raw::{decode_raw_to_linear_sized, is_raw_extension, LinearRawFrame};
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

fn render(
    mut frame: LinearRawFrame,
    recipe: FilmRecipe,
    ev: i8,
    warmth: i8,
    halo: HalationMode,
    grain: bool,
) -> Result<Vec<u8>, image::ImageError> {
    // Relative red/blue trim after the decoder's camera white balance.
    let gain = 2.0f32.powf(f32::from(warmth) / 12.);
    for pixel in &mut frame.linear_srgb {
        pixel[0] *= gain;
        pixel[2] /= gain;
    }
    let mut rgb = vec![0; frame.linear_srgb.len() * 3];
    frame.develop_to_srgb8_with_halation(ev, halo, &mut rgb);
    let mut lut = vec![[0; 3]; WORKING_LUT_ENTRIES];
    generate_recipe_lut_33(recipe, &mut lut);
    apply_mode_b_rgb8(&lut, &mut rgb);
    if grain {
        let (algo, strength, size) = recipe.recommended_grain();
        apply_grain_rgb8(
            &mut rgb,
            frame.width as usize,
            frame.height as usize,
            GrainConfig {
                algo,
                strength,
                size,
                seed: 1,
            },
        );
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 95).encode(
        &rgb,
        frame.width,
        frame.height,
        ExtendedColorType::Rgb8,
    )?;
    Ok(jpeg)
}

fn save_new(path: &Path, jpeg: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    let result = file.write_all(jpeg).and_then(|_| file.sync_all());
    if result.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    result
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, look, ev, warmth, halo, grain] = args.as_slice() else {
        return Err(
            "usage: redevelop INPUT.RAW NEW.jpg RECIPE EV_THIRDS WARMTH off|subtle|cine off|recipe"
                .into(),
        );
    };
    let src = Path::new(input);
    let dst = Path::new(output);
    if !is_raw_extension(src)
        || !matches!(
            dst.extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("jpg" | "jpeg")
        )
    {
        return Err("expected a RAW input and a new JPEG output".into());
    }
    if dst.exists() {
        return Err("output already exists".into());
    }
    let recipe = FilmRecipe::ALL
        .into_iter()
        .find(|r| r.name().eq_ignore_ascii_case(look))
        .ok_or("unknown recipe")?;
    let ev: i8 = ev.parse()?;
    let warmth: i8 = warmth.parse()?;
    if !(-12..=12).contains(&ev) || !(-12..=12).contains(&warmth) {
        return Err("EV thirds and warmth must be in -12..12".into());
    }
    let halo = match halo.as_str() {
        "off" => HalationMode::Off,
        "subtle" => HalationMode::Subtle,
        "cine" => HalationMode::Cine800T,
        _ => return Err("unknown halation".into()),
    };
    let grain = match grain.as_str() {
        "off" => false,
        "recipe" => true,
        _ => return Err("unknown grain".into()),
    };
    let frame = decode_raw_to_linear_sized(src, 2160, 1440)?;
    let jpeg = render(frame, recipe, ev, warmth, halo, grain)?;
    save_new(dst, &jpeg)?;
    Ok(())
}

#[test]
fn deterministic_redevelopment_preserves_existing_files() {
    let frame = || LinearRawFrame::new(32, 16, vec![[0.4, 0.2, 0.1]; 512]);
    let develop = |ev| {
        render(
            frame(),
            FilmRecipe::Portra400,
            ev,
            1,
            HalationMode::Off,
            true,
        )
        .unwrap()
    };
    let first = develop(0);
    assert_eq!(first, develop(0));
    assert_ne!(first, develop(3));
    let decoded = image::load_from_memory(&first).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (32, 16));
    let dir = std::env::temp_dir().join(std::format!("gm1-redevelop-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("original.jpg");
    save_new(&path, &first).unwrap();
    assert_eq!(
        save_new(&path, b"overwrite").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&path).unwrap(), first);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
