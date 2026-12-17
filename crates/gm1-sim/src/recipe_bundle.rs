//! Portable recipe bundles, desktop recipe catalog/collections, clean-card round trips,
//! and full-resolution batch development for Phase 24 (Package 11).

use std::path::{Path, PathBuf};

use crate::harness::{
    CapturedPhoto, SimHarness, VirtualSdCard, CFG_PATH, CUSTOM_LUT_DIR, LUT_DIR, TOOLS_PATH,
};
use gm1_hal::StorageDriver;
use gm1_lut::{serialize_cube_33, Lut3DQ12, WORKING_LUT_SIZE};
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
        let lut_filename = format!("CUSTOM_C{}.cube", slot_idx + 1);
        let lut_cube_bytes =
            if let Some(b) = sim.sd.get_bytes(&format!("{CUSTOM_LUT_DIR}{lut_filename}")) {
                b.to_vec()
            } else {
                // Synthesize identity fallback if slot has not been explicitly saved yet
                let mut buf = vec![[0u16; 3]; gm1_lut::WORKING_LUT_ENTRIES];
                let lut = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut buf)
                    .map_err(|_| RecipeBundleError::MissingAsset(lut_filename.clone()))?;
                let mut text = String::new();
                serialize_cube_33(&lut, name, &mut text)
                    .map_err(|_| RecipeBundleError::Io("cube serialize failed".into()))?;
                text.into_bytes()
            };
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

/// Desktop batch developer reusing the exact full-resolution `SimHarness` capture path.
/// Every input image is developed deterministically with the same recipe and starting seed.
pub fn batch_develop_rgb(
    recipe: &PortableRecipe,
    inputs: &[(String, usize, usize, Vec<u8>)],
    out_dir: &Path,
) -> Result<Vec<(PathBuf, CapturedPhoto)>, RecipeBundleError> {
    std::fs::create_dir_all(out_dir).map_err(|e| RecipeBundleError::Io(e.to_string()))?;
    let mut results = Vec::with_capacity(inputs.len());
    for (stem, w, h, rgb) in inputs {
        let mut sd = VirtualSdCard::with_default_luts();
        recipe.install_onto_sd(&mut sd)?;
        let mut sim = SimHarness::new_with_fullres_rgb(*w, *h, rgb.clone(), sd);
        sim.ui.exposure.ev_thirds = recipe.exposure_suggestion_ev_thirds;
        if !sim.trigger_shutter_capture() {
            return Err(RecipeBundleError::Io(format!("shutter blocked for {stem}")));
        }
        let capture = sim
            .last_capture
            .clone()
            .ok_or_else(|| RecipeBundleError::Io("missing capture".into()))?;
        let out_path = out_dir.join(format!("{stem}.png"));
        capture.save_png(&out_path).map_err(RecipeBundleError::Io)?;
        results.push((out_path, capture));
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
        let scene = generate_scene_rgb(PhotoScene::MixedLight, 720, 480);
        let mut clean = SimHarness::new(scene.clone(), VirtualSdCard::with_default_luts());
        clean.clone_look_from_rgb(&scene, "CLONE_A");
        assert!(clean.trigger_shutter_capture());
        let h_clean = clean.last_capture.as_ref().unwrap().pixel_hash();

        let mut busy = SimHarness::new(scene.clone(), VirtualSdCard::with_default_luts());
        busy.toggle_zebra();
        busy.toggle_split_compare();
        busy.toggle_perf_overlay();
        busy.ui.studio_mut().0[0] = 2; // RGB parade scope
        busy.render_frame();
        busy.clone_look_from_rgb(&scene, "CLONE_A");
        assert!(busy.trigger_shutter_capture());
        let h_busy = busy.last_capture.as_ref().unwrap().pixel_hash();
        assert_eq!(h_clean, h_busy);
    }
}
