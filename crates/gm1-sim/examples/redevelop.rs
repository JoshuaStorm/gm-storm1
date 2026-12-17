//! Develop one RAW through the desktop shutter on a fresh virtual card.
use gm1_hal::StorageDriver;
use gm1_lut::{FilmRecipe, GrainStrength, HalationMode};
use gm1_sim::{
    harness::{SimHarness, VirtualSdCard, CFG_PATH},
    raw::{decode_raw_to_linear_sized, is_raw_extension, LinearRawFrame},
    recipe_bundle::PortableRecipe,
};
use gm1_ui_core::{FixedName, StormConfig};
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;

fn recipe_card(look: &str) -> ResultOf<VirtualSdCard> {
    let mut sd = VirtualSdCard::with_default_luts();
    let mut cfg = StormConfig::default();
    if look.to_ascii_lowercase().ends_with(".gm1r") {
        let bundle = PortableRecipe::decode(&fs::read(look)?).map_err(|e| e.to_string())?;
        cfg = StormConfig::decode(&bundle.config_sector).ok_or("bad config")?;
        if cfg.active_slot != bundle.active_slot
            || bundle.lut_filename.contains(['/', '\\'])
            || (bundle.lut_filename != format!("CUSTOM_C{}.cube", usize::from(cfg.active_slot) + 1)
                && bundle.lut_filename
                    != format!(
                        "{}.cube",
                        cfg.slots[cfg.active_slot as usize].lut_name.as_str()
                    ))
        {
            return Err("inconsistent recipe slot or asset".into());
        }
        let mut check = vec![[0; 3]; gm1_lut::WORKING_LUT_ENTRIES];
        gm1_lut::parse_any_lut_into_33(
            "cube",
            std::str::from_utf8(&bundle.lut_cube_bytes)?,
            &mut check,
        )
        .map_err(|e| format!("invalid recipe LUT {e:?}"))?;
        bundle.install_onto_sd(&mut sd).map_err(|e| e.to_string())?;
    } else {
        let recipe = FilmRecipe::ALL
            .into_iter()
            .find(|r| r.name().eq_ignore_ascii_case(look))
            .ok_or("unknown recipe")?;
        let slot = &mut cfg.slots[0];
        slot.lut_name = FixedName::new(recipe.name());
        let p = &mut slot.params;
        (p.grain_algo, p.grain_strength, p.grain_size) = recipe.recommended_grain();
    }
    let slot = &mut cfg.slots[cfg.active_slot as usize];
    // V1 stores the secondary by card index only. A new catalog may silently
    // change that index when the embedded custom cube is installed.
    if slot.params.dual_blend_pct != 0 {
        return Err("dual LUTs need the original card catalog".into());
    }
    slot.lut_index = sd
        .list_cube_names()
        .iter()
        .position(|s| s == slot.lut_name.as_str())
        .ok_or("missing recipe source LUT")? as u8;
    sd.write_file(CFG_PATH, &cfg.encode())?;
    Ok(sd)
}

fn render(
    mut frame: LinearRawFrame,
    sd: VirtualSdCard,
    ev: i8,
    warmth: i8,
    halo: Option<HalationMode>,
    grain: bool,
) -> ResultOf<Vec<u8>> {
    let gain = 2.0f32.powf(f32::from(warmth) / 12.);
    for pixel in &mut frame.linear_srgb {
        pixel[0] *= gain;
        pixel[2] /= gain;
    }
    let (w, h) = (frame.width as usize, frame.height as usize);
    let preview = LinearRawFrame::new(
        720,
        480,
        (0..720 * 480)
            .map(|i| {
                let x = (2 * (i % 720) + 1) * w / 1440;
                let y = (2 * (i / 720) + 1) * h / 960;
                frame.linear_srgb[y * w + x]
            })
            .collect(),
    );
    let mut sim = SimHarness::new_with_fullres_raw(preview, frame, sd);
    sim.ui.exposure.ev_thirds = ev;
    let params = &mut sim.ui.active_slot_mut().params;
    if let Some(mode) = halo {
        params.halation = mode;
    }
    if !grain {
        params.grain_strength = GrainStrength::Off;
    }
    sim.rebake_lut();
    if !sim.trigger_shutter_capture() {
        return Err("recipe blocks capture, check roll and fallback settings".into());
    }
    let photo = sim.last_capture.ok_or("no primary")?;
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 95).encode(
        &photo.rgb,
        photo.width as u32,
        photo.height as u32,
        ExtendedColorType::Rgb8,
    )?;
    Ok(jpeg)
}

fn save_new(path: &Path, jpeg: &[u8]) -> io::Result<()> {
    save_with(path, |file| file.write_all(jpeg))
}

// Publish only complete JPEGs. Hard-link creation is exclusive even if a
// second developer finishes the same destination while this one encodes.
fn save_with(path: &Path, write: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.pending", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = write(&mut file).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::hard_link(&temp, path));
    let _ = fs::remove_file(temp);
    result
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, look, ev, warmth, halo, grain] = args.as_slice() else {
        return Err(
            "usage: redevelop INPUT.RAW NEW.jpg RECIPE_OR_GM1R EV_THIRDS WARMTH off|subtle|cine|recipe off|recipe"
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
    let sd = recipe_card(look)?;
    let ev: i8 = ev.parse()?;
    let warmth: i8 = warmth.parse()?;
    if !(-12..=12).contains(&ev) || !(-12..=12).contains(&warmth) {
        return Err("EV thirds and warmth must be in -12..12".into());
    }
    let halo = match halo.as_str() {
        "recipe" => None,
        "off" => Some(HalationMode::Off),
        "subtle" => Some(HalationMode::Subtle),
        "cine" => Some(HalationMode::Cine800T),
        _ => return Err("unknown halation".into()),
    };
    let grain = match grain.as_str() {
        "off" => false,
        "recipe" => true,
        _ => return Err("unknown grain".into()),
    };
    let frame = decode_raw_to_linear_sized(src, 2160, 1440)?;
    let jpeg = render(frame, sd, ev, warmth, halo, grain)?;
    save_new(dst, &jpeg)?;
    Ok(())
}

#[test]
fn deterministic_redevelopment_preserves_existing_files() {
    let frame = || LinearRawFrame::new(32, 16, vec![[0.4, 0.2, 0.1]; 512]);
    let develop = |ev| {
        render(
            frame(),
            recipe_card("PORTRA_400").unwrap(),
            ev,
            1,
            Some(HalationMode::Off),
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
    assert!(save_with(&path, |file| {
        file.write_all(b"partial")?;
        Err(io::Error::other("no space"))
    })
    .is_err());
    assert!(!path.exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    save_new(&path, &first).unwrap();
    assert_eq!(
        save_new(&path, b"overwrite").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&path).unwrap(), first);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn bundle_matches_clean_shutter() {
    use gm1_sim::scenes::{generate_scene_linear_raw, PhotoScene};
    let frame = || generate_scene_linear_raw(PhotoScene::MixedLight, 720, 480);
    let mut sim =
        SimHarness::new_with_fullres_raw(frame(), frame(), recipe_card("CINESTILL_800T").unwrap());
    sim.ui.active_slot_mut().params.halation = HalationMode::Cine800T;
    sim.ui.active_slot_mut().params.opacity_pct = 65;
    sim.rebake_lut();
    let mut bundle = PortableRecipe::from_harness(&sim, "Night", "", "", false).unwrap();
    let path = std::env::temp_dir().join(format!("gm1-night-{}.gm1r", std::process::id()));
    bundle.write_atomic(&path).unwrap();
    let load = || recipe_card(path.to_str().unwrap());
    let check = SimHarness::new_with_fullres_raw(frame(), frame(), load().unwrap());
    assert_eq!(sim.ui.active_slot(), check.ui.active_slot());
    assert_eq!(sim.ui.studio(), check.ui.studio());
    assert_eq!(sim.ui.exposure.ev_thirds, 0);
    let actual = render(frame(), load().unwrap(), 0, 0, None, true).unwrap();
    assert!(sim.trigger_shutter_capture());
    let mut expected = Vec::new();
    JpegEncoder::new_with_quality(&mut expected, 95)
        .encode(
            &sim.last_capture.unwrap().rgb,
            720,
            480,
            ExtendedColorType::Rgb8,
        )
        .unwrap();
    assert!(actual == expected);
    if let Ok(dir) = std::env::var("GM1_PROOF_DIR") {
        fs::write(Path::new(&dir).join("night.jpg"), actual).unwrap();
        fs::write(
            Path::new(&dir).join("day.jpg"),
            render(
                frame(),
                recipe_card("PORTRA_400").unwrap(),
                0,
                0,
                Some(HalationMode::Off),
                false,
            )
            .unwrap(),
        )
        .unwrap();
    }
    // A fresh card has no CLONED_LOOK LUT until the recipe installs it.
    let mut clone =
        SimHarness::new_with_fullres_raw(frame(), frame(), recipe_card("PORTRA_400").unwrap());
    clone.clone_look_from_rgb(
        &gm1_sim::scenes::generate_scene_rgb(PhotoScene::Skin, 720, 480),
        "CLONED_LOOK",
    );
    let cloned = PortableRecipe::from_harness(&clone, "Clone", "", "", false).unwrap();
    cloned.write_atomic(&path).unwrap();
    let mut fresh = SimHarness::new_with_fullres_raw(frame(), frame(), load().unwrap());
    assert!(clone.trigger_shutter_capture() && fresh.trigger_shutter_capture());
    assert_eq!(
        clone.last_capture.unwrap().pixel_hash(),
        fresh.last_capture.unwrap().pixel_hash()
    );
    bundle.lut_cube_bytes = b"broken".to_vec();
    bundle.write_atomic(&path).unwrap();
    assert!(load().is_err());
    fs::remove_file(path).unwrap();
}
