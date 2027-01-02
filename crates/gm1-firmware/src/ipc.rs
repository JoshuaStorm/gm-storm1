//! ARMv7-A <-> MN103 shared-SDRAM IPC dispatch, UniPhier L1/L2 cache coherency, and Task 1
//! mailbox poller. All shared SDRAM addresses come from `gm1_hal::ipc_layout`.

#[cfg(not(target_os = "none"))]
use crate::Armv7CacheControl;
use crate::{
    camera, gm1_capture_frame, gm1_cold_start, gm1_live_frame, gm1_preview_frame,
    ipc_render_osd_buffer, isp_lut, rebake_active_slot, runtime_mut, stage6_poll_step, valid_osd,
    CameraFrame, LiveFrame, RuntimeLease, BUSY, DISPATCH_MAGIC, OSD_BYTES,
};
#[cfg(target_os = "none")]
use crate::{
    osd::{read_live_osd_plane, LivePlaneSpec, OsdArgb8888Target},
    still_fx, FirmwareRuntime, DCACHE_LINE_BYTES, STAGE3B_ISP_BANK_ARM_BASE,
    STAGE3B_ISP_BANK_MN103_BASE, STAGE3B_ISP_BANK_STRIDE,
};
#[cfg(not(target_os = "none"))]
use gm1_hal::CacheControl;
#[cfg(target_os = "none")]
use gm1_lut::FilmRecipe;
#[cfg(target_os = "none")]
use gm1_ui_core::ActiveScreen;
use gm1_ui_core::{ShellMode, STORM_CFG_BYTES};
#[cfg(target_os = "none")]
use gm1_ui_theme::{MinimalHighContrastTheme, ThemeRenderer};

/// Stock GM1 v1.1 `03_armcode` bare-metal L1 (`DCIMVAC`) + UniPhier L2 (`0x612c0248 = 0x8000`)
/// invalidate range helper (`extern "C" fn(addr: u32, len: u32)`, Thumb mode, verified at `0x30ac8`).
#[cfg(target_os = "none")]
const GM1_STOCK_L1_L2_INV_THUMB: usize = 0x0003_0AC9;

/// Stock GM1 v1.1 `03_armcode` bare-metal L1 (`DCCIMVAC`) + UniPhier L2 (`0x612c0248 = 0x8002`)
/// clean-and-invalidate range helper (`extern "C" fn(addr: u32, len: u32)`, Thumb mode, verified at `0x30af2`).
#[cfg(target_os = "none")]
const GM1_STOCK_L1_L2_CLEAN_INV_THUMB: usize = 0x0003_0AF3;

/// Panasonic UniPhier SSC outer L2 cache (`0x612c0000`) line size in bytes (`UNIPHIER_SSC_LINE_SIZE`).
/// Hardware registers `0x612c024c` (start) and `0x612c0250` (size) mask off bits `[6:0]`, so a
/// `< 128`-byte range like `len = 64` becomes a 0-byte no-op in L2 unless aligned to 128 B!
#[cfg(target_os = "none")]
const UNIPHIER_L2_LINE_BYTES: u32 = gm1_hal::ipc_layout::UNIPHIER_L2_LINE_BYTES;

/// Invalidates `[addr..addr+len)` in both Cortex-A9 L1 D-cache and Panasonic's UniPhier L2
/// cache (`0x612c0000`) so ARM sees fresh writes made by MN103 or DMA in physical SDRAM.
#[inline(never)]
pub(crate) unsafe fn invalidate_l1_l2_sdram(addr: u32, len: u32) {
    if len == 0 {
        return;
    }
    #[cfg(target_os = "none")]
    {
        let l2_start = addr & !(UNIPHIER_L2_LINE_BYTES - 1);
        let l2_end = addr
            .saturating_add(len)
            .saturating_add(UNIPHIER_L2_LINE_BYTES - 1)
            & !(UNIPHIER_L2_LINE_BYTES - 1);
        let l2_len = l2_end.saturating_sub(l2_start);
        let f: unsafe extern "C" fn(u32, u32) = core::mem::transmute(GM1_STOCK_L1_L2_INV_THUMB);
        f(l2_start, l2_len);
        // Stock 0x0003_0AC9 (0x0019_F364) invalidates L1 BEFORE UniPhier L2 — reversed from
        // ARMv7-A Cortex-A9 + outer L2 spec! Speculative prefetch between L1 inv and L2 inv
        // can pull stale L2 data (e.g. old key_seq/key_code at 0x331FECC0) back into L1.
        // Issue post-L2 L1 DCIMVAC + DSB + ISB so ARM always reads fresh SDRAM.
        let mut cur = (addr as usize) & !(DCACHE_LINE_BYTES - 1);
        let end = (addr as usize).saturating_add(len as usize);
        while cur < end {
            core::arch::asm!(
                "mcr p15, 0, {0}, c7, c6, 1",
                in(reg) cur,
                options(nostack, preserves_flags)
            );
            cur = cur.saturating_add(DCACHE_LINE_BYTES);
        }
        core::arch::asm!("dsb", "isb", options(nostack, preserves_flags));
    }
    #[cfg(not(target_os = "none"))]
    {
        let _ = (addr, len);
    }
}

/// Flushes `[addr..addr+len)` out of both Cortex-A9 L1 D-cache and Panasonic's UniPhier L2
/// cache (`0x612c0000`) into physical SDRAM so MN103 (`0xB3xxxxxx`) sees writes coherently.
#[inline(never)]
pub(crate) unsafe fn flush_l1_l2_sdram(addr: u32, len: u32) {
    if len == 0 {
        return;
    }
    #[cfg(target_os = "none")]
    {
        // Stock 0x0003_0AF3 cleans+invalidates both Cortex-A9 L1 D-cache and UniPhier L2
        // (`0x612c0000`) in one pass; align to 128-byte UniPhier SSC L2 lines so sub-128 B
        // mailboxes (e.g. 64 B Stage 6 / IPC descriptors) are never masked to 0 bytes by L2!
        let l2_start = addr & !(UNIPHIER_L2_LINE_BYTES - 1);
        let l2_end = addr
            .saturating_add(len)
            .saturating_add(UNIPHIER_L2_LINE_BYTES - 1)
            & !(UNIPHIER_L2_LINE_BYTES - 1);
        let l2_len = l2_end.saturating_sub(l2_start);
        let f: unsafe extern "C" fn(u32, u32) =
            core::mem::transmute(GM1_STOCK_L1_L2_CLEAN_INV_THUMB);
        f(l2_start, l2_len);
    }
    #[cfg(not(target_os = "none"))]
    {
        Armv7CacheControl.clean_dcache_range(addr as usize as *const u8, len as usize);
    }
}

/// MN103 -> ARMv7-A IPC command codes accepted by `gm1_ipc_dispatch` (dispatch word 44).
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
pub(crate) const IPC_INVALID: u32 = u32::MAX;
/// Dedicated 64-byte Stage 6 physical button/dial input mailbox (`0x331F_ECC0`, MN103 `0xB31F_ECC0`),
/// strictly on its own 64 B cache line disjoint from Stage 4b (`0x331F_EC40`) and Stage 5 (`0x331F_EC80`):
/// `[shell_active: u32, key_code: u32, key_seq: u32, swallow_scratch: u32]`.
pub const STAGE6_INPUT_MBOX_ARM_BASE: u32 = gm1_hal::ipc_layout::INPUT_MBOX_ARM_BASE;
/// Stage 6 mbox word 13/14 handshake for in-UI `A:\STORM1.CFG` persistence.
#[cfg(target_os = "none")]
pub(crate) const STAGE6_SAVE_REQ_MAGIC: u32 = gm1_hal::ipc_layout::MAGIC_SV51; // "SV51"
#[cfg(target_os = "none")]
pub(crate) const STAGE6_SAVE_ACK_OK: u32 = gm1_hal::ipc_layout::MAGIC_SVOK; // "SVOK"
#[cfg(target_os = "none")]
pub(crate) const STAGE6_SAVE_ACK_ERR: u32 = gm1_hal::ipc_layout::MAGIC_SVER; // "SVER"
/// Dedicated 512-byte Stage 4a `STORM1_CFG.BIN` staging buffer strictly above the 6-recipe bank
/// (`0x331F_B000..0x331F_E600`) and strictly below the IPC mailbox (`0x331F_F000..0x3320_0000`).
pub const STAGE4A_CFG_ARM_BASE: u32 = gm1_hal::ipc_layout::CFG_STAGING_ARM_BASE;
/// Dedicated 4 KiB MN103<->ARM IPC mailbox at the top of `LUT_ARENA`, strictly above `.bss`
/// (`0x3310_0000..~0x331F_0000`) and below `movie_pool1` (`0x3320_0000`):
/// - ARM WBWA view (flushed via stock `0x0003_0AF3` L1 + UniPhier L2 clean-invalidate): `0x331F_F000`
/// - MN103 uncached view: `0xB31F_F000..0xB320_0000`
pub const IPC_MAILBOX_ARM_BASE: u32 = gm1_hal::ipc_layout::IPC_MAILBOX_ARM_BASE;
/// Active GM-STORM1 ISP/Stage-5 bank word (`0..=5` = active slot bank, `0xFF` = StockFallbackMode),
/// read by MN103 Stage 3b (`0xB31F_F01C`) and Stage 5 so Panasonic's Photo Style never overrides GM-STORM1.
pub const STAGE3B_ACTIVE_BANK_ARM_ADDR: u32 = gm1_hal::ipc_layout::ACTIVE_BANK_ARM_ADDR;

#[cfg(target_os = "none")]
pub(crate) unsafe fn publish_active_bank(rt: &FirmwareRuntime) {
    let bank = if rt.ui.shell_mode == ShellMode::StockFallbackMode {
        0xFFu32
    } else {
        (rt.ui.config.active_slot as u32).min(5)
    };
    core::ptr::write_volatile(STAGE3B_ACTIVE_BANK_ARM_ADDR as usize as *mut u32, bank);
    flush_l1_l2_sdram(IPC_MAILBOX_ARM_BASE, 64);
}
pub const IPC_MAILBOX_ARM_END: u32 = 0x3320_0000;

/// Translates an MN103 SDRAM address (`0x1000_0000..=0x1FFF_FFFF` cached, `0x9000_0000..=0x9FFF_FFFF`
/// IPC alias, or `0xB000_0000..=0xBFFF_FFFF` uncached `pool10` alias) into ARMv7-A's cached WBWA
/// SDRAM window (`0x3000_0000..=0x3FFF_FFFF`), matching stock `03_armcode` `FUN_0000823a`.
///
/// Rejects null/unaligned pointers, out-of-window addresses, and any pointer inside protected
/// `pool10` (`0x3300_0000..0x331F_EA00`), while permitting the Stage 4a config staging buffer
/// (`0x331F_EA00..0x331F_F000`) and the 4 KiB IPC mailbox (`0x331F_F000..0x3320_0000`).
pub const fn translate_mn103_to_arm_sdram(raw_addr: u32) -> Option<u32> {
    let top = raw_addr & 0xF000_0000;
    let offset = raw_addr & 0x0FFF_FFFF;
    let arm_addr = if top == 0x1000_0000 || top == 0x9000_0000 || top == 0xB000_0000 {
        offset + 0x3000_0000
    } else if top == 0x3000_0000 {
        raw_addr
    } else {
        return None;
    };
    if (arm_addr & 3) != 0 {
        return None;
    }
    if offset >= 0x0300_0000 && offset < 0x031F_EA00 {
        return None;
    }
    Some(arm_addr)
}

#[inline(never)]
unsafe fn ipc_reload_stage3b_config(arm_addr: u32) -> u32 {
    let off = arm_addr & 0x0FFF_FFFF;
    let Some(end_off) = off.checked_add(STORM_CFG_BYTES as u32) else {
        return IPC_INVALID;
    };
    if end_off > 0x1000_0000
        || (off >= 0x031F_EA00 && end_off > 0x0320_0000)
        || (off < 0x0300_0000 && end_off > 0x0300_0000)
    {
        return IPC_INVALID;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    invalidate_l1_l2_sdram(arm_addr, STORM_CFG_BYTES as u32);
    let raw = core::slice::from_raw_parts(arm_addr as usize as *const u8, STORM_CFG_BYTES);
    let Some(cfg) = gm1_ui_core::StormConfig::decode(raw) else {
        return 1;
    };
    let rt = runtime_mut();
    rt.ui.load_config(cfg);
    for (idx, slot) in rt.ui.config.slots.iter_mut().enumerate() {
        #[cfg(target_os = "none")]
        if (slot.lut_index as usize) < FilmRecipe::ALL.len() {
            let recipe = FilmRecipe::ALL[slot.lut_index as usize];
            if slot.lut_name.as_str().is_empty() {
                slot.lut_name = gm1_ui_core::FixedName::new(recipe.name());
            }
            let bank_off = (idx as u32) * STAGE3B_ISP_BANK_STRIDE;
            let arm_dst = (STAGE3B_ISP_BANK_ARM_BASE + bank_off) as usize
                as *mut [u8; isp_lut::GM1_ISP_LUT_BYTES];
            let mn103_dst = STAGE3B_ISP_BANK_MN103_BASE + bank_off;
            isp_lut::pack_gm1_isp_lut_recipe_9x9x9(
                recipe,
                slot.params.opacity_pct,
                slot.params.contrast,
                slot.params.saturation,
                &mut *arm_dst,
                mn103_dst,
            );
        }
        #[cfg(not(target_os = "none"))]
        let _ = (idx, slot);
    }
    // Mark working_lut_33 dirty so ModeB still capture lazily re-bakes if needed.
    rt.slot_baked = false;
    rt.cached_17 = false;
    #[cfg(target_os = "none")]
    {
        flush_l1_l2_sdram(STAGE3B_ISP_BANK_ARM_BASE, 6 * STAGE3B_ISP_BANK_STRIDE);
        publish_active_bank(rt);
        still_fx::sync_still_fx_active_flag(rt);
    }
    0
}

/// Dedicated 40-byte Stage 4b live `AVIO_PLANE_SetGfxDisplaySource` descriptor staging buffer
/// (`[magic="OSD1", output, plane, src_addr, stride, x, y, w, h, photo_style]`), strictly above
/// `STORM1.CFG` (`0x331F_EA00..0x331F_EC00`) and below the IPC mailbox (`0x331F_F000`).
pub const STAGE4B_OSD_DESC_ARM_BASE: u32 = gm1_hal::ipc_layout::OSD_DESC_ARM_BASE;
pub(crate) const STAGE4B_OSD_DESC_MAGIC: u32 = gm1_hal::ipc_layout::MAGIC_OSD1;

pub(crate) const fn translate_osd_fb_addr(raw_addr: u32) -> Option<u32> {
    let top = raw_addr & 0xF000_0000;
    let offset = raw_addr & 0x0FFF_FFFF;
    let arm_addr = match top {
        0x0000_0000 | 0x1000_0000 | 0x3000_0000 | 0x7000_0000 | 0x8000_0000 | 0x9000_0000
        | 0xA000_0000 | 0xB000_0000 => offset + 0x3000_0000,
        _ => return None,
    };
    // Reject ARM kernel/text/stacks (0x3000_0000..0x3060_0000) and protected pool10 (0x3300_0000..0x3320_0000).
    if (arm_addr & 3) != 0
        || offset < 0x0060_0000
        || (offset >= 0x0300_0000 && offset < 0x0320_0000)
    {
        return None;
    }
    Some(arm_addr)
}

/// Dedicated Stage 5 pre-JPEG full-res still descriptor staging buffer (`0x331F_ED00`,
/// MN103 `0xB31F_ED00`), strictly on its own 128 B UniPhier SSC L2 cache line disjoint from
/// Stage 4b (`0x331F_EC40`), Stage 6 (`0x331F_ECC0`), and Stage 4a (`0x331F_F020`):
/// `[magic="YC51", src_y_addr, y_stride, width, height, format_u16, photo_style, done_magic]`.
pub const STAGE5_STILL_DESC_ARM_BASE: u32 = gm1_hal::ipc_layout::STILL_DESC_ARM_BASE;
#[cfg(target_os = "none")]
pub(crate) const STAGE5_STILL_DESC_MAGIC: u32 = gm1_hal::ipc_layout::MAGIC_YC51;

#[inline(never)]
unsafe fn ipc_grade_camera_frame(ptr: u32, shutter: bool) -> u32 {
    let desc = ptr as usize as *const CameraFrame;
    if !camera::external(desc.cast(), core::mem::size_of::<CameraFrame>()) {
        return IPC_INVALID;
    }
    invalidate_l1_l2_sdram(ptr, core::mem::size_of::<CameraFrame>() as u32);
    let f = desc.read();
    if !f.valid() {
        return IPC_INVALID;
    }
    invalidate_l1_l2_sdram(f.data as usize as u32, f.bytes as u32);
    let status = if shutter {
        gm1_capture_frame(desc)
    } else {
        gm1_preview_frame(desc)
    };
    if status != IPC_INVALID && status != BUSY {
        flush_l1_l2_sdram(f.data as usize as u32, f.bytes as u32);
    }
    status
}

#[inline(never)]
unsafe fn ipc_live_frame_coherent(ptr: u32) -> u32 {
    let desc = ptr as usize as *const LiveFrame;
    if !camera::external(desc.cast(), core::mem::size_of::<LiveFrame>()) {
        return IPC_INVALID;
    }
    invalidate_l1_l2_sdram(ptr, core::mem::size_of::<LiveFrame>() as u32);
    let d = desc.read();
    if d.frame.valid() {
        invalidate_l1_l2_sdram(d.frame.data as usize as u32, d.frame.bytes as u32);
    }
    let status = gm1_live_frame(desc);
    if status != IPC_INVALID && status != BUSY && (status & 1) == 0 && valid_osd(d.overlay) {
        flush_l1_l2_sdram(d.overlay as usize as u32, OSD_BYTES as u32);
    }
    status
}

/// Strict MN103 -> ARMv7-A IPC command dispatcher (dispatch word 44).
///
/// - `IPC_CMD_PING` (`0`): returns `DISPATCH_MAGIC` (`0x53545231`) without touching `LUT_ARENA`.
/// - `IPC_CMD_COLD_START` (`1`): runs `gm1_cold_start()`.
/// - `IPC_CMD_LIVE_FRAME` (`2`), `IPC_CMD_CAPTURE_FRAME` (`3`), `IPC_CMD_PREVIEW_FRAME` (`4`):
///   translates `arg` from MN103 `0x1000_0000..0x2000_0000` (or accepts ARM `0x3000_0000..0x4000_0000`),
///   invalidates L1+UniPhier-L2 before reading, runs grading/OSD, and cleans L1+UniPhier-L2 after.
/// - `IPC_CMD_RELOAD_STAGE3B_CONFIG` (`8`): invalidates & decodes a 512-byte `STORM1_CFG.BIN`
///   from MN103 SDRAM, re-bakes Photo Styles `1..5` (`C1..C5`) into `0x331F_B000..`, and flushes L1+L2.
/// - `IPC_CMD_RENDER_OSD_BUFFER` (`9`): renders the 720×480 ARGB8888 HUD into an MN103-supplied
///   external SDRAM framebuffer and flushes L1+L2 for `AVIO_PLANE_SetGfxDisplaySource`.
/// - Any unknown command or invalid pointer returns `0xFFFF_FFFF` (`INVALID`) without mutating state.
///
/// # Safety
/// For frame/config/OSD commands, `arg` must point to a valid, CPU-owned buffer in the translated
/// ARM cached SDRAM window outside protected `pool10`.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_ipc_dispatch")]
pub unsafe extern "C" fn gm1_ipc_dispatch(cmd: u32, arg: u32) -> u32 {
    match cmd {
        IPC_CMD_PING => DISPATCH_MAGIC,
        IPC_CMD_COLD_START => gm1_cold_start(),
        IPC_CMD_LIVE_FRAME => {
            let Some(ptr) = translate_mn103_to_arm_sdram(arg) else {
                return IPC_INVALID;
            };
            ipc_live_frame_coherent(ptr)
        }
        IPC_CMD_CAPTURE_FRAME => {
            let Some(ptr) = translate_mn103_to_arm_sdram(arg) else {
                return IPC_INVALID;
            };
            ipc_grade_camera_frame(ptr, true)
        }
        IPC_CMD_PREVIEW_FRAME => {
            let Some(ptr) = translate_mn103_to_arm_sdram(arg) else {
                return IPC_INVALID;
            };
            ipc_grade_camera_frame(ptr, false)
        }
        IPC_CMD_SELECT_SLOT => {
            if arg >= 15 {
                return IPC_INVALID;
            }
            let Some(_lease) = RuntimeLease::acquire() else {
                return BUSY;
            };
            let rt = runtime_mut();
            rt.ui.config.active_slot = arg as u8;
            rt.ui.config.slots[arg as usize].lut_index = arg as u8;
            rebake_active_slot(rt, true);
            #[cfg(target_os = "none")]
            {
                publish_active_bank(rt);
                still_fx::sync_still_fx_active_flag(rt);
            }
            arg
        }
        IPC_CMD_SET_FALLBACK => {
            if arg > 1 {
                return IPC_INVALID;
            }
            let Some(_lease) = RuntimeLease::acquire() else {
                return BUSY;
            };
            let rt = runtime_mut();
            rt.ui.shell_mode = if arg == 0 {
                ShellMode::CustomShellActive
            } else {
                ShellMode::StockFallbackMode
            };
            #[cfg(target_os = "none")]
            {
                publish_active_bank(rt);
                still_fx::sync_still_fx_active_flag(rt);
            }
            arg
        }
        IPC_CMD_EXPORT_GM1_ISP_LUT => {
            let Some(arm_addr) = translate_mn103_to_arm_sdram(arg) else {
                return IPC_INVALID;
            };
            let off = arm_addr & 0x0FFF_FFFF;
            let Some(end_off) = off.checked_add(isp_lut::GM1_ISP_LUT_BYTES as u32) else {
                return IPC_INVALID;
            };
            if end_off > 0x1000_0000
                || (off >= 0x031F_EA00 && end_off > 0x0320_0000)
                || (off < 0x0300_0000 && end_off > 0x0300_0000)
            {
                return IPC_INVALID;
            }
            let Some(_lease) = RuntimeLease::acquire() else {
                return BUSY;
            };
            let rt = runtime_mut();
            if rt.ui.shell_mode == ShellMode::StockFallbackMode {
                return 1;
            }
            if !rt.slot_baked {
                rebake_active_slot(rt, true);
            }
            let out = &mut *(arm_addr as usize as *mut [u8; isp_lut::GM1_ISP_LUT_BYTES]);
            isp_lut::pack_gm1_isp_lut(&rt.working_lut_33, out, arg);
            flush_l1_l2_sdram(arm_addr, isp_lut::GM1_ISP_LUT_BYTES as u32);
            0
        }
        IPC_CMD_RELOAD_STAGE3B_CONFIG => {
            let Some(arm_addr) = translate_mn103_to_arm_sdram(arg) else {
                return IPC_INVALID;
            };
            ipc_reload_stage3b_config(arm_addr)
        }
        IPC_CMD_RENDER_OSD_BUFFER => {
            let Some(arm_addr) = translate_mn103_to_arm_sdram(arg) else {
                return IPC_INVALID;
            };
            ipc_render_osd_buffer(arm_addr)
        }
        IPC_CMD_STAGE6_STEP => stage6_poll_step(),
        #[cfg(target_os = "none")]
        IPC_CMD_STAGE5_GRADE_STILL => still_fx::grade_still_nv16(STAGE5_STILL_DESC_ARM_BASE),
        #[cfg(not(target_os = "none"))]
        IPC_CMD_STAGE5_GRADE_STILL => 0,
        _ => IPC_INVALID,
    }
}

/// Native GM1 `03_armcode` IPC callback adapter (dispatch word 45), matching stock `0x00024376`
/// (`dispatch_ipc_msg`) `blx handler(payload_ptr, payload_len)` ABI for service ID `0x8013`.
///
/// Accepts either:
/// - 8-byte fire-and-forget packet `[cmd: u32, arg: u32]`, or
/// - 12-byte synchronous packet `[cmd: u32, arg: u32, reply_ptr_mn103: u32]`: when
///   `reply_ptr_mn103 != 0`, validates & translates it into cached ARM SDRAM, writes
///   `[status: u32, DISPATCH_MAGIC: u32]` after dispatch, and cleans D-cache (`DCCMVAC`) so
///   MN103 polling `reply[1] == 0x53545231` sees the result coherently without an ARM->MN103 IRQ.
///
/// # Safety
/// `payload_ptr` must be readable for `payload_len` bytes when non-null and `payload_len >= 8`.
/// When `payload_len >= 12` and `reply_ptr_mn103 != 0`, the translated address must point to 8
/// writable bytes of caller-owned shared SDRAM outside `pool10`.
/// Stock GM1 `03_armcode` `os_tslp_ms(int32_t ms)` Thumb entry (`0x000e1d30 | 1`):
/// computes `(ms + 9) / 10` ticks, invokes µITRON `tslp_tsk` (`0x001b2594`), and returns `0`.
/// Unlike `dly_tsk` (`0x000e1d1f`), `tslp_tsk` wakes immediately (`< 5 µs`) whenever
/// `iwup_tsk(1)` (`0x0019bf08`) is called from hardware GIC IRQ `0x00024281` (or consumes a
/// queued `tcb->wupcnt` token in `0 µs` if Task 1 was mid-iteration when the IRQ fired).
#[cfg(target_os = "none")]
const GM1_STOCK_OS_TSLP_MS_THUMB: u32 = 0x000E_1D31;
/// Stock GM1 `03_armcode` µITRON `iwup_tsk(ID tskid)` ARM-mode entry (`0x0019bf08`, bit 0 = 0):
/// ISR-safe wakeup for Task 1 (`tskid = 1`, `itskpri = 1`, 8 KiB stack `0x00437640..0x00439640`).
#[cfg(target_os = "none")]
const GM1_STOCK_UITRON_IWUP_TSK_ARM: usize = 0x0019_BF08;
/// Stock GM1 `03_armcode` µITRON hardware ISR nesting counter (`!= 0` inside GIC IRQ handlers
/// such as `0x00024281`, where stock IRQ exit `0x0019a2f4` does NOT save/restore VFP/NEON
/// `d0..d31` unless a task preemption occurs).
#[cfg(target_os = "none")]
const GM1_UITRON_ISR_NEST_ADDR: u32 = 0x002C_F984;
/// MN103 Stage 4a checkpoint word (`0xB31FF020` uncached -> `0x331FF020` cached ARM).
#[cfg(target_os = "none")]
const STAGE4A_CKPT_ARM_ADDR: u32 = gm1_hal::ipc_layout::SD_CKPT_ARM_ADDR;
/// MN103 Stage 4a 512-byte `A:\STORM1.CFG` staging buffer (`0xB31FEA00` -> `0x331FEA00`).
#[cfg(target_os = "none")]
pub(crate) const STAGE4A_CFG_ARM_ADDR: u32 = gm1_hal::ipc_layout::CFG_STAGING_ARM_BASE;
/// Generic MN103 -> ARM SDRAM command mailbox (`0xB31FF024` -> `0x331FF024`):
/// `[cmd: u32, arg: u32, reply_mn103: u32, req_seq: u32]`.
#[cfg(target_os = "none")]
const SDRAM_CMD_MBOX_ARM_ADDR: u32 = gm1_hal::ipc_layout::SDRAM_CMD_MBOX_ARM_ADDR;

/// Background µITRON Task 1 (`tskid = 1`, `itskpri = 1`, full VFP context) mailbox loop entered
/// after stock `0x0000a040` (`act_tsk(47)`).
///
/// Sleeps via stock `0x000e1d31` (`os_tslp_ms` -> `tslp_tsk`, woken immediately by `iwup_tsk(1)`
/// from hardware GIC IRQ `0x00024281`), and services:
/// 1. Stage 5 `"YC51"` pre-JPEG full-res still grading (`0x331FED00`, highest priority),
/// 2. Stage 4a `A:\STORM1.CFG` reload (`*(0x331FF020) == 5` -> re-bake 6 ISP banks -> `6`),
/// 3. Generic MN103 -> ARM SDRAM command mailbox at `0x331FF024`, and
/// 4. Stage 6 interactive GM-STORM1 shell & boot startup splash.
#[inline(never)]
#[cfg(target_os = "none")]
unsafe fn task1_mailbox_loop() -> u32 {
    let sleep_ms: unsafe extern "C" fn(u32) -> u32 =
        core::mem::transmute(GM1_STOCK_OS_TSLP_MS_THUMB as usize);
    let mut last_seq: u32 = 0;
    let mut splash_frame: u8 = 0;
    let mut splash_active = false;
    let mut splash_done = false;

    // Poll almost immediately (~5 ms after cold boot) and at 2 ms cadence until the first
    // OSD1 plane appears so the GM-STORM1 startup splash covers the LCD before Live View pops up.
    if sleep_ms(5) != 0 {
        return 0;
    }

    loop {
        // 1. Stage 5 pre-JPEG full-res still grading FIRST: woken in < 5 µs by `iwup_tsk(1)` from
        //    GIC IRQ `0x00024281` with full Task 1 8 KiB stack and saved VFP/NEON context.
        invalidate_l1_l2_sdram(STAGE5_STILL_DESC_ARM_BASE, 64);
        if core::ptr::read_volatile(STAGE5_STILL_DESC_ARM_BASE as *const u32)
            == STAGE5_STILL_DESC_MAGIC
        {
            still_fx::grade_still_nv16(STAGE5_STILL_DESC_ARM_BASE);
        }

        invalidate_l1_l2_sdram(STAGE4A_CKPT_ARM_ADDR, 32);

        let ckpt_ptr = STAGE4A_CKPT_ARM_ADDR as *mut u32;
        if core::ptr::read_volatile(ckpt_ptr) == 5 {
            let status = ipc_reload_stage3b_config(STAGE4A_CFG_ARM_ADDR);
            let reply = IPC_MAILBOX_ARM_BASE as *mut u32;
            core::ptr::write_volatile(reply, status);
            core::ptr::write_volatile(reply.add(1), DISPATCH_MAGIC);
            core::ptr::write_volatile(ckpt_ptr, 6);
            flush_l1_l2_sdram(IPC_MAILBOX_ARM_BASE, 64);
        }

        let mbox = SDRAM_CMD_MBOX_ARM_ADDR as *const u32;
        let seq = core::ptr::read_volatile(mbox.add(3));
        if seq != 0 && seq != last_seq {
            last_seq = seq;
            let cmd = core::ptr::read_volatile(mbox);
            let arg = core::ptr::read_volatile(mbox.add(1));
            let raw_reply = core::ptr::read_volatile(mbox.add(2));
            let status = gm1_ipc_dispatch(cmd, arg);
            if raw_reply != 0 {
                if let Some(reply_arm) = translate_mn103_to_arm_sdram(raw_reply) {
                    let dst = reply_arm as usize as *mut u32;
                    core::ptr::write_volatile(dst, status);
                    core::ptr::write_volatile(dst.add(1), DISPATCH_MAGIC);
                    flush_l1_l2_sdram(reply_arm, 8);
                }
            }
        }

        // 4. Stage 6 interactive GM-STORM1 shell & non-blocking one-shot boot startup splash.
        let mut s6_drawn = 0u32;
        if !splash_done {
            invalidate_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
            let s6_mbox = STAGE6_INPUT_MBOX_ARM_BASE as usize as *mut u32;
            let s6_mode = core::ptr::read_volatile(s6_mbox);
            let is_probe = core::ptr::read_volatile(s6_mbox.add(11)) == 0x5052_4F42;
            if is_probe || (s6_mode != 0 && s6_mode != 3) {
                splash_done = true;
                splash_active = false;
                s6_drawn = stage6_poll_step();
            } else if let Some((fb_arm, w, h, stride, bpp, _)) = read_live_osd_plane() {
                if let Some(_lease) = RuntimeLease::acquire() {
                    let rt = runtime_mut();
                    let fb_ptr = fb_arm as usize as *mut u8;
                    if !splash_active {
                        splash_active = true;
                        core::ptr::write_volatile(s6_mbox, 3);
                        flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
                    }
                    if splash_frame < gm1_ui_core::SPLASH_TOTAL_FRAMES {
                        rt.ui.shell_mode = ShellMode::CustomShellActive;
                        rt.ui.active_screen = ActiveScreen::StartupSplash;
                        rt.ui.splash_frame = splash_frame;
                        let mut target = OsdArgb8888Target {
                            fb: &mut [],
                            live: Some(LivePlaneSpec {
                                fb_ptr,
                                w,
                                h,
                                stride,
                                bpp,
                            }),
                            drawn_pixels: 0,
                            dirty_rows: [0u32; 15],
                            skip_full_panel_fill: false,
                        };
                        let vm = rt.ui.view_model();
                        let _ = MinimalHighContrastTheme.render(&vm, &mut target);
                        flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
                        splash_frame = splash_frame.saturating_add(2);
                        s6_drawn = 1;
                    } else {
                        splash_done = true;
                        splash_active = false;
                        rt.ui.active_screen = ActiveScreen::LiveViewHud;
                        core::ptr::write_volatile(s6_mbox, 0);
                        flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
                        gm1_ui_theme::clear_live_plane_transparent(fb_ptr, w, h, stride, bpp);
                        flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
                    }
                }
            }
        } else {
            s6_drawn = stage6_poll_step();
        }

        if sleep_ms(if splash_active {
            25
        } else if !splash_done {
            2
        } else if s6_drawn > 0 {
            10
        } else {
            20
        }) != 0
        {
            return 0;
        }
    }
}

#[cfg(not(target_os = "none"))]
unsafe fn task1_mailbox_loop() -> u32 {
    0
}

#[inline(never)]
unsafe fn ipc_native_callback_thread(payload_ptr: *const u32, payload_len: u32) -> u32 {
    if payload_len < 8 {
        return IPC_INVALID;
    }
    let cmd = core::ptr::read_unaligned(payload_ptr);
    let arg = core::ptr::read_unaligned(payload_ptr.add(1));
    let reply_arm = if payload_len >= 12 {
        let raw_reply = core::ptr::read_unaligned(payload_ptr.add(2));
        if raw_reply != 0 {
            let Some(translated) = translate_mn103_to_arm_sdram(raw_reply) else {
                return IPC_INVALID;
            };
            Some(translated)
        } else {
            None
        }
    } else {
        None
    };
    let status = gm1_ipc_dispatch(cmd, arg);
    if let Some(arm_addr) = reply_arm {
        let dst = arm_addr as usize as *mut u32;
        dst.write_volatile(status);
        dst.add(1).write_volatile(DISPATCH_MAGIC);
        flush_l1_l2_sdram(arm_addr, 8);
    }
    status
}

/// Native GM1 `03_armcode` IPC callback adapter (dispatch word 45).
///
/// On hardware silicon, `0x00024281 -> 0x00024028 -> 0x00024376` invokes registered `0x8013`
/// callbacks in **hardware GIC IRQ mode** (`*(const u32*)0x002C_F984 != 0`), where stock ARM IRQ
/// exit (`0x0019a2f4..0x0019a300`) does NOT save/restore VFP/NEON `d0..d31` unless a µITRON task
/// preemption occurs. Therefore, when `*(0x002C_F984) != 0`, this entry executes **zero VFP/NEON
/// instructions** and simply invokes stock µITRON `iwup_tsk(1)` (`0x0019bf08`) to preempt/wake
/// Task 1 (`tskid = 1`, `itskpri = 1`, 8 KiB stack, full saved VFP context) in `< 5 µs`.
///
/// # Safety
/// `payload_ptr` must be readable for `payload_len` bytes when non-null and `payload_len >= 8`.
/// Passing `(null, DISPATCH_MAGIC)` enters the Stage 4a+ Task 1 background mailbox loop on target.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_ipc_native_callback")]
pub unsafe extern "C" fn gm1_ipc_native_callback(payload_ptr: *const u32, payload_len: u32) -> u32 {
    if payload_ptr.is_null() {
        if payload_len == DISPATCH_MAGIC {
            return task1_mailbox_loop();
        }
        return IPC_INVALID;
    }
    #[cfg(target_os = "none")]
    {
        let isr_nest = core::ptr::read_volatile(GM1_UITRON_ISR_NEST_ADDR as *const u32);
        // Before µITRON `sta_ker` starts, `*(0x002C_F984)` holds sentinel `0xF0F0_F0F0`; after boot
        // it is `0` in task mode and `1..16` inside hardware GIC IRQ handlers (`0x0019a3d4`).
        if isr_nest != 0 && isr_nest < 0x0001_0000 {
            if payload_len < 8 {
                return IPC_INVALID;
            }
            let iwup_tsk: unsafe extern "C" fn(i32) -> i32 =
                core::mem::transmute(GM1_STOCK_UITRON_IWUP_TSK_ARM);
            let _ = iwup_tsk(1);
            return 0;
        }
    }
    ipc_native_callback_thread(payload_ptr, payload_len)
}
