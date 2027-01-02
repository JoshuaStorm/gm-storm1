//! Pure-Rust DMC-GM1 firmware binary patcher for both CPUs:
//! - MN103 AM33-2 (`00_program` + `02_program2` call-site verification, erased-flash envelope checks,
//!   custom 32 kHz mono PCM electronic-shutter WAV resampler, and hook trampoline installation).
//! - ARMv7-A (`03_armcode` `CODE_CAVE` payload injection, Thumb-2 -> ARMv7-A interworking bridges,
//!   `DCCMVAU` + `ICIALLU` I-cache sync stub, and boot-loader `[0x025c]` NOR->RAM copy extension).

use serde::Serialize;

use crate::{
    encode_input_hook, encode_isp_lut_bridge, encode_jmp5, encode_jmp7_nop2, encode_osd_hook,
    encode_sd_config_loader, encode_still_hook, MN103_BRIDGE_ADDR, MN103_BRIDGE_ENVELOPE,
    MN103_CONSTRUCTOR_TAIL_SITE, MN103_INPUT_HOOK_ADDR, MN103_INPUT_HOOK_MAX,
    MN103_INPUT_LIVE_KEYS_OFF, MN103_KEY_SITE1, MN103_LIVE_KEYS_SITE, MN103_OSD_CALLER1_SITE,
    MN103_OSD_CALLER2_SITE, MN103_OSD_CLUT_HIDE_OFF, MN103_OSD_CLUT_HIDE_SITE, MN103_OSD_DRAW_OFF,
    MN103_OSD_DRAW_SITE, MN103_OSD_ENTRY2_OFF, MN103_OSD_FLIP1_OFF, MN103_OSD_FLIP1_SITE,
    MN103_OSD_FLIP2_OFF, MN103_OSD_FLIP2_SITE, MN103_OSD_HOOK_ADDR, MN103_OSD_HOOK_MAX,
    MN103_OSD_SWAP_OFF, MN103_OSD_SWAP_SITE, MN103_SD_LOADER_ADDR, MN103_SD_LOADER_MAX,
    MN103_STILL_HOOK_ADDR, MN103_STILL_HOOK_MAX, MN103_STILL_JPEG40_CALL_SITE,
    MN103_TASK9_RECEIVE_SITE,
};

pub const BANK_PRESERVING_PREFIX: usize = 0x0088_0000;
pub const MN103_ROM1_BASE: u32 = 0x4000_0000;
pub const MN103_ROM2_BASE: u32 = 0x7BC0_0000;
pub const UNSIGNED_POLICY_ROM_OFFSET: usize = 0x005C_5B40;

// Electronic shutter PCM audio bank constants (`00_program`).
pub const MN103_AUDIO_BANK_ROM_BASE: usize = 0x005F_2E1C;
pub const MN103_AUDIO_BANK_RAM_BASE: u32 = 0x7093_0AF0;
pub const MN103_ESHUTTER_PCM_RAM_ADDR: u32 = 0x7093_86D0;
pub const MN103_ESHUTTER_PCM_ROM_OFF: usize =
    MN103_AUDIO_BANK_ROM_BASE + (MN103_ESHUTTER_PCM_RAM_ADDR - MN103_AUDIO_BANK_RAM_BASE) as usize;
pub const MN103_ESHUTTER_PCM_MAX_BYTES: usize = 28_672;
pub const MN103_ESHUTTER_DMA_MAX_BYTES: usize = 6_656;
pub const MN103_ESHUTTER_SAMPLE_RATE: u32 = 32_000;
pub const MN103_ESHUTTER_CHANNELS: usize = 1;

pub const MN103_ESHUTTER_TABLE_PATCHES: [(u8, u32, u16, u32, u32); 9] = [
    (20, 0x4035_5383, 3840, 0x4035_538B, 0x7093_86D0),
    (21, 0x4035_539B, 3838, 0x4035_53A3, 0x7093_95D0),
    (22, 0x4035_53B4, 6700, 0x4035_53BC, 0x7093_A4CE),
    (14, 0x4035_53CD, 1280, 0x4035_53D5, 0x7093_BEFA),
    (15, 0x4035_53E6, 1522, 0x4035_53EE, 0x7093_C3FA),
    (16, 0x4035_53FF, 2880, 0x4035_5407, 0x7093_C9EC),
    (17, 0x4035_5418, 2358, 0x4035_5420, 0x7093_D52C),
    (18, 0x4035_5431, 2342, 0x4035_5439, 0x7093_DE62),
    (19, 0x4035_544A, 3912, 0x4035_5452, 0x7093_E788),
];

// ARMv7-A `03_armcode.decoded.bin` constants.
pub const ARM_DISPATCH_MAGIC: u32 = 0x5354_5231;
pub const ARM_CODE_CAVE_BASE: usize = 0x002D_2000;
pub const ARM_CODE_CAVE_END: usize = 0x0034_0000;
pub const ARM_CODE_CAVE_MAX_BYTES: usize = ARM_CODE_CAVE_END - ARM_CODE_CAVE_BASE;
pub const ARM_COLD_BOOT_STUB_ADDR: u32 = 0x0029_3674;
pub const ARM_IPC_REG_STUB_ADDR: u32 = 0x0033_FE40;
pub const ARM_STOCK_MAIN_ADDR: u32 = 0x0000_5D68;
pub const ARM_STOCK_MAIN_ORIG: [u8; 8] = [0x10, 0xB5, 0x00, 0xF0, 0xF8, 0xF8, 0x08, 0x49];
pub const ARM_STOCK_MAIN_CALLEE_THUMB: u32 = 0x0000_5F5E | 1;
pub const ARM_STOCK_MAIN_LITERAL_R1: u32 = 0x0019_9FA8;
pub const ARM_STOCK_MAIN_RESUME_THUMB: u32 = 0x0000_5D70 | 1;
pub const ARM_STOCK_TASK1_TAIL_ADDR: u32 = 0x0000_7FB0;
pub const ARM_STOCK_TASK1_TAIL_ORIG: [u8; 8] = [0xBD, 0xE8, 0x10, 0x40, 0x02, 0xF0, 0x44, 0xB8];
pub const ARM_STOCK_IPC_REGISTER_THUMB: u32 = 0x0001_54AC | 1;
pub const ARM_STOCK_TASK1_LOOP_THUMB: u32 = 0x0000_A040 | 1;
pub const ARM_STOCK_TOUCH_HITBOX_ADDR: u32 = 0x0001_371C;
pub const ARM_STOCK_TOUCH_HITBOX_ORIG: [u8; 8] = [0x84, 0x38, 0xB0, 0xF5, 0xBD, 0x7F, 0x07, 0xD2];
pub const ARM_IPC_SERVICE_ID_STORM1: u32 = 0x8013;

pub const ARMCODE_BOOT_NOR_BASE_OFF: usize = 0x0000_0244;
pub const ARMCODE_BOOT_DATA_END_OFF: usize = 0x0000_025C;
pub const ARMCODE_BOOT_BSS_START_OFF: usize = 0x0000_0260;
pub const STOCK_ARMCODE_NOR_BASE: u32 = 0x4176_0000;
pub const STOCK_ARMCODE_DATA_END: u32 = 0x002D_16B8;
pub const STOCK_ARMCODE_BSS_START: u32 = 0x0034_0000;

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[derive(Debug, Clone, Default)]
pub struct Mn103PatchOptions<'a> {
    pub isp_lut_bridge: bool,
    pub stage4a_sd_loader: bool,
    pub stage4b_osd_hook: bool,
    pub stage5_still_hook: bool,
    pub stage6_input_hook: bool,
    pub stage6_key_probe: bool,
    /// Optional `(wav_display_path, raw_wav_bytes)` for Stage 6 custom e-shutter sound.
    pub eshutter_wav: Option<(&'a str, &'a [u8])>,
    pub verify_erased_envelopes: bool,
    pub verify_unsigned_policy_byte: bool,
}

impl Mn103PatchOptions<'_> {
    /// Full Stage 6 production preset for in-memory co-sim over raw `00_program.decoded.bin`.
    pub fn cosim_stage6() -> Self {
        Self {
            isp_lut_bridge: true,
            stage4a_sd_loader: false,
            stage4b_osd_hook: true,
            stage5_still_hook: true,
            stage6_input_hook: true,
            stage6_key_probe: false,
            eshutter_wav: None,
            verify_erased_envelopes: true,
            verify_unsigned_policy_byte: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Stage4aSummary {
    pub loader_addr: String,
    pub loader_bytes: usize,
    pub ui_hook_site: String,
    pub prev_bytes: String,
    pub patch_bytes: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stage4bSummary {
    pub stub_addr: String,
    pub stub_bytes: usize,
    pub caller1_site: String,
    pub caller2_site: String,
    pub flip1_site: String,
    pub flip2_site: String,
    pub draw_site: String,
    pub swap_site: String,
    pub clut_hide_site: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stage5Summary {
    pub stub_addr: String,
    pub stub_bytes: usize,
    pub sites: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stage6Summary {
    pub stub_addr: String,
    pub stub_bytes: usize,
    pub sites: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EshutterPatchSummary {
    pub wav: String,
    pub ram_addr: String,
    pub rom_off: String,
    pub pcm_bytes: usize,
    pub duration_ms: f64,
    pub sound_ids: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Mn103PatchSummary {
    pub stub_addr: String,
    pub stub_bytes: usize,
    pub hook_site: String,
    pub prev_bytes: String,
    pub patch_bytes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage4a_sd_loader: Option<Stage4aSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage4b_osd_hook: Option<Stage4bSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage5_still_hook: Option<Stage5Summary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage6_eshutter_sound: Option<EshutterPatchSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage6_input_hook: Option<Stage6Summary>,
}

fn check_erased(buf: &[u8], off: usize, len: usize, label: &str) -> Result<(), String> {
    let slice = buf
        .get(off..off + len)
        .ok_or_else(|| format!("{label} range 0x{off:x}..0x{:x} out of bounds", off + len))?;
    if slice.iter().any(|&b| b != 0xFF) {
        return Err(format!("{label} is not erased 0xFF"));
    }
    Ok(())
}

fn verify_and_patch_site(
    rom: &mut [u8],
    rom_base: u32,
    site_addr: u32,
    expected: &[u8],
    replacement: &[u8],
) -> Result<(), String> {
    debug_assert_eq!(expected.len(), replacement.len());
    let off = site_addr
        .checked_sub(rom_base)
        .ok_or_else(|| format!("site 0x{site_addr:08x} below base 0x{rom_base:08x}"))?
        as usize;
    let cur = rom
        .get_mut(off..off + expected.len())
        .ok_or_else(|| format!("site 0x{site_addr:08x} out of bounds"))?;
    if cur != expected {
        return Err(format!(
            "Unexpected bytes at 0x{site_addr:08x}: {}",
            hex(cur)
        ));
    }
    cur.copy_from_slice(replacement);
    Ok(())
}

/// Resample a 16-bit PCM RIFF/WAVE byte slice into 64-byte-aligned 32 kHz signed 16-bit LE mono PCM.
pub fn resample_wav_bytes_to_gm1_pcm(
    wav_bytes: &[u8],
    target_rate: u32,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if wav_bytes.len() < 44 || &wav_bytes[0..4] != b"RIFF" || &wav_bytes[8..12] != b"WAVE" {
        return Err("Invalid RIFF/WAVE header".to_string());
    }
    let mut pos = 12usize;
    let mut fmt_info: Option<(u16, u16, u32)> = None;
    let mut data_slice: Option<&[u8]> = None;
    while pos + 8 <= wav_bytes.len() {
        let tag = &wav_bytes[pos..pos + 4];
        let chunk_len = u32::from_le_bytes([
            wav_bytes[pos + 4],
            wav_bytes[pos + 5],
            wav_bytes[pos + 6],
            wav_bytes[pos + 7],
        ]) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(chunk_len).min(wav_bytes.len());
        let body = &wav_bytes[body_start..body_end];
        if tag == b"fmt " {
            if body.len() < 16 {
                return Err("Truncated WAV fmt chunk".to_string());
            }
            let audio_fmt = u16::from_le_bytes([body[0], body[1]]);
            let channels = u16::from_le_bytes([body[2], body[3]]);
            let sample_rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            let bits_per_sample = u16::from_le_bytes([body[14], body[15]]);
            if audio_fmt != 1 {
                return Err(format!(
                    "Unsupported WAV format tag {audio_fmt} (expected PCM=1)"
                ));
            }
            if bits_per_sample != 16 {
                return Err(format!(
                    "Expected 16-bit PCM WAV, got {bits_per_sample}-bit"
                ));
            }
            if channels == 0 || sample_rate == 0 {
                return Err("Invalid WAV channel count or sample rate".to_string());
            }
            fmt_info = Some((channels, bits_per_sample, sample_rate));
        } else if tag == b"data" {
            data_slice = Some(body);
            break;
        }
        pos = body_start
            .saturating_add(chunk_len)
            .saturating_add(chunk_len & 1);
    }
    let (ch_u16, _bits, sr) = fmt_info.ok_or_else(|| "Missing WAV fmt chunk".to_string())?;
    let raw = data_slice.ok_or_else(|| "Missing WAV data chunk".to_string())?;
    let ch = ch_u16 as usize;
    let nf = raw.len() / (ch * 2);
    if nf == 0 {
        return Err("WAV file contains no audio samples".to_string());
    }

    let mut mono = Vec::with_capacity(nf);
    for frame in 0..nf {
        let mut acc = 0i32;
        for c in 0..ch {
            let off = (frame * ch + c) * 2;
            acc += i16::from_le_bytes([raw[off], raw[off + 1]]) as i32;
        }
        mono.push(if ch == 1 {
            acc
        } else {
            acc.div_euclid(ch as i32)
        });
    }
    let first_nz = mono.iter().position(|&x| x.abs() > 500).unwrap_or(0);
    let trim_start = first_nz.saturating_sub(16);
    let mono = &mono[trim_start..];
    if mono.is_empty() {
        return Err("WAV file contains no audio samples".to_string());
    }
    let peak = mono.iter().map(|&x| x.abs()).max().unwrap_or(0);
    let gain = if peak > 0 {
        32767.0 / (peak as f64)
    } else {
        1.0
    };
    let frame_bytes = MN103_ESHUTTER_CHANNELS * 2;
    let align_frames = 64 / frame_bytes;
    let ratio = (sr as f64) / (target_rate as f64);
    let max_frames = max_bytes.min(MN103_ESHUTTER_PCM_MAX_BYTES) / frame_bytes;
    let active_frames = (((mono.len() as f64) / ratio) as usize).min(max_frames);
    let total_frames = align_frames.max((active_frames / align_frames) * align_frames);

    let mut out = vec![0u8; total_frames * frame_bytes];
    let last_idx = mono.len() - 1;
    for i in 0..total_frames {
        let pos_f = (i as f64) * ratio;
        let idx = pos_f as usize;
        let frac = pos_f - (idx as f64);
        let sample = if idx >= last_idx {
            mono[last_idx] as f64
        } else {
            (mono[idx] as f64) * (1.0 - frac) + (mono[idx + 1] as f64) * frac
        };
        let s = (sample * gain).round().clamp(-32768.0, 32767.0) as i16;
        out[i * 2..i * 2 + 2].copy_from_slice(&s.to_le_bytes());
    }
    Ok(out)
}

pub fn patch_eshutter_wav_bytes(
    prog: &mut [u8],
    wav_label: &str,
    wav_bytes: &[u8],
) -> Result<EshutterPatchSummary, String> {
    let pcm = resample_wav_bytes_to_gm1_pcm(
        wav_bytes,
        MN103_ESHUTTER_SAMPLE_RATE,
        MN103_ESHUTTER_DMA_MAX_BYTES,
    )?;
    let pcm_len = pcm.len();
    if pcm_len > 32_767 || pcm_len > MN103_ESHUTTER_PCM_MAX_BYTES {
        return Err(format!(
            "Resampled e-shutter PCM too large: {pcm_len} bytes"
        ));
    }
    let rom_off = MN103_ESHUTTER_PCM_ROM_OFF;
    let dst = prog
        .get_mut(rom_off..rom_off + pcm_len)
        .ok_or_else(|| "00_program too short for e-shutter PCM audio bank".to_string())?;
    dst.copy_from_slice(&pcm);

    let pcm_len_le = (pcm_len as u16).to_le_bytes();
    let ram_ptr_le = MN103_ESHUTTER_PCM_RAM_ADDR.to_le_bytes();
    let mut sound_ids = Vec::with_capacity(MN103_ESHUTTER_TABLE_PATCHES.len());
    for (snd_id, len_vma, stock_len, ptr_vma, stock_ptr) in MN103_ESHUTTER_TABLE_PATCHES {
        let len_off = (len_vma - MN103_ROM1_BASE) as usize;
        let ptr_off = (ptr_vma - MN103_ROM1_BASE) as usize;
        let sl = stock_len.to_le_bytes();
        let expected_len = [0x2D, sl[0], sl[1]];
        if prog.get(len_off..len_off + 3) != Some(&expected_len) {
            return Err(format!(
                "Unexpected e-shutter len opcode for sound_id={snd_id} at 0x{len_vma:08x}"
            ));
        }
        let sp = stock_ptr.to_le_bytes();
        let expected_ptr = [0xFC, 0xCD, sp[0], sp[1], sp[2], sp[3]];
        if prog.get(ptr_off..ptr_off + 6) != Some(&expected_ptr) {
            return Err(format!(
                "Unexpected e-shutter ptr opcode for sound_id={snd_id} at 0x{ptr_vma:08x}"
            ));
        }
        prog[len_off..len_off + 3].copy_from_slice(&[0x2D, pcm_len_le[0], pcm_len_le[1]]);
        prog[ptr_off..ptr_off + 6].copy_from_slice(&[
            0xFC,
            0xCD,
            ram_ptr_le[0],
            ram_ptr_le[1],
            ram_ptr_le[2],
            ram_ptr_le[3],
        ]);
        sound_ids.push(snd_id);
    }
    let duration_ms = ((pcm_len as f64)
        / ((MN103_ESHUTTER_SAMPLE_RATE as usize * MN103_ESHUTTER_CHANNELS * 2) as f64)
        * 1000.0
        * 10.0)
        .round()
        / 10.0;
    Ok(EshutterPatchSummary {
        wav: wav_label.to_string(),
        ram_addr: format!("0x{MN103_ESHUTTER_PCM_RAM_ADDR:08x}"),
        rom_off: format!("0x{rom_off:06x}"),
        pcm_bytes: pcm_len,
        duration_ms,
        sound_ids,
    })
}

/// Single-source-of-truth MN103 `00_program` + `02_program2` patcher used by both `build_fw.py`
/// and `gm1-cosim` (eliminating drifted Python patch loops).
pub fn patch_mn103_firmware(
    prog: &mut [u8],
    prog2: &mut [u8],
    opts: &Mn103PatchOptions<'_>,
) -> Result<Option<Mn103PatchSummary>, String> {
    if !opts.isp_lut_bridge {
        return Ok(None);
    }
    let stub_off = (MN103_BRIDGE_ADDR - MN103_ROM1_BASE) as usize;
    if opts.verify_erased_envelopes {
        check_erased(
            prog,
            stub_off,
            MN103_BRIDGE_ENVELOPE,
            &format!("MN103 bridge envelope 0x{MN103_BRIDGE_ADDR:08x}"),
        )?;
    }
    if opts.verify_unsigned_policy_byte
        && prog.get(UNSIGNED_POLICY_ROM_OFFSET).copied() != Some(0x00)
    {
        return Err("Unsigned update policy byte 0x5c5b40 is not 0x00".to_string());
    }

    let stub = encode_isp_lut_bridge(MN103_BRIDGE_ADDR);
    prog[stub_off..stub_off + stub.len()].copy_from_slice(&stub);
    let hook_off = (MN103_CONSTRUCTOR_TAIL_SITE - MN103_ROM2_BASE) as usize;
    let prev_slice = prog2
        .get(hook_off..hook_off + 5)
        .ok_or_else(|| "02_program2 too short for 0x7bd9beab hook".to_string())?;
    let prev_bytes = hex(prev_slice);
    let jmp5 = encode_jmp5(MN103_CONSTRUCTOR_TAIL_SITE, MN103_BRIDGE_ADDR);
    prog2[hook_off..hook_off + 5].copy_from_slice(&jmp5);

    let mut summary = Mn103PatchSummary {
        stub_addr: format!("0x{MN103_BRIDGE_ADDR:08x}"),
        stub_bytes: stub.len(),
        hook_site: format!("0x{MN103_CONSTRUCTOR_TAIL_SITE:08x}"),
        prev_bytes,
        patch_bytes: hex(&jmp5),
        stage4a_sd_loader: None,
        stage4b_osd_hook: None,
        stage5_still_hook: None,
        stage6_eshutter_sound: None,
        stage6_input_hook: None,
    };

    if opts.stage4a_sd_loader {
        let loader_off = (MN103_SD_LOADER_ADDR - MN103_ROM1_BASE) as usize;
        if stub.len() > (MN103_SD_LOADER_ADDR - MN103_BRIDGE_ADDR) as usize {
            return Err("Stage 3b stub overlaps Stage 4a loader at 0x40830400".to_string());
        }
        if opts.verify_erased_envelopes {
            check_erased(
                prog,
                loader_off,
                MN103_SD_LOADER_MAX,
                "MN103 Stage 4a loader envelope 0x40830400",
            )?;
        }
        let expected_rx = [0xDD, 0x6F, 0x1A, 0xA4, 0x3B, 0xA0, 0x10];
        let jmp7_rx = encode_jmp7_nop2(MN103_TASK9_RECEIVE_SITE, MN103_SD_LOADER_ADDR);
        verify_and_patch_site(
            prog,
            MN103_ROM1_BASE,
            MN103_TASK9_RECEIVE_SITE,
            &expected_rx,
            &jmp7_rx,
        )?;
        let loader_stub = encode_sd_config_loader(MN103_SD_LOADER_ADDR);
        prog[loader_off..loader_off + loader_stub.len()].copy_from_slice(&loader_stub);
        summary.stage4a_sd_loader = Some(Stage4aSummary {
            loader_addr: format!("0x{MN103_SD_LOADER_ADDR:08x}"),
            loader_bytes: loader_stub.len(),
            ui_hook_site: format!("0x{MN103_TASK9_RECEIVE_SITE:08x}"),
            prev_bytes: hex(&expected_rx),
            patch_bytes: hex(&jmp7_rx),
        });
    }

    if opts.stage4b_osd_hook {
        let osd_off = (MN103_OSD_HOOK_ADDR - MN103_ROM1_BASE) as usize;
        if opts.verify_erased_envelopes {
            check_erased(
                prog,
                osd_off,
                MN103_OSD_HOOK_MAX,
                "MN103 Stage 4b OSD envelope 0x40830800",
            )?;
        }
        let osd_stub = encode_osd_hook(MN103_OSD_HOOK_ADDR);
        prog[osd_off..osd_off + osd_stub.len()].copy_from_slice(&osd_stub);

        for (site, expected, target) in [
            (
                MN103_OSD_CALLER1_SITE,
                [0xDD, 0xCF, 0xB2, 0xFB, 0xFF, 0xF0, 0x98],
                MN103_OSD_HOOK_ADDR,
            ),
            (
                MN103_OSD_CALLER2_SITE,
                [0xDD, 0x25, 0xAE, 0xFB, 0xFF, 0xF0, 0x98],
                MN103_OSD_HOOK_ADDR + MN103_OSD_ENTRY2_OFF as u32,
            ),
            (
                MN103_OSD_FLIP1_SITE,
                [0xDD, 0x23, 0xAB, 0xFB, 0xFF, 0xF0, 0x18],
                MN103_OSD_HOOK_ADDR + MN103_OSD_FLIP1_OFF as u32,
            ),
            (
                MN103_OSD_FLIP2_SITE,
                [0xDD, 0xA1, 0xAA, 0xFB, 0xFF, 0xF0, 0x18],
                MN103_OSD_HOOK_ADDR + MN103_OSD_FLIP2_OFF as u32,
            ),
            (
                MN103_OSD_CLUT_HIDE_SITE,
                [0xDD, 0x60, 0x8F, 0xFC, 0xFF, 0x00, 0x00],
                MN103_OSD_HOOK_ADDR + MN103_OSD_CLUT_HIDE_OFF as u32,
            ),
        ] {
            let patch = encode_jmp7_nop2(site, target);
            verify_and_patch_site(prog2, MN103_ROM2_BASE, site, &expected, &patch)?;
        }
        for (site, expected, target) in [
            (
                MN103_OSD_DRAW_SITE,
                [0xCD, 0xBE, 0x00, 0xF0, 0x24],
                MN103_OSD_HOOK_ADDR + MN103_OSD_DRAW_OFF as u32,
            ),
            (
                MN103_OSD_SWAP_SITE,
                [0xCD, 0x64, 0x0E, 0xF0, 0x44],
                MN103_OSD_HOOK_ADDR + MN103_OSD_SWAP_OFF as u32,
            ),
        ] {
            let patch = encode_jmp5(site, target);
            verify_and_patch_site(prog2, MN103_ROM2_BASE, site, &expected, &patch)?;
        }

        summary.stage4b_osd_hook = Some(Stage4bSummary {
            stub_addr: format!("0x{MN103_OSD_HOOK_ADDR:08x}"),
            stub_bytes: osd_stub.len(),
            caller1_site: format!("0x{MN103_OSD_CALLER1_SITE:08x}"),
            caller2_site: format!("0x{MN103_OSD_CALLER2_SITE:08x}"),
            flip1_site: format!("0x{MN103_OSD_FLIP1_SITE:08x}"),
            flip2_site: format!("0x{MN103_OSD_FLIP2_SITE:08x}"),
            draw_site: format!("0x{MN103_OSD_DRAW_SITE:08x}"),
            swap_site: format!("0x{MN103_OSD_SWAP_SITE:08x}"),
            clut_hide_site: format!("0x{MN103_OSD_CLUT_HIDE_SITE:08x}"),
        });
    }

    if opts.stage5_still_hook {
        let s5_off = (MN103_STILL_HOOK_ADDR - MN103_ROM1_BASE) as usize;
        if opts.verify_erased_envelopes {
            check_erased(
                prog,
                s5_off,
                MN103_STILL_HOOK_MAX,
                "MN103 Stage 5 still envelope 0x40830C00",
            )?;
        }
        let s5_stub = encode_still_hook(MN103_STILL_HOOK_ADDR);
        prog[s5_off..s5_off + s5_stub.len()].copy_from_slice(&s5_stub);
        let patch = encode_jmp5(MN103_STILL_JPEG40_CALL_SITE, MN103_STILL_HOOK_ADDR);
        verify_and_patch_site(
            prog2,
            MN103_ROM2_BASE,
            MN103_STILL_JPEG40_CALL_SITE,
            &[0xCD, 0x02, 0x23, 0x80, 0x08],
            &patch,
        )?;
        summary.stage5_still_hook = Some(Stage5Summary {
            stub_addr: format!("0x{MN103_STILL_HOOK_ADDR:08x}"),
            stub_bytes: s5_stub.len(),
            sites: vec![format!("0x{MN103_STILL_JPEG40_CALL_SITE:08x}")],
        });
    }

    if opts.stage6_input_hook {
        let s6_off = (MN103_INPUT_HOOK_ADDR - MN103_ROM1_BASE) as usize;
        if opts.verify_erased_envelopes {
            check_erased(
                prog,
                s6_off,
                MN103_INPUT_HOOK_MAX,
                "MN103 Stage 6 input envelope 0x40830D00",
            )?;
        }
        let s6_stub = encode_input_hook(MN103_INPUT_HOOK_ADDR, opts.stage6_key_probe);
        prog[s6_off..s6_off + s6_stub.len()].copy_from_slice(&s6_stub);
        let jmp7 = encode_jmp7_nop2(MN103_KEY_SITE1, MN103_INPUT_HOOK_ADDR);
        verify_and_patch_site(
            prog,
            MN103_ROM1_BASE,
            MN103_KEY_SITE1,
            &[0xDD, 0xC4, 0xBE, 0xFA, 0xFF, 0xE0, 0x14],
            &jmp7,
        )?;
        let mut sites = vec![format!("0x{MN103_KEY_SITE1:08x}")];
        if !opts.stage6_key_probe {
            let jmp5_lv = encode_jmp5(
                MN103_LIVE_KEYS_SITE,
                MN103_INPUT_HOOK_ADDR + MN103_INPUT_LIVE_KEYS_OFF as u32,
            );
            verify_and_patch_site(
                prog,
                MN103_ROM1_BASE,
                MN103_LIVE_KEYS_SITE,
                &[0xCD, 0x5E, 0x0B, 0xF0, 0x2C],
                &jmp5_lv,
            )?;
            sites.push(format!("0x{MN103_LIVE_KEYS_SITE:08x}"));
            if let Some((wav_label, wav_bytes)) = opts.eshutter_wav {
                summary.stage6_eshutter_sound =
                    Some(patch_eshutter_wav_bytes(prog, wav_label, wav_bytes)?);
            }
        }
        summary.stage6_input_hook = Some(Stage6Summary {
            stub_addr: format!("0x{MN103_INPUT_HOOK_ADDR:08x}"),
            stub_bytes: s6_stub.len(),
            sites,
        });
    }

    Ok(Some(summary))
}

// --- ARMv7-A `03_armcode` Patcher ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmHookKind {
    TouchHitbox,
    ColdBootPassthrough,
    ColdBootInit,
    IpcRegister0x8013,
    IpcRegister0x8013Poller,
}

impl ArmHookKind {
    pub fn from_name(name: &str) -> Result<Self, String> {
        match name {
            "touch_hitbox" => Ok(Self::TouchHitbox),
            "cold_boot_passthrough" => Ok(Self::ColdBootPassthrough),
            "cold_boot_init" => Ok(Self::ColdBootInit),
            "ipc_register_0x8013" => Ok(Self::IpcRegister0x8013),
            "ipc_register_0x8013_poller" => Ok(Self::IpcRegister0x8013Poller),
            other => Err(format!("Unknown hook name: {other}")),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TouchHitbox => "touch_hitbox",
            Self::ColdBootPassthrough => "cold_boot_passthrough",
            Self::ColdBootInit => "cold_boot_init",
            Self::IpcRegister0x8013 => "ipc_register_0x8013",
            Self::IpcRegister0x8013Poller => "ipc_register_0x8013_poller",
        }
    }

    pub const fn patch_addr(self) -> u32 {
        match self {
            Self::TouchHitbox => ARM_STOCK_TOUCH_HITBOX_ADDR,
            Self::ColdBootPassthrough | Self::ColdBootInit => ARM_STOCK_MAIN_ADDR,
            Self::IpcRegister0x8013 | Self::IpcRegister0x8013Poller => ARM_STOCK_TASK1_TAIL_ADDR,
        }
    }

    pub const fn expected_orig(self) -> [u8; 8] {
        match self {
            Self::TouchHitbox => ARM_STOCK_TOUCH_HITBOX_ORIG,
            Self::ColdBootPassthrough | Self::ColdBootInit => ARM_STOCK_MAIN_ORIG,
            Self::IpcRegister0x8013 | Self::IpcRegister0x8013Poller => ARM_STOCK_TASK1_TAIL_ORIG,
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::TouchHitbox => {
                "Stock FUN_0001371c Thumb-2 touch hitbox -> gm1_hook_touch_hitbox"
            }
            Self::ColdBootPassthrough => {
                "Stage 0 opt-in main() passthrough bridge (0x00005d68 -> 0x0033fe00, zero LUT_ARENA touch)"
            }
            Self::ColdBootInit => {
                "Stage 1 opt-in main() cold-start bridge (0x00005d68 -> gm1_cold_start -> stock 0x5f5e -> 0x5d70)"
            }
            Self::IpcRegister0x8013 => {
                "Opt-in uITRON Task 1 tail bridge (0x00007fb0 -> register_ipc_handler(0x8013, gm1_ipc_native_callback) -> 0xa040)"
            }
            Self::IpcRegister0x8013Poller => {
                "Stage 4a+ uITRON Task 1 tail bridge (0x00007fb0 -> register 0x8013 -> 0xa040 act_tsk(47) -> 20 Hz SDRAM mailbox poller)"
            }
        }
    }
}

pub fn encode_thumb2_abs_jump_to_arm(
    patch_addr: u32,
    target_arm_addr: u32,
) -> Result<Vec<u8>, String> {
    if (patch_addr & 1) != 0 {
        return Err(format!(
            "Thumb-2 jump patch_addr 0x{patch_addr:08x} must be 2-byte aligned"
        ));
    }
    if (target_arm_addr & 3) != 0 {
        return Err(format!(
            "ARM target 0x{target_arm_addr:08x} must be 4-byte aligned"
        ));
    }
    let mut out = Vec::with_capacity(10);
    if (patch_addr & 3) == 2 {
        out.extend_from_slice(&0xBF00u16.to_le_bytes());
    }
    out.extend_from_slice(&0xF8DFu16.to_le_bytes());
    out.extend_from_slice(&0xF000u16.to_le_bytes());
    out.extend_from_slice(&target_arm_addr.to_le_bytes());
    Ok(out)
}

pub fn encode_cold_boot_bridge(call_arm_fn: Option<u32>) -> Result<Vec<u8>, String> {
    let cache_sync: [u32; 13] = [
        0xE92D_4010, // push {r4, lr}
        0xE3A0_082D, // mov  r0, #0x2d0000
        0xE380_0A02, // orr  r0, r0, #0x2000 -> 0x002d2000
        0xE3A0_1834, // mov  r1, #0x340000
        0xEE07_0F3B, // mcr  p15, 0, r0, c7, c11, 1 (DCCMVAU)
        0xE280_0020, // add  r0, r0, #32
        0xE150_0001, // cmp  r0, r1
        0x3AFF_FFFB, // blo  -5
        0xF57F_F04F, // dsb  sy
        0xE3A0_0000, // mov  r0, #0
        0xEE07_0F15, // mcr  p15, 0, r0, c7, c5, 0 (ICIALLU)
        0xF57F_F04F, // dsb  sy
        0xF57F_F06F, // isb  sy
    ];
    let mut words = Vec::with_capacity(23);
    words.extend_from_slice(&cache_sync);
    if let Some(fn_addr) = call_arm_fn {
        if (fn_addr & 3) != 0 {
            return Err(format!(
                "ARM cold-boot target 0x{fn_addr:08x} must be 4-byte aligned"
            ));
        }
        words.extend_from_slice(&[
            0xE59F_C010,
            0xE12F_FF3C,
            0xE59F_C00C,
            0xE12F_FF3C,
            0xE59F_1008,
            0xE59F_F008,
            fn_addr,
            ARM_STOCK_MAIN_CALLEE_THUMB,
            ARM_STOCK_MAIN_LITERAL_R1,
            ARM_STOCK_MAIN_RESUME_THUMB,
        ]);
    } else {
        words.extend_from_slice(&[
            0xE59F_C008,
            0xE12F_FF3C,
            0xE59F_1004,
            0xE59F_F004,
            ARM_STOCK_MAIN_CALLEE_THUMB,
            ARM_STOCK_MAIN_LITERAL_R1,
            ARM_STOCK_MAIN_RESUME_THUMB,
        ]);
    }
    let mut out = Vec::with_capacity(words.len() * 4);
    for w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
    Ok(out)
}

pub fn encode_ipc_register_bridge(
    callback_arm_fn: u32,
    service_id: u32,
    enable_mailbox_loop: bool,
) -> Result<Vec<u8>, String> {
    if (callback_arm_fn & 3) != 0 {
        return Err(format!(
            "ARM IPC callback 0x{callback_arm_fn:08x} must be 4-byte aligned"
        ));
    }
    if !(0x8001..=0x8013).contains(&service_id) {
        return Err(format!(
            "IPC class-2 service_id 0x{service_id:04x} outside 0x8001..=0x8013"
        ));
    }
    let words: Vec<u32> = if !enable_mailbox_loop {
        vec![
            0xE59F_0010,
            0xE59F_1010,
            0xE59F_C010,
            0xE12F_FF3C,
            0xE8BD_4010,
            0xE59F_F008,
            service_id,
            callback_arm_fn,
            ARM_STOCK_IPC_REGISTER_THUMB,
            ARM_STOCK_TASK1_LOOP_THUMB,
        ]
    } else {
        vec![
            0xE59F_0028,
            0xE59F_1028,
            0xE59F_C028,
            0xE12F_FF3C,
            0xE59F_C024,
            0xE12F_FF3C,
            0xE3A0_0000,
            0xE59F_101C,
            0xE59F_C00C,
            0xE12F_FF3C,
            0xE8BD_4010,
            0xE12F_FF1E,
            service_id,
            callback_arm_fn,
            ARM_STOCK_IPC_REGISTER_THUMB,
            ARM_STOCK_TASK1_LOOP_THUMB,
            ARM_DISPATCH_MAGIC,
        ]
    };
    let mut out = Vec::with_capacity(words.len() * 4);
    for w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct ArmHookRecord {
    pub name: String,
    pub patch_addr: String,
    pub orig_hex: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stub_addr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stub_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stub_end: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_arm_fn: Option<String>,
    pub target_arm_addr: String,
    pub trampoline_hex: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BootCopyEndPatch {
    pub offset: String,
    pub orig: String,
    pub patched: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArmPatchSummary {
    pub inject_offset: usize,
    pub cave_max_bytes: usize,
    pub hooks: Vec<ArmHookRecord>,
    pub boot_copy_end_patch: BootCopyEndPatch,
}

fn read_u32_le(buf: &[u8], off: usize) -> Result<u32, String> {
    let s = buf
        .get(off..off + 4)
        .ok_or_else(|| format!("read_u32_le(0x{off:x}) out of bounds"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Injects `gm1-payload.bin` into `03_armcode`, applies requested Thumb-2 -> ARMv7-A hook
/// trampolines, and extends the boot-loader's NOR->RAM copy limit (`0x025c`).
pub fn patch_armcode_firmware(
    armcode: &mut [u8],
    payload: &[u8],
    inject_offset: usize,
    cave_max_bytes: usize,
    hooks: &[ArmHookKind],
) -> Result<ArmPatchSummary, String> {
    if payload.len() < 48 {
        return Err("Payload too short for GM1_DISPATCH table".to_string());
    }
    let magic = read_u32_le(payload, 0)?;
    if magic != ARM_DISPATCH_MAGIC {
        return Err(format!("Invalid GM1_DISPATCH magic: 0x{magic:08x}"));
    }
    if payload.len() > cave_max_bytes {
        return Err(format!(
            "Payload size {} bytes exceeds code cave limit {} bytes",
            payload.len(),
            cave_max_bytes
        ));
    }
    let end = inject_offset + payload.len();
    let cave_slice = armcode
        .get_mut(inject_offset..end)
        .ok_or_else(|| "Injection range exceeds 03_armcode.decoded.bin length".to_string())?;
    if cave_slice.iter().any(|&b| b != 0) {
        return Err(format!(
            "Target code cave 0x{inject_offset:08x}..0x{end:08x} is not zero-filled!"
        ));
    }
    cave_slice.copy_from_slice(payload);

    let word_count = (payload.len() / 4).min(46);
    let read_dispatch_word = |idx: usize| -> Result<u32, String> {
        if idx >= word_count {
            return Err(format!("Payload too short for dispatch word {idx}"));
        }
        read_u32_le(payload, idx * 4)
    };

    let mut used_addrs = Vec::with_capacity(hooks.len());
    let mut records = Vec::with_capacity(hooks.len());
    let mut boot_copy_target_end = end;

    for &hook in hooks {
        let addr = hook.patch_addr();
        if used_addrs.contains(&addr) {
            return Err(format!("Conflicting hooks targeting 0x{addr:08x}"));
        }
        used_addrs.push(addr);

        let expected = hook.expected_orig();
        let addr_usize = addr as usize;
        let actual = armcode
            .get(addr_usize..addr_usize + expected.len())
            .ok_or_else(|| format!("Hook site 0x{addr:08x} out of bounds"))?;
        if actual != expected {
            return Err(format!(
                "Stock prologue mismatch at {} (0x{addr:08x}): expected={} actual={}",
                hook.as_str(),
                hex(&expected),
                hex(actual)
            ));
        }

        let (target_arm, stub_addr_opt, stub_bytes_opt, stub_end_opt, call_arm_opt) = match hook {
            ArmHookKind::TouchHitbox => {
                let target = read_dispatch_word(10)?;
                (target, None, None, None, None)
            }
            ArmHookKind::ColdBootPassthrough | ArmHookKind::ColdBootInit => {
                let call_fn = if hook == ArmHookKind::ColdBootInit {
                    Some(read_dispatch_word(30)?)
                } else {
                    None
                };
                let stub = encode_cold_boot_bridge(call_fn)?;
                let stub_addr = ARM_COLD_BOOT_STUB_ADDR as usize;
                let stub_end = stub_addr + stub.len();
                if stub_addr >= ARM_CODE_CAVE_BASE && ARM_CODE_CAVE_BASE + payload.len() > stub_addr
                {
                    return Err(format!(
                        "Payload end 0x{:08x} overlaps bridge stub 0x{stub_addr:08x}",
                        ARM_CODE_CAVE_BASE + payload.len()
                    ));
                }
                if stub_end > ARM_CODE_CAVE_END {
                    return Err(format!(
                        "Bridge stub end 0x{stub_end:08x} exceeds CODE_CAVE limit 0x00340000"
                    ));
                }
                let dst = armcode
                    .get_mut(stub_addr..stub_end)
                    .ok_or_else(|| "Cold-boot stub out of bounds".to_string())?;
                if dst.iter().any(|&b| b != 0) {
                    return Err(format!(
                        "Bridge stub region 0x{stub_addr:08x}..0x{stub_end:08x} is not zero-filled"
                    ));
                }
                dst.copy_from_slice(&stub);
                boot_copy_target_end = boot_copy_target_end.max(stub_end);
                (
                    ARM_COLD_BOOT_STUB_ADDR,
                    Some(format!("0x{stub_addr:08x}")),
                    Some(stub.len()),
                    Some(stub_end),
                    call_fn.map(|f| format!("0x{f:08x}")),
                )
            }
            ArmHookKind::IpcRegister0x8013 | ArmHookKind::IpcRegister0x8013Poller => {
                let cb_fn = read_dispatch_word(45)?;
                let poller = hook == ArmHookKind::IpcRegister0x8013Poller;
                let stub = encode_ipc_register_bridge(cb_fn, ARM_IPC_SERVICE_ID_STORM1, poller)?;
                let stub_addr = ARM_IPC_REG_STUB_ADDR as usize;
                let stub_end = stub_addr + stub.len();
                if stub_addr >= ARM_CODE_CAVE_BASE && ARM_CODE_CAVE_BASE + payload.len() > stub_addr
                {
                    return Err(format!(
                        "Payload end 0x{:08x} overlaps bridge stub 0x{stub_addr:08x}",
                        ARM_CODE_CAVE_BASE + payload.len()
                    ));
                }
                if stub_end > ARM_CODE_CAVE_END {
                    return Err(format!(
                        "Bridge stub end 0x{stub_end:08x} exceeds CODE_CAVE limit 0x00340000"
                    ));
                }
                let dst = armcode
                    .get_mut(stub_addr..stub_end)
                    .ok_or_else(|| "IPC register stub out of bounds".to_string())?;
                if dst.iter().any(|&b| b != 0) {
                    return Err(format!(
                        "Bridge stub region 0x{stub_addr:08x}..0x{stub_end:08x} is not zero-filled"
                    ));
                }
                dst.copy_from_slice(&stub);
                boot_copy_target_end = boot_copy_target_end.max(stub_end);
                (
                    ARM_IPC_REG_STUB_ADDR,
                    Some(format!("0x{stub_addr:08x}")),
                    Some(stub.len()),
                    Some(stub_end),
                    Some(format!("0x{cb_fn:08x}")),
                )
            }
        };

        let tramp = encode_thumb2_abs_jump_to_arm(addr, target_arm)?;
        if tramp.len() != expected.len() {
            return Err(format!(
                "Trampoline length mismatch for {}: {} != {}",
                hook.as_str(),
                tramp.len(),
                expected.len()
            ));
        }
        armcode[addr_usize..addr_usize + tramp.len()].copy_from_slice(&tramp);
        records.push(ArmHookRecord {
            name: hook.as_str().to_string(),
            patch_addr: format!("0x{addr:08x}"),
            orig_hex: hex(&expected),
            description: hook.description().to_string(),
            stub_addr: stub_addr_opt,
            stub_bytes: stub_bytes_opt,
            stub_end: stub_end_opt,
            call_arm_fn: call_arm_opt,
            target_arm_addr: format!("0x{target_arm:08x}"),
            trampoline_hex: hex(&tramp),
        });
    }

    // Extend stock boot-loader `[0x025c]` NOR->RAM copy limit to cover `CODE_CAVE` + bridge stubs.
    let nor_base = read_u32_le(armcode, ARMCODE_BOOT_NOR_BASE_OFF)?;
    let data_end = read_u32_le(armcode, ARMCODE_BOOT_DATA_END_OFF)?;
    let bss_start = read_u32_le(armcode, ARMCODE_BOOT_BSS_START_OFF)?;
    if nor_base != STOCK_ARMCODE_NOR_BASE
        || data_end != STOCK_ARMCODE_DATA_END
        || bss_start != STOCK_ARMCODE_BSS_START
    {
        return Err(format!(
            "Unexpected 03_armcode boot-loader literal pool: nor=0x{nor_base:08x} data_end=0x{data_end:08x} bss_start=0x{bss_start:08x}"
        ));
    }
    let aligned_end = ((boot_copy_target_end + 3) & !3) as u32;
    if !(0x002D_2000..=STOCK_ARMCODE_BSS_START).contains(&aligned_end) {
        return Err(format!(
            "Boot copy end 0x{aligned_end:08x} outside [0x002d2000, 0x{STOCK_ARMCODE_BSS_START:08x}]"
        ));
    }
    armcode[ARMCODE_BOOT_DATA_END_OFF..ARMCODE_BOOT_DATA_END_OFF + 4]
        .copy_from_slice(&aligned_end.to_le_bytes());

    Ok(ArmPatchSummary {
        inject_offset,
        cave_max_bytes,
        hooks: records,
        boot_copy_end_patch: BootCopyEndPatch {
            offset: format!("0x{ARMCODE_BOOT_DATA_END_OFF:08x}"),
            orig: format!("0x{STOCK_ARMCODE_DATA_END:08x}"),
            patched: format!("0x{aligned_end:08x}"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_patch_synthetic_roundtrip_and_conflict_guards() {
        let mut arm = vec![0u8; 0x0034_0100];
        arm[ARMCODE_BOOT_NOR_BASE_OFF..ARMCODE_BOOT_NOR_BASE_OFF + 4]
            .copy_from_slice(&STOCK_ARMCODE_NOR_BASE.to_le_bytes());
        arm[ARMCODE_BOOT_DATA_END_OFF..ARMCODE_BOOT_DATA_END_OFF + 4]
            .copy_from_slice(&STOCK_ARMCODE_DATA_END.to_le_bytes());
        arm[ARMCODE_BOOT_BSS_START_OFF..ARMCODE_BOOT_BSS_START_OFF + 4]
            .copy_from_slice(&STOCK_ARMCODE_BSS_START.to_le_bytes());
        arm[ARM_STOCK_MAIN_ADDR as usize..ARM_STOCK_MAIN_ADDR as usize + 8]
            .copy_from_slice(&ARM_STOCK_MAIN_ORIG);
        arm[ARM_STOCK_TASK1_TAIL_ADDR as usize..ARM_STOCK_TASK1_TAIL_ADDR as usize + 8]
            .copy_from_slice(&ARM_STOCK_TASK1_TAIL_ORIG);

        let mut words = [0u32; 46];
        words[0] = ARM_DISPATCH_MAGIC;
        words[30] = 0x002D_4000;
        words[45] = 0x002D_5000;
        let mut payload = Vec::with_capacity(46 * 4);
        for w in words {
            payload.extend_from_slice(&w.to_le_bytes());
        }

        // Conflicting hooks on 0x5d68 must fail cleanly.
        let mut conflict_arm = arm.clone();
        assert!(patch_armcode_firmware(
            &mut conflict_arm,
            &payload,
            ARM_CODE_CAVE_BASE,
            ARM_CODE_CAVE_MAX_BYTES,
            &[ArmHookKind::ColdBootPassthrough, ArmHookKind::ColdBootInit],
        )
        .is_err());

        // Stage 6 hook pair (`cold_boot_init` + `ipc_register_0x8013_poller`) succeeds and extends [0x025c] to 0x0033fe84.
        let summary = patch_armcode_firmware(
            &mut arm,
            &payload,
            ARM_CODE_CAVE_BASE,
            ARM_CODE_CAVE_MAX_BYTES,
            &[
                ArmHookKind::ColdBootInit,
                ArmHookKind::IpcRegister0x8013Poller,
            ],
        )
        .expect("arm patch succeeds");
        assert_eq!(summary.hooks.len(), 2);
        assert_eq!(summary.hooks[0].stub_bytes, Some(92));
        assert_eq!(summary.hooks[1].stub_bytes, Some(68));
        assert_eq!(summary.boot_copy_end_patch.patched, "0x0033fe84");
    }

    #[test]
    fn wav_resampler_produces_64b_aligned_32khz_mono_pcm() {
        // Synthesize a minimal 16 kHz stereo 16-bit PCM WAV with a 1 kHz pulse.
        let sr = 16_000u32;
        let ch = 2u16;
        let nf = 400usize;
        let data_bytes = nf * (ch as usize) * 2;
        let mut wav = Vec::with_capacity(44 + data_bytes);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&ch.to_le_bytes());
        wav.extend_from_slice(&sr.to_le_bytes());
        wav.extend_from_slice(&(sr * (ch as u32) * 2).to_le_bytes());
        wav.extend_from_slice(&(ch * 2).to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());
        for i in 0..nf {
            let s: i16 = if (i / 8) % 2 == 0 { 12_000 } else { -12_000 };
            wav.extend_from_slice(&s.to_le_bytes());
            wav.extend_from_slice(&s.to_le_bytes());
        }
        let pcm = resample_wav_bytes_to_gm1_pcm(&wav, 32_000, 6_656).expect("resample ok");
        assert_eq!(pcm.len() % 64, 0);
        assert!(pcm.len() >= 1_536 && pcm.len() <= 6_656);
    }
}
