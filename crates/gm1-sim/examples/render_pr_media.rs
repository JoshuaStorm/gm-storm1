//! Renders deterministic simulator visual comparison sheets into `docs/media/` for PR media.

use std::path::PathBuf;

use gm1_lut::diffusion::{apply_diffusion_rgb8, DiffusionGrade, DiffusionProfile};
use gm1_lut::film_stock::{apply_film_stock_lut33, FilmDevConfig, FilmStock};
use gm1_lut::glitch_fx::{
    apply_digital_rgb8, apply_geometry_rgb8, CuratedPatch, DigitalMode, ExtremeRack, GeometryMode,
};
use gm1_lut::grain::{GrainSize, GrainStrength};
use gm1_lut::grain_textures::{apply_grain_texture_rgb8, GrainTexture, GrainTextureConfig};
use gm1_lut::lens::{apply_lens_profile_rgb8, LensConfig, LensProfile};
use gm1_lut::{Lut3DQ12, WORKING_LUT_ENTRIES, WORKING_LUT_SIZE};
use gm1_sim::scenes::{generate_scene_rgb, PhotoScene};
use image::{ImageBuffer, Rgb};

const TW: usize = 320;
const TH: usize = 216;
const GAP: usize = 8;

fn bake_and_apply_stock(src: &[u8], stock: FilmStock) -> Vec<u8> {
    let mut lut = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    let _ = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut lut);
    apply_film_stock_lut33(
        FilmDevConfig {
            stock,
            iso_speed: stock.box_iso(),
            ..Default::default()
        },
        &mut lut,
    );
    let mut out = src.to_vec();
    for px in out.as_chunks_mut::<3>().0 {
        let q = [
            ((px[0] as u16) << 4) | ((px[0] as u16) >> 4),
            ((px[1] as u16) << 4) | ((px[1] as u16) >> 4),
            ((px[2] as u16) << 4) | ((px[2] as u16) >> 4),
        ];
        let o = gm1_lut::pipeline::tetrahedral_sample_q12(&lut, WORKING_LUT_SIZE, q);
        px[0] = ((o[0] as u32 * 255 + 2048) >> 12).min(255) as u8;
        px[1] = ((o[1] as u32 * 255 + 2048) >> 12).min(255) as u8;
        px[2] = ((o[2] as u32 * 255 + 2048) >> 12).min(255) as u8;
    }
    out
}

fn save_grid(path: &PathBuf, cols: usize, rows: usize, tiles: &[Vec<u8>]) {
    let w = cols * TW + (cols + 1) * GAP;
    let h = rows * TH + (rows + 1) * GAP;
    let mut canvas = vec![20u8; w * h * 3];
    for (idx, tile) in tiles.iter().enumerate() {
        let c = idx % cols;
        let r = idx / cols;
        let ox = GAP + c * (TW + GAP);
        let oy = GAP + r * (TH + GAP);
        for y in 0..TH {
            let src_off = y * TW * 3;
            let dst_off = ((oy + y) * w + ox) * 3;
            canvas[dst_off..dst_off + TW * 3].copy_from_slice(&tile[src_off..src_off + TW * 3]);
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let img: ImageBuffer<Rgb<u8>, _> = ImageBuffer::from_raw(w as u32, h as u32, canvas).unwrap();
    img.save(path).unwrap();
}

fn main() {
    let media_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/media");

    // 1. Photographic pipeline: 4 repeatable scenes + 3 film stocks + Helios 58 lens profile
    let daylight = generate_scene_rgb(PhotoScene::Daylight, TW, TH);
    let skin = generate_scene_rgb(PhotoScene::Skin, TW, TH);
    let mixed = generate_scene_rgb(PhotoScene::MixedLight, TW, TH);
    let contrast = generate_scene_rgb(PhotoScene::HighContrast, TW, TH);

    let portra = bake_and_apply_stock(&skin, FilmStock::Portra400);
    let cine800t = bake_and_apply_stock(&mixed, FilmStock::Cinestill800T);
    let velvia = bake_and_apply_stock(&daylight, FilmStock::Velvia50);
    let mut helios = skin.clone();
    apply_lens_profile_rgb8(
        &mut helios,
        TW,
        TH,
        LensConfig {
            profile: LensProfile::Helios58,
            aperture_f10: 17,
            strength_pct: 100,
        },
    );
    save_grid(
        &media_dir.join("gemini_photographic_pipeline.png"),
        4,
        2,
        &[
            daylight,
            skin.clone(),
            mixed,
            contrast.clone(),
            portra,
            cine800t,
            velvia,
            helios,
        ],
    );

    // 2. Grain textures (Package 14) + Diffusion/halation personalities (Package 15)
    let mut g_silk = skin.clone();
    apply_grain_texture_rgb8(
        &mut g_silk,
        TW,
        TH,
        GrainTextureConfig {
            texture: GrainTexture::Silk,
            strength: GrainStrength::Fine,
            size: GrainSize::Small,
            ..Default::default()
        },
    );
    let mut g_double = skin.clone();
    apply_grain_texture_rgb8(
        &mut g_double,
        TW,
        TH,
        GrainTextureConfig {
            texture: GrainTexture::DoubleCoat,
            strength: GrainStrength::Weak,
            size: GrainSize::Medium,
            ..Default::default()
        },
    );
    let mut g_pushed = skin.clone();
    apply_grain_texture_rgb8(
        &mut g_pushed,
        TW,
        TH,
        GrainTextureConfig {
            texture: GrainTexture::Pushed,
            strength: GrainStrength::Strong,
            size: GrainSize::Large,
            ..Default::default()
        },
    );

    let mut d_amber = contrast.clone();
    apply_diffusion_rgb8(
        &mut d_amber,
        TW,
        TH,
        DiffusionProfile::AmberEdge,
        DiffusionGrade::Grade1_4,
    );
    let mut d_champ = contrast.clone();
    apply_diffusion_rgb8(
        &mut d_champ,
        TW,
        TH,
        DiffusionProfile::Champagne,
        DiffusionGrade::Grade1_2,
    );
    let mut d_cold = contrast.clone();
    apply_diffusion_rgb8(
        &mut d_cold,
        TW,
        TH,
        DiffusionProfile::ColdGlass,
        DiffusionGrade::Grade1,
    );
    save_grid(
        &media_dir.join("gemini_grain_and_diffusion.png"),
        4,
        2,
        &[
            skin, g_silk, g_double, g_pushed, contrast, d_amber, d_champ, d_cold,
        ],
    );

    // 3. Extreme glitch families (16-20) + curated patches (21)
    let base = generate_scene_rgb(PhotoScene::MixedLight, TW, TH);
    let mut bitplane = base.clone();
    apply_digital_rgb8(
        &mut bitplane,
        TW,
        TH,
        DigitalMode::BitplaneAvalanche,
        75,
        42,
    );
    let mut voronoi = base.clone();
    apply_geometry_rgb8(&mut voronoi, TW, TH, GeometryMode::VoronoiShatter, 75, 42);
    let mut droste = base.clone();
    apply_geometry_rgb8(&mut droste, TW, TH, GeometryMode::Droste, 70, 42);

    let run_patch = |p: CuratedPatch| {
        let mut r = ExtremeRack::default();
        r.load_patch(p);
        let mut img = base.clone();
        r.apply_rgb8(&mut img, TW, TH);
        img
    };
    save_grid(
        &media_dir.join("gemini_glitch_patches.png"),
        4,
        2,
        &[
            base.clone(),
            bitplane,
            voronoi,
            droste,
            run_patch(CuratedPatch::DeadChannel),
            run_patch(CuratedPatch::Meltdown),
            run_patch(CuratedPatch::Cathedral),
            run_patch(CuratedPatch::Afterimage),
        ],
    );
    println!(
        "Wrote 3 simulator PR media sheets to {}",
        media_dir.display()
    );
}
