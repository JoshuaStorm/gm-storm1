//! Host AM33-2 (Panasonic MN103) hook emitters for DMC-GM1 firmware.
//!
//! Every shared SDRAM address (`0xB31F_*`) is derived directly from `gm1_hal::ipc_layout` so
//! ARMv7-A Rust (`gm1-firmware`) and MN103 AM33-2 hooks can never drift out of sync.

pub mod asm;
pub mod patch;

pub use asm::{encode_call_rel32, encode_jmp5, encode_jmp7_nop2, Am33Emitter};
use gm1_hal::ipc_layout;

// Verified DMC-GM1 v1.1 MN103 ROM/RAM addresses (`00_program` & `02_program2`).
pub const MN103_BRIDGE_ADDR: u32 = 0x4083_0000;
pub const MN103_BRIDGE_ENVELOPE: usize = 0x1000;
pub const MN103_CONSTRUCTOR_TAIL_SITE: u32 = 0x7BD9_BEAB;
pub const MN103_CONSTRUCTOR_TAIL_RETURN: u32 = 0x7BD9_BEB2;
pub const MN103_NATIVE_CONSTRUCTOR_TAIL: u32 = 0x7BDA_5482;
pub const MN103_NATIVE_BANKED_COPY: u32 = 0x7BD9_A58A;
pub const MN103_IPC_SEND: u32 = 0x7BC1_5CD5;
pub const IPC_CLASS2_MASK_ADDR: u32 = 0x93F0_100C;
pub const IPC_SERVICE_0X8013_BIT: u32 = 1 << 19;

pub const MN103_SD_LOADER_ADDR: u32 = 0x4083_0400;
pub const MN103_SD_LOADER_MAX: usize = 0x0400;
pub const MN103_TASK9_RECEIVE_SITE: u32 = 0x4024_58D0;
pub const MN103_TASK9_RECEIVE_RETURN: u32 = 0x4024_58D7;
pub const MN103_NATIVE_TASK9_RECEIVE: u32 = 0x7BC8_733F;
pub const MN103_NATIVE_FILE_OPEN: u32 = 0x4024_6E3A;
pub const MN103_NATIVE_FILE_CLOSE: u32 = 0x4024_6EAC;
pub const MN103_NATIVE_FILE_READ: u32 = 0x4024_6EC8;
pub const MN103_NATIVE_FILE_SIZE: u32 = 0x4024_6F28;
pub const MN103_NATIVE_FS_WRITE: u32 = 0x7BDB_0618;

pub const MN103_OSD_HOOK_ADDR: u32 = 0x4083_0800;
pub const MN103_OSD_ENTRY2_OFF: usize = 0x40;
pub const MN103_OSD_FLIP1_OFF: usize = 0xB0;
pub const MN103_OSD_FLIP2_OFF: usize = 0xF0;
pub const MN103_OSD_DRAW_OFF: usize = 0x180;
pub const MN103_OSD_SWAP_OFF: usize = 0x1C0;
pub const MN103_OSD_CLUT_HIDE_OFF: usize = 0x360;
pub const MN103_OSD_HOOK_MAX: usize = 0x0400;
pub const MN103_AVIO_SET_GFX_SOURCE: u32 = 0x7BCE_16A7;
pub const MN103_OSD_CALLER1_SITE: u32 = 0x7BD2_63D8;
pub const MN103_OSD_CALLER1_RETURN: u32 = 0x7BD2_63DF;
pub const MN103_OSD_CALLER2_SITE: u32 = 0x7BD2_6882;
pub const MN103_OSD_CALLER2_RETURN: u32 = 0x7BD2_6889;
pub const MN103_AVIO_CHANGE_GFX_ADDR: u32 = 0x7BCE_19C2;
pub const MN103_OSD_FLIP1_SITE: u32 = 0x7BD2_6E9F;
pub const MN103_OSD_FLIP1_RETURN: u32 = 0x7BD2_6EA6;
pub const MN103_OSD_FLIP2_SITE: u32 = 0x7BD2_6F21;
pub const MN103_OSD_FLIP2_RETURN: u32 = 0x7BD2_6F28;
pub const MN103_OSD_DRAW_TARGET: u32 = 0x7BD2_6058;
pub const MN103_OSD_DRAW_SITE: u32 = 0x7BD2_5F9A;
pub const MN103_OSD_DRAW_RETURN: u32 = 0x7BD2_5F9F;
pub const MN103_OSD_SWAP_TARGET: u32 = 0x7BD2_6E17;
pub const MN103_OSD_SWAP_SITE: u32 = 0x7BD2_5FB3;
pub const MN103_OSD_SWAP_RETURN: u32 = 0x7BD2_5FB8;
pub const MN103_OSD_SWAP_SKIP_RETURN: u32 = 0x7BD2_600E;
pub const MN103_OSD_SET_CLUT_HIDE_TARGET: u32 = 0x7BD2_50DC;
pub const MN103_OSD_CLUT_HIDE_SITE: u32 = 0x7BD5_C17C;
pub const MN103_OSD_CLUT_HIDE_RETURN: u32 = 0x7BD5_C183;
pub const MN103_OSD_PLAYBACK_FLAG: u32 = 0x7092_EBD4;
/// Official `OSD_SetClutOverlayHide(hide, disp_id)` (`0x7bd250dc`) flags consumed at `0x7bd26029 ->
/// 0x7bd26a01 -> 0x7bce098f`: `disp_id=0` (`0x7092_EC0C`) hides LCD CLUT Planes 2 (`0x9C01_6E42`,
/// 640×480 Live Histogram) & 3 (`0x9C01_6E82`) while leaving LCD Plane 6 (`0x9C01_6D96`, our 720×480
/// 32-bit RGBA UI + Stock Menu plane) 100% opaque; `disp_id=1` (`0x7092_EC10`) mirrors HDMI.
pub const MN103_OSD_LAYER0_HIDE_FLAG: u32 = 0x7092_EC0C;
pub const MN103_OSD_LAYER1_HIDE_FLAG: u32 = 0x7092_EC10;
/// Stock Menu CLUT-overlay hide byte (`0x7bd5c415`: `1` while Stock Menu owns `0x7092_EC0C = 1`).
pub const MN103_STOCK_MENU_HIDE_BYTE: u32 = 0x7093_0224;

pub const MN103_STILL_HOOK_ADDR: u32 = 0x4083_0C00;
pub const MN103_STILL_ENTRY_B_OFF: usize = 0x30;
pub const MN103_STILL_ENTRY_C_OFF: usize = 0x60;
pub const MN103_STILL_HOOK_MAX: usize = 0x0100;
pub const MN103_TASK27_SEND_MSG: u32 = 0x7BD3_0807;
pub const MN103_MEMPROT_LOCK: u32 = 0x4028_C5C2;
pub const MN103_MEMPROT_UNLOCK: u32 = 0x4028_C5D0;
pub const MN103_STILL_JPEG40_CALL_SITE: u32 = 0x7BD2_E505;
pub const MN103_STILL_JPEG40_CALL_RETURN: u32 = 0x7BD2_E50A;
pub const MN103_STILL_RESIZE52_CALL_SITE: u32 = 0x7BD3_D6F3;
pub const MN103_STILL_RESIZE52_CALL_RETURN: u32 = 0x7BD3_D6FA;
pub const MN103_NATIVE_JPEG_UNPACK_4SLOT: u32 = 0x7BD2_EEE0;
pub const MN103_STILL_JPEG_CALL_SITE: u32 = 0x7BD2_EAEB;
pub const MN103_STILL_JPEG_CALL_RETURN: u32 = 0x7BD2_EAF0;
pub const MN103_NATIVE_JPEG_UNPACK_21090: u32 = 0x7BD2_EC15;
pub const MN103_STILL_21090_CALL_SITE: u32 = 0x7BD2_E9EF;
pub const MN103_STILL_21090_CALL_RETURN: u32 = 0x7BD2_E9F4;
pub const MN103_NATIVE_JPEG_UNPACK_1SLOT: u32 = 0x7BD2_F055;
pub const MN103_STILL_1SLOT_CALL_SITE: u32 = 0x7BD2_EBB7;
pub const MN103_STILL_1SLOT_CALL_RETURN: u32 = 0x7BD2_EBBC;
/// Stage 5 bounded post-IPI watchdog: `30,000` outer polls × `30,000` pure-register backoff
/// iterations (`~5.625 s` fail-safe ceiling per pass on 240 MHz AM33-2, `~188 µs` `"STR1"` poll
/// latency; ARM's hardware GIC IPI calls `iwup_tsk(1)` -> Task 1 `grade_still_nv16`, exiting
/// immediately once `"STR1"` is published). Both immediates MUST remain strictly `< 0x8000`
/// because AM33-2 `mov imm16, Dn` (`0x2C`/`0x2D`) sign-extends 16-bit immediates to 32 bits.
pub const STILL_WAIT_OUTER: u16 = 30_000;
pub const STILL_WAIT_BACKOFF: u16 = 30_000;
const _: () = {
    assert!(STILL_WAIT_OUTER > 0 && STILL_WAIT_OUTER < 0x8000);
    assert!(STILL_WAIT_BACKOFF > 0 && STILL_WAIT_BACKOFF < 0x8000);
};
pub const MN103_HW_CONST_PREVIEW_ADDR: u32 = 0x7010_156C;
pub const MN103_HW_CONST_PREVIEW_APPLY: u32 = 0x700F_C960;

pub const MN103_INPUT_HOOK_ADDR: u32 = 0x4083_0D00;
pub const MN103_INPUT_ENTRY2_OFF: usize = 0x40;
pub const MN103_INPUT_LIVE_KEYS_OFF: usize = 0x80;
pub const MN103_INPUT_HOOK_MAX: usize = 0x0400;
pub const MN103_KEY_DISPATCH_TARGET: u32 = 0x400F_A5CB;
pub const MN103_KEY_SITE1: u32 = 0x4014_E707;
pub const MN103_KEY_SITE1_RETURN: u32 = 0x4014_E70E;
pub const MN103_KEY_SITE2_RETURN: u32 = 0x4014_E721;
pub const MN103_LIVE_KEYS_SITE: u32 = 0x4021_2957;
pub const MN103_LIVE_KEYS_RETURN: u32 = 0x4021_295C;
pub const MN103_LIVE_KEYS_TARGET: u32 = 0x4021_34B5;
pub const MN103_MENU_KEYS_TARGET: u32 = 0x4021_566C;
pub const MN103_HW_DIAL_DISPATCH: u32 = 0x4022_FF95;
pub const MN103_HW_ISO_NEXT: u32 = 0x4014_D972;
pub const MN103_HW_ISO_PREV: u32 = 0x4014_D9B4;
pub const MN103_HW_ISO_COMMIT: u32 = 0x4020_E36E;
pub const MN103_HW_ISO_TABLE: u32 = 0x708F_3A68;
pub const MN103_HW_ISO_IDX: u32 = 0x7010_2B1C;
pub const MN103_HW_AE_FLUSH: u32 = 0x4020_AC23;
pub const MN103_HW_UI_NOTIFY: u32 = 0x4022_62DC;
pub const MN103_HW_MODE_ADDR: u32 = 0x7010_1224;
pub const MN103_HW_SUBMODE_ADDR: u32 = 0x7010_1225;

const KEY_DISP_RETURN: u8 = 0x0A;
const KEY_QMENU_PHYS: u8 = 0x25;
const KEY_DISP_HUD: u8 = 0x09;
const KEY_PLAY: u8 = 0x08;
const HUD_YIELD_EDGE_MASK: u8 = 0x10;
const HUD_YIELD_KEY_MIN: u8 = 0x07;
const HUD_YIELD_KEY_MAX: u8 = 0x08;

/// Emit the leaf MN103 -> shared SDRAM HUD telemetry mirror (clobbers only `d0` and `a1`).
fn emit_mirror_hud_telemetry(e: &mut Am33Emitter) {
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::OSD_DESC_MN103_BASE + 36);
    e.emit_with_u32(b"\xfc\xac", 0x700F_C710); // live TV
    e.emit(b"\xf8\x71\x04");
    e.emit_with_u32(b"\xfc\xac", 0x700F_C70E); // live AV
    e.emit(b"\xf8\x71\x06");
    e.emit_with_u32(b"\xfc\xac", 0x700F_C724); // live direct ISO
    e.emit(b"\xf8\x71\x08");
    e.emit_with_u32(b"\xfc\xac", 0x700F_C718); // M-mode signed 1/3-stop meter
    e.emit(b"\xf8\x71\x0a");
    e.emit_with_u32(b"\xfc\xac", 0x7026_4F00); // lens AV
    e.emit(b"\xf8\x11\x0c");
    e.emit_with_u32(b"\xfc\xa8", 0x7010_2AFA); // EV 0..30
    e.emit(b"\x28\x01\xf8\x51\x10"); // add 1, d0; movbu d0, (16, a1)
    e.emit_with_u32(b"\xfc\xa8", MN103_HW_ISO_IDX);
    e.emit(b"\xf8\x51\x11");
    e.emit_with_u32(b"\xfc\xa8", MN103_HW_MODE_ADDR);
    e.emit(b"\xf8\x51\x12");
    e.emit_with_u32(b"\xfc\xa8", 0x7092_DAC8); // level ready
    e.emit(b"\xf8\x51\x13");
    e.emit_with_u32(b"\xfc\xac", 0x7010_2CE2); // manual TV
    e.emit(b"\xf8\x71\x14");
    e.emit_with_u32(b"\xfc\xac", 0x7010_2CE0); // manual AV
    e.emit(b"\xf8\x71\x16");
    e.emit_with_u32(b"\xfc\xa4", 0x7092_DAA0); // roll_i16 | (pitch_i16 << 16)
    e.emit(b"\xf8\x11\x18");
}

/// Encode the live `9×9×9` hardware ISP LUT bridge (`0x4083_0000`, hooked from `0x7BD9_BEAB`).
/// Selects the bank from ARM's `ACTIVE_BANK_MN103_ADDR` (`0..=5`, `>= 6` = Stock bypass),
/// completely decoupled from Panasonic's stock Photo Style (`0x7010_1252`).
pub fn encode_isp_lut_bridge(base_addr: u32) -> Vec<u8> {
    let mut e = Am33Emitter::new(base_addr, MN103_BRIDGE_ENVELOPE);
    // 1. Hardware-verified constructor-tail prologue
    e.emit(b"\xf8\xfe\xe8\xcf\xf8\xf2\xe7\x4e\x34\x43\x38\x5b\x34\xf2\xff\xce\xf8\xcf\xf8");
    e.call_rel32(MN103_NATIVE_CONSTRUCTOR_TAIL, 0xF0, 36);
    e.emit(b"\xf2\xe7\xcf\x08\x4e\x54");

    // 2. Validate normal context (0x8050 == 0), 64 B ctx, STR1 ready, and 5,856 B ISP parent
    e.emit(b"\x30\x50\x80\xa0\x00");
    e.skip_bra16(0xC8, "tail_return");
    e.emit(b"\x5d\x58\x94\xf1\xd0");
    e.emit_with_u32(b"\xfc\xc8", 0x7000_0000);
    e.skip_bra16(0xC6, "tail_return");
    e.emit_with_u32(b"\xfc\xc8", 0x70FF_FFC0);
    e.skip_bra16(0xC7, "tail_return");

    e.emit_with_u32(b"\xfc\xa4", ipc_layout::IPC_MAILBOX_MN103_BASE + 4);
    e.emit_with_u32(b"\xfc\xc8", ipc_layout::MAGIC_STR1);
    e.skip_bra16(0xC8, "tail_return");
    e.emit_with_u32(b"\xfc\xa4", ipc_layout::IPC_MAILBOX_MN103_BASE);
    e.emit(b"\xa0\x00");
    e.skip_bra16(0xC8, "tail_return");

    e.emit(b"\x5d\x58\xf8\x25\x24\x94\x92\xf1\xd0\xf8\xe0\x03");
    e.skip_bra16(0xC8, "tail_return");
    e.emit(b"\xf1\xd0");
    e.emit_with_u32(b"\xfc\xc8", 0x7000_0000);
    e.skip_bra16(0xC6, "tail_return");
    e.emit_with_u32(b"\xfc\xc8", 0x70FF_E920);
    e.skip_bra16(0xC7, "tail_return");
    e.emit(b"\xfa\x00\x88\x0a\xa0\x01");
    e.skip_bra16(0xC7, "tail_return");
    e.emit(b"\xfa\x04\xa4\x0a\xa1");
    e.skip_bra16(0xC8, "tail_return");
    e.emit(b"\xfa\x60\x8c\x0a\xfa\xc8\x80\x00");
    e.br8(0xC8, "parent_valid");
    e.emit(b"\xfa\xc8\x83\x00");
    e.skip_bra16(0xC8, "tail_return");

    e.label("parent_valid");
    // 3. Mirror live AE telemetry (8-bit movbu on EV byte 16 so iso_idx/mode/level_ready are preserved)
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::OSD_DESC_MN103_BASE + 36);
    e.emit_with_u32(b"\xfc\xac", 0x700F_C710);
    e.emit(b"\xf8\x71\x04");
    e.emit_with_u32(b"\xfc\xac", 0x700F_C70E);
    e.emit(b"\xf8\x71\x06");
    e.emit_with_u32(b"\xfc\xac", 0x700F_C724);
    e.emit(b"\xf8\x71\x08");
    e.emit_with_u32(b"\xfc\xac", 0x700F_C718);
    e.emit(b"\xf8\x71\x0a");
    e.emit_with_u32(b"\xfc\xac", 0x7026_4F00);
    e.emit(b"\xf8\x11\x0c");
    e.emit_with_u32(b"\xfc\xa8", 0x7010_2AFA);
    e.emit(b"\x28\x01\xf8\x51\x10");
    e.emit_with_u32(b"\xfc\xa8", 0x7010_1252);
    e.emit(b"\x61");

    // 4. Select ISP LUT bank directly from ARM's active GM-STORM1 slot (`0xB31F_F01C`: 0..=5; >=6 = Stock bypass)
    e.emit_with_u32(b"\xfc\xa4", ipc_layout::ACTIVE_BANK_MN103_ADDR);
    const BANK_LABELS: [&str; 6] = ["b1", "b2", "b3", "b4", "b5", "b6"];
    for (bank_idx, &next_lbl) in BANK_LABELS.iter().enumerate() {
        e.emit(&[0xA0, bank_idx as u8]);
        e.br8(0xC9, next_lbl);
        let table_addr = ipc_layout::ISP_LUT_BANK_MN103_BASE
            + (bank_idx as u32) * ipc_layout::ISP_LUT_BANK_STRIDE;
        e.emit_with_u32(b"\xfc\xdd", table_addr);
        e.bra16("do_apply");
        e.label(next_lbl);
    }
    e.bra16("tail_return");

    e.label("do_apply");
    e.emit(b"\x98\xfa\xd0\xb0\x0a");
    e.call_rel32(MN103_NATIVE_BANKED_COPY, 0xF0, 124);
    e.emit(
        b"\x80\x07\xfa\x52\xa8\x0a\xfa\x12\xac\x0a\x00\xfa\x72\xaa\x0a\x2c\x83\x00\xfa\x72\x8c\x0a",
    );

    e.label("tail_return");
    e.emit(b"\x5b\x54\xf2\xff\xce\x08\xf8\xfe\x20\xce\xf0\xf8\xfe\x18");
    e.jmp_rel32(MN103_CONSTRUCTOR_TAIL_RETURN);
    e.finish("encode_isp_lut_bridge")
}

/// Encode Task 9 Receive `A:\STORM1.CFG` SD loader (`0x4083_0400`, hooked from `0x4024_58D0`).
pub fn encode_sd_config_loader(base_addr: u32) -> Vec<u8> {
    let mut e = Am33Emitter::new(base_addr, MN103_SD_LOADER_MAX);
    e.call_rel32(MN103_NATIVE_TASK9_RECEIVE, 0xA0, 16);
    e.emit(b"\xcf\xf8");
    e.emit_with_u32(b"\xfc\xa4", ipc_layout::SD_LOADED_MN103_ADDR);
    e.emit(b"\xa0\x00");
    e.br8(0xC9, "rx_done");
    e.emit_with_u32(b"\xfc\xa8", 0x7010_1252);
    e.emit(b"\x28\x01");
    e.emit_with_u32(b"\xfc\xa5", ipc_layout::IPC_SENT_MN103_ADDR);
    e.emit(b"\xa1");
    e.br8(0xC8, "rx_done");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::IPC_SENT_MN103_ADDR);
    e.emit(b"\x60\xa5\x00");
    e.br8(0xC8, "rx_done");
    e.call_local("load_cfg_helper", 0xF0, 20);
    e.label("rx_done");
    e.emit(b"\xce\xf8");
    e.jmp_rel32(MN103_TASK9_RECEIVE_RETURN);

    e.label("load_cfg_helper");
    e.emit(b"\xfa\xfe");
    e.emit_i16(-160);
    e.emit_with_u32(b"\xfc\xa4", IPC_CLASS2_MASK_ADDR);
    e.emit_with_u32(b"\xfc\xe0", IPC_SERVICE_0X8013_BIT);
    e.skip_bra16(0xC9, "done");

    let emit_ckpt = |e: &mut Am33Emitter, val: u8| {
        e.emit_with_u32(b"\xfc\xdc", ipc_layout::SD_CKPT_MN103_ADDR);
        e.emit(&[0x80, val, 0x60]);
    };
    emit_ckpt(&mut e, 1);

    e.mov_abs32(b"\xfc\xdc", "str_cfg_path");
    e.mov_abs32(b"\xfc\xdd", "str_rb");
    e.call_rel32(MN103_NATIVE_FILE_OPEN, 0xC0, 32);
    e.emit(b"\xf1\xd3\xaf\x00");
    e.skip_bra16(0xC9, "done");
    emit_ckpt(&mut e, 2);

    e.emit(b"\xf1\xec");
    e.call_rel32(MN103_NATIVE_FILE_SIZE, 0x00, 8);
    e.emit(b"\xfa\xc8");
    e.emit_u16(ipc_layout::CFG_STAGING_BYTES as u16);
    e.skip_bra16(0xC8, "close_only");
    emit_ckpt(&mut e, 3);

    e.emit_with_u32(b"\xfc\xde", ipc_layout::CFG_STAGING_MN103_BASE);
    e.emit(b"\x8a\x08");
    e.label("chunk_loop");
    e.emit(b"\x3c\x20\x40\xf1\xed\x80\x40");
    e.call_rel32(MN103_NATIVE_FILE_READ, 0x20, 20);
    e.emit(b"\xa0\x40");
    e.skip_bra16(0xC8, "close_only");
    e.emit(b"\x3c\x20\x40\x99\x85\x10");
    e.label("copy_loop");
    e.emit(b"\x70\x61\x50\x51\x29\xff");
    e.br8(0xC9, "copy_loop");
    e.emit(b"\x96\x2a\xff");
    e.br8(0xC9, "chunk_loop");

    e.emit(b"\xf1\xec");
    e.call_rel32(MN103_NATIVE_FILE_CLOSE, 0x80, 8);
    emit_ckpt(&mut e, 4);

    e.emit(b"\x3c\xfa\xd0");
    e.emit_i16(128);
    e.emit(&[
        0x80,
        ipc_layout::IPC_CMD_RELOAD_STAGE3B_CONFIG as u8,
        0x60,
        0x50,
    ]);
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::CFG_STAGING_MN103_BASE);
    e.emit(b"\x60\x50");
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::IPC_MAILBOX_MN103_BASE);
    e.emit(b"\x60");

    e.emit_with_u32(b"\xfc\xcc", ipc_layout::IPC_SERVICE_STORM1);
    e.emit(b"\x3c\xfa\xd0");
    e.emit_i16(128);
    e.emit(b"\x85\x0c\x95\x00");
    e.call_rel32(MN103_IPC_SEND, 0xF0, 24);
    e.emit(b"\xa0\x00");
    e.skip_bra16(0xC2, "done");
    emit_ckpt(&mut e, 5);
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::SD_LOADED_MN103_ADDR);
    e.emit(b"\x80\x01\x60");
    e.bra16("done");

    e.label("close_only");
    e.emit(b"\xf1\xec");
    e.call_rel32(MN103_NATIVE_FILE_CLOSE, 0x80, 8);

    e.label("done");
    e.emit(b"\xfa\xfe");
    e.emit_i16(160);
    e.emit(b"\xdf\xf0\x14");

    e.align4_zero();
    e.label("str_cfg_path");
    e.emit(b"A:\\STORM1.CFG\0");
    e.align4_zero();
    e.label("str_rb");
    e.emit(b"rb\0");
    e.finish("encode_sd_config_loader")
}

/// Encode AVIO OSD display/flip/draw/swap hook + SD config writer (`0x4083_0800`).
pub fn encode_osd_hook(base_addr: u32) -> Vec<u8> {
    let mut e = Am33Emitter::new(base_addr, MN103_OSD_HOOK_MAX);
    let emit_entry = |e: &mut Am33Emitter, skip_lbl: &'static str, ret_addr: u32| {
        e.emit(b"\xcf\xf8");
        e.call_local("osd_notify_helper", 0, 0);
        e.emit(b"\xa0\x00");
        e.br8(0xC9, skip_lbl);
        e.emit(b"\xce\xf8");
        e.call_rel32(MN103_AVIO_SET_GFX_SOURCE, 0xF0, 0x98);
        e.jmp_rel32(ret_addr);
        e.label(skip_lbl);
        e.emit(b"\xce\xf8\x00");
        e.jmp_rel32(ret_addr);
    };

    emit_entry(&mut e, "skip_avio_1", MN103_OSD_CALLER1_RETURN);
    e.pad_nop_to(MN103_OSD_ENTRY2_OFF, "osd entry 1");
    emit_entry(&mut e, "skip_avio_2", MN103_OSD_CALLER2_RETURN);

    e.label("osd_notify_helper");
    e.emit(b"\x70\xa0\x00");
    e.br8(0xC9, "pass_through");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x71\xa0\x00");
    e.br8(0xC9, "suppress");
    e.emit_with_u32(b"\xfc\xa8", 0x7010_1252);
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::OSD_DESC_MN103_BASE + 36);
    e.emit(b"\x61");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::OSD_DESC_MN103_BASE + 4);
    e.emit(b"\x2d\x08\x00");
    e.label("copy_loop");
    e.emit(b"\x70\x61\x20\x04\x21\x04\x29\xff");
    e.br8(0xC9, "copy_loop");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::OSD_DESC_MN103_BASE);
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::MAGIC_OSD1);
    e.emit(b"\x61");
    e.label("pass_through");
    e.emit(b"\x00\xdf\x00\x00");
    e.label("suppress");
    e.emit(b"\x80\x01\xdf\x00\x00");

    e.pad_nop_to(MN103_OSD_FLIP1_OFF, "osd helper");
    let emit_flip = |e: &mut Am33Emitter, skip_lbl: &'static str, ret_addr: u32| {
        e.emit(b"\xcf\xf8");
        e.call_local("osd_flip_helper", 0, 0);
        e.emit(b"\xa0\x00");
        e.br8(0xC9, skip_lbl);
        e.emit(b"\xce\xf8");
        e.call_rel32(MN103_AVIO_CHANGE_GFX_ADDR, 0xF0, 24);
        e.jmp_rel32(ret_addr);
        e.label(skip_lbl);
        e.emit(b"\xce\xf8\x00");
        e.jmp_rel32(ret_addr);
    };
    emit_flip(&mut e, "skip_flip_1", MN103_OSD_FLIP1_RETURN);
    e.pad_nop_to(MN103_OSD_FLIP2_OFF, "osd flip 1");
    emit_flip(&mut e, "skip_flip_2", MN103_OSD_FLIP2_RETURN);

    e.label("osd_flip_helper");
    e.emit(b"\xa0\x00");
    e.br8(0xC9, "flip_pass");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x70\xa0\x00");
    e.br8(0xC9, "flip_suppress");
    e.emit(b"\xa5\x06");
    e.br8(0xC9, "flip_pass");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::OSD_DESC_MN103_BASE);
    e.emit(b"\xf1\xd4\xf8\x10\x0c\x70");
    e.emit_with_u32(b"\xfc\xc8", ipc_layout::MAGIC_OSD1);
    e.br8(0xC8, "flip_pass");
    e.emit(b"\x00\xf8\x10\x04\x80\x06\xf8\x10\x08\x2c\x80\x0b\xf8\x10\x10\x2c\xd2\x02\xf8\x10\x1c\x2c\xe0\x01\xf8\x10\x20");
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::MAGIC_OSD1);
    e.emit(b"\x60");
    e.label("flip_pass");
    e.emit(b"\x00\xdf\x00\x00");
    e.label("flip_suppress");
    e.emit(b"\x80\x01\xdf\x00\x00");

    e.pad_nop_to(MN103_OSD_DRAW_OFF, "osd flip helper");
    // Draw gate
    e.emit(b"\xcf\xf8");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x70\xa0\x00");
    e.br8(0xC9, "skip_draw");
    e.emit(b"\xce\xf8");
    e.call_rel32(MN103_OSD_DRAW_TARGET, 0xF0, 36);
    e.jmp_rel32(MN103_OSD_DRAW_RETURN);
    e.label("skip_draw");
    e.emit(b"\xce\xf8");
    e.jmp_rel32(MN103_OSD_DRAW_RETURN);

    e.pad_nop_to(MN103_OSD_SWAP_OFF, "osd draw gate");
    // Swap gate (also services STORM1.CFG save requests + mirrors live HUD telemetry)
    e.emit(b"\xcf\xf8");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\xf8\x00\x34");
    e.emit_with_u32(b"\xfc\xc8", ipc_layout::MAGIC_SV51);
    e.br8(0xC9, "no_save_req");
    e.call_local("save_storm1_cfg", 0, 4);
    e.label("no_save_req");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x70\xa0\x02");
    e.br8(0xC9, "no_mirror_swap");
    e.call_local("mirror_hud_telemetry", 0, 0);
    e.br8(0xCA, "skip_swap");
    e.label("no_mirror_swap");
    e.emit(b"\x70\xa0\x00");
    e.br8(0xC9, "skip_swap");
    e.call_local("avio_histo_restore", 0, 0);
    e.emit(b"\xce\xf8");
    e.call_rel32(MN103_OSD_SWAP_TARGET, 0xF0, 68);
    e.jmp_rel32(MN103_OSD_SWAP_RETURN);
    e.label("skip_swap");
    e.call_local("avio_histo_hide", 0, 0);
    e.emit(b"\xce\xf8");
    // Jump past Layer 1 (0x7bd25fb8..0x7bd2600d) straight to 0x7bd2600e when our UI is active.
    e.jmp_rel32(MN103_OSD_SWAP_SKIP_RETURN);

    // Hide LCD CLUT Planes 2 (`0x9C01_6E42`, 640×480 Live Histogram) & 3 (`0x9C01_6E82`) — plus HDMI
    // mirror (`0x7092_EC10`) — via Panasonic's official `OSD_SetClutOverlayHide` flags (`0x7092_EC0C = 1`,
    // `0x7092_EC10 = 1`), consumed 8 instructions after `0x7bd2600e` by `0x7bd26029 -> 0x7bd26a01 ->
    // 0x7bce098f` and committed on VSYNC by `0x7bc960f0` / `0x7bc9611d` (exact match with Stock Menu's
    // `0x7bd5c1ae -> 0x7bd250dc`). Never touches Plane 6 (`0x9C01_6D96 = 0x0080`, our 720×480 32-bit RGBA
    // UI plane), Playback (`0x7092_EBD4 == 1`), or Stock Menu (`*(u8*)0x7093_0224 != 0`).
    e.label("avio_histo_hide");
    e.emit_with_u32(b"\xfc\xa4", MN103_OSD_PLAYBACK_FLAG); // mov (0x7092ebd4), d0
    e.emit(b"\xa0\x01"); // cmp 1, d0
    e.br8(0xC8, "avio_histo_ret"); // beq avio_histo_ret (Playback active)
    e.emit_with_u32(b"\xfc\xa4", MN103_OSD_LAYER0_HIDE_FLAG); // mov (0x7092ec0c), d0
    e.emit(b"\xa0\x00"); // cmp 0, d0
    e.br8(0xC9, "avio_histo_ret"); // bne avio_histo_ret (already hidden)
    e.emit(b"\x80\x01"); // mov 1, d0
    e.emit_with_u32(b"\xfc\x81", MN103_OSD_LAYER0_HIDE_FLAG); // mov d0, (0x7092ec0c)
    e.emit_with_u32(b"\xfc\x81", MN103_OSD_LAYER1_HIDE_FLAG); // mov d0, (0x7092ec10)
    e.emit_with_u32(b"\xfc\x81", ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR);
    e.label("avio_histo_ret");
    e.emit(b"\xdf\x00\x00");

    // Restore LCD & HDMI CLUT overlays (`0x7092_EC0C = 0`, `0x7092_EC10 = 0`) on return to stock Live View
    // ONLY when our Swap gate hid them (`we_hid != 0`) and neither Playback (`0x7092_EBD4 == 1`) nor
    // Stock Menu (`*(u8*)0x7093_0224 != 0`) owns `0x7092_EC0C = 1`.
    e.label("avio_histo_restore");
    e.emit_with_u32(b"\xfc\xa4", ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR);
    e.emit(b"\xa0\x00"); // cmp 0, d0
    e.br8(0xC8, "avio_histo_ret"); // beq avio_histo_ret
    e.emit(b"\x00"); // clr d0
    e.emit_with_u32(b"\xfc\x81", ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR);
    e.emit_with_u32(b"\xfc\xa4", MN103_OSD_PLAYBACK_FLAG); // mov (0x7092ebd4), d0
    e.emit(b"\xa0\x01"); // cmp 1, d0
    e.br8(0xC8, "avio_histo_ret"); // beq avio_histo_ret
    e.emit_with_u32(b"\xfc\xa8", MN103_STOCK_MENU_HIDE_BYTE); // movbu (0x70930224), d0
    e.emit(b"\xa0\x00"); // cmp 0, d0
    e.br8(0xC9, "avio_histo_ret"); // bne avio_histo_ret (Stock Menu owns EC0C=1)
    e.emit(b"\x00"); // clr d0
    e.emit_with_u32(b"\xfc\x81", MN103_OSD_LAYER0_HIDE_FLAG); // mov d0, (0x7092ec0c)
    e.emit_with_u32(b"\xfc\x81", MN103_OSD_LAYER1_HIDE_FLAG); // mov d0, (0x7092ec10)
    e.emit(b"\xdf\x00\x00");

    e.label("mirror_hud_telemetry");
    emit_mirror_hud_telemetry(&mut e);
    e.emit(b"\xdf\x00\x00");

    e.label("save_storm1_cfg");
    e.emit(b"\xfa\xfe");
    e.emit_i16(-32);
    e.mov_abs32(b"\xfc\xdc", "str_cfg_path");
    e.mov_abs32(b"\xfc\xdd", "str_wb");
    e.call_rel32(MN103_NATIVE_FILE_OPEN, 0xC0, 32);
    e.emit(b"\xf1\xd3\xaf\x00");
    e.br8(0xC8, "save_fail");
    e.emit(b"\x3c\xfa\xd0");
    e.emit_i16(24);
    e.emit(b"\x43\x04\x00\x42\x08\xf1\xec");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::CFG_STAGING_MN103_BASE);
    e.emit(b"\x2c\x00\x02\x04");
    e.call_rel32(MN103_NATIVE_FS_WRITE, 0xA0, 84);
    e.emit(b"\xf1\xec");
    e.call_rel32(MN103_NATIVE_FILE_CLOSE, 0x80, 8);
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x00\xf8\x10\x34");
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::MAGIC_SVOK);
    e.emit(b"\xf8\x10\x38");
    e.br8(0xCA, "save_done");
    e.label("save_fail");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x00\xf8\x10\x34");
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::MAGIC_SVER);
    e.emit(b"\xf8\x10\x38");
    e.label("save_done");
    e.emit(b"\xfa\xfe");
    e.emit_i16(32);
    e.emit(b"\xdf\x00\x04");

    e.pad_nop_to(MN103_OSD_CLUT_HIDE_OFF, "osd save_storm1_cfg");
    // Entry 7 (+0x360, jumped from 0x7bd5c17c: `call 0x7bd250dc,[],0`, sole caller of
    // `OSD_SetClutOverlayHide(hide=d0, disp_id=d1)` in `00_program` + `02_program2`).
    // Intercepts `0x7bd25f6b -> 0x7bd5c253 -> 0x402caf53 -> 0x402cc98a` on EVERY 60 Hz frame
    // (including idle frames `*(0x7092ec1c) == 0` where `0x7bd25f7c` skips `0x7bd25fb3`) so
    // `0x7092_EC0C` / `0x7092_EC10` never ping-pong `0 <-> 1` while GM-STORM1 UI is active.
    e.emit_with_u32(b"\xfc\xa0", MN103_OSD_PLAYBACK_FLAG); // mov (0x7092ebd4), a0
    e.emit(b"\xb0\x01"); // cmp 1, a0
    e.br8(0xC8, "clut_hide_stock"); // beq clut_hide_stock (Playback active)
    e.emit_with_u32(b"\xfc\xa0", ipc_layout::INPUT_MBOX_MN103_BASE); // mov (0xB31FECC0), a0
    e.emit(b"\xb0\x00"); // cmp 0, a0
    e.br8(0xC8, "clut_hide_stock"); // beq clut_hide_stock (shell_active == 0)
    e.emit(b"\x80\x01"); // mov 1, d0 (force hide = 1)
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR); // mov WE_HID, a0
    e.emit(b"\x60"); // mov d0, (a0)
    e.call_rel32(MN103_OSD_SET_CLUT_HIDE_TARGET, 0, 0);
    e.jmp_rel32(MN103_OSD_CLUT_HIDE_RETURN);
    e.label("clut_hide_stock");
    e.call_rel32(MN103_OSD_SET_CLUT_HIDE_TARGET, 0, 0);
    e.emit(b"\xa5\x00"); // cmp 0, d1 (`0x7bd250dc` shifted disp_id: 0 -> 0, 1 -> 4)
    e.br8(0xC8, "clut_hide_ret"); // beq clut_hide_ret
    e.emit(b"\x00"); // clr d0
    e.emit_with_u32(b"\xfc\x81", ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR); // mov d0, (WE_HID)
    e.label("clut_hide_ret");
    e.jmp_rel32(MN103_OSD_CLUT_HIDE_RETURN);

    e.emit_u8(0x00);
    e.align4_zero();
    e.label("str_cfg_path");
    e.emit(b"A:\\STORM1.CFG\0");
    e.align4_zero();
    e.label("str_wb");
    e.emit(b"wb\0");
    e.align4_zero();
    e.finish("encode_osd_hook")
}

/// Encode live still-capture JPEG (`0x7bd2e505`, `0xF8060040`/`0xF8060042`) hook (`0x4083_0C00`).
pub fn encode_still_hook(base_addr: u32) -> Vec<u8> {
    let mut e = Am33Emitter::new(base_addr, MN103_STILL_HOOK_MAX);

    // Entry A (+0x00, 0x7bd2e505 — Task 27 0xF8060040/42/43/44 JPEG submitter).
    // `stage5_jpeg40_grade` is non-leaf (calls MN103_IPC_SEND), so MUST use frame=4 (`ret [], 4`)
    // so AM33-2 saves MDR on the stack across the nested call!
    e.emit(b"\xcf\xf8");
    e.call_local("stage5_jpeg40_grade", 0, 4);
    e.emit(b"\xce\xf8");
    e.call_rel32(MN103_TASK27_SEND_MSG, 0x80, 8);
    e.jmp_rel32(MN103_STILL_JPEG40_CALL_RETURN);
    e.label("done_early");
    e.emit(b"\xdf\x00\x04");

    // Helper: count all 0x7bd2e505 calls in cnt_90, and on 0xF8060040/0xF8060042
    // JPEG encodes with width >= 1000, publish "YC51", fire UniPhier hardware GIC IPI via
    // MN103_IPC_SEND(0x8013, [11, 0, 0], 12, 0), and wait for ARM's "STR1".
    e.label("stage5_jpeg40_grade");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::STILL_DESC_MN103_BASE);
    e.emit(b"\xf8\x01\x20\x28\x01\xf8\x11\x20"); // (*(a1 + 32))++ [cnt_90]
    e.emit(b"\xf8\x04\x04"); // mov (4, a0), d1  [msg_id]
    e.emit_with_u32(b"\xfc\xc9", 0xF806_0040); // cmp 0xF8060040, d1
    e.br8(0xC8, "is_jpeg_enc"); // beq is_jpeg_enc
    e.emit_with_u32(b"\xfc\xc9", 0xF806_0042); // cmp 0xF8060042, d1
    e.br8(0xC9, "done_early"); // bne done_early
    e.label("is_jpeg_enc");
    e.emit(b"\xf8\x20\x08"); // mov (8, a0), a0  [job_ptr]
    e.emit(b"\xf8\x00\x18"); // mov (24, a0), d0 [width]
    e.emit(b"\xfa\xc8\xe8\x03"); // cmp 1000, d0
    e.br8(0xC4, "done_early"); // bcs done_early (skip 160x120 thumbnails)
    e.emit(b"\xf8\x01\x28\x28\x01\xf8\x11\x28"); // (*(a1 + 40))++ [cnt_91]
                                                 // Bypass ARM grading in StockFallbackMode (ACTIVE_BANK >= 6)
    e.emit_with_u32(b"\xfc\xa4", ipc_layout::ACTIVE_BANK_MN103_ADDR);
    e.emit(b"\xa0\x06");
    e.br8(0xC6, "done_early");
    // Zero-lag bypass when no Stage 5 still FX are enabled in the active slot (0xB31F_ED3C == 0).
    e.emit(b"\xf8\x01\x3c\xa0\x00"); // mov (60, a1), d0; cmp 0, d0
    e.br8(0xC8, "done_early");
    // Ensure ARM IPC service 0x8013 is registered before calling MN103_IPC_SEND.
    e.emit_with_u32(b"\xfc\xa4", IPC_CLASS2_MASK_ADDR);
    e.emit_with_u32(b"\xfc\xe0", IPC_SERVICE_0X8013_BIT);
    e.br8(0xC8, "done_early");
    e.emit_with_u32(b"\xfc\xa4", ipc_layout::ACTIVE_BANK_MN103_ADDR);
    e.emit(b"\x28\x01"); // photo_style = active_bank + 1
    e.emit(b"\xf8\x11\x18\x00\xf8\x11\x1c"); // +24=photo_style, +28=done_magic=0
    for (src_off, dst_off) in [
        (12u8, 4u8), // +4=src_y
        (40, 8),     // +8=y_stride
        (24, 12),    // +12=width
        (28, 16),    // +16=height
        (48, 20),    // +20=format
        (16, 48),    // +48=src_uv
        (52, 52),    // +52=uv_stride
    ] {
        e.emit(&[0xF8, 0x00, src_off, 0xF8, 0x11, dst_off]);
    }
    // Publish "YC51" magic LAST (release-order), then fire hardware GIC IPI via MN103_IPC_SEND
    // (`0x9C01_3002`) so ARM's dedicated IPC task (`0x00024376`) grades immediately without
    // relying on `os_sleep_ms(20)` wakeup!
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::MAGIC_YC51);
    e.emit(b"\x61"); // mov d0, (a1)
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::IPC_PKT_MN103_BASE);
    e.emit(&[0x80, ipc_layout::IPC_CMD_STAGE5_GRADE_STILL as u8, 0x60]);
    e.emit(b"\x00\xf8\x10\x04\xf8\x10\x08");
    e.emit_with_u32(b"\xfc\xcc", ipc_layout::IPC_SERVICE_STORM1);
    e.emit(b"\x85\x0c\x95\x00");
    e.call_rel32(MN103_IPC_SEND, 0xF0, 24);
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::STILL_DESC_MN103_BASE);
    e.emit(b"\xa0\x00");
    e.br8(0xC0, "ipc_fail");
    e.emit(b"\x2d"); // mov imm16, d1 (outer poll count)
    e.emit_u16(STILL_WAIT_OUTER);
    e.label("wait_loop");
    e.emit(b"\xf8\x01\x1c"); // mov (28, a1), d0
    e.emit_with_u32(b"\xfc\xc8", ipc_layout::MAGIC_STR1);
    e.br8(0xC8, "done");
    e.emit(b"\x2c"); // mov imm16, d0 (pure-register backoff — zero SDRAM reads)
    e.emit_u16(STILL_WAIT_BACKOFF);
    e.label("backoff_loop");
    e.emit(b"\x28\xff"); // add -1, d0
    e.br8(0xC9, "backoff_loop");
    e.emit(b"\x29\xff"); // add -1, d1
    e.br8(0xC9, "wait_loop");
    // Cancel any unclaimed "YC51" and record timeout/reject in STILL_CNT_21090 (+36).
    e.label("ipc_fail");
    e.emit(b"\x00\x61");
    e.emit(b"\xf8\x01\x24\x28\x01\xf8\x11\x24");
    e.label("done");
    e.emit(b"\xdf\x00\x04");
    e.finish("encode_still_hook")
}

/// Encode physical button & rear-dial input hook + hardware exposure/ISO steppers (`0x4083_0D00`).
pub fn encode_input_hook(base_addr: u32, key_probe: bool) -> Vec<u8> {
    let mut e = Am33Emitter::new(base_addr, MN103_INPUT_HOOK_MAX);
    let emit_entry = |e: &mut Am33Emitter, swallow_lbl: &'static str, ret_addr: u32| {
        e.emit(b"\xcf\xf8");
        e.call_local("stage6_key_filter", 0, 0);
        e.emit(b"\xa0\x00");
        e.br8(0xC9, swallow_lbl);
        e.emit(b"\xce\xf8");
        e.call_rel32(MN103_KEY_DISPATCH_TARGET, 0xE0, 20);
        e.jmp_rel32(ret_addr);
        e.label(swallow_lbl);
        e.emit(b"\xce\xf8\x00");
        e.jmp_rel32(ret_addr);
    };

    emit_entry(&mut e, "swallow_1", MN103_KEY_SITE1_RETURN);
    e.pad_nop_to(MN103_INPUT_ENTRY2_OFF, "input entry 1");
    emit_entry(&mut e, "swallow_2", MN103_KEY_SITE2_RETURN);
    e.pad_nop_to(MN103_INPUT_LIVE_KEYS_OFF, "input entry 2");

    // Entry 3 (+0x80, jumped from 0x40212957: Live View shooting button dispatcher)
    e.emit(b"\xcf\xf8");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x75\xa5\x02");
    e.br8(0xC9, "live_chk_edge");
    e.call_local("mirror_hud_ae", 0, 0);
    e.label("live_chk_edge");
    e.emit(b"\xf8\x00\x04\xa0\x00");
    e.skip_bra16(0xC9, "live_pass");
    e.emit(b"\xa5\x01");
    e.skip_bra16(0xC9, "live_route_menu");
    e.emit(b"\xf8\xec\x80");
    e.br8(0xC8, "live_chk_disp");
    e.emit(&[0x85, KEY_DISP_RETURN]);
    e.call_local("stage6_key_filter", 0, 0);
    e.br8(0xCA, "live_swallow");
    e.label("live_chk_disp");
    e.emit(b"\xf8\xec\x40");
    e.br8(0xC8, "live_chk_hud_keys");
    e.emit(&[0x85, KEY_DISP_HUD]);
    e.call_local("stage6_key_filter", 0, 0);
    e.br8(0xCA, "live_swallow");
    e.label("live_chk_hud_keys");
    e.emit(b"\xa5\x02");
    e.skip_bra16(0xC8, "live_pass");
    e.emit(b"\xf8\xec\x03");
    e.br8(0xC8, "live_chk_hud_up");
    e.emit(b"\xf8\xec\x01");
    e.br8(0xC8, "live_hud_right");
    e.emit(b"\x85\x03");
    e.call_local("stage6_key_filter", 0, 0);
    e.br8(0xCA, "live_swallow");
    e.label("live_hud_right");
    e.emit(b"\x85\x04");
    e.call_local("stage6_key_filter", 0, 0);
    e.br8(0xCA, "live_swallow");
    e.label("live_chk_hud_up");
    e.emit_with_u32(b"\xfc\xec", 0x0800_0004);
    e.br8(0xC8, "live_chk_hud_dec");
    e.emit(b"\x80\x01");
    e.call_local("stage6_hud_adjust_hw", 0, 4);
    e.br8(0xCA, "live_swallow");
    e.label("live_chk_hud_dec");
    e.emit_with_u32(b"\xfc\xec", 0x0400_0008);
    e.br8(0xC8, "live_chk_hud_menu");
    e.emit(b"\x80\xff");
    e.call_local("stage6_hud_adjust_hw", 0, 4);
    e.br8(0xCA, "live_swallow");
    e.label("live_chk_hud_menu");
    e.emit(&[0xF8, 0xEC, HUD_YIELD_EDGE_MASK]);
    e.skip_bra16(0xC9, "live_pass");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::INPUT_MBOX_MN103_BASE);
    e.emit(b"\x00\x61");
    e.bra16("live_pass");
    e.label("live_swallow");
    e.emit(b"\xce\xf8");
    e.jmp_rel32(MN103_LIVE_KEYS_RETURN);
    e.label("live_route_menu");
    e.emit(b"\xce\xf8");
    e.call_rel32(MN103_MENU_KEYS_TARGET, 0xF0, 28);
    e.jmp_rel32(MN103_LIVE_KEYS_RETURN);
    e.label("live_pass");
    e.emit(b"\xce\xf8");
    e.call_rel32(MN103_LIVE_KEYS_TARGET, 0xF0, 44);
    e.jmp_rel32(MN103_LIVE_KEYS_RETURN);

    e.label("stage6_key_filter");
    e.emit_with_u32(b"\xfc\xdc", ipc_layout::INPUT_MBOX_MN103_BASE);
    if key_probe {
        e.emit_with_u32(b"\xfc\xcc", 0x5052_4F42);
        e.emit(b"\xf8\x10\x2c\x84\xf8\xc4\x10\xa0\x02");
        e.br8(0xC8, "pass_through");
        e.emit(b"\xf8\x14\x04\xf8\x00\x08\x82\xf8\xe2\x07\xf8\xc2\x02\x91\x21\x0c\xf1\x69\x65\x28\x01\xf8\x10\x08");
        e.br8(0xCA, "pass_through");
    } else {
        e.emit(b"\x70\xa0\x01");
        e.br8(0xC8, "shell_open");
        e.emit(b"\xa0\x02");
        e.br8(0xC8, "hud_mode");
        e.emit(&[0xA5, KEY_DISP_HUD]);
        e.br8(0xC8, "open_hud");
        e.emit(&[0xA5, KEY_QMENU_PHYS]);
        e.br8(0xC8, "open_shell");
        e.emit(&[0xA5, KEY_DISP_RETURN]);
        e.br8(0xC8, "open_shell");
        e.emit(b"\x84\x1c");
        e.emit(&[0xA0, KEY_QMENU_PHYS]);
        e.br8(0xC8, "swallow_only");
        e.emit(&[0xA0, KEY_DISP_RETURN]);
        e.br8(0xC8, "swallow_only");
        e.emit(&[0xA0, KEY_DISP_HUD]);
        e.br8(0xC8, "swallow_only");
        e.br8(0xCA, "pass_through");

        e.label("open_hud");
        e.emit(b"\x80\x02\x60");
        e.br8(0xCA, "swallow_only");

        e.label("hud_mode");
        e.emit(&[0xA5, KEY_DISP_HUD]);
        e.br8(0xC8, "enqueue_key");
        e.emit(&[0xA5, KEY_QMENU_PHYS]);
        e.br8(0xC8, "open_shell");
        e.emit(&[0xA5, KEY_DISP_RETURN]);
        e.br8(0xC8, "open_shell");
        e.emit(&[0xA5, HUD_YIELD_KEY_MIN]);
        e.br8(0xC4, "hud_chk_dpad");
        e.emit(&[0xA5, HUD_YIELD_KEY_MAX]);
        e.br8(0xC5, "hud_chk_dpad");
        e.emit(b"\x00\x60");
        e.br8(0xCA, "pass_through");
        e.label("hud_chk_dpad");
        e.emit(b"\x84\x1c");
        e.emit(&[0xA0, KEY_DISP_HUD]);
        e.br8(0xC8, "swallow_only");
        e.emit(b"\xa0\x03");
        e.br8(0xC4, "pass_through");
        e.emit(b"\xa0\x06");
        e.br8(0xC5, "swallow_only");
        e.emit(b"\xa0\x04");
        e.br8(0xC5, "swallow_only");
        e.emit(b"\x84\xf8\xc4\x10\xa0\x02");
        e.br8(0xC8, "swallow_only");
        e.br8(0xCA, "enqueue_key");

        e.label("open_shell");
        e.emit(b"\x80\x01\x60");
        e.br8(0xCA, "enqueue_key");

        e.label("shell_open");
        e.emit(b"\x84\x1c\xa0\x02");
        e.br8(0xC4, "pass_through");
        e.emit(b"\x84\xf8\xc4\x10\xa0\x02");
        e.br8(0xC8, "swallow_only");
        e.emit(&[0xA5, KEY_PLAY]);
        e.br8(0xC9, "enqueue_key");
        e.emit(b"\x00\x60");

        e.label("enqueue_key");
        e.emit(b"\xf8\x14\x04\xf8\x00\x08\x82\xf8\xe2\x07\xf8\xc2\x02\x91\x21\x0c\xf1\x69\x65\x28\x01\xf8\x10\x08");
    }

    e.label("swallow_only");
    e.emit(b"\x80\x01\xdf\x00\x00");
    e.label("pass_through");
    e.emit(b"\x00\xdf\x00\x00");

    e.label("stage6_hud_adjust_hw");
    e.emit(b"\x82");
    e.emit_with_u32(b"\xfc\xdd", ipc_layout::INPUT_HUD_FOCUS_MN103_ADDR);
    e.emit(b"\x71\xa0\x02");
    e.br8(0xC8, "hw_adj_iso");
    e.emit(b"\xa0\x01");
    e.br8(0xC8, "hw_adj_av");
    e.emit(b"\xa0\x03");
    e.br8(0xC8, "hw_adj_ev");
    e.emit(b"\x90\x0e");
    e.br8(0xCA, "hw_adj_dial");
    e.label("hw_adj_av");
    e.emit(b"\x90\x0c");
    e.br8(0xCA, "hw_adj_dial");
    e.label("hw_adj_ev");
    e.emit(b"\x90\x04");
    e.br8(0xCA, "hw_adj_dial_go");
    e.label("hw_adj_dial");
    e.emit_with_u32(b"\xfc\xa8", MN103_HW_MODE_ADDR);
    e.emit(b"\xa0\x0b");
    e.br8(0xC9, "hw_adj_dial_go_d0");
    e.emit(b"\x90\x0f");
    e.br8(0xCA, "hw_adj_dial_go_d0");
    e.label("hw_adj_dial_go");
    e.emit_with_u32(b"\xfc\xa8", MN103_HW_MODE_ADDR);
    e.label("hw_adj_dial_go_d0");
    e.emit_with_u32(b"\xfc\xa9", MN103_HW_SUBMODE_ADDR);
    e.emit(b"\xf1\xe9");
    e.call_rel32(MN103_HW_DIAL_DISPATCH, 0xF0, 20);
    e.call_rel32(MN103_HW_AE_FLUSH, 0x80, 8);
    e.call_local("mirror_hud_ae", 0, 0);
    e.emit(b"\xdf\x00\x04");

    e.label("hw_adj_iso");
    e.emit_with_u32(b"\xfc\xa8", MN103_HW_ISO_IDX);
    e.emit_with_u32(b"\xfc\xdc", MN103_HW_ISO_TABLE);
    e.emit(b"\x85\x01\xaa\x00");
    e.br8(0xC3, "hw_iso_down");
    e.call_rel32(MN103_HW_ISO_NEXT, 0xE0, 16);
    e.br8(0xCA, "hw_iso_commit");
    e.label("hw_iso_down");
    e.call_rel32(MN103_HW_ISO_PREV, 0xF0, 20);
    e.label("hw_iso_commit");
    e.call_rel32(MN103_HW_ISO_COMMIT, 0x80, 8);
    e.call_rel32(MN103_HW_AE_FLUSH, 0x80, 8);
    e.call_rel32(MN103_HW_UI_NOTIFY, 0x80, 8);
    e.call_local("mirror_hud_ae", 0, 0);
    e.emit(b"\xdf\x00\x04");

    e.label("mirror_hud_ae");
    emit_mirror_hud_telemetry(&mut e);
    // Default native hardware Constant Preview ON whenever in Manual (M) mode (mode == 18).
    e.emit_with_u32(b"\xfc\xa8", MN103_HW_MODE_ADDR);
    e.emit(b"\xa0\x12");
    e.br8(0xC9, "cp_done");
    e.emit_with_u32(b"\xfc\xa8", MN103_HW_CONST_PREVIEW_ADDR);
    e.emit(b"\xa0\x00");
    e.br8(0xC9, "cp_done");
    e.emit(b"\x80\x01");
    e.emit_with_u32(b"\xfc\x82", MN103_HW_CONST_PREVIEW_ADDR);
    e.emit_with_u32(b"\xfc\x82", MN103_HW_CONST_PREVIEW_APPLY);
    e.label("cp_done");
    e.emit(b"\xdf\x00\x00");
    e.finish("encode_input_hook")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_mn103_hooks_fit_envelopes() {
        let isp = encode_isp_lut_bridge(MN103_BRIDGE_ADDR);
        let sd = encode_sd_config_loader(MN103_SD_LOADER_ADDR);
        let osd = encode_osd_hook(MN103_OSD_HOOK_ADDR);
        let still = encode_still_hook(MN103_STILL_HOOK_ADDR);
        let input = encode_input_hook(MN103_INPUT_HOOK_ADDR, false);
        let probe = encode_input_hook(MN103_INPUT_HOOK_ADDR, true);
        assert!(isp.len() <= MN103_BRIDGE_ENVELOPE);
        assert!(sd.len() <= MN103_SD_LOADER_MAX);
        assert!(osd.len() <= MN103_OSD_HOOK_MAX);
        assert!(still.len() <= MN103_STILL_HOOK_MAX);
        assert!(input.len() <= MN103_INPUT_HOOK_MAX);
        assert!(probe.len() <= MN103_INPUT_HOOK_MAX);
        // Ensure still hook (0x40830C00) never reaches input hook (0x40830D00).
        assert!(
            MN103_STILL_HOOK_ADDR + still.len() as u32 <= MN103_INPUT_HOOK_ADDR,
            "still hook overlaps input hook"
        );
    }
}
