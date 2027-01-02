//! Shared ARMv7-A <-> MN103 SDRAM mailbox & descriptor layout (top 20 KiB of `LUT_ARENA`:
//! ARM WBWA `0x331F_B000..0x3320_0000`, MN103 uncached `0xB31F_B000..0xB320_0000`).
//!
//! Single source of truth shared by `#![no_std]` `gm1-firmware` and the host `gm1-mn103` AM33-2
//! emitter so ARM and MN103 addresses can never drift out of sync or collide on a 128-byte
//! UniPhier SSC L2 cache line.

/// UniPhier SSC L2 cache line size in bytes.
pub const UNIPHIER_L2_LINE_BYTES: u32 = 128;

/// Offset between ARMv7-A WBWA SDRAM (`0x3000_0000..0x3FFF_FFFF`) and MN103 uncached SDRAM
/// (`0xB000_0000..0xBFFF_FFFF`).
pub const ARM_TO_MN103_UNCACHED_OFFSET: u32 = 0x8000_0000;

/// Converts an ARM WBWA address in `0x3000_0000..0x3FFF_FFFF` to MN103's uncached alias.
pub const fn arm_to_mn103(arm_addr: u32) -> u32 {
    arm_addr.wrapping_add(ARM_TO_MN103_UNCACHED_OFFSET)
}

/// Pre-baked 6-slot `9×9×9` hardware ISP LUT bank (`6 × 0x900 = 13,824 B`).
pub const ISP_LUT_BANK_ARM_BASE: u32 = 0x331F_B000;
pub const ISP_LUT_BANK_MN103_BASE: u32 = arm_to_mn103(ISP_LUT_BANK_ARM_BASE);
pub const ISP_LUT_BANK_STRIDE: u32 = 0x900;
pub const ISP_LUT_BANK_COUNT: u32 = 6;

/// `512 B` `A:\STORM1.CFG` staging buffer (`0x331F_EA00..0x331F_EC00`).
pub const CFG_STAGING_ARM_BASE: u32 = 0x331F_EA00;
pub const CFG_STAGING_MN103_BASE: u32 = arm_to_mn103(CFG_STAGING_ARM_BASE);
pub const CFG_STAGING_BYTES: u32 = 512;

/// `12 B` MN103 -> ARM IPC request packet staging (`0x331F_EC00..0x331F_EC40`).
pub const IPC_PKT_ARM_BASE: u32 = 0x331F_EC00;
pub const IPC_PKT_MN103_BASE: u32 = arm_to_mn103(IPC_PKT_ARM_BASE);

/// `64 B` live OSD plane descriptor + AE/level telemetry (`0x331F_EC40..0x331F_EC80`):
/// `[magic="OSD1", output, plane, src_addr, stride, x, y, w, h, photo_style,
///   ae_tv_av, ae_sv_meter, ae_lens_av, ae_meta, ae_manual_tv_av, ae_level]`.
pub const OSD_DESC_ARM_BASE: u32 = 0x331F_EC40;
pub const OSD_DESC_MN103_BASE: u32 = arm_to_mn103(OSD_DESC_ARM_BASE);

/// `64 B` physical button/dial input mailbox (`0x331F_ECC0..0x331F_ED00`):
/// `[shell_active, key_code, key_seq, ring[8], probe_magic, hud_focus, save_req, save_ack, rsv]`.
pub const INPUT_MBOX_ARM_BASE: u32 = 0x331F_ECC0;
pub const INPUT_MBOX_MN103_BASE: u32 = arm_to_mn103(INPUT_MBOX_ARM_BASE);
pub const INPUT_HUD_FOCUS_MN103_ADDR: u32 = INPUT_MBOX_MN103_BASE + 48;

/// `64 B` pre-JPEG full-res still descriptor (`0x331F_ED00..0x331F_ED40`), strictly on its own
/// 128 B UniPhier L2 cache line disjoint from `OSD_DESC`, `INPUT_MBOX`, and `IPC_MAILBOX`:
/// `[magic="YC51", src_y, y_stride, width, height, format_u16, active_slot_plus1, done_magic,
///   cnt_90, cnt_21090, cnt_91, status, src_uv, uv_stride, stages, still_fx_active]`.
pub const STILL_DESC_ARM_BASE: u32 = 0x331F_ED00;
pub const STILL_DESC_MN103_BASE: u32 = arm_to_mn103(STILL_DESC_ARM_BASE);
pub const STILL_CNT_90_MN103_ADDR: u32 = STILL_DESC_MN103_BASE + 32;
pub const STILL_CNT_21090_MN103_ADDR: u32 = STILL_DESC_MN103_BASE + 36;
pub const STILL_CNT_91_MN103_ADDR: u32 = STILL_DESC_MN103_BASE + 40;
/// `1` when any Stage 5 still FX is enabled in the active slot, `0` for zero-lag bypass.
pub const STILL_FX_ACTIVE_ARM_ADDR: u32 = STILL_DESC_ARM_BASE + 60;
pub const STILL_FX_ACTIVE_MN103_ADDR: u32 = STILL_DESC_MN103_BASE + 60;

/// Dedicated `64 B` MN103-only OSD state scratch (`0x331F_ED80..0x331F_EDC0`, MN103 `0xB31F_ED80`),
/// strictly on its own 128 B UniPhier L2 cache line so ARM flushes of `INPUT_MBOX` (`0x331F_ECC0`)
/// or `STILL_DESC` (`0x331F_ED00`) can never overwrite MN103's CLUT-overlay hide latch.
pub const MN103_OSD_STATE_ARM_BASE: u32 = 0x331F_ED80;
pub const INPUT_WE_HID_LAYER1_MN103_ADDR: u32 = arm_to_mn103(MN103_OSD_STATE_ARM_BASE);

/// `64 B` IPC reply & control mailbox (`0x331F_F000..0x331F_F040`):
/// - `+0x00`: reply status (`0` = OK)
/// - `+0x04`: `"STR1"` ready magic
/// - `+0x08`: MN103 sent / edge-trigger latch
/// - `+0x0C`: SD config loaded flag (`1` = done)
/// - `+0x10..+0x17`: SDRAM command reply `[status, STR1]`
/// - `+0x1C`: active GM-STORM1 ISP/still bank (`0..=5` = slot bank, `0xFF` = StockFallbackMode)
/// - `+0x20`: SD config loader checkpoint (`0..=6`)
/// - `+0x24..+0x33`: SDRAM command mailbox `[cmd, arg, reply_mn103, req_seq]`
pub const IPC_MAILBOX_ARM_BASE: u32 = 0x331F_F000;
pub const IPC_MAILBOX_MN103_BASE: u32 = arm_to_mn103(IPC_MAILBOX_ARM_BASE);
pub const IPC_SENT_MN103_ADDR: u32 = IPC_MAILBOX_MN103_BASE + 8;
pub const SD_LOADED_MN103_ADDR: u32 = IPC_MAILBOX_MN103_BASE + 12;
pub const SDRAM_CMD_REPLY_MN103_ADDR: u32 = IPC_MAILBOX_MN103_BASE + 16;
pub const ACTIVE_BANK_ARM_ADDR: u32 = IPC_MAILBOX_ARM_BASE + 0x1C;
pub const ACTIVE_BANK_MN103_ADDR: u32 = arm_to_mn103(ACTIVE_BANK_ARM_ADDR);
pub const SD_CKPT_ARM_ADDR: u32 = IPC_MAILBOX_ARM_BASE + 0x20;
pub const SD_CKPT_MN103_ADDR: u32 = arm_to_mn103(SD_CKPT_ARM_ADDR);
pub const SDRAM_CMD_MBOX_ARM_ADDR: u32 = IPC_MAILBOX_ARM_BASE + 0x24;
pub const SDRAM_CMD_MBOX_MN103_ADDR: u32 = arm_to_mn103(SDRAM_CMD_MBOX_ARM_ADDR);

/// Magic tokens exchanged across shared SDRAM.
pub const IPC_SERVICE_STORM1: u32 = 0x8013;
pub const MAGIC_STR1: u32 = 0x5354_5231; // "STR1"
pub const MAGIC_OSD1: u32 = 0x4F53_4431; // "OSD1"
pub const MAGIC_YC51: u32 = 0x5943_3531; // "YC51"
pub const MAGIC_SV51: u32 = 0x3135_5653; // "SV51"
pub const MAGIC_SVOK: u32 = 0x4B4F_5653; // "SVOK"
pub const MAGIC_SVER: u32 = 0x5245_5653; // "SVER"

/// IPC command codes accepted by `gm1_ipc_dispatch`.
pub const IPC_CMD_PING: u32 = 0;
pub const IPC_CMD_COLD_START: u32 = 1;
pub const IPC_CMD_LIVE_FRAME: u32 = 2;
pub const IPC_CMD_CAPTURE_FRAME: u32 = 3;
pub const IPC_CMD_PREVIEW_FRAME: u32 = 4;
pub const IPC_CMD_SELECT_SLOT: u32 = 5;
pub const IPC_CMD_SET_FALLBACK: u32 = 6;
pub const IPC_CMD_EXPORT_GM1_ISP_LUT: u32 = 7;
pub const IPC_CMD_RELOAD_STAGE3B_CONFIG: u32 = 8;
pub const IPC_CMD_RENDER_OSD_BUFFER: u32 = 9;
pub const IPC_CMD_STAGE6_STEP: u32 = 10;
pub const IPC_CMD_STAGE5_GRADE_STILL: u32 = 11;

// Compile-time invariants: non-overlap & 128 B UniPhier SSC L2 cache-line isolation.
const _: () = {
    const fn l2_line(addr: u32) -> u32 {
        addr / UNIPHIER_L2_LINE_BYTES
    }
    assert!(
        ISP_LUT_BANK_ARM_BASE + ISP_LUT_BANK_STRIDE * ISP_LUT_BANK_COUNT <= CFG_STAGING_ARM_BASE
    );
    assert!(CFG_STAGING_ARM_BASE + CFG_STAGING_BYTES <= IPC_PKT_ARM_BASE);
    assert!(IPC_PKT_ARM_BASE + 64 <= OSD_DESC_ARM_BASE);
    assert!(OSD_DESC_ARM_BASE + 64 <= INPUT_MBOX_ARM_BASE);
    assert!(INPUT_MBOX_ARM_BASE + 64 <= STILL_DESC_ARM_BASE);
    assert!(STILL_DESC_ARM_BASE + 64 <= MN103_OSD_STATE_ARM_BASE);
    assert!(MN103_OSD_STATE_ARM_BASE + 64 <= IPC_MAILBOX_ARM_BASE);
    assert!(IPC_MAILBOX_ARM_BASE + 64 <= 0x3320_0000);

    // Still descriptor (`0x331F_ED00`) must NEVER share an L2 line with OSD/Input or IPC mailbox.
    assert!(l2_line(STILL_DESC_ARM_BASE) != l2_line(OSD_DESC_ARM_BASE));
    assert!(l2_line(STILL_DESC_ARM_BASE) != l2_line(INPUT_MBOX_ARM_BASE));
    assert!(l2_line(STILL_DESC_ARM_BASE) != l2_line(IPC_MAILBOX_ARM_BASE));
    // MN103-only OSD state (`0x331F_ED80`) must NEVER share an L2 line with ARM-flushed mailboxes.
    assert!(l2_line(MN103_OSD_STATE_ARM_BASE) != l2_line(OSD_DESC_ARM_BASE));
    assert!(l2_line(MN103_OSD_STATE_ARM_BASE) != l2_line(INPUT_MBOX_ARM_BASE));
    assert!(l2_line(MN103_OSD_STATE_ARM_BASE) != l2_line(STILL_DESC_ARM_BASE));
    assert!(l2_line(MN103_OSD_STATE_ARM_BASE) != l2_line(IPC_MAILBOX_ARM_BASE));
    // IPC mailbox (`0x331F_F000`) must NEVER share an L2 line with OSD/Input/CFG.
    assert!(l2_line(IPC_MAILBOX_ARM_BASE) != l2_line(CFG_STAGING_ARM_BASE));
    assert!(l2_line(IPC_MAILBOX_ARM_BASE) != l2_line(OSD_DESC_ARM_BASE));
    assert!(l2_line(IPC_MAILBOX_ARM_BASE) != l2_line(INPUT_MBOX_ARM_BASE));
};
