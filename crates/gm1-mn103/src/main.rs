//! JSON CLI outputting all AM33-2 MN103 hook blobs & shared SDRAM addresses for `tools/patcher`.

use gm1_hal::ipc_layout;
use gm1_mn103::*;

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn main() {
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
        "    \"sdram_cmd_mbox\": {}",
        ipc_layout::SDRAM_CMD_MBOX_MN103_ADDR
    );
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
