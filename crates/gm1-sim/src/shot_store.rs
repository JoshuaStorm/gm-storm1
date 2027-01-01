//! Simulator capture transactions. A single directory rename publishes the
//! primary and its post-exposure state together. Hidden staging dirs are inert.
use crate::harness::{SimHarness, VirtualSdCard, CFG_PATH, EXT_PATH, LUT_DIR, TOOLS_PATH};
use gm1_hal::StorageDriver;
use gm1_ui_core::{
    crc32_ieee,
    ext::{ExtToolkit, STORM_EXT_BYTES},
    studio::Toolkit,
    StormConfig,
};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct SavedShot {
    pub directory: PathBuf,
    pub warnings: Vec<String>,
    /// Zero-based bracket indices that failed to write after the primary was saved,
    /// eligible for targeted retry via `SimHarness::retry_failed_brackets` without re-shooting.
    pub failed_brackets: Vec<usize>,
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn png(rgb: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(rgb, w as u32, h as u32, ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

// SHOT1: Magic(5), exposure ID(16), next seed(4), primary CRC(4), two sectors(1024), LUT CRCs(8), receipt CRC(4).
// SHOT2: Same layout with 512-byte STEX extension sector inserted before the receipt CRC.
const CONFIG: usize = 5 + 16 + 4 + 4;
const TOOLS: usize = CONFIG + gm1_ui_core::STORM_CFG_BYTES;
const ASSETS: usize = TOOLS + gm1_ui_core::STORM_CFG_BYTES;
const CHECKSUM_V1: usize = ASSETS + 8;
const EXT_OFFSET: usize = CHECKSUM_V1;
const CHECKSUM_V2: usize = EXT_OFFSET + STORM_EXT_BYTES;

fn assets(sd: &VirtualSdCard, cfg: &StormConfig) -> Result<[u8; 8], String> {
    let slot = &cfg.slots[cfg.active_slot as usize];
    let digest = |name: &str| {
        sd.get_bytes(&format!("{LUT_DIR}{name}.cube"))
            .map(crc32_ieee)
            .ok_or_else(|| format!("missing LUT {name}"))
    };
    let mut bytes = [0; 8];
    bytes[..4].copy_from_slice(&digest(slot.lut_name.as_str())?.to_le_bytes());
    if slot.params.dual_blend_pct > 0 {
        let names = sd.list_cube_names();
        let name = names
            .get(slot.lut_b_index as usize)
            .ok_or("missing secondary LUT")?;
        bytes[4..].copy_from_slice(&digest(name)?.to_le_bytes());
    }
    Ok(bytes)
}

impl SimHarness {
    /// Reuse an ID only after definite failure. For an ambiguous outcome,
    /// recover the published directory instead of re-rendering the exposure.
    pub fn save_shot(&mut self, root: &Path, id: u128) -> Result<SavedShot, String> {
        self.save_with(root, id, write_new)
    }

    fn save_with(
        &mut self,
        root: &Path,
        id: u128,
        mut write: impl FnMut(&Path, &[u8]) -> io::Result<()>,
    ) -> Result<SavedShot, String> {
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let directory = root.join(format!("shot-{id}"));
        let temp = root.join(format!(".pending-{id}"));
        if directory.try_exists().map_err(|e| e.to_string())? {
            return Err("shot already published, resume from its directory".into());
        }
        let lut_crc = assets(&self.sd, &self.ui.config)?;
        fs::create_dir(&temp).map_err(|e| e.to_string())?;
        let mut warnings = Vec::new();
        let mut failed_brackets = Vec::new();
        let ext_bytes = self.ui.ext.encode();
        let ext_non_default = !self.ui.ext.is_neutral();
        let result = self.capture_with(|photo, brackets, cfg, tools| {
            let primary = png(&photo.rgb, photo.width, photo.height)?;
            let mut state = b"SHOT2".to_vec();
            state.extend(id.to_le_bytes());
            state.extend(photo.shot_seed.wrapping_add(1).to_le_bytes());
            state.extend(crc32_ieee(&primary).to_le_bytes());
            state.extend(cfg.encode());
            state.extend(tools.encode());
            state.extend(lut_crc);
            state.extend(ext_bytes);
            state.extend(crc32_ieee(&state).to_le_bytes());
            write(&temp.join("primary.png"), &primary).map_err(|e| e.to_string())?;
            write(&temp.join("resume.bin"), &state).map_err(|e| e.to_string())?;
            let mut optional = |name: &str, data: Result<Vec<u8>, String>| -> bool {
                let path = temp.join(name);
                if let Err(e) =
                    data.and_then(|bytes| write(&path, &bytes).map_err(|e| e.to_string()))
                {
                    let _ = fs::remove_file(path);
                    warnings.push(format!("{name} failed ({e})"));
                    return false;
                }
                true
            };
            if photo.has_sidecar {
                let _ = optional("settings.bin", Ok(photo.metadata.to_vec()));
                if ext_non_default {
                    let _ = optional("ext.bin", Ok(ext_bytes.to_vec()));
                }
            }
            for (i, frame) in brackets.iter().enumerate() {
                if !optional(&format!("look-{}.png", i + 1), png(frame, 720, 480)) {
                    failed_brackets.push(i);
                }
            }
            sync_dir(&temp).map_err(|e| e.to_string())?;
            fs::rename(&temp, &directory).map_err(|e| e.to_string())?;
            // Publication already happened. A flush warning cannot undo it.
            if let Err(e) = sync_dir(root) {
                warnings.push(format!("directory flush failed ({e})"));
            }
            Ok(())
        });
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&temp);
            return Err(e);
        }
        Ok(SavedShot {
            directory,
            warnings,
            failed_brackets,
        })
    }

    /// Retries ONLY failed bracket outputs in an already-published shot directory.
    /// Keeps `primary.png` intact and never increments `shot_counter`, `studio.used()`, or `roll_shot`.
    pub fn retry_failed_brackets(&mut self, saved: &mut SavedShot) -> Result<usize, String> {
        self.retry_failed_brackets_with(saved, write_new)
    }

    fn retry_failed_brackets_with(
        &mut self,
        saved: &mut SavedShot,
        mut write: impl FnMut(&Path, &[u8]) -> io::Result<()>,
    ) -> Result<usize, String> {
        if !saved.directory.join("primary.png").is_file() {
            return Err("cannot retry brackets without saved primary".into());
        }
        let pending = std::mem::take(&mut saved.failed_brackets);
        let mut still_failed = Vec::new();
        let mut written = 0usize;
        for idx in pending {
            let Some(frame) = self.last_brackets.get(idx) else {
                still_failed.push(idx);
                continue;
            };
            let path = saved.directory.join(format!("look-{}.png", idx + 1));
            if path.exists() {
                written += 1;
                continue;
            }
            match png(frame, 720, 480)
                .and_then(|bytes| write(&path, &bytes).map_err(|e| e.to_string()))
            {
                Ok(()) => written += 1,
                Err(e) => {
                    let _ = fs::remove_file(&path);
                    saved
                        .warnings
                        .push(format!("retry look-{}.png failed ({e})", idx + 1));
                    still_failed.push(idx);
                }
            }
        }
        let _ = sync_dir(&saved.directory);
        saved.failed_brackets = still_failed;
        self.ui.status_toast = gm1_ui_core::FixedName::new(if saved.failed_brackets.is_empty() {
            "BRACKETS RETRIED"
        } else {
            "BRACKET RETRY ERR"
        });
        Ok(written)
    }

    /// Restore absolute counters, never increment them on replay. This requires
    /// the same virtual card assets as the original capture.
    pub fn resume_shot(&mut self, directory: &Path) -> Result<(), String> {
        let bytes = fs::read(directory.join("resume.bin")).map_err(|e| e.to_string())?;
        let is_v1 = bytes.len() == CHECKSUM_V1 + 4
            && bytes.starts_with(b"SHOT1")
            && crc32_ieee(&bytes[..CHECKSUM_V1]).to_le_bytes() == bytes[CHECKSUM_V1..];
        let is_v2 = bytes.len() == CHECKSUM_V2 + 4
            && bytes.starts_with(b"SHOT2")
            && crc32_ieee(&bytes[..CHECKSUM_V2]).to_le_bytes() == bytes[CHECKSUM_V2..];
        if !is_v1 && !is_v2 {
            return Err("invalid shot receipt".into());
        }
        let id = u128::from_le_bytes(bytes[5..21].try_into().unwrap());
        if directory.file_name() != Some(std::ffi::OsStr::new(&format!("shot-{id}"))) {
            return Err("unpublished or mismatched shot".into());
        }
        let photo = fs::read(directory.join("primary.png")).map_err(|e| e.to_string())?;
        if crc32_ieee(&photo).to_le_bytes() != bytes[25..29] {
            return Err("primary checksum mismatch".into());
        }
        let config = &bytes[CONFIG..TOOLS];
        let tools = &bytes[TOOLS..ASSETS];
        let decoded = StormConfig::decode(config).ok_or("invalid configuration")?;
        if assets(&self.sd, &decoded)? != bytes[ASSETS..CHECKSUM_V1] {
            return Err("LUTs changed since exposure".into());
        }
        if Toolkit::decode(tools).is_none() {
            return Err("invalid shot sectors".into());
        }
        let ext_bytes = if is_v2 {
            let raw_ext = &bytes[EXT_OFFSET..CHECKSUM_V2];
            if ExtToolkit::decode(raw_ext).is_none() {
                return Err("invalid extension sector".into());
            }
            raw_ext.to_vec()
        } else {
            ExtToolkit::default().encode().to_vec()
        };
        self.sd.write_file(CFG_PATH, config)?;
        self.sd.write_file(TOOLS_PATH, tools)?;
        self.sd.write_file(EXT_PATH, &ext_bytes)?;
        self.reboot();
        self.shot_counter = u32::from_le_bytes(bytes[21..25].try_into().unwrap());
        Ok(())
    }
}

#[test]
fn interrupted_primary_partial_brackets_and_reboot() {
    use crate::harness::VirtualSdCard;
    let dir = std::env::temp_dir().join(format!("gm1-shot-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut sim = SimHarness::new_with_fullres_rgb(
        64,
        48,
        vec![77; 64 * 48 * 3],
        VirtualSdCard::with_default_luts(),
    );
    sim.clone_look_from_rgb(&vec![120; 720 * 480 * 3], "CLONED_LOOK");
    let studio = &mut sim.ui.studio_mut().0;
    studio[160] = 1;
    studio[161] = 1;
    studio[159] = 1;
    studio[152] = 1;
    let before = (sim.ui.config, sim.ui.tools, sim.shot_counter);
    for fail in ["primary.png", "resume.bin"] {
        let result = sim.save_with(&dir, 7, |p, b| {
            if p.ends_with(fail) {
                write_new(p, &b[..5])?;
                return Err(io::Error::other("interrupted write"));
            }
            write_new(p, b)
        });
        assert!(result.is_err());
        assert_eq!((sim.ui.config, sim.ui.tools, sim.shot_counter), before);
        assert!(sim.last_capture.is_none());
        assert!(!dir.join("shot-7").exists());
    }
    // Simulated removal between the primary and the receipt.
    assert!(sim
        .save_with(&dir, 7, |p, b| {
            write_new(p, b)?;
            if p.ends_with("primary.png") {
                fs::rename(dir.join(".pending-7"), dir.join("removed-card"))?;
            }
            Ok(())
        })
        .is_err());
    assert_eq!((sim.ui.config, sim.ui.tools, sim.shot_counter), before);
    assert!(!dir.join("shot-7").exists());
    let saved = sim
        .save_with(&dir, 7, |p, b| {
            if p.ends_with("look-1.png") {
                return Err(io::Error::other("card full"));
            }
            write_new(p, b)
        })
        .unwrap();
    assert_eq!(saved.warnings.len(), 1);
    assert_eq!(
        fs::read(saved.directory.join("settings.bin")).unwrap(),
        sim.last_capture.as_ref().unwrap().metadata
    );
    assert!(!saved.directory.join("look-1.png").exists());
    // Virtual film-roll locks are retired; used stays 0 and locked stays false.
    assert_eq!(sim.ui.studio().used(), 0);
    assert!(sim.save_shot(&dir, 7).is_err());
    sim.reboot();
    for _ in 0..2 {
        sim.resume_shot(&saved.directory).unwrap();
        assert!(!sim.ui.studio().locked());
        assert_eq!(sim.ui.studio().used(), 0);
        assert_eq!(sim.shot_counter, before.2 + 1);
    }
    fs::rename(&saved.directory, dir.join(".pending-7")).unwrap();
    assert!(sim.resume_shot(&dir.join(".pending-7")).is_err());
    fs::rename(dir.join(".pending-7"), &saved.directory).unwrap();
    let cube = format!("{LUT_DIR}CLONED_LOOK.cube");
    let lut = sim.sd.get_bytes(&cube).unwrap().to_vec();
    sim.sd.write_file(&cube, b"changed").unwrap();
    assert!(sim.resume_shot(&saved.directory).is_err());
    sim.sd.write_file(&cube, &lut).unwrap();
    let receipt = saved.directory.join("resume.bin");
    let original = fs::read(&receipt).unwrap();
    fs::write(&receipt, &original[..13]).unwrap();
    assert!(sim.resume_shot(&saved.directory).is_err());
    fs::write(&receipt, original).unwrap();
    fs::write(saved.directory.join("primary.png"), b"truncated").unwrap();
    assert!(sim.resume_shot(&saved.directory).is_err());
    assert_eq!(sim.ui.studio().used(), 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn p2_partial_bracket_retry_keeps_primary_and_counters_across_reboot() {
    use crate::harness::VirtualSdCard;
    use gm1_ui_core::CaptureUiState;
    let dir = std::env::temp_dir().join(format!(
        "gm1-p2-retry-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let mut sim = SimHarness::new_with_fullres_rgb(
        64,
        48,
        vec![96; 64 * 48 * 3],
        VirtualSdCard::with_default_luts(),
    );
    // Configure manual roll (limit=6, manual=1, delay_review=1) + 2-look brackets + 24-frame lab chemistry cycle
    {
        let studio = &mut sim.ui.studio_mut().0;
        studio[160] = 1; // Roll limit = 6
        studio[161] = 1; // Manual advance = On
        studio[162] = 1; // Delay review = On
        studio[152] = 1; // Bracket = 2 looks
    }
    sim.ui.active_slot_mut().lab.set(52, 1); // Analog Lab 24-frame chemistry cycle
    assert_eq!(sim.view_model().capture_ui_state(), CaptureUiState::Ready);

    // Fail look-2.png write while primary.png and look-1.png succeed
    let mut saved = sim
        .save_with(&dir, 99, |p, b| {
            if p.ends_with("look-2.png") {
                return Err(io::Error::other("transient card error"));
            }
            write_new(p, b)
        })
        .unwrap();
    assert_eq!(saved.failed_brackets, vec![1]);
    assert!(saved.directory.join("primary.png").is_file());
    assert!(saved.directory.join("look-1.png").is_file());
    assert!(!saved.directory.join("look-2.png").exists());
    let primary_before = fs::read(saved.directory.join("primary.png")).unwrap();
    let used_before = sim.ui.studio().used();
    let shot_counter_before = sim.shot_counter;
    let lab_shot_before = sim.ui.active_slot().roll_shot;
    // Virtual film-roll locks are retired: shutter & review remain unblocked.
    assert_eq!(used_before, 0);
    assert_eq!(sim.view_model().capture_ui_state(), CaptureUiState::Writing);
    assert!(sim.ui.studio().review_allowed());

    // Retry ONLY the failed bracket: writes look-2.png without touching primary.png or any counters!
    let retried = sim.retry_failed_brackets(&mut saved).unwrap();
    assert_eq!(retried, 1);
    assert!(saved.failed_brackets.is_empty());
    assert!(saved.directory.join("look-2.png").is_file());
    assert_eq!(
        fs::read(saved.directory.join("primary.png")).unwrap(),
        primary_before
    );
    assert_eq!(sim.ui.studio().used(), used_before);
    assert_eq!(sim.shot_counter, shot_counter_before);
    assert_eq!(sim.ui.active_slot().roll_shot, lab_shot_before);

    // Reboot & resume verify counters and seed survive intact without virtual roll locking
    sim.reboot();
    sim.resume_shot(&saved.directory).unwrap();
    assert_eq!(sim.ui.studio().used(), 0);
    assert_eq!(sim.shot_counter, shot_counter_before);
    assert!(!sim.ui.studio().locked());
    assert!(sim.ui.studio().review_allowed());
    assert_eq!(sim.view_model().capture_ui_state(), CaptureUiState::Ready);

    let _ = fs::remove_dir_all(&dir);
}
