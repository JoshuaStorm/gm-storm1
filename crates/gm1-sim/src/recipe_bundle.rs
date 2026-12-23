//! Portable recipe bundles, desktop recipe catalog/collections, clean-card round trips,
//! and full-resolution batch development for Phase 24 (Package 11).

use std::collections::HashSet;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};

use crate::harness::{
    CapturedPhoto, SimHarness, VirtualSdCard, CFG_PATH, CUSTOM_LUT_DIR, EXT_PATH, LUT_DIR,
    TOOLS_PATH,
};
use gm1_hal::StorageDriver;
use gm1_ui_core::ext::{ExtToolkit, STORM_EXT_BYTES};
use gm1_ui_core::{crc32_ieee, FixedName, StormConfig, LUT_NAME_LEN, STORM_CFG_BYTES};

pub const RECIPE_BUNDLE_MAGIC: &[u8; 4] = b"GM1R";
pub const RECIPE_BUNDLE_VERSION: u16 = 2;

/// Metadata and portable asset bundle for a complete GM-STORM1 recipe (v1 & v2).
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
    pub ext_sector: [u8; STORM_EXT_BYTES],
    pub lut_filename: String,
    pub lut_content_crc32: u32,
    pub lut_cube_bytes: Vec<u8>,
    pub lut_b_filename: Option<String>,
    pub lut_b_content_crc32: u32,
    pub lut_b_cube_bytes: Option<Vec<u8>>,
    pub locked_seed: Option<u32>,
}

/// Errors encountered while importing or validating a portable recipe bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipeBundleError {
    Io(String),
    InvalidMagic,
    UnsupportedVersion(u16),
    CorruptChecksum,
    MissingAsset(String),
    AssetContentMismatch {
        filename: String,
        expected_crc: u32,
        actual_crc: u32,
    },
    InvalidConfigSector,
    InvalidToolsSector,
    InvalidExtSector,
}

impl core::fmt::Display for RecipeBundleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::InvalidMagic => write!(f, "invalid portable recipe magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported recipe version {v}"),
            Self::CorruptChecksum => write!(f, "portable recipe CRC32 mismatch"),
            Self::MissingAsset(name) => write!(f, "missing required LUT/model asset: {name}"),
            Self::AssetContentMismatch {
                filename,
                expected_crc,
                actual_crc,
            } => write!(
                f,
                "LUT asset '{filename}' content mismatch (expected 0x{expected_crc:08x}, got 0x{actual_crc:08x})"
            ),
            Self::InvalidConfigSector => write!(f, "invalid STORM1_CFG.BIN sector"),
            Self::InvalidToolsSector => write!(f, "invalid STORM1_TOOLS.BIN sector"),
            Self::InvalidExtSector => write!(f, "invalid STORM1_EXT.BIN sector"),
        }
    }
}

impl PortableRecipe {
    /// Captures the active slot from `sim` into a self-contained v2 portable recipe bundle,
    /// including dual-LUT secondary identity/content, `STORM1_EXT.BIN`, and optional locked seed.
    pub fn from_harness(
        sim: &SimHarness,
        name: &str,
        author_notes: &str,
        collection: &str,
        favorite: bool,
    ) -> Result<Self, RecipeBundleError> {
        let slot_idx = sim.ui.config.active_slot;
        let slot = sim.ui.active_slot();
        // Keep the editable source, including CLONE LOOK, alongside its grade.
        // A baked CUSTOM_C file would apply that grade twice on a new card.
        let lut_filename = format!("{}.cube", slot.lut_name.as_str());
        let lut_cube_bytes = sim
            .sd
            .get_bytes(&format!("{LUT_DIR}{lut_filename}"))
            .ok_or_else(|| RecipeBundleError::MissingAsset(lut_filename.clone()))?
            .to_vec();
        let lut_content_crc32 = crc32_ieee(&lut_cube_bytes);

        let (lut_b_filename, lut_b_content_crc32, lut_b_cube_bytes) =
            if slot.params.dual_blend_pct > 0 {
                let names = sim.sd.list_cube_names();
                let sec_stem = names
                    .get(slot.lut_b_index as usize)
                    .cloned()
                    .ok_or_else(|| {
                        RecipeBundleError::MissingAsset(format!("lut_b_index={}", slot.lut_b_index))
                    })?;
                let sec_file = format!("{sec_stem}.cube");
                let sec_bytes = sim
                    .sd
                    .get_bytes(&format!("{LUT_DIR}{sec_file}"))
                    .ok_or_else(|| RecipeBundleError::MissingAsset(sec_file.clone()))?
                    .to_vec();
                let sec_crc = crc32_ieee(&sec_bytes);
                (Some(sec_file), sec_crc, Some(sec_bytes))
            } else {
                (None, 0, None)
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
            ext_sector: sim.ui.ext.encode(),
            lut_filename,
            lut_content_crc32,
            lut_cube_bytes,
            lut_b_filename,
            lut_b_content_crc32,
            lut_b_cube_bytes,
            locked_seed: Some(sim.shot_counter),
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
        if self.format_version >= 2 {
            out.extend_from_slice(&self.ext_sector);
            out.extend_from_slice(&self.lut_content_crc32.to_le_bytes());
            let has_seed = self.locked_seed.is_some();
            let has_b = self.lut_b_filename.is_some() && self.lut_b_cube_bytes.is_some();
            let flags = u8::from(has_seed) | (u8::from(has_b) << 1);
            out.push(flags);
            out.extend_from_slice(&self.locked_seed.unwrap_or(0).to_le_bytes());
            if has_b {
                push_str(&mut out, self.lut_b_filename.as_deref().unwrap_or(""));
                out.extend_from_slice(&self.lut_b_content_crc32.to_le_bytes());
                let b_bytes = self.lut_b_cube_bytes.as_deref().unwrap_or(&[]);
                out.extend_from_slice(&(b_bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(b_bytes);
            }
        }
        let crc = crc32_ieee(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }

    /// Decodes and validates a v1 or v2 portable recipe blob.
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
        if lut_len == 0 || cursor + lut_len > body.len() {
            return Err(RecipeBundleError::MissingAsset(lut_filename));
        }
        let lut_cube_bytes = body[cursor..cursor + lut_len].to_vec();
        cursor += lut_len;

        if format_version == 1 {
            if cursor != body.len() {
                return Err(RecipeBundleError::CorruptChecksum);
            }
            let lut_content_crc32 = crc32_ieee(&lut_cube_bytes);
            return Ok(Self {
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
                ext_sector: ExtToolkit::default().encode(),
                lut_filename,
                lut_content_crc32,
                lut_cube_bytes,
                lut_b_filename: None,
                lut_b_content_crc32: 0,
                lut_b_cube_bytes: None,
                locked_seed: None,
            });
        }

        // Format v2 trailer: ext_sector(512) + lut_crc(4) + flags(1) + seed(4) + optional secondary LUT
        if cursor + STORM_EXT_BYTES + 4 + 1 + 4 > body.len() {
            return Err(RecipeBundleError::CorruptChecksum);
        }
        let mut ext_sector = [0u8; STORM_EXT_BYTES];
        ext_sector.copy_from_slice(&body[cursor..cursor + STORM_EXT_BYTES]);
        cursor += STORM_EXT_BYTES;
        if ExtToolkit::decode(&ext_sector).is_none() {
            return Err(RecipeBundleError::InvalidExtSector);
        }
        let lut_content_crc32 = u32::from_le_bytes([
            body[cursor],
            body[cursor + 1],
            body[cursor + 2],
            body[cursor + 3],
        ]);
        cursor += 4;
        let flags = body[cursor];
        cursor += 1;
        let seed_val = u32::from_le_bytes([
            body[cursor],
            body[cursor + 1],
            body[cursor + 2],
            body[cursor + 3],
        ]);
        cursor += 4;
        let locked_seed = if (flags & 1) != 0 {
            Some(seed_val)
        } else {
            None
        };
        let (lut_b_filename, lut_b_content_crc32, lut_b_cube_bytes) = if (flags & 2) != 0 {
            let b_name = read_str(body, &mut cursor)?;
            if cursor + 8 > body.len() {
                return Err(RecipeBundleError::CorruptChecksum);
            }
            let b_crc = u32::from_le_bytes([
                body[cursor],
                body[cursor + 1],
                body[cursor + 2],
                body[cursor + 3],
            ]);
            cursor += 4;
            let b_len = u32::from_le_bytes([
                body[cursor],
                body[cursor + 1],
                body[cursor + 2],
                body[cursor + 3],
            ]) as usize;
            cursor += 4;
            if b_len == 0 || cursor + b_len != body.len() {
                return Err(RecipeBundleError::MissingAsset(b_name));
            }
            let b_bytes = body[cursor..cursor + b_len].to_vec();
            (Some(b_name), b_crc, Some(b_bytes))
        } else {
            if cursor != body.len() {
                return Err(RecipeBundleError::CorruptChecksum);
            }
            (None, 0, None)
        };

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
            ext_sector,
            lut_filename,
            lut_content_crc32,
            lut_cube_bytes,
            lut_b_filename,
            lut_b_content_crc32,
            lut_b_cube_bytes,
            locked_seed,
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

    /// Validates all sectors and LUT asset content hashes before mutating any destination.
    pub fn validate(&self) -> Result<StormConfig, RecipeBundleError> {
        let cfg = StormConfig::decode(&self.config_sector)
            .ok_or(RecipeBundleError::InvalidConfigSector)?;
        if gm1_ui_core::studio::Toolkit::decode(&self.tools_sector).is_none() {
            return Err(RecipeBundleError::InvalidToolsSector);
        }
        if ExtToolkit::decode(&self.ext_sector).is_none() {
            return Err(RecipeBundleError::InvalidExtSector);
        }
        if self.lut_cube_bytes.is_empty() {
            return Err(RecipeBundleError::MissingAsset(self.lut_filename.clone()));
        }
        let actual_a = crc32_ieee(&self.lut_cube_bytes);
        if self.format_version >= 2 && actual_a != self.lut_content_crc32 {
            return Err(RecipeBundleError::AssetContentMismatch {
                filename: self.lut_filename.clone(),
                expected_crc: self.lut_content_crc32,
                actual_crc: actual_a,
            });
        }
        let slot = &cfg.slots[cfg.active_slot as usize];
        if slot.params.dual_blend_pct > 0 {
            let b_name = self
                .lut_b_filename
                .as_ref()
                .ok_or_else(|| RecipeBundleError::MissingAsset("secondary LUT".into()))?;
            let b_bytes = self
                .lut_b_cube_bytes
                .as_ref()
                .filter(|b| !b.is_empty())
                .ok_or_else(|| RecipeBundleError::MissingAsset(b_name.clone()))?;
            let actual_b = crc32_ieee(b_bytes);
            if actual_b != self.lut_b_content_crc32 {
                return Err(RecipeBundleError::AssetContentMismatch {
                    filename: b_name.clone(),
                    expected_crc: self.lut_b_content_crc32,
                    actual_crc: actual_b,
                });
            }
        }
        Ok(cfg)
    }

    /// Resolves and installs a LUT asset onto `sd` by content identity. If the receiving card
    /// already holds a different `.cube` under the same filename, installs under a content-hashed
    /// stem so neither card asset is clobbered. Returns the resolved catalog stem.
    fn resolve_or_install_lut(
        sd: &mut VirtualSdCard,
        filename: &str,
        bytes: &[u8],
        content_crc: u32,
    ) -> Result<String, RecipeBundleError> {
        let base_stem = filename.strip_suffix(".cube").unwrap_or(filename);
        // 1. Check if an identical LUT (same content CRC32) already exists on the card (even if renamed).
        for existing_stem in sd.list_cube_names() {
            let path = format!("{LUT_DIR}{existing_stem}.cube");
            if let Some(existing_bytes) = sd.get_bytes(&path) {
                if crc32_ieee(existing_bytes) == content_crc && existing_bytes == bytes {
                    return Ok(existing_stem);
                }
            }
        }
        // 2. Choose target stem: keep original name unless a different cube already occupies it.
        let orig_path = format!("{LUT_DIR}{base_stem}.cube");
        let resolved_stem = if sd.get_bytes(&orig_path).is_some() {
            let suffix = format!("_{:04X}", content_crc & 0xFFFF);
            let max_prefix = LUT_NAME_LEN.saturating_sub(suffix.len());
            let prefix: String = base_stem.chars().take(max_prefix).collect();
            format!("{prefix}{suffix}")
        } else {
            base_stem.chars().take(LUT_NAME_LEN).collect()
        };
        let resolved_file = format!("{resolved_stem}.cube");
        sd.write_file(&format!("{CUSTOM_LUT_DIR}{resolved_file}"), bytes)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        sd.write_file(&format!("{LUT_DIR}{resolved_file}"), bytes)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        Ok(resolved_stem)
    }

    /// Atomically validates and installs this portable recipe onto a `VirtualSdCard` (clean or
    /// reordered card), remapping primary and secondary LUT indices to match the receiving catalog.
    /// On any error, `sd` is left completely untouched.
    pub fn install_onto_sd(&self, sd: &mut VirtualSdCard) -> Result<(), RecipeBundleError> {
        let mut cfg = self.validate()?;
        let mut staged = sd.clone();

        let stem_a = Self::resolve_or_install_lut(
            &mut staged,
            &self.lut_filename,
            &self.lut_cube_bytes,
            crc32_ieee(&self.lut_cube_bytes),
        )?;
        let stem_b = if let (Some(b_name), Some(b_bytes)) = (
            self.lut_b_filename.as_deref(),
            self.lut_b_cube_bytes.as_deref(),
        ) {
            Some(Self::resolve_or_install_lut(
                &mut staged,
                b_name,
                b_bytes,
                crc32_ieee(b_bytes),
            )?)
        } else {
            None
        };

        let catalog = staged.list_cube_names();
        let idx_a = catalog
            .iter()
            .position(|n| n == &stem_a)
            .ok_or_else(|| RecipeBundleError::MissingAsset(stem_a.clone()))?;
        let active = cfg.active_slot as usize;
        cfg.slots[active].lut_name = FixedName::new(&stem_a);
        cfg.slots[active].lut_index = idx_a as u8;
        if let Some(sb) = stem_b {
            let idx_b = catalog
                .iter()
                .position(|n| n == &sb)
                .ok_or_else(|| RecipeBundleError::MissingAsset(sb.clone()))?;
            cfg.slots[active].lut_b_index = idx_b as u8;
        }

        staged
            .write_file(CFG_PATH, &cfg.encode())
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        staged
            .write_file(TOOLS_PATH, &self.tools_sector)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        staged
            .write_file(EXT_PATH, &self.ext_sector)
            .map_err(|e| RecipeBundleError::Io(e.to_string()))?;
        *sd = staged;
        Ok(())
    }

    /// Atomically applies this portable recipe to a running `SimHarness`. If validation or
    /// resolution fails, the active look, slots, and SD card remain completely unchanged.
    pub fn apply_to_harness(&self, sim: &mut SimHarness) -> Result<(), RecipeBundleError> {
        let mut staged_sd = sim.sd.clone();
        self.install_onto_sd(&mut staged_sd)?;
        sim.sd = staged_sd;
        sim.reboot();
        sim.ui.exposure.ev_thirds = self.exposure_suggestion_ev_thirds;
        if let Some(seed) = self.locked_seed {
            sim.shot_counter = seed;
        }
        sim.render_frame();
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
        busy_preview.press_button(PhysicalButton::Fn2QMenu);
        busy_preview.press_button(PhysicalButton::MenuSet); // Open LUT editor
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

    #[test]
    fn milestone_1_silk_fine_amber_edge_dual_lut_portable_reordered_card_and_atomic_rejection() {
        use gm1_lut::diffusion::{DiffusionGrade, DiffusionProfile};
        use gm1_lut::grain_textures::GrainTexture;

        let portrait = generate_scene_rgb(PhotoScene::Skin, 720, 480);
        let mut sim = SimHarness::new(portrait.clone(), VirtualSdCard::with_default_luts());

        // 1. Capture untreated baseline with seed 77.
        sim.shot_counter = 77;
        assert!(sim.trigger_shutter_capture());
        let untreated_hash = sim.last_capture.as_ref().unwrap().pixel_hash();

        // 2. Select dual-LUT blend (A=slot0, B=index 2, blend=35%) + Silk Fine + Amber Edge 1/16
        //    purely through UI controls (Studio page 17: HALATION + GRAIN rows 6..9).
        sim.select_secondary_lut(2);
        sim.press_button(PhysicalButton::Fn2QMenu);
        sim.press_button(PhysicalButton::MenuSet);
        sim.ui.editor_field = LutEditorField::DualBlend;
        sim.rotate_dial(7); // 0% -> 35%
        assert_eq!(sim.view_model().lut_params.dual_blend_pct, 35);
        sim.press_button(PhysicalButton::Playback);

        sim.ui.active_screen = ActiveScreen::Studio;
        sim.ui.studio_cursor = 176; // Grain tex (default Silk)
        assert_eq!(sim.ui.ext().grain_texture, GrainTexture::Silk);
        sim.press_button(PhysicalButton::DpadDown); // cursor 177: Tex str
        sim.rotate_dial(2); // Off -> Trace -> Fine
        assert_eq!(sim.ui.ext().grain_texture_strength, GrainStrength::Fine);
        sim.press_button(PhysicalButton::DpadDown); // cursor 178: Diffusion (default AmberEdge)
        assert_eq!(sim.ui.ext().diffusion_profile, DiffusionProfile::AmberEdge);
        sim.press_button(PhysicalButton::DpadDown); // cursor 179: Diff grade
        sim.rotate_dial(1); // Off -> 1/16
        assert_eq!(sim.ui.ext().diffusion_grade, DiffusionGrade::Grade1_16);
        sim.press_button(PhysicalButton::Playback); // back to LiveViewHud

        // Persist config + tools + ext via SaveCustomSlot.
        sim.ui.active_screen = ActiveScreen::LutEditorScreen;
        sim.ui.editor_field = LutEditorField::SaveCustomSlot;
        sim.press_button(PhysicalButton::MenuSet);
        sim.press_button(PhysicalButton::Playback);

        // Shoot backlit portrait at fixed seed 77.
        sim.shot_counter = 77;
        assert!(sim.trigger_shutter_capture());
        let styled_capture = sim.last_capture.clone().unwrap();
        let styled_hash = styled_capture.pixel_hash();
        assert_ne!(
            styled_hash, untreated_hash,
            "Silk Fine + Amber Edge 1/16 must visibly change saved pixels"
        );

        // 3. Reboot and verify bit-identical capture at the same seed.
        sim.reboot();
        assert_eq!(sim.ui.ext().grain_texture, GrainTexture::Silk);
        assert_eq!(sim.ui.ext().grain_texture_strength, GrainStrength::Fine);
        assert_eq!(sim.ui.ext().diffusion_profile, DiffusionProfile::AmberEdge);
        assert_eq!(sim.ui.ext().diffusion_grade, DiffusionGrade::Grade1_16);
        sim.shot_counter = 77;
        assert!(sim.trigger_shutter_capture());
        assert_eq!(
            sim.last_capture.as_ref().unwrap().pixel_hash(),
            styled_hash,
            "reboot must reproduce Silk Fine + Amber Edge 1/16 bit-for-bit"
        );

        // 4. Export v2 portable recipe (with locked seed 77) and verify round-trip encode/decode.
        sim.shot_counter = 77;
        let bundle = PortableRecipe::from_harness(
            &sim,
            "SILK_AMBER_PORTRAIT",
            "Silk Fine + Amber Edge 1/16 dual-LUT portrait",
            "Portraits",
            true,
        )
        .unwrap();
        assert_eq!(bundle.format_version, 2);
        assert!(bundle.lut_b_filename.is_some());
        assert!(bundle.lut_b_cube_bytes.is_some());
        let encoded = bundle.encode();
        let decoded = PortableRecipe::decode(&encoded).unwrap();
        assert_eq!(decoded, bundle);

        // 5. Fresh card with a REORDERED catalog AND a same-name colliding LUT with different bytes.
        let mut reordered_sd = VirtualSdCard::default();
        let dummy_cube = b"TITLE \"DUMMY\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        reordered_sd
            .write_file(&format!("{LUT_DIR}AAA_FIRST.cube"), dummy_cube)
            .unwrap();
        reordered_sd
            .write_file(&format!("{LUT_DIR}AAB_SECOND.cube"), dummy_cube)
            .unwrap();
        let colliding_path = format!("{LUT_DIR}{}", decoded.lut_filename);
        reordered_sd
            .write_file(&colliding_path, dummy_cube)
            .unwrap();

        let mut fresh_sim = SimHarness::new(portrait.clone(), reordered_sd);
        decoded.apply_to_harness(&mut fresh_sim).unwrap();

        // Colliding LUT on receiving card must remain intact!
        assert_eq!(
            fresh_sim.sd.get_bytes(&colliding_path).unwrap(),
            dummy_cube,
            "importing a colliding LUT name must not overwrite an existing different cube"
        );
        // Locked-seed capture on fresh reordered card must match original bit-for-bit!
        assert!(fresh_sim.trigger_shutter_capture());
        assert_eq!(
            fresh_sim.last_capture.as_ref().unwrap().pixel_hash(),
            styled_hash,
            "fresh reordered card must reproduce dual-LUT + Silk Fine + Amber Edge 1/16 bit-for-bit"
        );

        // 6. Atomic rejection: altered asset content or missing secondary LUT must NOT mutate valid slot.
        let valid_cfg = fresh_sim.ui.config;
        let valid_ext = fresh_sim.ui.ext;

        let mut bad_crc_bundle = decoded.clone();
        bad_crc_bundle.lut_b_cube_bytes.as_mut().unwrap()[0] ^= 0xFF;
        assert!(matches!(
            bad_crc_bundle.apply_to_harness(&mut fresh_sim),
            Err(RecipeBundleError::AssetContentMismatch { .. })
        ));
        assert_eq!(fresh_sim.ui.config, valid_cfg);
        assert_eq!(fresh_sim.ui.ext, valid_ext);

        let mut missing_b_bundle = decoded.clone();
        missing_b_bundle.lut_b_cube_bytes = None;
        assert!(matches!(
            missing_b_bundle.apply_to_harness(&mut fresh_sim),
            Err(RecipeBundleError::MissingAsset(_))
        ));
        assert_eq!(fresh_sim.ui.config, valid_cfg);
        assert_eq!(fresh_sim.ui.ext, valid_ext);

        // 7. Legacy v1 single-LUT bundle remains readable and defaults ext cleanly.
        let mut v1 = bundle.clone();
        v1.format_version = 1;
        let v1_bytes = v1.encode();
        let v1_decoded = PortableRecipe::decode(&v1_bytes).unwrap();
        assert_eq!(v1_decoded.format_version, 1);
        assert!(ExtToolkit::decode(&v1_decoded.ext_sector)
            .unwrap()
            .is_neutral());
    }

    #[test]
    fn e2e_virtual_darkroom_box_vs_push_bleach_bypass_and_fresh_card_replay() {
        use gm1_lut::film_stock::{DevProcess, FilmStock, PrintResponse};
        use gm1_lut::grain_textures::GrainTexture;

        let scene = generate_scene_rgb(PhotoScene::Skin, 360, 240);

        // 1. Box-speed exposure (0 EV, push=0) with Portra 400 + Silk Fine grain.
        let mut box_sim = SimHarness::new_with_fullres_rgb(
            360,
            240,
            scene.clone(),
            VirtualSdCard::with_default_luts(),
        );
        box_sim.ui.exposure.ev_thirds = 0;
        box_sim.ui.ext_mut().film_stock = FilmStock::Portra400;
        box_sim.ui.ext_mut().film_push_pull = 0;
        box_sim.ui.ext_mut().grain_texture = GrainTexture::Silk;
        box_sim.ui.ext_mut().grain_texture_strength = GrainStrength::Fine;
        box_sim.rebake_lut();
        box_sim.shot_counter = 21;
        assert!(box_sim.trigger_shutter_capture());
        let box_cap = box_sim.last_capture.clone().unwrap();

        // 2. Two-stop under (-6 thirds) + two-stop push (+2) with the EXACT SAME grain setting:
        //    shadow texture, color separation, and highlight response must differ from box speed.
        let mut push_sim = SimHarness::new_with_fullres_rgb(
            360,
            240,
            scene.clone(),
            VirtualSdCard::with_default_luts(),
        );
        push_sim.ui.exposure.ev_thirds = -6;
        push_sim.ui.ext_mut().film_stock = FilmStock::Portra400;
        push_sim.ui.ext_mut().film_push_pull = 2;
        push_sim.ui.ext_mut().dev_process = DevProcess::HighTempPush;
        push_sim.ui.ext_mut().print_response = PrintResponse::OpticalFiber;
        push_sim.ui.ext_mut().yellow_filter = 4;
        push_sim.ui.ext_mut().grain_texture = GrainTexture::Silk;
        push_sim.ui.ext_mut().grain_texture_strength = GrainStrength::Fine;
        push_sim.rebake_lut();
        push_sim.shot_counter = 21;
        assert!(push_sim.trigger_shutter_capture());
        let push_cap = push_sim.last_capture.clone().unwrap();
        assert_ne!(
            box_cap.pixel_hash(),
            push_cap.pixel_hash(),
            "2-stop push must differ from box speed even at identical grain setting"
        );

        // 3. Bleach bypass and Cross-Process E-6 produce distinct chemical signatures.
        let mut bleach_sim = SimHarness::new_with_fullres_rgb(
            360,
            240,
            scene.clone(),
            VirtualSdCard::with_default_luts(),
        );
        bleach_sim.ui.ext_mut().film_stock = FilmStock::Portra400;
        bleach_sim.ui.ext_mut().dev_process = DevProcess::BleachBypass;
        bleach_sim.rebake_lut();
        bleach_sim.shot_counter = 21;
        assert!(bleach_sim.trigger_shutter_capture());
        let bleach_hash = bleach_sim.last_capture.as_ref().unwrap().pixel_hash();
        assert_ne!(bleach_hash, box_cap.pixel_hash());
        assert_ne!(bleach_hash, push_cap.pixel_hash());

        // 4. Save the pushed fictional stock as a portable v2 recipe and reproduce bit-identically
        //    on a fresh virtual card with the locked seed.
        push_sim.shot_counter = 21;
        let bundle = PortableRecipe::from_harness(
            &push_sim,
            "PORTRA_PUSH2_FIBER",
            "Two-stop under + two-stop high-temp push on fiber print",
            "VirtualDarkroom",
            true,
        )
        .unwrap();
        let bytes = bundle.encode();
        let decoded = PortableRecipe::decode(&bytes).unwrap();
        let mut fresh = SimHarness::new_with_fullres_rgb(360, 240, scene, VirtualSdCard::default());
        decoded.apply_to_harness(&mut fresh).unwrap();
        assert_eq!(fresh.ui.ext().dev_process, DevProcess::HighTempPush);
        assert_eq!(fresh.ui.ext().print_response, PrintResponse::OpticalFiber);
        assert_eq!(fresh.ui.ext().yellow_filter, 4);
        assert!(fresh.trigger_shutter_capture());
        assert_eq!(
            fresh.last_capture.as_ref().unwrap().pixel_hash(),
            push_cap.pixel_hash(),
            "fresh card must reproduce pushed Virtual Darkroom stock bit-for-bit"
        );
    }
}
