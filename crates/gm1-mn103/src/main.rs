//! Rust CLI for GM-STORM1 dual-CPU firmware emitters and binary patchers (`gm1-mn103`).
//!
//! - `gm1-mn103` (no arguments): prints the JSON manifest (`sdram` + hex hook `blobs`).
//! - `gm1-mn103 patch-mn103 ...`: patches `00_program` + `02_program2` in pure Rust and prints JSON.
//! - `gm1-mn103 patch-arm ...`: patches `03_armcode` + `gm1-payload.bin` in pure Rust and prints JSON.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use gm1_hal::ipc_layout;
use gm1_mn103::patch::{
    patch_armcode_firmware, patch_mn103_firmware, ArmHookKind, Mn103PatchOptions,
    ARM_CODE_CAVE_BASE, ARM_CODE_CAVE_MAX_BYTES,
};
use gm1_mn103::*;

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn print_manifest() {
    let isp = encode_isp_lut_bridge(MN103_BRIDGE_ADDR);
    let sd = encode_sd_config_loader(MN103_SD_LOADER_ADDR);
    let osd = encode_osd_hook(MN103_OSD_HOOK_ADDR);
    let still = encode_still_hook(MN103_STILL_HOOK_ADDR);
    let input = encode_input_hook(MN103_INPUT_HOOK_ADDR, false);
    let input_probe = encode_input_hook(MN103_INPUT_HOOK_ADDR, true);

    println!("{{");
    println!("  \"sdram\": {{");
    println!(
        "    \"isp_lut_bank\": {},",
        ipc_layout::ISP_LUT_BANK_MN103_BASE
    );
    println!(
        "    \"isp_lut_stride\": {},",
        ipc_layout::ISP_LUT_BANK_STRIDE
    );
    println!(
        "    \"cfg_staging\": {},",
        ipc_layout::CFG_STAGING_MN103_BASE
    );
    println!("    \"ipc_pkt\": {},", ipc_layout::IPC_PKT_MN103_BASE);
    println!("    \"osd_desc\": {},", ipc_layout::OSD_DESC_MN103_BASE);
    println!("    \"input_mbox\": {},", ipc_layout::INPUT_MBOX_MN103_BASE);
    println!(
        "    \"hud_focus\": {},",
        ipc_layout::INPUT_HUD_FOCUS_MN103_ADDR
    );
    println!(
        "    \"we_hid_layer1\": {},",
        ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR
    );
    println!("    \"still_desc\": {},", ipc_layout::STILL_DESC_MN103_BASE);
    println!(
        "    \"ipc_mailbox\": {},",
        ipc_layout::IPC_MAILBOX_MN103_BASE
    );
    println!(
        "    \"active_bank\": {},",
        ipc_layout::ACTIVE_BANK_MN103_ADDR
    );
    println!(
        "    \"sdram_cmd_mbox\": {},",
        ipc_layout::SDRAM_CMD_MBOX_MN103_ADDR
    );
    println!("    \"still_wait_outer\": {},", STILL_WAIT_OUTER);
    println!("    \"still_wait_backoff\": {}", STILL_WAIT_BACKOFF);
    println!("  }},");
    println!("  \"blobs\": {{");
    println!("    \"isp_lut_bridge\": \"{}\",", hex(&isp));
    println!("    \"sd_config_loader\": \"{}\",", hex(&sd));
    println!("    \"osd_hook\": \"{}\",", hex(&osd));
    println!("    \"still_hook\": \"{}\",", hex(&still));
    println!("    \"input_hook\": \"{}\",", hex(&input));
    println!("    \"input_hook_keyprobe\": \"{}\"", hex(&input_probe));
    println!("  }}");
    println!("}}");
}

fn run_patch_mn103(args: &[String]) -> Result<(), String> {
    let mut prog_in: Option<PathBuf> = None;
    let mut prog2_in: Option<PathBuf> = None;
    let mut prog_out: Option<PathBuf> = None;
    let mut prog2_out: Option<PathBuf> = None;
    let mut wav_path: Option<PathBuf> = None;
    let mut wav_label: Option<String> = None;
    let mut isp_lut_bridge = false;
    let mut stage4a_sd_loader = false;
    let mut stage4b_osd_hook = false;
    let mut stage5_still_hook = false;
    let mut stage6_input_hook = false;
    let mut stage6_key_probe = false;
    let mut verify_unsigned_policy_byte = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--program" => {
                i += 1;
                prog_in = Some(PathBuf::from(args.get(i).ok_or("missing --program value")?));
            }
            "--program2" => {
                i += 1;
                prog2_in = Some(PathBuf::from(
                    args.get(i).ok_or("missing --program2 value")?,
                ));
            }
            "--out-program" => {
                i += 1;
                prog_out = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-program value")?,
                ));
            }
            "--out-program2" => {
                i += 1;
                prog2_out = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-program2 value")?,
                ));
            }
            "--eshutter-wav" => {
                i += 1;
                wav_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing --eshutter-wav value")?,
                ));
            }
            "--eshutter-label" => {
                i += 1;
                wav_label = Some(args.get(i).ok_or("missing --eshutter-label value")?.clone());
            }
            "--isp-bridge" => isp_lut_bridge = true,
            "--sd-loader" => stage4a_sd_loader = true,
            "--osd-hook" => stage4b_osd_hook = true,
            "--still-hook" => stage5_still_hook = true,
            "--input-hook" => stage6_input_hook = true,
            "--key-probe" => stage6_key_probe = true,
            "--require-unsigned-policy" => verify_unsigned_policy_byte = true,
            other => return Err(format!("unknown patch-mn103 flag: {other}")),
        }
        i += 1;
    }

    let p1 = prog_in.ok_or("missing --program")?;
    let p2 = prog2_in.ok_or("missing --program2")?;
    let o1 = prog_out.ok_or("missing --out-program")?;
    let o2 = prog2_out.ok_or("missing --out-program2")?;

    let mut prog = fs::read(&p1).map_err(|e| format!("read {}: {e}", p1.display()))?;
    let mut prog2 = fs::read(&p2).map_err(|e| format!("read {}: {e}", p2.display()))?;
    let wav_data = match &wav_path {
        Some(wp) => Some(fs::read(wp).map_err(|e| format!("read {}: {e}", wp.display()))?),
        None => None,
    };
    let label_str = wav_label.or_else(|| wav_path.as_ref().map(|p| p.display().to_string()));
    let opts = Mn103PatchOptions {
        isp_lut_bridge,
        stage4a_sd_loader,
        stage4b_osd_hook,
        stage5_still_hook,
        stage6_input_hook,
        stage6_key_probe,
        eshutter_wav: match (label_str.as_deref(), wav_data.as_deref()) {
            (Some(l), Some(b)) => Some((l, b)),
            _ => None,
        },
        verify_erased_envelopes: true,
        verify_unsigned_policy_byte,
    };
    let summary = patch_mn103_firmware(&mut prog, &mut prog2, &opts)?;
    fs::write(&o1, &prog).map_err(|e| format!("write {}: {e}", o1.display()))?;
    fs::write(&o2, &prog2).map_err(|e| format!("write {}: {e}", o2.display()))?;
    println!(
        "{}",
        serde_json::to_string(&summary).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn run_patch_arm(args: &[String]) -> Result<(), String> {
    let mut arm_in: Option<PathBuf> = None;
    let mut payload_in: Option<PathBuf> = None;
    let mut arm_out: Option<PathBuf> = None;
    let mut inject_offset = ARM_CODE_CAVE_BASE;
    let mut cave_max = ARM_CODE_CAVE_MAX_BYTES;
    let mut hooks: Vec<ArmHookKind> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--armcode" => {
                i += 1;
                arm_in = Some(PathBuf::from(args.get(i).ok_or("missing --armcode value")?));
            }
            "--payload" => {
                i += 1;
                payload_in = Some(PathBuf::from(args.get(i).ok_or("missing --payload value")?));
            }
            "--out-armcode" => {
                i += 1;
                arm_out = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-armcode value")?,
                ));
            }
            "--inject-offset" => {
                i += 1;
                let s = args.get(i).ok_or("missing --inject-offset value")?;
                inject_offset = if let Some(h) = s.strip_prefix("0x") {
                    usize::from_str_radix(h, 16).map_err(|e| e.to_string())?
                } else {
                    s.parse::<usize>().map_err(|e| e.to_string())?
                };
            }
            "--cave-max" => {
                i += 1;
                let s = args.get(i).ok_or("missing --cave-max value")?;
                cave_max = s.parse::<usize>().map_err(|e| e.to_string())?;
            }
            "--hooks" => {
                i += 1;
                let s = args.get(i).ok_or("missing --hooks value")?;
                for name in s.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    hooks.push(ArmHookKind::from_name(name)?);
                }
            }
            other => return Err(format!("unknown patch-arm flag: {other}")),
        }
        i += 1;
    }

    let ai = arm_in.ok_or("missing --armcode")?;
    let pi = payload_in.ok_or("missing --payload")?;
    let ao = arm_out.ok_or("missing --out-armcode")?;
    let mut armcode = fs::read(&ai).map_err(|e| format!("read {}: {e}", ai.display()))?;
    let payload = fs::read(&pi).map_err(|e| format!("read {}: {e}", pi.display()))?;
    let summary = patch_armcode_firmware(&mut armcode, &payload, inject_offset, cave_max, &hooks)?;
    fs::write(&ao, &armcode).map_err(|e| format!("write {}: {e}", ao.display()))?;
    println!(
        "{}",
        serde_json::to_string(&summary).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        None => {
            print_manifest();
            Ok(())
        }
        Some("patch-mn103") => run_patch_mn103(&args[1..]),
        Some("patch-arm") => run_patch_arm(&args[1..]),
        Some(other) => Err(format!("unknown subcommand: {other}")),
    };
    if let Err(err) = res {
        eprintln!("gm1-mn103 error: {err}");
        process::exit(1);
    }
}
