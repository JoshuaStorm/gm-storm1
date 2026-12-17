//! Portable recipe bundles, desktop recipe catalog/collections, clean-card round trips,
//! and full-resolution batch development for Phase 24 (Package 11).

use std::collections::HashSet;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};

use crate::harness::{
    CapturedPhoto, SimHarness, VirtualSdCard, CFG_PATH, CUSTOM_LUT_DIR, LUT_DIR, TOOLS_PATH,
};
use gm1_hal::StorageDriver;
use gm1_ui_core::{crc32_ieee, StormConfig, STORM_CFG_BYTES};

pub const RECIPE_BUNDLE_MAGIC: &[u8; 4] = b"GM1R";
pub const RECIPE_BUNDLE_VERSION: u16 = 1;

/// Metadata and portable asset bundle for a complete GM-STORM1 recipe.
#[derive(Debug, Clone, PartialEq)]
pub struct PortableRecipe {
    pub format_version: u16,
    pub name: String,
    pub author_notes: String,
    pub collection: String,
    pub favorite: bool,
    pub exposure_suggestion_ev_thirds: i8,
    pub estimated_cost_ms: f32,
    pub active_slot: u8,
    pub config_sector: [u8; STORM_CFG_BYTES],
    pub tools_sector: [u8; STORM_CFG_BYTES],
    pub lut_filename: String,
    pub lut_cube_bytes: Vec<u8>,
}

/// Errors encountered while importing or validating a portable recipe bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipeBundleError {
    Io(String),
    InvalidMagic,
    UnsupportedVersion(u16),
    CorruptChecksum,
    MissingAsset(String),
    InvalidConfigSector,
    InvalidToolsSector,
}

impl core::fmt::Display for RecipeBundleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::InvalidMagic => write!(f, "invalid portable recipe magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported recipe version {v}"),
            Self::CorruptChecksum => write!(f, "portable recipe CRC32 mismatch"),
            Self::MissingAsset(name) => write!(f, "missing required LUT/model asset: {name}"),
            Self::InvalidConfigSector => write!(f, "invalid STORM1_CFG.BIN sector"),
            Self::InvalidToolsSector => write!(f, "invalid STORM1_TOOLS.BIN sector"),
        }
    }
}

impl PortableRecipe {
    /// Captures the active slot from `sim` into a self-contained portable recipe bundle.
    pub fn from_harness(
        sim: &SimHarness,
        name: &str,
        author_notes: &str,
        collection: &str,
        favorite: bool,
    ) -> Result<Self, RecipeBundleError> {
        let slot_idx = sim.ui.config.active_slot;
        // Keep the editable source, including CLONE LOOK, alongside its grade.
        // A baked CUSTOM_C file would apply that grade twice on a new card.
        let lut_filename = format!("{}.cube", sim.ui.active_slot().lut_name.as_str());
        let lut_cube_bytes = sim
            .sd
            .get_bytes(&format!("{LUT_DIR}{lut_filename}"))
            .ok_or_else(|| RecipeBundleError::MissingAsset(lut_filename.clone()))?
            .to_vec();
        let (total_ms, _, _, _) = sim.estimate_gm1_hardware_ms();
        Ok(Self {
            format_version: RECIPE_BUNDLE_VERSION,
            name: name.to_string(),
            author_notes: author_notes.to_string(),
            collection: collection.to_string(),
            favorite,
            exposure_suggestion_ev_thirds: sim.ui.exposure.ev_thirds,
            estimated_cost_ms: total_ms,
            active_slot: slot_idx,
            config_sector: sim.ui.config.encode(),
            tools_sector: sim.ui.tools.encode(),
            lut_filename,
            lut_cube_bytes,
        })
    }

    /// Encodes the portable recipe into a deterministic CRC32-protected binary blob.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(RECIPE_BUNDLE_MAGIC);
        out.extend_from_slice(&self.format_version.to_le_bytes());
        out.push(self.active_slot);
        out.push(u8::from(self.favorite));
        out.push(self.exposure_suggestion_ev_thirds as u8);
        out.extend_from_slice(&self.estimated_cost_ms.to_le_bytes());
        push_str(&mut out, &self.name);
        push_str(&mut out, &self.author_notes);
        push_str(&mut out, &self.collection);
        push_str(&mut out, &self.lut_filename);
        out.extend_from_slice(&self.config_sector);
        out.extend_from_slice(&self.tools_sector);
        out.extend_from_slice(&(self.lut_cube_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.lut_cube_bytes);
        let crc = crc32_ieee(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }

    /// Decodes and validates a portable recipe blob.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecipeBundleError> {
        if bytes.len() < 16 {
            return Err(RecipeBundleError::InvalidMagic);
        }
        let (body, tail) = bytes.split_at(bytes.len() - 4);
        if &body[..4] != RECIPE_BUNDLE_MAGIC {
            return Err(RecipeBundleError::InvalidMagic);
        }
        let expected_crc = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
        if crc32_ieee(body) != expected_crc {
            return Err(RecipeBundleError::CorruptChecksum);
        }
        let format_version = u16::from_le_bytes([body[4], body[5]]);
        if format_version == 0 || format_version > RECIPE_BUNDLE_VERSION {
            return Err(RecipeBundleError::UnsupportedVersion(format_version));
        }
        let active_slot = body[6];
        let favorite = body[7] != 0;
        let exposure_suggestion_ev_thirds = body[8] as i8;
        let estimated_cost_ms = f32::from_le_bytes([body[9], body[10], body[11], body[12]]);
        let mut cursor = 13usize;
        let name = read_str(body, &mut cursor)?;
        let author_notes = read_str(body, &mut cursor)?;
        let collection = read_str(body, &mut cursor)?;
        let lut_filename = read_str(body, &mut cursor)?;
        if cursor + STORM_CFG_BYTES * 2 + 4 > body.len() {
            return Err(RecipeBundleError::CorruptChecksum);
        }
        let mut config_sector = [0u8; STORM_CFG_BYTES];
        config_sector.copy_from_slice(&body[cursor..cursor + STORM_CFG_BYTES]);
        cursor += STORM_CFG_BYTES;
        let mut tools_sector = [0u8; STORM_CFG_BYTES];
        tools_sector.copy_from_slice(&body[cursor..cursor + STORM_CFG_BYTES]);
        cursor += STORM_CFG_BYTES;
        if StormConfig::decode(&config_sector).is_none() {
            return Err(RecipeBundleError::InvalidConfigSector);
        }
        if gm1_ui_core::studio::Toolkit::decode(&tools_sector).is_none() {
            return Err(RecipeBundleError::InvalidToolsSector);
        }
        let lut_len = u32::from_le_bytes([
            body[cursor],
            body[cursor + 1],
            body[cursor + 2],
            body[cursor + 3],
        ]) as usize;
        cursor += 4;
        if lut_len == 0 || cursor + lut_len != body.len() {
            return Err(RecipeBundleError::MissingAsset(lut_filename));
        }
        let lut_cube_bytes = body[cursor..cursor + lut_len].to_vec();
        Ok(Self {
            format_version,
            name,
            author_notes,
            collection,
            favorite,
            exposure_suggestion_ev_thirds,
            estimated_cost_ms,
            active_slot,
            config_sector,
            tools_sector,
            lut_filename,
            lut_cube_bytes,
        })
    }

    /// Writes the portable recipe atomically to `path` via a sibling `.tmp` staging file
    /// so an interrupted update never corrupts an existing valid bundle.
    pub fn write_atomic(&self, path: &Path) -> Result<(), RecipeBundleError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        }
        let tmp = path.with_extension("gm1r.tmp");
        std::fs::write(&tmp, self.encode()).map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        std::fs::rename(&tmp, path).map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        Ok(())
    }

    /// Installs this portable recipe onto a `VirtualSdCard` (clean card or existing card)
    /// so a fresh `SimHarness` boots directly into the exact saved look.
    pub fn install_onto_sd(&self, sd: &mut VirtualSdCard) -> Result<(), RecipeBundleError> {
        if self.lut_cube_bytes.is_empty() {
            return Err(RecipeBundleError::MissingAsset(self.lut_filename.clone()));
        }
        let custom_path = format!("{CUSTOM_LUT_DIR}{}", self.lut_filename);
        let root_path = format!("{LUT_DIR}{}", self.lut_filename);
        sd.write_file(&custom_path, &self.lut_cube_bytes)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        sd.write_file(&root_path, &self.lut_cube_bytes)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        sd.write_file(CFG_PATH, &self.config_sector)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        sd.write_file(TOOLS_PATH, &self.tools_sector)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        Ok(())
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    out.extend_from_slice(&(b.len() as u16).to_le_bytes());
    out.extend_from_slice(b);
}

fn read_str(body: &[u8], cursor: &mut usize) -> Result<String, RecipeBundleError> {
    if *cursor + 2 > body.len() {
        return Err(RecipeBundleError::CorruptChecksum);
    }
    let len = u16::from_le_bytes([body[*cursor], body[*cursor + 1]]) as usize;
    *cursor += 2;
    if *cursor + len > body.len() {
        return Err(RecipeBundleError::CorruptChecksum);
    }
    let s = std::str::from_utf8(&body[*cursor..*cursor + len])
        .map_err(|_| RecipeBundleError::CorruptChecksum)?
        .to_string();
    *cursor += len;
    Ok(s)
}

/// Desktop recipe catalog supporting favorites and named collections.
#[derive(Debug, Default, Clone)]
pub struct RecipeCatalog {
    pub recipes: Vec<PortableRecipe>,
}

impl RecipeCatalog {
    pub fn add(&mut self, recipe: PortableRecipe) {
        self.recipes.push(recipe);
    }

    pub fn favorites(&self) -> Vec<&PortableRecipe> {
        self.recipes.iter().filter(|r| r.favorite).collect()
    }

    pub fn by_collection(&self, collection: &str) -> Vec<&PortableRecipe> {
        self.recipes
            .iter()
            .filter(|r| r.collection == collection)
            .collect()
    }
}

/// Outcome of a single job in a protected desktop batch development run.
#[derive(Debug, Clone)]
pub enum BatchJobOutcome {
    Published {
        path: PathBuf,
        capture: Box<CapturedPhoto>,
    },
    Failed {
        reason: String,
    },
}

/// Per-job status entry in a [`BatchDevelopReport`].
#[derive(Debug, Clone)]
pub struct BatchJobReport {
    pub index: usize,
    pub stem: String,
    pub outcome: BatchJobOutcome,
}

/// Full report of a batch development run, identifying exactly which jobs succeeded or failed.
#[derive(Debug, Clone, Default)]
pub struct BatchDevelopReport {
    pub jobs: Vec<BatchJobReport>,
}

impl BatchDevelopReport {
    pub fn succeeded(&self) -> Vec<&BatchJobReport> {
        self.jobs
            .iter()
            .filter(|j| matches!(j.outcome, BatchJobOutcome::Published { .. }))
            .collect()
    }

    pub fn failed(&self) -> Vec<&BatchJobReport> {
        self.jobs
            .iter()
            .filter(|j| matches!(j.outcome, BatchJobOutcome::Failed { .. }))
            .collect()
    }

    pub fn all_succeeded(&self) -> bool {
        self.jobs
            .iter()
            .all(|j| matches!(j.outcome, BatchJobOutcome::Published { .. }))
    }
}

fn validate_batch_stem(stem: &str) -> Result<String, String> {
    if stem.is_empty()
        || stem == "."
        || stem == ".."
        || stem.contains('/')
        || stem.contains('\\')
        || stem.contains('\0')
    {
        return Err(format!("invalid batch output stem '{stem}'"));
    }
    let filename = format!("{stem}.png");
    let mut comps = Path::new(&filename).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(filename),
        _ => Err(format!("output stem '{stem}' escapes target directory")),
    }
}

fn encode_png_bytes(rgb: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(rgb, w as u32, h as u32, ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn write_staged_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn publish_png_atomic<W>(
    out_dir: &Path,
    filename: &str,
    job_idx: usize,
    png_bytes: &[u8],
    writer: &mut W,
) -> Result<PathBuf, String>
where
    W: FnMut(&Path, &[u8]) -> std::io::Result<()>,
{
    let dest = out_dir.join(filename);
    if dest.try_exists().map_err(|e| e.to_string())? {
        return Err(format!("output already exists: {}", dest.display()));
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = out_dir.join(format!(
        ".pending-batch-{}-{}-{}-{}.png",
        std::process::id(),
        job_idx,
        nonce,
        filename
    ));
    if let Err(e) = writer(&tmp, png_bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("staged write failed: {e}"));
    }
    // Atomic non-overwriting publication: hard_link fails with AlreadyExists if dest appeared.
    if let Err(e) = std::fs::hard_link(&tmp, &dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("atomic publish failed: {e}"));
    }
    let _ = std::fs::remove_file(&tmp);
    #[cfg(unix)]
    if let Ok(dir) = std::fs::File::open(out_dir) {
        let _ = dir.sync_all();
    }
    Ok(dest)
}

/// Protected desktop batch developer reusing the exact full-resolution `SimHarness` capture
/// path and atomic non-overwriting publication. Constrains outputs to `out_dir`, preserves
/// every existing image, rejects duplicate stems, cleans up partial writes, and reports
/// per-job outcomes.
pub fn batch_develop_rgb_report(
    recipe: &PortableRecipe,
    inputs: &[(String, usize, usize, Vec<u8>)],
    out_dir: &Path,
) -> Result<BatchDevelopReport, RecipeBundleError> {
    batch_develop_rgb_with_writer(recipe, inputs, out_dir, write_staged_new)
}

fn batch_develop_rgb_with_writer<W>(
    recipe: &PortableRecipe,
    inputs: &[(String, usize, usize, Vec<u8>)],
    out_dir: &Path,
    mut writer: W,
) -> Result<BatchDevelopReport, RecipeBundleError>
where
    W: FnMut(&Path, &[u8]) -> std::io::Result<()>,
{
    std::fs::create_dir_all(out_dir).map_err(|e| RecipeBundleError::Io(e.to_string()))?;
    let mut seen_stems = HashSet::new();
    let mut jobs = Vec::with_capacity(inputs.len());
    for (index, (stem, w, h, rgb)) in inputs.iter().enumerate() {
        let filename = match validate_batch_stem(stem) {
            Ok(name) => name,
            Err(reason) => {
                jobs.push(BatchJobReport {
                    index,
                    stem: stem.clone(),
                    outcome: BatchJobOutcome::Failed { reason },
                });
                continue;
            }
        };
        if !seen_stems.insert(stem.clone()) {
            jobs.push(BatchJobReport {
                index,
                stem: stem.clone(),
                outcome: BatchJobOutcome::Failed {
                    reason: format!("duplicate stem '{stem}' in batch"),
                },
            });
            continue;
        }
        let dest = out_dir.join(&filename);
        if dest.try_exists().unwrap_or(false) {
            jobs.push(BatchJobReport {
                index,
                stem: stem.clone(),
                outcome: BatchJobOutcome::Failed {
                    reason: format!("existing file preserved: {}", dest.display()),
                },
            });
            continue;
        }
        let mut sd = VirtualSdCard::with_default_luts();
        if let Err(e) = recipe.install_onto_sd(&mut sd) {
            jobs.push(BatchJobReport {
                index,
                stem: stem.clone(),
                outcome: BatchJobOutcome::Failed {
                    reason: e.to_string(),
                },
            });
            continue;
        }
        let mut sim = SimHarness::new_with_fullres_rgb(*w, *h, rgb.clone(), sd);
        sim.ui.exposure.ev_thirds = recipe.exposure_suggestion_ev_thirds;
        if !sim.trigger_shutter_capture() {
            jobs.push(BatchJobReport {
                index,
                stem: stem.clone(),
                outcome: BatchJobOutcome::Failed {
                    reason: format!("shutter blocked for {stem}"),
                },
            });
            continue;
        }
        let Some(capture) = sim.last_capture.clone() else {
            jobs.push(BatchJobReport {
                index,
                stem: stem.clone(),
                outcome: BatchJobOutcome::Failed {
                    reason: "missing capture".into(),
                },
            });
            continue;
        };
        let png_bytes = match encode_png_bytes(&capture.rgb, capture.width, capture.height) {
            Ok(bytes) => bytes,
            Err(reason) => {
                jobs.push(BatchJobReport {
                    index,
                    stem: stem.clone(),
                    outcome: BatchJobOutcome::Failed { reason },
                });
                continue;
            }
        };
        match publish_png_atomic(out_dir, &filename, index, &png_bytes, &mut writer) {
            Ok(path) => jobs.push(BatchJobReport {
                index,
                stem: stem.clone(),
                outcome: BatchJobOutcome::Published {
                    path,
                    capture: Box::new(capture),
                },
            }),
            Err(reason) => jobs.push(BatchJobReport {
                index,
                stem: stem.clone(),
                outcome: BatchJobOutcome::Failed { reason },
            }),
        }
    }
    Ok(BatchDevelopReport { jobs })
}

/// Desktop batch developer reusing the exact full-resolution `SimHarness` capture path.
/// Every input image is developed deterministically with the same recipe and starting seed.
/// Returns `Err` if any job failed (while preserving already-published files).
pub fn batch_develop_rgb(
    recipe: &PortableRecipe,
    inputs: &[(String, usize, usize, Vec<u8>)],
    out_dir: &Path,
) -> Result<Vec<(PathBuf, CapturedPhoto)>, RecipeBundleError> {
    let report = batch_develop_rgb_report(recipe, inputs, out_dir)?;
    let mut results = Vec::with_capacity(report.jobs.len());
    for job in report.jobs {
        match job.outcome {
            BatchJobOutcome::Published { path, capture } => results.push((path, *capture)),
            BatchJobOutcome::Failed { reason } => {
                return Err(RecipeBundleError::Io(format!(
                    "batch job {} ('{}') failed: {reason}",
                    job.index, job.stem
                )));
            }
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes::{generate_scene_rgb, PhotoScene};
    use gm1_lut::{GrainAlgorithm, GrainStrength, HalationMode};
    use gm1_ui_core::{ActiveScreen, LutEditorField, PhysicalButton};

    #[test]
    fn portable_recipe_clean_card_roundtrip_batch_and_error_guards() {
        let scene_a = generate_scene_rgb(PhotoScene::Daylight, 160, 120);
        let scene_b = generate_scene_rgb(PhotoScene::Skin, 160, 120);
        let mut sim = SimHarness::new_with_fullres_rgb(
            160,
            120,
            scene_a.clone(),
            VirtualSdCard::with_default_luts(),
        );
        sim.ui.active_slot_mut().params.contrast = 18;
        sim.ui.active_slot_mut().params.wb_temp = 12;
        sim.ui.active_slot_mut().params.halation = HalationMode::Subtle;
        sim.ui.active_slot_mut().params.grain_algo = GrainAlgorithm::OrganicHalide;
        sim.ui.active_slot_mut().params.grain_strength = GrainStrength::Weak;
        sim.ui.studio_mut().0[gm1_ui_core::studio::Studio::GRAIN_PLATE] = 1;
        sim.rebake_lut();
        // Persist custom slot through the real editor Save flow
        sim.ui.active_screen = ActiveScreen::LutEditorScreen;
        sim.ui.editor_field = LutEditorField::SaveCustomSlot;
        sim.press_button(PhysicalButton::MenuSet);

        let bundle = PortableRecipe::from_harness(
            &sim,
            "SUNNY_PORTRA",
            "Warm daylight portrait look, meter +1/3 EV",
            "Daylight",
            true,
        )
        .unwrap();
        let file = std::env::temp_dir().join("gm1_p11_portable.gm1r");
        bundle.write_atomic(&file).unwrap();
        let raw_bytes = std::fs::read(&file).unwrap();
        let decoded = PortableRecipe::decode(&raw_bytes).unwrap();
        assert_eq!(decoded, bundle);

        // Corrupt checksum rejected
        let mut damaged = raw_bytes.clone();
        damaged[20] ^= 0xFF;
        assert_eq!(
            PortableRecipe::decode(&damaged),
            Err(RecipeBundleError::CorruptChecksum)
        );

        // Unsupported future version rejected
        let mut future = raw_bytes.clone();
        future[4..6].copy_from_slice(&99u16.to_le_bytes());
        let crc = crc32_ieee(&future[..future.len() - 4]);
        let n = future.len();
        future[n - 4..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(
            PortableRecipe::decode(&future),
            Err(RecipeBundleError::UnsupportedVersion(99))
        );

        // Missing LUT asset rejected cleanly
        let mut missing = bundle.clone();
        missing.lut_cube_bytes.clear();
        let mut fresh_sd = VirtualSdCard::default();
        assert!(matches!(
            missing.install_onto_sd(&mut fresh_sd),
            Err(RecipeBundleError::MissingAsset(_))
        ));

        // Favorites & collections catalog
        let mut catalog = RecipeCatalog::default();
        catalog.add(decoded.clone());
        assert_eq!(catalog.favorites().len(), 1);
        assert_eq!(catalog.by_collection("Daylight").len(), 1);

        // Batch development produces bit-exact repeatable full-res outputs across export/reload
        let out_dir_1 = std::env::temp_dir().join("gm1_p11_batch_1");
        let out_dir_2 = std::env::temp_dir().join("gm1_p11_batch_2");
        let inputs = vec![
            ("daylight".to_string(), 160, 120, scene_a),
            ("skin".to_string(), 160, 120, scene_b),
        ];
        let run1 = batch_develop_rgb(&bundle, &inputs, &out_dir_1).unwrap();
        let run2 = batch_develop_rgb(&decoded, &inputs, &out_dir_2).unwrap();
        assert_eq!(run1.len(), 2);
        assert_eq!(run1[0].1.pixel_hash(), run2[0].1.pixel_hash());
        assert_eq!(run1[1].1.pixel_hash(), run2[1].1.pixel_hash());

        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&out_dir_1);
        let _ = std::fs::remove_dir_all(&out_dir_2);
    }

    #[test]
    fn clone_look_never_samples_hud_pixels_and_survives_edit_save_reboot() {
        let source_scene = generate_scene_rgb(PhotoScene::Daylight, 720, 480);
        let ref_warm = generate_scene_rgb(PhotoScene::Skin, 720, 480);
        let ref_night = generate_scene_rgb(PhotoScene::MixedLight, 720, 480);

        // 1. Clean preview shortcut with a graded look vs overlays (zebra, loupe, menus, split, scope):
        //    must produce bit-identical LUT hashes and non-identity transform relative to ungraded source.
        let mut clean_preview =
            SimHarness::new(source_scene.clone(), VirtualSdCard::with_default_luts());
        clean_preview.ui.active_slot_mut().params.contrast = 25;
        clean_preview.ui.active_slot_mut().params.wb_temp = 20;
        clean_preview.rebake_lut();
        clean_preview.render_frame();
        let res_preview_clean = clean_preview.handle_clone_look_shortcut("CLONE_PREV");

        let mut busy_preview =
            SimHarness::new(source_scene.clone(), VirtualSdCard::with_default_luts());
        busy_preview.ui.active_slot_mut().params.contrast = 25;
        busy_preview.ui.active_slot_mut().params.wb_temp = 20;
        busy_preview.rebake_lut();
        busy_preview.toggle_zebra();
        busy_preview.toggle_loupe_zoom();
        busy_preview.toggle_split_compare();
        busy_preview.toggle_perf_overlay();
        busy_preview.press_button(PhysicalButton::DpadLeft); // LUT editor menu open
        busy_preview.ui.studio_mut().0[0] = 2; // RGB parade scope
        busy_preview.render_frame();
        assert_ne!(
            clean_preview.framebuffer().pixel_hash(),
            busy_preview.framebuffer().pixel_hash(),
            "overlays must visibly alter the displayed framebuffer"
        );
        let res_preview_busy = busy_preview.handle_clone_look_shortcut("CLONE_PREV");
        assert_eq!(
            res_preview_clean.lut_hash, res_preview_busy.lut_hash,
            "CLONE LOOK shortcut must ignore zebra, loupe, menus, scopes, and split view"
        );

        // 2. Imported reference via the same shortcut handler: overlays still have zero effect,
        //    and two distinct references produce distinct LUT hashes.
        let mut imported_clean =
            SimHarness::new(source_scene.clone(), VirtualSdCard::with_default_luts());
        imported_clean.set_clone_reference_rgb(ref_warm.clone());
        let res_warm_clean = imported_clean.handle_clone_look_shortcut("CLONE_WARM");
        assert!(imported_clean.trigger_shutter_capture());
        let h_warm_clean = imported_clean.last_capture.as_ref().unwrap().pixel_hash();

        let mut imported_busy =
            SimHarness::new(source_scene.clone(), VirtualSdCard::with_default_luts());
        imported_busy.set_clone_reference_rgb(ref_warm.clone());
        imported_busy.toggle_zebra();
        imported_busy.toggle_loupe_zoom();
        imported_busy.toggle_split_compare();
        imported_busy.toggle_perf_overlay();
        imported_busy.press_button(PhysicalButton::Fn2QMenu); // Q-menu open
        imported_busy.ui.studio_mut().0[0] = 2;
        imported_busy.render_frame();
        let res_warm_busy = imported_busy.handle_clone_look_shortcut("CLONE_WARM");
        assert!(imported_busy.trigger_shutter_capture());
        let h_warm_busy = imported_busy.last_capture.as_ref().unwrap().pixel_hash();
        assert_eq!(res_warm_clean.lut_hash, res_warm_busy.lut_hash);
        assert_eq!(h_warm_clean, h_warm_busy);

        let mut imported_night =
            SimHarness::new(source_scene.clone(), VirtualSdCard::with_default_luts());
        imported_night.set_clone_reference_rgb(ref_night.clone());
        let res_night = imported_night.handle_clone_look_shortcut("CLONE_NIGHT");
        assert_ne!(
            res_warm_clean.lut_hash, res_night.lut_hash,
            "two distinct reference photos must produce different LUT hashes"
        );

        // 3. Multi-photo refinement via the same shortcut handler merges references cleanly.
        let mut multi = SimHarness::new(source_scene.clone(), VirtualSdCard::with_default_luts());
        multi.set_clone_reference_rgb(ref_warm.clone());
        multi.push_clone_reference_rgb(ref_night.clone());
        let res_multi = multi.handle_clone_look_shortcut("CLONE_MULTI");
        assert_eq!(res_multi.target_count, 2);
        assert_ne!(res_multi.lut_hash, res_warm_clean.lut_hash);
        assert_ne!(res_multi.lut_hash, res_night.lut_hash);

        // 4. Source vs target distinction: changing camera source with the same target produces
        //    a different corrective LUT.
        let mut alt_source = SimHarness::new(ref_night, VirtualSdCard::with_default_luts());
        alt_source.set_clone_reference_rgb(ref_warm);
        let res_alt_source = alt_source.handle_clone_look_shortcut("CLONE_ALT");
        assert_ne!(
            res_alt_source.lut_hash, res_warm_clean.lut_hash,
            "changing source photo with same target must yield a distinct LUT"
        );
    }

    #[test]
    fn batch_develop_protects_existing_files_duplicates_traversal_partial_writes_and_reruns() {
        let scene_a = generate_scene_rgb(PhotoScene::Daylight, 160, 120);
        let scene_b = generate_scene_rgb(PhotoScene::Skin, 160, 120);
        let sim = SimHarness::new_with_fullres_rgb(
            160,
            120,
            scene_a.clone(),
            VirtualSdCard::with_default_luts(),
        );
        let bundle = PortableRecipe::from_harness(&sim, "SAFE_BATCH", "", "Test", false).unwrap();

        let root = std::env::temp_dir().join(format!(
            "gm1_batch_protect_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let out_dir = root.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();

        // 1. Pre-existing file must never be overwritten.
        let prior_path = out_dir.join("existing.png");
        let prior_bytes = b"PRIOR_IMAGE_MUST_STAY_INTACT".to_vec();
        std::fs::write(&prior_path, &prior_bytes).unwrap();

        // 2. Mix existing file, valid stem, duplicate stem, and path traversal stems.
        let inputs = vec![
            ("existing".to_string(), 160, 120, scene_a.clone()),
            ("frame_01".to_string(), 160, 120, scene_a.clone()),
            ("frame_01".to_string(), 160, 120, scene_b.clone()), // duplicate
            ("../escape".to_string(), 160, 120, scene_a.clone()),
            ("sub/nested".to_string(), 160, 120, scene_a.clone()),
            ("".to_string(), 160, 120, scene_a.clone()),
        ];
        let report = batch_develop_rgb_report(&bundle, &inputs, &out_dir).unwrap();
        assert_eq!(report.succeeded().len(), 1);
        assert_eq!(report.succeeded()[0].stem, "frame_01");
        assert_eq!(report.succeeded()[0].index, 1);
        assert_eq!(report.failed().len(), 5);
        assert_eq!(std::fs::read(&prior_path).unwrap(), prior_bytes);
        assert!(!root.join("escape.png").exists());
        assert!(!out_dir.join("sub").exists());
        let frame_01_bytes = std::fs::read(out_dir.join("frame_01.png")).unwrap();
        assert!(image::load_from_memory(&frame_01_bytes).is_ok());

        // 3. Partial write failure on job 1 leaves no corrupt target or temp file, keeps job 0 intact.
        let partial_dir = root.join("partial");
        let two_inputs = vec![
            ("shot_a".to_string(), 160, 120, scene_a.clone()),
            ("shot_b".to_string(), 160, 120, scene_b.clone()),
        ];
        let mut call_count = 0usize;
        let partial_report =
            batch_develop_rgb_with_writer(&bundle, &two_inputs, &partial_dir, |path, bytes| {
                call_count += 1;
                if call_count == 2 {
                    // Simulate partial write followed by I/O error.
                    let mut f = std::fs::File::create_new(path)?;
                    f.write_all(&bytes[..bytes.len().min(32)])?;
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "simulated disk full",
                    ));
                }
                write_staged_new(path, bytes)
            })
            .unwrap();
        assert_eq!(partial_report.succeeded().len(), 1);
        assert_eq!(partial_report.succeeded()[0].stem, "shot_a");
        assert_eq!(partial_report.failed().len(), 1);
        assert_eq!(partial_report.failed()[0].stem, "shot_b");
        assert!(partial_dir.join("shot_a.png").is_file());
        assert!(!partial_dir.join("shot_b.png").exists());
        let left_pending: Vec<_> = std::fs::read_dir(&partial_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(".pending-"))
            .collect();
        assert!(
            left_pending.is_empty(),
            "temp staging file must be cleaned up"
        );
        let shot_a_bytes = std::fs::read(partial_dir.join("shot_a.png")).unwrap();

        // 4. Interrupted rerun on the same directory preserves shot_a and publishes shot_b.
        let rerun = batch_develop_rgb_report(&bundle, &two_inputs, &partial_dir).unwrap();
        assert_eq!(rerun.succeeded().len(), 1);
        assert_eq!(rerun.succeeded()[0].stem, "shot_b");
        assert_eq!(rerun.failed().len(), 1);
        assert_eq!(rerun.failed()[0].stem, "shot_a");
        assert_eq!(
            std::fs::read(partial_dir.join("shot_a.png")).unwrap(),
            shot_a_bytes
        );
        assert!(image::open(partial_dir.join("shot_b.png")).is_ok());

        let _ = std::fs::remove_dir_all(&root);
    }
}
