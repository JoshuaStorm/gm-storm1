//! Pure-Rust Dual-CPU Hardware Co-Simulator (`GNU AM33-2 + Unicorn ARMv7-A`) for Panasonic DMC-GM1.
//!
//! Enforces the 4 structural hardware fidelity rules that single-shot or Python-glued micro-tests miss:
//! 1. **Full 60 Hz Parent OSD Loop + Real LCD VSYNC ISR**: steps `0x402caf58 -> 0x402cc98a ->
//!    0x7bd5c172 -> 0x7bd5c17c -> 0x7bd25f72` across alternating dirty (`*(0x7092ec1c) != 0`) and
//!    idle (`*(0x7092ec1c) == 0`) ticks, catching 30/60 Hz preview strobe before flashing.
//! 2. **Real ARM GIC IRQ Context (`FPEXC = 0`) + µITRON `iwup_tsk(1)` -> `os_tslp_ms` Wakeup**:
//!    executes stock `0x00024028` IPC ring dispatch on `SP_irq` with `*(0x002C_F984) = 1` and
//!    `FPEXC = 0` so ANY illegal VFP/NEON instruction in ISR mode immediately traps in Unicorn.
//! 3. **Time-Coupled Dual-CPU Watchdog Accounting at True 16 MP (`4592×3448`) Scale**: counts
//!    exact ARMv7-A instructions on real `4592×3448` NV16 / line-YUV422 frames, converts elapsed
//!    ARM time (`250 MIPS` + SDRAM L2 DMA tax) into `240 MHz` AM33-2 cycles, and fails with a real
//!    AM33-2 `wait_loop` watchdog timeout (`cnt_21090++`, `YC51 -> 0`) if ARM exceeds MN103's budget.
//! 4. **Typed Rust Config (`StormConfig` + `ExtToolkit`) & 128 B UniPhier SSC L2 Coherency**:
//!    eliminates untyped byte-offset poking and detects sub-128 B L2 flushes and 128 B L2 writeback
//!    false-sharing across CPUs.

pub mod am33;
pub mod hw_profiles;
pub mod monitors;
pub mod unicorn;

use std::cell::RefCell;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gm1_hal::ipc_layout;
use gm1_mn103::patch::{
    patch_armcode_firmware, patch_mn103_firmware, ArmHookKind, Mn103PatchOptions,
    ARM_CODE_CAVE_BASE, ARM_CODE_CAVE_MAX_BYTES, BANK_PRESERVING_PREFIX,
};
use gm1_mn103::{
    IPC_CLASS2_MASK_ADDR, IPC_SERVICE_0X8013_BIT, MN103_AVIO_CHANGE_GFX_ADDR,
    MN103_AVIO_SET_GFX_SOURCE, MN103_BRIDGE_ADDR, MN103_CONSTRUCTOR_TAIL_RETURN,
    MN103_HW_DIAL_DISPATCH, MN103_HW_ISO_NEXT, MN103_HW_ISO_PREV, MN103_IPC_SEND,
    MN103_KEY_DISPATCH_TARGET, MN103_KEY_SITE1, MN103_KEY_SITE1_RETURN, MN103_LIVE_KEYS_RETURN,
    MN103_LIVE_KEYS_SITE, MN103_LIVE_KEYS_TARGET, MN103_MENU_KEYS_TARGET, MN103_NATIVE_BANKED_COPY,
    MN103_OSD_CALLER1_RETURN, MN103_OSD_CALLER1_SITE, MN103_OSD_CLUT_HIDE_SITE,
    MN103_OSD_DRAW_RETURN, MN103_OSD_DRAW_SITE, MN103_OSD_DRAW_TARGET, MN103_OSD_FLIP1_RETURN,
    MN103_OSD_FLIP1_SITE, MN103_OSD_LAYER0_HIDE_FLAG, MN103_OSD_PLAYBACK_FLAG,
    MN103_OSD_SWAP_RETURN, MN103_OSD_SWAP_SITE, MN103_OSD_SWAP_SKIP_RETURN, MN103_OSD_SWAP_TARGET,
    MN103_STILL_HOOK_ADDR, MN103_STILL_JPEG40_CALL_SITE, MN103_STOCK_MENU_HIDE_BYTE,
    MN103_TASK27_SEND_MSG, STILL_WAIT_BACKOFF, STILL_WAIT_OUTER,
};
use gm1_ui_core::{ext::ExtToolkit, StormConfig, STORM_CFG_BYTES};

use crate::am33::{Am33Runner, Am33StepSpec, REG_A0, REG_A1, REG_D0, REG_D1, REG_PC, REG_SP};
use crate::monitors::{CacheCoherencyMonitor, MemprotTransitionReport, UniPhierMemprotFirewall};
use crate::unicorn::{
    unicorn_available, ArmUnicorn, UcError, UC_ARM_REG_CPSR, UC_ARM_REG_D0, UC_ARM_REG_FPEXC,
    UC_ARM_REG_FPSCR, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2,
    UC_ARM_REG_R3, UC_ARM_REG_SP, UC_HOOK_BLOCK, UC_HOOK_CODE, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE,
    UC_MEM_WRITE,
};

#[derive(Debug, Clone)]
pub struct ArtifactPaths {
    pub repo_root: PathBuf,
    pub sim_bin: PathBuf,
    pub prog_bin: PathBuf,
    pub prog2_bin: PathBuf,
    pub armcode_bin: PathBuf,
    pub payload_bin: PathBuf,
}

impl ArtifactPaths {
    pub fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root")
            .to_path_buf()
    }

    /// Discover required local firmware & simulator binaries.
    /// - When `GM1_REQUIRE_FIRMWARE=1` (`./tools/ci.sh --require-firmware`), panics if any artifact is missing.
    /// - Otherwise returns `None` with a clear notice so public hosted CI without gitignored ROMs skips cleanly.
    pub fn discover_or_skip() -> Option<Self> {
        let root = Self::repo_root();
        let require = env::var("GM1_REQUIRE_FIRMWARE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        let decoded = root.join("build").join("gm1-v11-decoded");
        let paths = Self {
            sim_bin: root
                .join("build")
                .join("toolchain")
                .join("mn103-sim")
                .join("gdb-mn10300-build")
                .join("gm5-mn103-sim-rtos_aliases"),
            prog_bin: decoded.join("00_program.decoded.bin"),
            prog2_bin: decoded.join("02_program2.decoded.bin"),
            armcode_bin: decoded.join("03_armcode.decoded.bin"),
            payload_bin: root.join("build").join("gm1-payload.bin"),
            repo_root: root.clone(),
        };

        let mut missing: Vec<String> = Vec::new();
        for (label, p) in [
            ("AM33-2 simulator", &paths.sim_bin),
            ("00_program.decoded.bin", &paths.prog_bin),
            ("02_program2.decoded.bin", &paths.prog2_bin),
            ("03_armcode.decoded.bin", &paths.armcode_bin),
            ("build/gm1-payload.bin", &paths.payload_bin),
        ] {
            if !p.is_file() {
                missing.push(format!("{label} ({})", p.display()));
            }
        }
        if !unicorn_available(&root) {
            missing.push("libunicorn.2.{dylib,so}".to_string());
        }

        if !missing.is_empty() {
            let msg = format!(
                "missing local firmware/cosim artifacts: {}",
                missing.join(", ")
            );
            assert!(!require, "[gm1-cosim] GM1_REQUIRE_FIRMWARE=1 failed: {msg}");
            eprintln!("[gm1-cosim] SKIP ({msg})");
            return None;
        }
        Some(paths)
    }
}

/// Silicon-verified physical GM1 GPIO button scanner entries (`00_program.decoded.bin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpioButton {
    Left,
    Right,
    Up,
    Down,
    Set,
    Disp,
    QMenu,
    DialCcw,
    DialCw,
}

impl GpioButton {
    pub const fn spec(self) -> (u32, u32, u32, u8) {
        match self {
            Self::Left => (0x4021_580A, 0x4021_5836, 0x0000_0001, 3),
            Self::Right => (0x4021_580A, 0x4021_5836, 0x0000_0002, 4),
            Self::Up => (0x4021_580A, 0x4021_5836, 0x0000_0004, 5),
            Self::Down => (0x4021_580A, 0x4021_5836, 0x0000_0008, 6),
            Self::Set => (0x4021_587F, 0x4021_588F, 0x0000_0010, 7),
            Self::Disp => (0x4021_58A1, 0x4021_58B3, 0x0000_0040, 9),
            Self::QMenu => (0x4021_588F, 0x4021_58A1, 0x0000_0080, 0x0A),
            Self::DialCcw => (0x4021_58C8, 0x4021_58DD, 0x0400_0000, 14),
            Self::DialCw => (0x4021_58B3, 0x4021_58C8, 0x0800_0000, 15),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GpioPressReport {
    pub am33_stop: String,
    pub arm_drawn: u32,
    pub shell_active: u32,
    pub key_seq: u32,
}

#[derive(Debug, Clone)]
pub struct GpioReleaseReport {
    pub press: GpioPressReport,
    pub release_stop: String,
    pub key_seq_after_release: u32,
}

#[derive(Debug, Clone)]
pub struct LiveEdgeReport {
    pub edge_mask: u32,
    pub am33_stop: String,
    pub am33_regs: [u32; 10],
    pub arm_drawn: u32,
    pub shell_active: u32,
    pub key_seq: u32,
    pub hud_focus: u32,
}

#[derive(Debug, Clone)]
pub struct OsdFlipReport {
    pub stop: String,
    pub plane: u32,
    pub active_fb_mn103: u32,
    pub osd1_src_addr: u32,
}

#[derive(Debug, Clone)]
pub struct VsyncIdleReport {
    pub draw_stop: String,
    pub swap_stop: String,
    pub arm_ret: u32,
    pub fb_unchanged: bool,
}

#[derive(Debug, Clone)]
pub struct AeTelemetryReport {
    pub stop: String,
    pub photo_style: u32,
    pub tv_av: u32,
    pub sv: u32,
    pub lens_av: u32,
    pub ev_encoded: u32,
}

#[derive(Debug, Clone)]
pub struct Stage5FastJob {
    pub src_y_mn103: u32,
    pub src_uv_mn103: u32,
    pub y_stride: u32,
    pub uv_stride: u32,
    pub width: u32,
    pub height: u32,
    pub fmt: u32,
    pub y_init: Option<Vec<u8>>,
    pub msg_id: u32,
    pub bypass_mn103_unlock: bool,
    pub lock_firewall: bool,
    pub ipc_class2_mask: u32,
    pub ipc_send_rc: i32,
}

impl Default for Stage5FastJob {
    fn default() -> Self {
        Self {
            src_y_mn103: 0x9380_0000,
            src_uv_mn103: 0,
            y_stride: 1472,
            uv_stride: 0,
            width: 1440,
            height: 256,
            fmt: 3,
            y_init: None,
            msg_id: 0xF806_0040,
            bypass_mn103_unlock: false,
            lock_firewall: false,
            ipc_class2_mask: IPC_SERVICE_0X8013_BIT,
            ipc_send_rc: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Stage5FastReport {
    pub am33_phase1_stop: String,
    pub am33_phase1_steps: u64,
    pub arm_status: Option<u32>,
    pub done_magic: u32,
    pub stages: u32,
    pub changed_bytes: usize,
    pub unlock_report: MemprotTransitionReport,
    pub relock_report: MemprotTransitionReport,
    pub phase3_stop: String,
    pub phase3_steps: u64,
    pub desc_words: [u32; 16],
    pub y_locked_after: bool,
    pub pool10_still_locked: bool,
    pub y_after: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct OsdFrameInput {
    /// When `None`, reads live `shell_active` flushed by ARM into `0x331F_ECC0`!
    pub shell_override: Option<u32>,
    pub dirty_ec1c: bool,
    pub disp_mode: u32,
    pub playback: bool,
    pub stock_menu_hide: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsdFrameTrace {
    pub hw_plane6_rgba_6d96: u16,
    pub hw_plane2_histo_6e42: u16,
    pub hw_plane3_clut_6e82: u16,
    pub ec0c_hide_flag: u32,
    pub we_hid_layer1: u32,
}

#[derive(Debug, Clone)]
pub struct StillCaptureJob {
    pub src_y_mn103: u32,
    pub src_uv_mn103: u32,
    pub width: u32,
    pub height: u32,
    pub y_stride: u32,
    pub uv_stride: u32,
    pub format: u32,
    pub msg_id: u32,
    pub lock_firewall: bool,
    pub bypass_mn103_hook: bool,
    /// Optional artificial override of `STILL_WAIT_OUTER` to verify watchdog timeout handling!
    pub watchdog_outer_override: Option<u16>,
}

impl StillCaptureJob {
    /// True 16 MP (`4592×3448`) semi-planar NV16 job (`format = 3`) in SDRAM (`0x9100_0000` / `0x9200_0000`).
    pub fn true_16mp_nv16() -> Self {
        Self {
            src_y_mn103: 0x9100_0000,
            src_uv_mn103: 0x9200_0000,
            width: 4592,
            height: 3448,
            y_stride: 4608,
            uv_stride: 4608,
            format: 3,
            msg_id: 0xF806_0040,
            lock_firewall: false,
            bypass_mn103_hook: false,
            watchdog_outer_override: None,
        }
    }

    /// Post-shot review / screennail (`1440×1080`) line-interleaved YUV422 job (`format = 1`, `src_uv = 0`).
    pub fn screennail_1440x1080_line_yuv422() -> Self {
        Self {
            src_y_mn103: 0x9380_0000,
            src_uv_mn103: 0,
            width: 1440,
            height: 1080,
            y_stride: 1472,
            uv_stride: 0,
            format: 1,
            msg_id: 0xF806_0040,
            lock_firewall: false,
            bypass_mn103_hook: false,
            watchdog_outer_override: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StillCaptureReport {
    pub bypassed_arm: bool,
    pub timed_out: bool,
    pub arm_insns: u64,
    pub arm_estimated_seconds: f64,
    pub am33_elapsed_cycles: u64,
    pub am33_watchdog_budget_cycles: u64,
    pub iwup_calls: Vec<u32>,
    pub tslp_calls: Vec<u32>,
    pub stages_mask: u32,
    pub done_magic: u32,
    pub arm_status: u32,
    pub desc_words: [u32; 16],
    pub unlock_report: MemprotTransitionReport,
    pub relock_report: MemprotTransitionReport,
}

struct SharedArmHookState {
    cache: CacheCoherencyMonitor,
    memprot: UniPhierMemprotFirewall,
    drop_locked_writes: bool,
    locked_write_restore: Vec<(u64, Vec<u8>)>,
    block_insns: u64,
    count_blocks_enabled: bool,
    iwup_calls: Vec<u32>,
    tslp_calls: Vec<u32>,
    stop_task1_after_tslp_count: usize,
    ext_io_buf: [u8; STORM_CFG_BYTES],
}

pub struct Gm1CosimMachine {
    pub am33: Am33Runner,
    pub arm: ArmUnicorn,
    pub width: u32,
    pub height: u32,
    pub bpp: u32,
    pub stride: u32,
    pub photo_style: u8,
    pub fb_buffers_mn103: [u32; 2],
    pub active_fb_idx: usize,
    pub active_fb_mn103: u32,
    pub active_fb_arm: u32,
    state: Rc<RefCell<SharedArmHookState>>,
    patched_prog2_bytes: Vec<u8>,
    pub fn_on_input: u32,
    pub fn_render_osd: u32,
    pub fn_cold_start: u32,
    pub fn_load_cfg: u32,
    pub fn_save_cfg: u32,
    pub fn_sync_telemetry: u32,
    pub fn_tools_io: u32,
    pub fn_video_hook: u32,
    pub fn_ipc_dispatch: u32,
    pub fn_ipc_native_cb: u32,
}

impl Gm1CosimMachine {
    pub const SENTINEL_PC: u32 = 0x005F_FF00;
    pub const SP_TASK1: u32 = 0x0043_9640;
    pub const SP_IRQ: u32 = 0x0041_4000;
    pub const EXT_IO_STUB_ADDR: u32 = 0x005F_FE00;
    pub const ARM_ISR_NEST_ADDR: u64 = 0x002C_F984;

    /// Conservative Cortex-A9 effective throughput on SDRAM-backed imaging loops (`250 MIPS`)
    /// plus `240 MHz` AM33-2 clock used for time-coupled dual-CPU watchdog enforcement.
    pub const CORTEX_A9_EFFECTIVE_MIPS: f64 = 250_000_000.0;
    pub const AM33_CLOCK_HZ: f64 = 240_000_000.0;

    pub fn boot(paths: &ArtifactPaths) -> Result<Self, String> {
        Self::boot_with_geometry(paths, 720, 480, 4)
    }

    pub fn boot_with_geometry(
        paths: &ArtifactPaths,
        width: u32,
        height: u32,
        bpp: u32,
    ) -> Result<Self, String> {
        let mut prog = fs::read(&paths.prog_bin).map_err(|e| format!("read 00_program: {e}"))?;
        if prog.len() > BANK_PRESERVING_PREFIX {
            prog.truncate(BANK_PRESERVING_PREFIX);
        }
        let mut prog2 = fs::read(&paths.prog2_bin).map_err(|e| format!("read 02_program2: {e}"))?;
        patch_mn103_firmware(&mut prog, &mut prog2, &Mn103PatchOptions::cosim_stage6())?;

        let mut armcode =
            fs::read(&paths.armcode_bin).map_err(|e| format!("read 03_armcode: {e}"))?;
        let payload = fs::read(&paths.payload_bin).map_err(|e| format!("read gm1-payload: {e}"))?;
        patch_armcode_firmware(
            &mut armcode,
            &payload,
            ARM_CODE_CAVE_BASE,
            ARM_CODE_CAVE_MAX_BYTES,
            &[
                ArmHookKind::ColdBootInit,
                ArmHookKind::IpcRegister0x8013Poller,
            ],
        )?;

        let read_word = |idx: usize| -> u32 {
            let off = idx * 4;
            u32::from_le_bytes([
                payload[off],
                payload[off + 1],
                payload[off + 2],
                payload[off + 3],
            ])
        };
        let fn_on_input = read_word(4);
        let fn_render_osd = read_word(5);
        let fn_load_cfg = read_word(21);
        let fn_save_cfg = read_word(22);
        let fn_sync_telemetry = read_word(25);
        let fn_cold_start = read_word(30);
        let fn_tools_io = read_word(37);
        let fn_video_hook = read_word(43);
        let fn_ipc_dispatch = read_word(44);
        let fn_ipc_native_cb = read_word(45);

        let am33 = Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2)?;
        let mut arm = ArmUnicorn::new(&paths.repo_root)?;
        arm.enable_vfp().map_err(|e| e.to_string())?;

        // Map full bare-metal ARMv7-A + 16 MP still + shared `pool10` + OSD + IPC ring address spaces:
        // - `0x0000_0000..0x0060_0000`: stock `03_armcode` + `CODE_CAVE` + `.bss` + IRQ/Task1 stacks
        // - `0x3100_0000..0x32F0_0000`: true 16 MP (`4592×3448`, 15.9 MiB Y + 15.9 MiB UV) SDRAM window!
        // - `0x3310_0000..0x3320_0000`: `LUT_ARENA` + shared MN103<->ARM SDRAM mailboxes
        // - `0x3380_0000..0x33C0_0000`: screennail (`1440×1080`) still buffer window
        // - `0x3430_0000..0x3470_0000`: double-buffered 720×480 32-bit RGBA LCD OSD planes
        // - `0x93F0_0000..0x93F1_0000`: hardware UniPhier IPC ring & class-2 mask window
        // - `0x9C01_3000..0x9C01_4000`: UniPhier GIC / IPI ack MMIO window
        for (base, size) in [
            (0x0000_0000u64, 0x0060_0000usize),
            (0x3100_0000, 0x0200_0000),
            (0x3310_0000, 0x0010_0000),
            (0x3380_0000, 0x0040_0000),
            (0x3430_0000, 0x0040_0000),
            (0x93F0_0000, 0x0001_0000),
            (0x9C01_3000, 0x0000_1000),
        ] {
            arm.mem_map(base, size).map_err(|e| e.to_string())?;
        }
        arm.mem_write(0x0000_0000, &armcode)
            .map_err(|e| e.to_string())?;

        // Stub RTOS/MMIO leaf boundaries in `03_armcode` so stock `0x00024028` IPC ring poll,
        // `0x0002428a` handler registration, `0x0019bf08` `iwup_tsk`, and `0x000e1d30` `os_tslp_ms`
        // execute natively inside Unicorn.
        let thumb_ret0 = [0x00, 0x20, 0x70, 0x47]; // movs r0, #0; bx lr
        for addr in [
            0x0003_0AC8u64,
            0x0003_0AF2,
            0x0000_A040,
            0x000E_1D30,
            0x0000_60A8,
            0x0002_3D6C,
        ] {
            arm.mem_write(addr, &thumb_ret0)
                .map_err(|e| e.to_string())?;
        }
        // `0x0019_BF08` (`iwup_tsk`, ARM mode): `mov r0, #0; bx lr`
        arm.mem_write(
            0x0019_BF08,
            &[0x00, 0x00, 0xA0, 0xE3, 0x1E, 0xFF, 0x2F, 0xE1],
        )
        .map_err(|e| e.to_string())?;
        // `EXT_IO_STUB_ADDR` (ARM mode `bx lr`) for `ConfigIo` (`STORM1_EXT.BIN` read/write).
        arm.write_u32(Self::EXT_IO_STUB_ADDR as u64, 0xE12F_FF1E)
            .map_err(|e| e.to_string())?;
        // Booted RTOS task mode (`isr_nest = 0` at `0x002C_F984`, replacing pre-RTOS `0xF0F0_F0F0`).
        arm.write_u32(Self::ARM_ISR_NEST_ADDR, 0)
            .map_err(|e| e.to_string())?;

        let state = Rc::new(RefCell::new(SharedArmHookState {
            cache: CacheCoherencyMonitor::new(),
            memprot: UniPhierMemprotFirewall::default(),
            drop_locked_writes: true,
            locked_write_restore: Vec::new(),
            block_insns: 0,
            count_blocks_enabled: false,
            iwup_calls: Vec::new(),
            tslp_calls: Vec::new(),
            stop_task1_after_tslp_count: 1,
            ext_io_buf: ExtToolkit::default().encode(),
        }));

        // 1. L1 + 128 B UniPhier SSC L2 cache-coherency hooks (`0x00030AC8` inv, `0x00030AF2` clean+inv).
        {
            let st = Rc::clone(&state);
            arm.add_code_or_block_hook(UC_HOOK_CODE, 0x0003_0AC8, 0x0003_0AC8, move |ctx, _, _| {
                let r0 = ctx.reg_read_u32(UC_ARM_REG_R0);
                let r1 = ctx.reg_read_u32(UC_ARM_REG_R1);
                st.borrow_mut().cache.on_arm_invalidate(r0, r1);
            })
            .map_err(|e| e.to_string())?;
        }
        {
            let st = Rc::clone(&state);
            arm.add_code_or_block_hook(UC_HOOK_CODE, 0x0003_0AF2, 0x0003_0AF2, move |ctx, _, _| {
                let r0 = ctx.reg_read_u32(UC_ARM_REG_R0);
                let r1 = ctx.reg_read_u32(UC_ARM_REG_R1);
                st.borrow_mut().cache.on_arm_clean_invalidate(r0, r1);
            })
            .map_err(|e| e.to_string())?;
        }
        for (lo, hi) in CacheCoherencyMonitor::DEFAULT_TRACKED_RANGES {
            let st = Rc::clone(&state);
            arm.add_mem_hook(
                UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE,
                lo as u64,
                (hi - 1) as u64,
                move |ctx, access, addr, size, _| {
                    let pc = ctx.reg_read_u32(UC_ARM_REG_PC);
                    st.borrow_mut().cache.on_arm_mem_access(
                        access == UC_MEM_WRITE,
                        addr as u32,
                        size as u32,
                        pc,
                    );
                },
            )
            .map_err(|e| e.to_string())?;
        }

        // 2. UniPhier `0x9C02_A000` 2 MiB SDRAM hardware firewall write-drop monitor on still buffers.
        for (lo, hi) in [
            (0x3100_0000u64, 0x3300_0000u64),
            (0x3380_0000u64, 0x33C0_0000u64),
        ] {
            let st = Rc::clone(&state);
            arm.add_mem_hook(
                UC_HOOK_MEM_WRITE,
                lo,
                hi - 1,
                move |ctx, _, addr, size, _| {
                    let pc = ctx.reg_read_u32(UC_ARM_REG_PC);
                    let mut s = st.borrow_mut();
                    if !s.memprot.check_arm_write(addr as u32, size, pc) && s.drop_locked_writes {
                        let prev = ctx.mem_read(addr, size);
                        s.locked_write_restore.push((addr, prev));
                    }
                },
            )
            .map_err(|e| e.to_string())?;
        }

        // 3. Fast native Rust `UC_HOOK_BLOCK` instruction profiler over `CODE_CAVE` (`0x002D2000..0x00340000`).
        {
            let st = Rc::clone(&state);
            arm.add_code_or_block_hook(
                UC_HOOK_BLOCK,
                0x002D_2000,
                0x0034_0000,
                move |_, _, size| {
                    let mut s = st.borrow_mut();
                    if s.count_blocks_enabled {
                        s.block_insns += (size / 4) as u64;
                    }
                },
            )
            .map_err(|e| e.to_string())?;
        }

        // 4. µITRON `iwup_tsk` (`0x0019_BF08`) and `os_tslp_ms` (`0x000E_1D30`) hooks + `EXT_IO_STUB_ADDR`.
        {
            let st = Rc::clone(&state);
            arm.add_code_or_block_hook(UC_HOOK_CODE, 0x0019_BF08, 0x0019_BF08, move |ctx, _, _| {
                let tskid = ctx.reg_read_u32(UC_ARM_REG_R0);
                st.borrow_mut().iwup_calls.push(tskid);
            })
            .map_err(|e| e.to_string())?;
        }
        {
            let st = Rc::clone(&state);
            arm.add_code_or_block_hook(UC_HOOK_CODE, 0x000E_1D30, 0x000E_1D30, move |ctx, _, _| {
                let ms = ctx.reg_read_u32(UC_ARM_REG_R0);
                let should_stop = {
                    let mut s = st.borrow_mut();
                    s.tslp_calls.push(ms);
                    if s.tslp_calls.len() == 1 {
                        // Task 1 wakes from `os_tslp_ms`: reset instruction profiler right at wakeup!
                        s.block_insns = 0;
                        s.count_blocks_enabled = true;
                    }
                    s.tslp_calls.len() >= s.stop_task1_after_tslp_count
                };
                if should_stop {
                    ctx.emu_stop();
                }
            })
            .map_err(|e| e.to_string())?;
        }
        {
            let st = Rc::clone(&state);
            arm.add_code_or_block_hook(
                UC_HOOK_CODE,
                Self::EXT_IO_STUB_ADDR as u64,
                Self::EXT_IO_STUB_ADDR as u64,
                move |ctx, _, _| {
                    let is_write = ctx.reg_read_u32(UC_ARM_REG_R0);
                    let buf_ptr = ctx.reg_read_u32(UC_ARM_REG_R2) as u64;
                    let nbytes = ctx.reg_read_u32(UC_ARM_REG_R3) as usize;
                    if nbytes == STORM_CFG_BYTES {
                        let mut s = st.borrow_mut();
                        if is_write == 1 {
                            let bytes = ctx.mem_read(buf_ptr, STORM_CFG_BYTES);
                            s.ext_io_buf.copy_from_slice(&bytes);
                        } else {
                            ctx.mem_write(buf_ptr, &s.ext_io_buf);
                        }
                        ctx.reg_write_u32(UC_ARM_REG_R0, STORM_CFG_BYTES as u32);
                    } else {
                        ctx.reg_write_u32(UC_ARM_REG_R0, 0);
                    }
                },
            )
            .map_err(|e| e.to_string())?;
        }

        let fb_buffers_mn103 = [0x1430_0000u32, 0x1446_0000u32];
        let mut mach = Self {
            am33,
            arm,
            width,
            height,
            bpp,
            stride: width * bpp,
            photo_style: 1,
            fb_buffers_mn103,
            active_fb_idx: 0,
            active_fb_mn103: fb_buffers_mn103[0],
            active_fb_arm: fb_buffers_mn103[0] + 0x2000_0000,
            state,
            patched_prog2_bytes: prog2,
            fn_on_input,
            fn_render_osd,
            fn_cold_start,
            fn_load_cfg,
            fn_save_cfg,
            fn_sync_telemetry,
            fn_tools_io,
            fn_video_hook,
            fn_ipc_dispatch,
            fn_ipc_native_cb,
        };

        // Initialize stock ARM IPC handler table (`0x0000_607C`), register `0x8013 -> gm1_ipc_native_callback`
        // (`0x0002_428A`), run `gm1_cold_start()`, and publish initial `OSD1` descriptor from AM33-2!
        assert_eq!(
            mach.call_thumb(0x0000_607C, 0, 0, Self::SP_TASK1)
                .map_err(|e| e.to_string())?,
            0
        );
        assert_eq!(
            mach.call_thumb(0x0002_428A, 0x8013, mach.fn_ipc_native_cb, Self::SP_TASK1)
                .map_err(|e| e.to_string())?,
            0
        );
        assert_eq!(
            mach.call_arm(mach.fn_cold_start, 0, 0, 0, 0)
                .map_err(|e| e.to_string())?,
            0x5354_5231
        );
        mach.publish_osd_descriptor()?;
        Ok(mach)
    }

    fn flush_locked_write_restores(&mut self) -> Result<(), UcError> {
        let restores: Vec<(u64, Vec<u8>)> = {
            let mut s = self.state.borrow_mut();
            std::mem::take(&mut s.locked_write_restore)
        };
        for (addr, prev) in restores.into_iter().rev() {
            self.arm.mem_write(addr, &prev)?;
        }
        Ok(())
    }

    pub fn call_arm(
        &mut self,
        fn_addr: u32,
        r0: u32,
        r1: u32,
        r2: u32,
        r3: u32,
    ) -> Result<u32, UcError> {
        let cpsr = self.arm.reg_read_u32(UC_ARM_REG_CPSR)?;
        self.arm.reg_write_u32(UC_ARM_REG_CPSR, cpsr & !0x20)?;
        self.arm.reg_write_u32(UC_ARM_REG_SP, Self::SP_TASK1)?;
        self.arm.reg_write_u32(UC_ARM_REG_LR, Self::SENTINEL_PC)?;
        self.arm.reg_write_u32(UC_ARM_REG_R0, r0)?;
        self.arm.reg_write_u32(UC_ARM_REG_R1, r1)?;
        self.arm.reg_write_u32(UC_ARM_REG_R2, r2)?;
        self.arm.reg_write_u32(UC_ARM_REG_R3, r3)?;
        let res = self
            .arm
            .emu_start(fn_addr as u64, Self::SENTINEL_PC as u64, 0);
        self.flush_locked_write_restores()?;
        res?;
        self.arm.reg_read_u32(UC_ARM_REG_R0)
    }

    pub fn call_thumb(&mut self, fn_addr: u32, r0: u32, r1: u32, sp: u32) -> Result<u32, UcError> {
        self.arm.reg_write_u32(UC_ARM_REG_SP, sp)?;
        self.arm
            .reg_write_u32(UC_ARM_REG_LR, Self::SENTINEL_PC | 1)?;
        self.arm.reg_write_u32(UC_ARM_REG_R0, r0)?;
        self.arm.reg_write_u32(UC_ARM_REG_R1, r1)?;
        let res = self
            .arm
            .emu_start((fn_addr | 1) as u64, Self::SENTINEL_PC as u64, 0);
        self.flush_locked_write_restores()?;
        res?;
        self.arm.reg_read_u32(UC_ARM_REG_R0)
    }

    pub fn cache_violations(&self) -> Vec<monitors::CacheViolation> {
        self.state.borrow().cache.violations.clone()
    }

    pub fn cache_inv_count(&self) -> u64 {
        self.state.borrow().cache.inv_count
    }

    pub fn cache_cln_count(&self) -> u64 {
        self.state.borrow().cache.cln_count
    }

    pub fn mark_mn103_write(&mut self, addr: u32, len: u32) {
        self.state.borrow_mut().cache.mark_mn103_write(addr, len);
    }

    pub fn check_dma_read(&mut self, label: &str, addr: u32, len: u32) {
        self.state
            .borrow_mut()
            .cache
            .check_dma_read(label, addr, len);
    }

    pub fn memprot_violations(&self) -> Vec<monitors::MemprotViolation> {
        self.state.borrow().memprot.violations.clone()
    }

    pub fn clear_memprot_violations(&mut self) {
        self.state.borrow_mut().memprot.violations.clear();
    }

    pub fn is_memprot_locked(&self, mn103_addr: u32) -> bool {
        self.state.borrow().memprot.is_locked(mn103_addr)
    }

    pub fn set_block_counter_enabled(&mut self, enabled: bool) {
        let mut s = self.state.borrow_mut();
        if enabled {
            s.block_insns = 0;
        }
        s.count_blocks_enabled = enabled;
    }

    pub fn block_insns(&self) -> u64 {
        self.state.borrow().block_insns
    }

    /// Run one AM33-2 step with ARM's shared mailbox (`INPUT_MBOX`, `OSD_DESC`, `WE_HID`) and
    /// `photo_style` (`0x7010_1252`) automatically synchronized into MN103 SDRAM (and L1/L2 checked).
    pub fn run_am33_with_sync(
        &mut self,
        mut spec: Am33StepSpec,
    ) -> Result<am33::Am33StepResult, String> {
        self.state.borrow_mut().cache.check_dma_read(
            "mn103_mbox",
            ipc_layout::INPUT_MBOX_ARM_BASE,
            64,
        );
        let mbox = self
            .arm
            .mem_read(ipc_layout::INPUT_MBOX_ARM_BASE as u64, 64)
            .map_err(|e| e.to_string())?;
        let osd1 = self
            .arm
            .mem_read(ipc_layout::OSD_DESC_ARM_BASE as u64, 40)
            .map_err(|e| e.to_string())?;
        let mn103_osd_state = self
            .arm
            .mem_read(ipc_layout::MN103_OSD_STATE_ARM_BASE as u64, 16)
            .map_err(|e| e.to_string())?;

        spec.mem_writes
            .entry(0x7010_1252)
            .or_insert_with(|| vec![self.photo_style]);
        spec.mem_writes
            .entry(ipc_layout::OSD_DESC_MN103_BASE)
            .or_insert(osd1);
        spec.mem_writes
            .entry(ipc_layout::INPUT_MBOX_MN103_BASE)
            .or_insert(mbox);
        spec.mem_writes
            .entry(ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR)
            .or_insert(mn103_osd_state);
        self.am33.run(&spec)
    }

    pub fn publish_osd_descriptor(&mut self) -> Result<(), String> {
        let desc_addr = 0x700F_1000u32;
        let words: [u32; 8] = [
            0,
            6,
            self.active_fb_mn103,
            self.stride,
            0,
            0,
            self.width,
            self.height,
        ];
        let mut desc_bytes = Vec::with_capacity(32);
        for w in words {
            desc_bytes.extend_from_slice(&w.to_le_bytes());
        }
        let mut spec = Am33StepSpec::default();
        spec.mem_writes.insert(desc_addr, desc_bytes);
        spec.regs.insert(REG_A0, desc_addr);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_OSD_CALLER1_SITE);
        spec.stops
            .insert(MN103_AVIO_SET_GFX_SOURCE, "reached_avio".to_string());
        spec.stops
            .insert(MN103_OSD_CALLER1_RETURN, "suppressed".to_string());
        spec.dumps
            .insert("osd1".to_string(), (ipc_layout::OSD_DESC_MN103_BASE, 40));
        let res = self.run_am33_with_sync(spec)?;
        if res.stop != "reached_avio" && res.stop != "suppressed" {
            return Err(format!("unexpected OSD descriptor stop: {}", res.stop));
        }
        let osd1 = &res.dumps["osd1"];
        self.arm
            .mem_write(ipc_layout::OSD_DESC_ARM_BASE as u64, osd1)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::OSD_DESC_ARM_BASE, osd1.len() as u32);
        Ok(())
    }

    // --- Typed `StormConfig` & `ExtToolkit` Helpers (Zero Raw Byte Offsets!) ---

    pub fn read_storm_config(&mut self) -> Result<StormConfig, String> {
        let staging = ipc_layout::CFG_STAGING_ARM_BASE;
        let rc = self
            .call_arm(self.fn_save_cfg, staging, STORM_CFG_BYTES as u32, 0, 0)
            .map_err(|e| e.to_string())?;
        if rc != STORM_CFG_BYTES as u32 {
            return Err(format!("gm1_save_config returned {rc}"));
        }
        let raw = self
            .arm
            .mem_read(staging as u64, STORM_CFG_BYTES)
            .map_err(|e| e.to_string())?;
        StormConfig::decode(&raw).ok_or_else(|| "StormConfig::decode failed".to_string())
    }

    pub fn write_storm_config(&mut self, cfg: &StormConfig) -> Result<(), String> {
        let staging = ipc_layout::CFG_STAGING_ARM_BASE;
        let encoded = cfg.encode();
        self.arm
            .mem_write(staging as u64, &encoded)
            .map_err(|e| e.to_string())?;
        let rc = self
            .call_arm(self.fn_load_cfg, staging, STORM_CFG_BYTES as u32, 0, 0)
            .map_err(|e| e.to_string())?;
        if rc != 0 {
            return Err(format!("gm1_load_config returned {rc}"));
        }
        Ok(())
    }

    pub fn mutate_storm_config<F: FnOnce(&mut StormConfig)>(&mut self, f: F) -> Result<(), String> {
        let mut cfg = self.read_storm_config()?;
        f(&mut cfg);
        self.write_storm_config(&cfg)
    }

    pub fn read_ext_toolkit(&mut self) -> Result<ExtToolkit, String> {
        let rc = self
            .call_arm(self.fn_tools_io, Self::EXT_IO_STUB_ADDR, 3, 0, 0)
            .map_err(|e| e.to_string())?;
        if rc != 0 {
            return Err(format!("gm1_tools_io(save_ext=3) returned {rc}"));
        }
        let raw = self.state.borrow().ext_io_buf;
        ExtToolkit::decode(&raw).ok_or_else(|| "ExtToolkit::decode failed".to_string())
    }

    pub fn write_ext_toolkit(&mut self, ext: &ExtToolkit) -> Result<(), String> {
        self.state.borrow_mut().ext_io_buf = ext.encode();
        let rc = self
            .call_arm(self.fn_tools_io, Self::EXT_IO_STUB_ADDR, 2, 0, 0)
            .map_err(|e| e.to_string())?;
        if rc != 0 {
            return Err(format!("gm1_tools_io(load_ext=2) returned {rc}"));
        }
        Ok(())
    }

    pub fn mutate_ext_toolkit<F: FnOnce(&mut ExtToolkit)>(&mut self, f: F) -> Result<(), String> {
        let mut ext = self.read_ext_toolkit()?;
        f(&mut ext);
        self.write_ext_toolkit(&ext)
    }

    pub fn set_rtc_date(
        &mut self,
        year_since_2000: u32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
    ) -> Result<(), String> {
        let rtc = (year_since_2000 & 0x7F)
            | ((month & 0x0F) << 7)
            | ((day & 0x1F) << 11)
            | ((hour & 0x1F) << 16)
            | ((minute & 0x3F) << 21);
        let rc = self
            .call_arm(self.fn_sync_telemetry, 0, 0, rtc, 0)
            .map_err(|e| e.to_string())?;
        if rc != 0 {
            return Err(format!("sync_camera_telemetry returned {rc}"));
        }
        Ok(())
    }

    pub fn press_gpio_button(&mut self, btn: GpioButton) -> Result<GpioPressReport, String> {
        let (start_pc, end_pc, mask, _key) = btn.spec();
        let sp_addr = 0x700F_0000u32;
        let gpio_addr = 0x700F_2000u32;

        let mut spec = Am33StepSpec::default();
        spec.mem_writes
            .insert(gpio_addr, mask.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(sp_addr + 4, gpio_addr.to_le_bytes().to_vec());
        spec.regs.insert(REG_SP, sp_addr);
        spec.regs.insert(REG_PC, start_pc);
        spec.regs.insert(REG_A0, gpio_addr);
        spec.stops
            .insert(MN103_KEY_DISPATCH_TARGET, "stock_passthrough".to_string());
        spec.stops
            .insert(end_pc, "swallowed_by_gm_storm1".to_string());
        spec.dumps
            .insert("mbox".to_string(), (ipc_layout::INPUT_MBOX_MN103_BASE, 64));

        let res = self.run_am33_with_sync(spec)?;
        let mbox_out = &res.dumps["mbox"];
        self.arm
            .mem_write(ipc_layout::INPUT_MBOX_ARM_BASE as u64, mbox_out)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::INPUT_MBOX_ARM_BASE, 64);

        let arm_drawn = self
            .call_arm(self.fn_ipc_dispatch, 10, 0, 0, 0)
            .map_err(|e| e.to_string())?;
        let shell_active = self
            .arm
            .read_u32(ipc_layout::INPUT_MBOX_ARM_BASE as u64)
            .map_err(|e| e.to_string())?;
        let key_seq = self
            .arm
            .read_u32((ipc_layout::INPUT_MBOX_ARM_BASE + 8) as u64)
            .map_err(|e| e.to_string())?;

        Ok(GpioPressReport {
            am33_stop: res.stop,
            arm_drawn,
            shell_active,
            key_seq,
        })
    }

    pub fn press_and_release_gpio(&mut self, btn: GpioButton) -> Result<GpioReleaseReport, String> {
        let press = self.press_gpio_button(btn)?;
        let (_, _, _, key_code) = btn.spec();
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_D0, 0x0F00_0002);
        spec.regs.insert(REG_D1, (2u32 << 16) | (key_code as u32));
        spec.regs.insert(REG_A0, 0);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_KEY_SITE1);
        spec.stops
            .insert(MN103_KEY_DISPATCH_TARGET, "stock_passthrough".to_string());
        spec.stops
            .insert(MN103_KEY_SITE1_RETURN, "swallowed_by_gm_storm1".to_string());
        spec.dumps
            .insert("mbox".to_string(), (ipc_layout::INPUT_MBOX_MN103_BASE, 64));

        let res_rel = self.run_am33_with_sync(spec)?;
        let mbox_out = &res_rel.dumps["mbox"];
        self.arm
            .mem_write(ipc_layout::INPUT_MBOX_ARM_BASE as u64, mbox_out)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::INPUT_MBOX_ARM_BASE, 64);
        let _ = self
            .call_arm(self.fn_ipc_dispatch, 10, 0, 0, 0)
            .map_err(|e| e.to_string())?;
        let key_seq_after_release = self
            .arm
            .read_u32((ipc_layout::INPUT_MBOX_ARM_BASE + 8) as u64)
            .map_err(|e| e.to_string())?;
        Ok(GpioReleaseReport {
            press,
            release_stop: res_rel.stop,
            key_seq_after_release,
        })
    }

    pub fn press_raw_key(&mut self, key_code: u32) -> Result<GpioPressReport, String> {
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_D0, 0x0F00_0002);
        spec.regs.insert(REG_D1, key_code);
        spec.regs.insert(REG_A0, 0);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_KEY_SITE1);
        spec.stops
            .insert(MN103_KEY_DISPATCH_TARGET, "stock_passthrough".to_string());
        spec.stops
            .insert(MN103_KEY_SITE1_RETURN, "swallowed_by_gm_storm1".to_string());
        spec.dumps
            .insert("mbox".to_string(), (ipc_layout::INPUT_MBOX_MN103_BASE, 64));

        let res = self.run_am33_with_sync(spec)?;
        let mbox_out = &res.dumps["mbox"];
        self.arm
            .mem_write(ipc_layout::INPUT_MBOX_ARM_BASE as u64, mbox_out)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::INPUT_MBOX_ARM_BASE, 64);

        let arm_drawn = self
            .call_arm(self.fn_ipc_dispatch, 10, 0, 0, 0)
            .map_err(|e| e.to_string())?;
        let shell_active = self
            .arm
            .read_u32(ipc_layout::INPUT_MBOX_ARM_BASE as u64)
            .map_err(|e| e.to_string())?;
        let key_seq = self
            .arm
            .read_u32((ipc_layout::INPUT_MBOX_ARM_BASE + 8) as u64)
            .map_err(|e| e.to_string())?;

        Ok(GpioPressReport {
            am33_stop: res.stop,
            arm_drawn,
            shell_active,
            key_seq,
        })
    }

    pub fn press_live_edge(&mut self, edge_mask: u32) -> Result<LiveEdgeReport, String> {
        let btn_struct = 0x700F_3000u32;
        let mut btn_bytes = [0u8; 8];
        btn_bytes[4..8].copy_from_slice(&edge_mask.to_le_bytes());

        let mut spec = Am33StepSpec::default();
        spec.mem_writes.insert(btn_struct, btn_bytes.to_vec());
        spec.regs.insert(REG_A0, btn_struct);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_LIVE_KEYS_SITE);
        spec.stops
            .insert(MN103_LIVE_KEYS_TARGET, "stock_live_dispatch".to_string());
        spec.stops
            .insert(MN103_MENU_KEYS_TARGET, "menu_decoder".to_string());
        spec.stops
            .insert(MN103_LIVE_KEYS_RETURN, "swallowed_by_gm_storm1".to_string());
        spec.stops
            .insert(MN103_HW_DIAL_DISPATCH, "hw_dial_dispatch".to_string());
        spec.stops
            .insert(MN103_HW_ISO_NEXT, "hw_iso_next".to_string());
        spec.stops
            .insert(MN103_HW_ISO_PREV, "hw_iso_prev".to_string());
        spec.dumps
            .insert("mbox".to_string(), (ipc_layout::INPUT_MBOX_MN103_BASE, 64));

        let res = self.run_am33_with_sync(spec)?;
        let mbox_out = &res.dumps["mbox"];
        self.arm
            .mem_write(ipc_layout::INPUT_MBOX_ARM_BASE as u64, mbox_out)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::INPUT_MBOX_ARM_BASE, 64);

        let arm_drawn = self
            .call_arm(self.fn_ipc_dispatch, 10, 0, 0, 0)
            .map_err(|e| e.to_string())?;
        let shell_active = self
            .arm
            .read_u32(ipc_layout::INPUT_MBOX_ARM_BASE as u64)
            .map_err(|e| e.to_string())?;
        let key_seq = self
            .arm
            .read_u32((ipc_layout::INPUT_MBOX_ARM_BASE + 8) as u64)
            .map_err(|e| e.to_string())?;
        let hud_focus = self
            .arm
            .read_u32((ipc_layout::INPUT_MBOX_ARM_BASE + 48) as u64)
            .map_err(|e| e.to_string())?;

        Ok(LiveEdgeReport {
            edge_mask,
            am33_stop: res.stop,
            am33_regs: res.registers,
            arm_drawn,
            shell_active,
            key_seq,
            hud_focus,
        })
    }

    pub fn flip_stock_osd_buffer(&mut self, plane: u32) -> Result<OsdFlipReport, String> {
        let next_idx = 1 - self.active_fb_idx;
        let next_mn103 = self.fb_buffers_mn103[next_idx];
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_D0, 0);
        spec.regs.insert(REG_D1, plane);
        spec.regs.insert(REG_A1, next_mn103);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_OSD_FLIP1_SITE);
        spec.stops
            .insert(MN103_AVIO_CHANGE_GFX_ADDR, "flipped".to_string());
        spec.stops
            .insert(MN103_OSD_FLIP1_RETURN, "suppressed".to_string());
        spec.dumps
            .insert("osd1".to_string(), (ipc_layout::OSD_DESC_MN103_BASE, 40));

        let res = self.run_am33_with_sync(spec)?;
        let osd1 = &res.dumps["osd1"];
        self.arm
            .mem_write(ipc_layout::OSD_DESC_ARM_BASE as u64, osd1)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::OSD_DESC_ARM_BASE, osd1.len() as u32);

        if res.stop == "flipped" && plane == 6 {
            self.active_fb_idx = next_idx;
            self.active_fb_mn103 = next_mn103;
            self.active_fb_arm = next_mn103 + 0x2000_0000;
        }
        let osd1_src_addr = u32::from_le_bytes(osd1[12..16].try_into().unwrap());
        Ok(OsdFlipReport {
            stop: res.stop,
            plane,
            active_fb_mn103: self.active_fb_mn103,
            osd1_src_addr,
        })
    }

    pub fn tick_vsync_idle(&mut self) -> Result<VsyncIdleReport, String> {
        let fb_before = self.read_osd_fb()?;

        let mut draw_spec = Am33StepSpec::default();
        draw_spec.regs.insert(REG_SP, 0x700F_0000);
        draw_spec.regs.insert(REG_PC, MN103_OSD_DRAW_SITE);
        draw_spec
            .stops
            .insert(MN103_OSD_DRAW_TARGET, "stock_draw".to_string());
        draw_spec
            .stops
            .insert(MN103_OSD_DRAW_RETURN, "suppressed".to_string());
        let res_draw = self.run_am33_with_sync(draw_spec)?;

        let mut swap_spec = Am33StepSpec::default();
        swap_spec.regs.insert(REG_SP, 0x700F_0000);
        swap_spec.regs.insert(REG_PC, MN103_OSD_SWAP_SITE);
        swap_spec
            .stops
            .insert(MN103_OSD_SWAP_TARGET, "stock_swap".to_string());
        swap_spec
            .stops
            .insert(MN103_OSD_SWAP_RETURN, "stock_swap_ret".to_string());
        swap_spec
            .stops
            .insert(MN103_OSD_SWAP_SKIP_RETURN, "suppressed".to_string());
        let res_swap = self.run_am33_with_sync(swap_spec)?;

        let arm_ret = self
            .call_arm(self.fn_ipc_dispatch, 10, 0, 0, 0)
            .map_err(|e| e.to_string())?;
        let fb_after = self.read_osd_fb()?;
        Ok(VsyncIdleReport {
            draw_stop: res_draw.stop,
            swap_stop: res_swap.stop,
            arm_ret,
            fb_unchanged: fb_after == fb_before,
        })
    }

    pub fn advance_idle_ticks(&mut self, ticks: usize) -> Result<(), String> {
        for _ in 0..ticks {
            self.call_arm(self.fn_ipc_dispatch, 10, 0, 0, 0)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn load_storm1_cfg_via_stage4a(&mut self, cfg: &StormConfig) -> Result<u32, String> {
        let encoded = cfg.encode();
        self.arm
            .mem_write(ipc_layout::CFG_STAGING_ARM_BASE as u64, &encoded)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::CFG_STAGING_ARM_BASE, encoded.len() as u32);
        self.call_arm(
            self.fn_ipc_dispatch,
            8,
            ipc_layout::CFG_STAGING_MN103_BASE,
            0,
            0,
        )
        .map_err(|e| e.to_string())
    }

    pub fn publish_ae_telemetry(
        &mut self,
        tv_apex: u16,
        av_apex: u16,
        sv_apex: u16,
        ev_raw: u8,
        lens_av: u16,
        meter_thirds: i16,
    ) -> Result<AeTelemetryReport, String> {
        let parent = 0x700F_4000u32;
        let ctx = 0x700F_5000u32;
        let sp = 0x700F_0000u32;
        let mut spec = Am33StepSpec::default();
        spec.mem_writes
            .insert(sp + 0x58, ctx.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(ctx + 36, parent.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(parent + 0xA88, 1u32.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(parent + 0xAA4, 1u32.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(parent + 0xA8C, 0x0080u16.to_le_bytes().to_vec());
        let mut reply = [0u8; 8];
        reply[4..8].copy_from_slice(&ipc_layout::MAGIC_STR1.to_le_bytes());
        spec.mem_writes
            .insert(ipc_layout::IPC_MAILBOX_MN103_BASE, reply.to_vec());
        let mut av_tv = [0u8; 4];
        av_tv[0..2].copy_from_slice(&av_apex.to_le_bytes());
        av_tv[2..4].copy_from_slice(&tv_apex.to_le_bytes());
        spec.mem_writes.insert(0x700F_C70E, av_tv.to_vec());
        spec.mem_writes
            .insert(0x700F_C718, meter_thirds.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(0x700F_C724, sv_apex.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(0x7026_4F00, lens_av.to_le_bytes().to_vec());
        spec.mem_writes.insert(0x7010_2AFA, vec![ev_raw]);
        spec.regs.insert(REG_SP, sp);
        spec.regs.insert(REG_PC, MN103_BRIDGE_ADDR + 42);
        spec.stops
            .insert(MN103_CONSTRUCTOR_TAIL_RETURN, "bridge_tail".to_string());
        spec.stops
            .insert(MN103_NATIVE_BANKED_COPY, "bridge_apply_bank".to_string());
        spec.dumps
            .insert("osd1_ae".to_string(), (ipc_layout::OSD_DESC_MN103_BASE, 64));

        let res = self.run_am33_with_sync(spec)?;
        let osd1_ae = &res.dumps["osd1_ae"];
        self.arm
            .mem_write(ipc_layout::OSD_DESC_ARM_BASE as u64, osd1_ae)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::OSD_DESC_ARM_BASE, osd1_ae.len() as u32);
        let photo_style = u32::from_le_bytes(osd1_ae[36..40].try_into().unwrap());
        let tv_av = u32::from_le_bytes(osd1_ae[40..44].try_into().unwrap());
        let sv = u32::from_le_bytes(osd1_ae[44..48].try_into().unwrap());
        let lens_av_w = u32::from_le_bytes(osd1_ae[48..52].try_into().unwrap());
        let ev_encoded = u32::from_le_bytes(osd1_ae[52..56].try_into().unwrap());
        Ok(AeTelemetryReport {
            stop: res.stop,
            photo_style,
            tv_av,
            sv,
            lens_av: lens_av_w,
            ev_encoded,
        })
    }

    pub fn read_osd_fb(&mut self) -> Result<Vec<u8>, String> {
        let nbytes = (self.height * self.stride) as usize;
        self.state.borrow_mut().cache.check_dma_read(
            "lcdif_osd_dma",
            self.active_fb_arm,
            nbytes as u32,
        );
        self.arm
            .mem_read(self.active_fb_arm as u64, nbytes)
            .map_err(|e| e.to_string())
    }

    pub fn read_isp_bank(&mut self, slot_idx: usize) -> Result<Vec<u8>, String> {
        let addr = ipc_layout::ISP_LUT_BANK_ARM_BASE + (slot_idx as u32) * 0x900;
        self.state.borrow_mut().cache.check_dma_read(
            &format!("isp_lut_bank_{slot_idx}"),
            addr,
            2284,
        );
        self.arm
            .mem_read(addr as u64, 2284)
            .map_err(|e| e.to_string())
    }

    // --- Structural Check #1: Enclosing 60 Hz Parent OSD Loop + Real LCD VSYNC ISR ---

    pub fn run_parent_osd_60hz_sequence(
        &mut self,
        frames: &[OsdFrameInput],
        unhook_clut_hide_negative_control: bool,
    ) -> Result<Vec<OsdFrameTrace>, String> {
        const OSD_PRE_CLUT_POLICY: u32 = 0x402C_AF58;
        const OSD_PRE_CLUT_POLICY_RET: u32 = 0x402C_AF5D;
        const OSD_POST_PRE_CALL: u32 = 0x7BD2_5F72;
        const OSD_DIRTY_DRAW_ENTRY: u32 = 0x7BD2_5F8C;
        const OSD_IDLE_TAIL_ENTRY: u32 = 0x7BD2_6013;
        const OSD_TAIL_CALL_6A01: u32 = 0x7BD2_6029;
        const OSD_TAIL_AFTER_6A01: u32 = 0x7BD2_602E;
        const LCD_VSYNC_COMMIT_START: u32 = 0x7BC9_60E2;
        const LCD_VSYNC_COMMIT_END: u32 = 0x7BC9_61FA;

        let temp_dir = tempfile::Builder::new()
            .prefix("gm1-cosim-osd-p2-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let prog2_path = if unhook_clut_hide_negative_control {
            let mut p2 = self.patched_prog2_bytes.clone();
            let off = (MN103_OSD_CLUT_HIDE_SITE - 0x7BC0_0000) as usize;
            p2[off..off + 7].copy_from_slice(&[0xDD, 0x60, 0x8F, 0xFC, 0xFF, 0x00, 0x00]);
            let p = temp_dir.path().join("02_program2_unhooked_c17c.bin");
            fs::write(&p, p2).map_err(|e| e.to_string())?;
            p
        } else {
            self.am33.prog2_path.clone()
        };

        let mut state_dca4: Vec<u8> = vec![
            0x00, 0x01, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x80, 0x00,
            0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        ];
        let mut sh_plane6_63c4 = vec![0x80, 0x00, 0xA1, 0x11];
        let mut sh_64c4 = vec![0x80, 0x00, 0x80, 0x00];
        let mut sh_652c = vec![0x80, 0x00, 0x80, 0x00];
        let (mut hw_6d96, mut hw_6e42, mut hw_6e82) = (0x0080u16, 0x0080u16, 0x0080u16);
        let (mut dirty_c2e4, mut dirty_c2e8, mut dirty_c2f8) = (0u32, 0u32, 0u32);
        let (mut ec0c, mut ec10, mut ec34) = (0u32, 0u32, 0u32);
        let mut we_hid = self
            .arm
            .read_u32(ipc_layout::MN103_OSD_STATE_ARM_BASE as u64)
            .map_err(|e| e.to_string())?;
        let mut trace = Vec::with_capacity(frames.len());

        for frame in frames {
            let mbox = if let Some(sh) = frame.shell_override {
                let mut m = vec![0u8; 64];
                m[..4].copy_from_slice(&sh.to_le_bytes());
                m
            } else {
                self.state.borrow_mut().cache.check_dma_read(
                    "mn103_osd_input_mbox",
                    ipc_layout::INPUT_MBOX_ARM_BASE,
                    64,
                );
                self.arm
                    .mem_read(ipc_layout::INPUT_MBOX_ARM_BASE as u64, 64)
                    .map_err(|e| e.to_string())?
            };
            let playback_val: u32 = if frame.playback { 1 } else { 0xFFFF_FFFF };
            let sp0 = 0x700F_0000u32;

            // 1a. Step `0x402caf58 -> 0x402cc98a -> 0x7bd5c172 -> 0x7bd5c17c` (runs EVERY 60 Hz frame!).
            let mut s1 = Am33StepSpec::default();
            let mut disp_pair = Vec::with_capacity(8);
            disp_pair.extend_from_slice(&frame.disp_mode.to_le_bytes());
            disp_pair.extend_from_slice(&frame.disp_mode.to_le_bytes());
            s1.mem_writes.insert(0x7022_2878, disp_pair);
            s1.mem_writes
                .insert(ipc_layout::INPUT_MBOX_MN103_BASE, mbox.clone());
            s1.mem_writes.insert(
                ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR,
                we_hid.to_le_bytes().to_vec(),
            );
            s1.mem_writes
                .insert(MN103_OSD_PLAYBACK_FLAG, playback_val.to_le_bytes().to_vec());
            let mut ec_pair = Vec::with_capacity(8);
            ec_pair.extend_from_slice(&ec0c.to_le_bytes());
            ec_pair.extend_from_slice(&ec10.to_le_bytes());
            s1.mem_writes.insert(MN103_OSD_LAYER0_HIDE_FLAG, ec_pair);
            s1.regs.insert(REG_SP, sp0);
            s1.regs.insert(REG_PC, OSD_PRE_CLUT_POLICY);
            s1.stops
                .insert(OSD_PRE_CLUT_POLICY_RET, "clut_policy_done".to_string());
            s1.dumps
                .insert("ec".to_string(), (MN103_OSD_LAYER0_HIDE_FLAG, 8));
            s1.dumps.insert(
                "we_hid".to_string(),
                (ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR, 4),
            );
            let r1 = self.am33.run_with_prog2(&prog2_path, &s1)?;
            assert_eq!(r1.stop, "clut_policy_done");
            ec0c = u32::from_le_bytes(r1.dumps["ec"][0..4].try_into().unwrap());
            ec10 = u32::from_le_bytes(r1.dumps["ec"][4..8].try_into().unwrap());
            we_hid = u32::from_le_bytes(r1.dumps["we_hid"][0..4].try_into().unwrap());

            // Mirror MN103's uncached write to `INPUT_WE_HID_LAYER1` into ARM SDRAM + cache monitor
            // so any accidental 128 B L2 overlap with `INPUT_MBOX` is caught immediately!
            self.arm
                .write_u32(ipc_layout::MN103_OSD_STATE_ARM_BASE as u64, we_hid)
                .map_err(|e| e.to_string())?;
            self.state
                .borrow_mut()
                .cache
                .mark_mn103_write(ipc_layout::MN103_OSD_STATE_ARM_BASE, 4);

            // 1b. Step parent OSD dirty/idle branch `0x7bd25f72` (`dirty == 0` jumps to `0x7bd26013`, skipping Swap!).
            let mut s_branch = Am33StepSpec::default();
            let mut ec1c_bytes = vec![0u8; 8];
            ec1c_bytes[..4].copy_from_slice(&(u32::from(frame.dirty_ec1c)).to_le_bytes());
            s_branch.mem_writes.insert(0x7092_EC1C, ec1c_bytes);
            s_branch.regs.insert(REG_SP, sp0);
            s_branch.regs.insert(REG_PC, OSD_POST_PRE_CALL);
            s_branch
                .stops
                .insert(OSD_DIRTY_DRAW_ENTRY, "dirty_path".to_string());
            s_branch
                .stops
                .insert(OSD_IDLE_TAIL_ENTRY, "idle_skip_swap".to_string());
            let r_branch = self.am33.run_with_prog2(&prog2_path, &s_branch)?;

            if r_branch.stop == "dirty_path" {
                let mut s_sw = Am33StepSpec::default();
                s_sw.mem_writes
                    .insert(ipc_layout::INPUT_MBOX_MN103_BASE, mbox);
                s_sw.mem_writes.insert(
                    ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR,
                    we_hid.to_le_bytes().to_vec(),
                );
                s_sw.mem_writes
                    .insert(MN103_OSD_PLAYBACK_FLAG, playback_val.to_le_bytes().to_vec());
                let mut ec_in = Vec::with_capacity(8);
                ec_in.extend_from_slice(&ec0c.to_le_bytes());
                ec_in.extend_from_slice(&ec10.to_le_bytes());
                s_sw.mem_writes.insert(MN103_OSD_LAYER0_HIDE_FLAG, ec_in);
                s_sw.mem_writes
                    .insert(MN103_STOCK_MENU_HIDE_BYTE, vec![frame.stock_menu_hide]);
                s_sw.regs.insert(REG_SP, sp0);
                s_sw.regs.insert(REG_PC, MN103_OSD_SWAP_SITE);
                s_sw.stops
                    .insert(MN103_OSD_SWAP_TARGET, "swap_pass".to_string());
                s_sw.stops
                    .insert(MN103_OSD_SWAP_SKIP_RETURN, "swap_skip".to_string());
                s_sw.dumps
                    .insert("ec".to_string(), (MN103_OSD_LAYER0_HIDE_FLAG, 8));
                s_sw.dumps.insert(
                    "we_hid".to_string(),
                    (ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR, 4),
                );
                let r_sw = self.am33.run_with_prog2(&prog2_path, &s_sw)?;
                assert!(r_sw.stop == "swap_pass" || r_sw.stop == "swap_skip");
                ec0c = u32::from_le_bytes(r_sw.dumps["ec"][0..4].try_into().unwrap());
                ec10 = u32::from_le_bytes(r_sw.dumps["ec"][4..8].try_into().unwrap());
                we_hid = u32::from_le_bytes(r_sw.dumps["we_hid"][0..4].try_into().unwrap());
                self.arm
                    .write_u32(ipc_layout::MN103_OSD_STATE_ARM_BASE as u64, we_hid)
                    .map_err(|e| e.to_string())?;
                self.state
                    .borrow_mut()
                    .cache
                    .mark_mn103_write(ipc_layout::MN103_OSD_STATE_ARM_BASE, 4);
            } else {
                assert_eq!(r_branch.stop, "idle_skip_swap");
            }

            // 2. Step `0x7bd26029 -> 0x7bd26a01 -> 0x7bce098f` (shadow staging) + real LCD VSYNC ISR!
            let mut s_tail = Am33StepSpec::default();
            s_tail
                .mem_writes
                .insert(0x7092_63C4, sh_plane6_63c4.clone());
            s_tail.mem_writes.insert(0x7092_64C4, sh_64c4.clone());
            s_tail.mem_writes.insert(0x7092_652C, sh_652c.clone());
            let mut dlcd = Vec::with_capacity(8);
            dlcd.extend_from_slice(&dirty_c2e4.to_le_bytes());
            dlcd.extend_from_slice(&dirty_c2e8.to_le_bytes());
            s_tail.mem_writes.insert(0x7092_C2E4, dlcd);
            s_tail
                .mem_writes
                .insert(0x7092_C2F8, dirty_c2f8.to_le_bytes().to_vec());
            s_tail.mem_writes.insert(0x7092_DCA4, state_dca4.clone());
            let mut ec_tail = Vec::with_capacity(8);
            ec_tail.extend_from_slice(&ec0c.to_le_bytes());
            ec_tail.extend_from_slice(&ec10.to_le_bytes());
            s_tail
                .mem_writes
                .insert(MN103_OSD_LAYER0_HIDE_FLAG, ec_tail);
            s_tail
                .mem_writes
                .insert(0x7092_EC34, ec34.to_le_bytes().to_vec());
            s_tail.regs.insert(REG_SP, sp0);
            s_tail.regs.insert(REG_PC, OSD_TAIL_CALL_6A01);
            s_tail
                .stops
                .insert(OSD_TAIL_AFTER_6A01, "tail_done".to_string());
            s_tail.dumps.insert("sh_p6".to_string(), (0x7092_63C4, 4));
            s_tail.dumps.insert("sh0".to_string(), (0x7092_64C4, 4));
            s_tail.dumps.insert("sh1".to_string(), (0x7092_652C, 4));
            s_tail
                .dumps
                .insert("dirty_lcd".to_string(), (0x7092_C2E4, 8));
            s_tail
                .dumps
                .insert("dirty_p6".to_string(), (0x7092_C2F8, 4));
            s_tail
                .dumps
                .insert("dca4".to_string(), (0x7092_DCA4, state_dca4.len()));
            s_tail.dumps.insert("ec34".to_string(), (0x7092_EC34, 4));
            let r_tail = self.am33.run_with_prog2(&prog2_path, &s_tail)?;
            assert_eq!(r_tail.stop, "tail_done");
            sh_plane6_63c4 = r_tail.dumps["sh_p6"].clone();
            sh_64c4 = r_tail.dumps["sh0"].clone();
            sh_652c = r_tail.dumps["sh1"].clone();
            state_dca4 = r_tail.dumps["dca4"].clone();
            ec34 = u32::from_le_bytes(r_tail.dumps["ec34"][0..4].try_into().unwrap());
            dirty_c2e4 = u32::from_le_bytes(r_tail.dumps["dirty_lcd"][0..4].try_into().unwrap());
            dirty_c2e8 = u32::from_le_bytes(r_tail.dumps["dirty_lcd"][4..8].try_into().unwrap());
            dirty_c2f8 = u32::from_le_bytes(r_tail.dumps["dirty_p6"][0..4].try_into().unwrap());

            // 3. Real LCD VSYNC ISR (`0x7bc960e2..0x7bc961fa`) commits shadows into `0x9C01_6D96/6E42/6E82`!
            let flag_one_ptr = 0x700F_0100u32;
            let mut sp_ptrs = Vec::with_capacity(9 * 4);
            for _ in 0..9 {
                sp_ptrs.extend_from_slice(&flag_one_ptr.to_le_bytes());
            }
            let mut ones = Vec::with_capacity(6 * 4);
            for _ in 0..6 {
                ones.extend_from_slice(&1u32.to_le_bytes());
            }
            let mut s_vs = Am33StepSpec::default();
            s_vs.mem_writes.insert(sp0, sp_ptrs);
            s_vs.mem_writes.insert(flag_one_ptr, ones);
            s_vs.mem_writes.insert(0x7092_63C4, sh_plane6_63c4.clone());
            s_vs.mem_writes.insert(0x7092_64C4, sh_64c4.clone());
            s_vs.mem_writes.insert(0x7092_652C, sh_652c.clone());
            let mut dlcd2 = Vec::with_capacity(8);
            dlcd2.extend_from_slice(&dirty_c2e4.to_le_bytes());
            dlcd2.extend_from_slice(&dirty_c2e8.to_le_bytes());
            s_vs.mem_writes.insert(0x7092_C2E4, dlcd2);
            s_vs.mem_writes
                .insert(0x7092_C2F8, dirty_c2f8.to_le_bytes().to_vec());
            let mut p6_init = Vec::with_capacity(4);
            p6_init.extend_from_slice(&hw_6d96.to_le_bytes());
            p6_init.extend_from_slice(&0x11A1u16.to_le_bytes());
            s_vs.mem_writes.insert(0x9C01_6D96, p6_init);
            s_vs.mem_writes
                .insert(0x9C01_6E42, hw_6e42.to_le_bytes().to_vec());
            s_vs.mem_writes
                .insert(0x9C01_6E82, hw_6e82.to_le_bytes().to_vec());
            s_vs.regs.insert(REG_SP, sp0);
            s_vs.regs.insert(REG_PC, LCD_VSYNC_COMMIT_START);
            s_vs.stops
                .insert(LCD_VSYNC_COMMIT_END, "lcd_vsync_done".to_string());
            s_vs.dumps.insert("hw_6d96".to_string(), (0x9C01_6D96, 2));
            s_vs.dumps.insert("hw_6e42".to_string(), (0x9C01_6E42, 2));
            s_vs.dumps.insert("hw_6e82".to_string(), (0x9C01_6E82, 2));
            s_vs.dumps.insert("dirty_lcd".to_string(), (0x7092_C2E4, 8));
            s_vs.dumps.insert("dirty_p6".to_string(), (0x7092_C2F8, 4));
            let r_vs = self.am33.run_with_prog2(&prog2_path, &s_vs)?;
            assert_eq!(r_vs.stop, "lcd_vsync_done");
            hw_6d96 = u16::from_le_bytes(r_vs.dumps["hw_6d96"][0..2].try_into().unwrap());
            hw_6e42 = u16::from_le_bytes(r_vs.dumps["hw_6e42"][0..2].try_into().unwrap());
            hw_6e82 = u16::from_le_bytes(r_vs.dumps["hw_6e82"][0..2].try_into().unwrap());
            dirty_c2e4 = u32::from_le_bytes(r_vs.dumps["dirty_lcd"][0..4].try_into().unwrap());
            dirty_c2e8 = u32::from_le_bytes(r_vs.dumps["dirty_lcd"][4..8].try_into().unwrap());
            dirty_c2f8 = u32::from_le_bytes(r_vs.dumps["dirty_p6"][0..4].try_into().unwrap());

            trace.push(OsdFrameTrace {
                hw_plane6_rgba_6d96: hw_6d96,
                hw_plane2_histo_6e42: hw_6e42,
                hw_plane3_clut_6e82: hw_6e82,
                ec0c_hide_flag: ec0c,
                we_hid_layer1: we_hid,
            });
        }
        Ok(trace)
    }

    // --- Structural Checks #2 & #3: Real GIC IRQ (`FPEXC = 0`) + Time-Coupled 16 MP Watchdog ---

    pub fn seed_still_planes(
        &mut self,
        job: &StillCaptureJob,
        fill_highlights: bool,
    ) -> Result<(), String> {
        let y_arm = 0x3000_0000 + (job.src_y_mn103 & 0x0FFF_FFFF);
        let is_line_yuv422 = job.format == 1 && job.src_uv_mn103 == 0;
        let rows = job.height as usize;
        let ys = job.y_stride as usize;
        if is_line_yuv422 {
            let mut buf = vec![0u8; ys * rows * 2];
            for r in 0..rows {
                let y_off = (r * 2) * ys;
                let base_y = ((r * 5 + 72) & 0xFF) as u8;
                buf[y_off..y_off + ys].fill(base_y);
                if fill_highlights && (rows / 4..rows / 4 + 32.min(rows / 2)).contains(&r) {
                    let h0 = (ys / 3).min(ys);
                    let h1 = (h0 + 48).min(ys);
                    buf[y_off + h0..y_off + h1].fill(248);
                }
                // Odd rows are Panasonic signed-i8 CbCr (`0x00` = neutral grey).
            }
            self.arm
                .mem_write(y_arm as u64, &buf)
                .map_err(|e| e.to_string())?;
        } else {
            let mut y_buf = vec![112u8; ys * rows];
            if fill_highlights && rows >= 128 && ys >= 256 {
                for r in 64..96 {
                    y_buf[r * ys + 128..r * ys + 192].fill(248);
                }
            }
            self.arm
                .mem_write(y_arm as u64, &y_buf)
                .map_err(|e| e.to_string())?;
            if job.src_uv_mn103 != 0 {
                let uv_arm = 0x3000_0000 + (job.src_uv_mn103 & 0x0FFF_FFFF);
                let uvs = (if job.uv_stride >= job.width {
                    job.uv_stride
                } else {
                    job.y_stride
                }) as usize;
                let uv_buf = vec![0u8; uvs * rows]; // signed-i8 neutral chroma = 0x00
                self.arm
                    .mem_write(uv_arm as u64, &uv_buf)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn capture_still_realistic(
        &mut self,
        job: &StillCaptureJob,
    ) -> Result<StillCaptureReport, String> {
        let unlock_len = if job.width >= 2000 {
            0x01F0_0000
        } else {
            0x0040_0000
        };
        {
            let mut s = self.state.borrow_mut();
            s.memprot
                .set_range_locked(job.src_y_mn103, unlock_len, job.lock_firewall);
            if job.src_uv_mn103 != 0 {
                s.memprot
                    .set_range_locked(job.src_uv_mn103, unlock_len, job.lock_firewall);
            }
            // Protected `pool10` (`0x9300_0000`) stays locked so any stray touch is caught!
            s.memprot.set_range_locked(0x9300_0000, 0x0020_0000, true);
        }

        let outer_loops = job.watchdog_outer_override.unwrap_or(STILL_WAIT_OUTER) as u64;
        // Conservative AM33-2 cycle model: 1.5 cycles per `add -1, d3; bne -1` inner backoff iteration.
        let am33_watchdog_budget_cycles = (outer_loops * (STILL_WAIT_BACKOFF as u64) * 3) / 2;

        if job.bypass_mn103_hook {
            // Direct ARM grading check (e.g. negative-control firewall write-drop test).
            let mut desc = [0u8; 64];
            for (i, w) in [
                ipc_layout::MAGIC_YC51,
                job.src_y_mn103,
                job.y_stride,
                job.width,
                job.height,
                job.format,
                1u32,
            ]
            .into_iter()
            .enumerate()
            {
                desc[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
            }
            desc[48..52].copy_from_slice(&job.src_uv_mn103.to_le_bytes());
            desc[52..56].copy_from_slice(&job.uv_stride.to_le_bytes());
            desc[60..64].copy_from_slice(&1u32.to_le_bytes());
            self.arm
                .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, &desc)
                .map_err(|e| e.to_string())?;
            self.state
                .borrow_mut()
                .cache
                .mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
            let arm_status = self
                .call_arm(self.fn_ipc_dispatch, 11, 0, 0, 0)
                .map_err(|e| e.to_string())?;
            let after = self
                .arm
                .mem_read(ipc_layout::STILL_DESC_ARM_BASE as u64, 64)
                .map_err(|e| e.to_string())?;
            let mut desc_words = [0u32; 16];
            for (i, dst) in desc_words.iter_mut().enumerate() {
                *dst = u32::from_le_bytes(after[i * 4..(i + 1) * 4].try_into().unwrap());
            }
            return Ok(StillCaptureReport {
                bypassed_arm: false,
                timed_out: false,
                arm_insns: 0,
                arm_estimated_seconds: 0.0,
                am33_elapsed_cycles: 0,
                am33_watchdog_budget_cycles,
                iwup_calls: Vec::new(),
                tslp_calls: Vec::new(),
                stages_mask: desc_words[14],
                done_magic: desc_words[7],
                arm_status,
                desc_words,
                unlock_report: MemprotTransitionReport::default(),
                relock_report: MemprotTransitionReport::default(),
            });
        }

        // Phase 1: Execute real AM33-2 `0x7bd2e505 -> 0x4083_0C00`.
        let msg_addr = 0x700F_6000u32;
        let job_addr = 0x700F_6100u32;
        let mut job_buf = vec![0u8; 64];
        job_buf[12..16].copy_from_slice(&job.src_y_mn103.to_le_bytes());
        job_buf[16..20].copy_from_slice(&job.src_uv_mn103.to_le_bytes());
        job_buf[24..28].copy_from_slice(&job.width.to_le_bytes());
        job_buf[28..32].copy_from_slice(&job.height.to_le_bytes());
        job_buf[40..44].copy_from_slice(&job.y_stride.to_le_bytes());
        job_buf[48..52].copy_from_slice(&job.format.to_le_bytes());
        job_buf[52..56].copy_from_slice(&job.uv_stride.to_le_bytes());
        let mut msg_buf = Vec::with_capacity(12);
        msg_buf.extend_from_slice(&0u32.to_le_bytes());
        msg_buf.extend_from_slice(&job.msg_id.to_le_bytes());
        msg_buf.extend_from_slice(&job_addr.to_le_bytes());

        self.state.borrow_mut().cache.check_dma_read(
            "mn103_still_fx_active",
            ipc_layout::STILL_DESC_ARM_BASE,
            64,
        );
        let prev_desc = self
            .arm
            .mem_read(ipc_layout::STILL_DESC_ARM_BASE as u64, 64)
            .map_err(|e| e.to_string())?;
        let mut still_desc_init = vec![0u8; 64];
        still_desc_init[32..44].copy_from_slice(&prev_desc[32..44]);
        still_desc_init[60..64].copy_from_slice(&prev_desc[60..64]);
        let active_bank_bytes = self
            .arm
            .mem_read(ipc_layout::ACTIVE_BANK_ARM_ADDR as u64, 4)
            .map_err(|e| e.to_string())?;
        let mmio_in = self.state.borrow().memprot.export_am33_mmio_page(9);

        let build_s5_spec = |still_desc: Vec<u8>, mmio: Vec<u8>| -> Am33StepSpec {
            let mut s = Am33StepSpec {
                extra_maps: vec![
                    (0x93F0_1000, 0x0000_1000),
                    (0xB000_0000, 0x0100_0000),
                    (
                        UniPhierMemprotFirewall::MMIO_BASE,
                        UniPhierMemprotFirewall::MMIO_SIZE as u32,
                    ),
                ],
                ..Default::default()
            };
            s.mem_writes
                .insert(UniPhierMemprotFirewall::MMIO_BASE, mmio);
            s.mem_writes.insert(
                IPC_CLASS2_MASK_ADDR,
                IPC_SERVICE_0X8013_BIT.to_le_bytes().to_vec(),
            );
            s.mem_writes.insert(
                ipc_layout::ACTIVE_BANK_MN103_ADDR,
                active_bank_bytes.clone(),
            );
            s.mem_writes
                .insert(ipc_layout::STILL_DESC_MN103_BASE, still_desc);
            s.mem_writes.insert(msg_addr, msg_buf.clone());
            s.mem_writes.insert(job_addr, job_buf.clone());
            s.dumps
                .insert("desc".to_string(), (ipc_layout::STILL_DESC_MN103_BASE, 64));
            s.dumps
                .insert("ipc_pkt".to_string(), (ipc_layout::IPC_PKT_MN103_BASE, 12));
            s.dumps.insert(
                "mmio".to_string(),
                (
                    UniPhierMemprotFirewall::MMIO_BASE,
                    UniPhierMemprotFirewall::MMIO_SIZE,
                ),
            );
            s.dumps.insert("stack".to_string(), (0x700E_FF80, 0x100));
            s
        };

        let mut p1 = build_s5_spec(still_desc_init, mmio_in);
        p1.regs.insert(REG_A0, msg_addr);
        p1.regs.insert(REG_SP, 0x700F_0000);
        p1.regs.insert(REG_PC, MN103_STILL_JPEG40_CALL_SITE);
        p1.stops.insert(MN103_IPC_SEND, "ipc_send".to_string());
        p1.stops
            .insert(MN103_TASK27_SEND_MSG, "bypassed_arm".to_string());
        let r1 = self.am33.run(&p1)?;

        if r1.stop == "bypassed_arm" {
            let d1_desc = &r1.dumps["desc"];
            self.arm
                .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, d1_desc)
                .map_err(|e| e.to_string())?;
            self.state
                .borrow_mut()
                .cache
                .mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
            let mut desc_words = [0u32; 16];
            for (i, dst) in desc_words.iter_mut().enumerate() {
                *dst = u32::from_le_bytes(d1_desc[i * 4..(i + 1) * 4].try_into().unwrap());
            }
            return Ok(StillCaptureReport {
                bypassed_arm: true,
                timed_out: false,
                arm_insns: 0,
                arm_estimated_seconds: 0.0,
                am33_elapsed_cycles: 0,
                am33_watchdog_budget_cycles,
                iwup_calls: Vec::new(),
                tslp_calls: Vec::new(),
                stages_mask: 0,
                done_magic: 0,
                arm_status: 0,
                desc_words,
                unlock_report: MemprotTransitionReport::default(),
                relock_report: MemprotTransitionReport::default(),
            });
        }
        if r1.stop != "ipc_send" {
            return Err(format!("Phase 1 unexpected AM33 stop: {}", r1.stop));
        }

        // Verify AM33-2 IPC ABI (`0x8013`, `len=12`, `[11, 0, 0]`, `"YC51"` published before IPI).
        assert_eq!(r1.registers[REG_D0], 0x8013);
        assert_eq!(r1.registers[REG_D1], 12);
        assert_eq!(r1.registers[REG_A0], ipc_layout::IPC_PKT_MN103_BASE);
        assert_eq!(r1.registers[REG_A1], 0);
        let pkt = &r1.dumps["ipc_pkt"];
        assert_eq!(
            [
                u32::from_le_bytes(pkt[0..4].try_into().unwrap()),
                u32::from_le_bytes(pkt[4..8].try_into().unwrap()),
                u32::from_le_bytes(pkt[8..12].try_into().unwrap()),
            ],
            [11, 0, 0]
        );
        let d1_desc = &r1.dumps["desc"];
        assert_eq!(
            u32::from_le_bytes(d1_desc[0..4].try_into().unwrap()),
            ipc_layout::MAGIC_YC51
        );
        let unlock_report = self
            .state
            .borrow_mut()
            .memprot
            .apply_am33_mmio_dump(&r1.dumps["mmio"], 9);

        // Phase 2a: Real ARM GIC IRQ (`0x0002_4028`) with `*(0x002C_F984) = 1`, `SP_irq`,
        // **`FPEXC = 0`** (hardware trap on ANY VFP/NEON instruction!), and `D0..D31` + `FPSCR` canaries!
        self.arm
            .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, d1_desc)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);

        let mut canaries = [0u64; 32];
        for (i, slot) in canaries.iter_mut().enumerate() {
            let val = 0xDEAD_BEEF_CAFE_0000u64 | (i as u64);
            *slot = val;
            self.arm
                .reg_write_u64(UC_ARM_REG_D0 + (i as i32), val)
                .map_err(|e| e.to_string())?;
        }
        let fpscr_canary = 0x2000_0010u32;
        self.arm
            .reg_write_u32(UC_ARM_REG_FPSCR, fpscr_canary)
            .map_err(|e| e.to_string())?;

        // Enqueue the exact MN103 ring 0 packet at `0x93F0_1110` and arm `isr_nest = 1` + `FPEXC = 0`!
        let mut ring_hdr = Vec::with_capacity(8);
        ring_hdr.extend_from_slice(&768u32.to_le_bytes());
        ring_hdr.extend_from_slice(&0u16.to_le_bytes());
        ring_hdr.extend_from_slice(&16u16.to_le_bytes());
        let mut ring_msg = Vec::with_capacity(16);
        ring_msg.extend_from_slice(&0x8013u16.to_le_bytes());
        ring_msg.extend_from_slice(&12u16.to_le_bytes());
        ring_msg.extend_from_slice(pkt);
        self.arm
            .mem_write(0x93F0_1110, &ring_hdr)
            .map_err(|e| e.to_string())?;
        self.arm
            .mem_write(0x93F0_1118, &ring_msg)
            .map_err(|e| e.to_string())?;
        {
            let mut s = self.state.borrow_mut();
            s.iwup_calls.clear();
            s.tslp_calls.clear();
            s.stop_task1_after_tslp_count = 2;
        }
        self.arm
            .write_u32(Self::ARM_ISR_NEST_ADDR, 1)
            .map_err(|e| e.to_string())?;
        self.arm
            .reg_write_u32(UC_ARM_REG_FPEXC, 0x0000_0000)
            .map_err(|e| e.to_string())?;

        // Dispatch through stock `0x0002_4028` (`ipc_ring_poll` -> `0x00024376` -> `gm1_ipc_native_callback`)!
        self.call_thumb(0x0002_4028, 0, 0, Self::SP_IRQ)
            .map_err(|e| {
                format!("GIC IRQ 0x00024028 trapped (likely illegal VFP/NEON with FPEXC=0!): {e}")
            })?;

        let iwup_calls = self.state.borrow().iwup_calls.clone();
        if iwup_calls != [1] {
            return Err(format!(
                "Expected GIC IRQ to wake Task 1 via iwup_tsk(1), got iwup_calls={iwup_calls:?}"
            ));
        }
        let magic_after_irq = self
            .arm
            .read_u32(ipc_layout::STILL_DESC_ARM_BASE as u64)
            .map_err(|e| e.to_string())?;
        if magic_after_irq != ipc_layout::MAGIC_YC51 {
            return Err(
                "GIC IRQ must NOT grade YC51 on SP_irq — Task 1 owns VFP/NEON grading!".to_string(),
            );
        }

        // Re-enable FPEXC to verify all 32 NEON `D0..D31` + `FPSCR` canaries survived 100% untouched!
        self.arm
            .reg_write_u32(UC_ARM_REG_FPEXC, 0x4000_0000)
            .map_err(|e| e.to_string())?;
        let fpscr_after = self
            .arm
            .reg_read_u32(UC_ARM_REG_FPSCR)
            .map_err(|e| e.to_string())?;
        if fpscr_after != fpscr_canary {
            return Err(format!(
                "FPSCR clobbered in GIC IRQ: got 0x{fpscr_after:08x}, expected 0x{fpscr_canary:08x}"
            ));
        }
        for (i, &expected) in canaries.iter().enumerate() {
            let actual = self
                .arm
                .reg_read_u64(UC_ARM_REG_D0 + (i as i32))
                .map_err(|e| e.to_string())?;
            if actual != expected {
                return Err(format!(
                    "NEON register D{i} clobbered in GIC IRQ: got 0x{actual:016x}, expected 0x{expected:016x}"
                ));
            }
        }

        // Phase 2b: µITRON context switch exits GIC IRQ (`*(0x002C_F984) = 0`) and wakes Task 1
        // (`0x0000_7FB0` -> `task1_mailbox_loop` -> `grade_still_nv16` -> `os_tslp_ms`), while counting
        // exact ARMv7-A instructions!
        self.arm
            .write_u32(Self::ARM_ISR_NEST_ADDR, 0)
            .map_err(|e| e.to_string())?;
        {
            let mut s = self.state.borrow_mut();
            s.block_insns = 0;
            s.count_blocks_enabled = false;
        }
        let mut stack_frame = [0u8; 8];
        stack_frame[0..4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        stack_frame[4..8].copy_from_slice(&(Self::SENTINEL_PC | 1).to_le_bytes());
        self.arm
            .mem_write((Self::SP_TASK1 - 8) as u64, &stack_frame)
            .map_err(|e| e.to_string())?;
        self.arm
            .reg_write_u32(UC_ARM_REG_SP, Self::SP_TASK1 - 8)
            .map_err(|e| e.to_string())?;
        let task1_res = self
            .arm
            .emu_start((0x0000_7FB0 | 1) as u64, Self::SENTINEL_PC as u64, 0);
        self.flush_locked_write_restores()
            .map_err(|e| e.to_string())?;
        {
            self.state.borrow_mut().count_blocks_enabled = false;
        }
        task1_res.map_err(|e| format!("Task 1 mailbox wakeup failed: {e}"))?;

        let (arm_insns, tslp_calls) = {
            let mut s = self.state.borrow_mut();
            s.cache.check_dma_read(
                "mn103_still_desc_reply",
                ipc_layout::STILL_DESC_ARM_BASE,
                64,
            );
            (s.block_insns, s.tslp_calls.clone())
        };
        if tslp_calls.is_empty() {
            return Err("Task 1 failed to sleep via os_tslp_ms (0x000e1d30)!".to_string());
        }

        // Convert ARM instruction count + 16 MP SDRAM L2 bandwidth overhead into 240 MHz AM33-2 cycles!
        let dma_tax_seconds = if job.width >= 4000 { 0.025 } else { 0.003 };
        let arm_estimated_seconds =
            (arm_insns as f64) / Self::CORTEX_A9_EFFECTIVE_MIPS + dma_tax_seconds;
        let am33_elapsed_cycles = (arm_estimated_seconds * Self::AM33_CLOCK_HZ).ceil() as u64;
        let arm_finished_before_watchdog = am33_elapsed_cycles <= am33_watchdog_budget_cycles;

        let desc_after_arm = self
            .arm
            .mem_read(ipc_layout::STILL_DESC_ARM_BASE as u64, 64)
            .map_err(|e| e.to_string())?;

        // Phase 3: Time-coupled AM33-2 post-IPI `wait_loop`!
        // - If ARM finished within MN103's cycle budget, MN103 sees `"STR1"` (`desc_after_arm`) and exits immediately.
        // - If ARM exceeded MN103's cycle budget, `"STR1"` was NOT ready when MN103's watchdog expired:
        //   we withhold `"STR1"` (`d1_desc`, still `"YC51"`) and step AM33-2 with a small outer count
        //   through real `wait_loop` exhaustion to verify MN103 increments `cnt_21090` and clears `"YC51"`!
        let mmio_p3 = self.state.borrow().memprot.export_am33_mmio_page(9);
        let desc_for_mn103 = if arm_finished_before_watchdog {
            desc_after_arm.clone()
        } else {
            d1_desc.clone()
        };
        let mut p3 = build_s5_spec(desc_for_mn103, mmio_p3);
        p3.mem_writes.insert(0x700E_FF80, r1.dumps["stack"].clone());
        // `MN103_IPC_SEND` returns `d0 = 0` (`mov 0, d0; ret [d2,d3,a2,a3], 24` = `80 00 df f0 18`).
        p3.mem_writes
            .insert(MN103_IPC_SEND, vec![0x80, 0x00, 0xDF, 0xF0, 0x18]);
        if !arm_finished_before_watchdog {
            // Patch the 2-Immediate `STILL_WAIT_OUTER` / `STILL_WAIT_BACKOFF` inside `0x4083_0C00`
            // to `2 × 4` iterations so AM33-2 executes the exact real watchdog-expiry code path fast!
            let s5_blob = gm1_mn103::encode_still_hook(MN103_STILL_HOOK_ADDR);
            let outer_le = STILL_WAIT_OUTER.to_le_bytes();
            let backoff_le = STILL_WAIT_BACKOFF.to_le_bytes();
            if let Some(pos) = s5_blob
                .windows(3)
                .position(|w| w == [0x2D, outer_le[0], outer_le[1]])
            {
                p3.mem_writes
                    .insert(MN103_STILL_HOOK_ADDR + (pos as u32), vec![0x2D, 0x02, 0x00]);
            }
            if let Some(pos) = s5_blob
                .windows(3)
                .position(|w| w == [0x2C, backoff_le[0], backoff_le[1]])
            {
                p3.mem_writes
                    .insert(MN103_STILL_HOOK_ADDR + (pos as u32), vec![0x2C, 0x04, 0x00]);
            }
        }
        for (reg_idx, &val) in r1.registers.iter().enumerate().take(9) {
            p3.regs.insert(reg_idx, val);
        }
        p3.regs.insert(REG_PC, MN103_IPC_SEND);
        p3.stops
            .insert(MN103_TASK27_SEND_MSG, "reached_jpeg_dma".to_string());
        p3.budget = 200_000;
        let r3 = self.am33.run(&p3)?;
        if r3.stop != "reached_jpeg_dma" {
            return Err(format!("Phase 3 failed to reach 0x7bd30807: {}", r3.stop));
        }
        if r3.registers[REG_SP] != 0x700E_FFF8 {
            return Err(format!(
                "Stack imbalance entering 0x7bd30807: got SP=0x{:08x}, expected 0x700efff8",
                r3.registers[REG_SP]
            ));
        }

        let final_desc = &r3.dumps["desc"];
        self.arm
            .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, final_desc)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
        let relock_report = self
            .state
            .borrow_mut()
            .memprot
            .apply_am33_mmio_dump(&r3.dumps["mmio"], 9);

        let mut desc_words = [0u32; 16];
        for (i, dst) in desc_words.iter_mut().enumerate() {
            *dst = u32::from_le_bytes(final_desc[i * 4..(i + 1) * 4].try_into().unwrap());
        }
        let mut arm_words = [0u32; 16];
        for (i, dst) in arm_words.iter_mut().enumerate() {
            *dst = u32::from_le_bytes(desc_after_arm[i * 4..(i + 1) * 4].try_into().unwrap());
        }

        Ok(StillCaptureReport {
            bypassed_arm: false,
            timed_out: !arm_finished_before_watchdog,
            arm_insns,
            arm_estimated_seconds,
            am33_elapsed_cycles,
            am33_watchdog_budget_cycles,
            iwup_calls,
            tslp_calls,
            stages_mask: arm_words[14],
            done_magic: desc_words[7],
            arm_status: arm_words[11],
            desc_words,
            unlock_report,
            relock_report,
        })
    }

    /// Dual-CPU Stage 5 still capture harness supporting custom `y_init`, `ipc_class2_mask`,
    /// `ipc_send_rc` fault injection, pixel diff counting, and `0x9C02_A000` firewall inspection.
    pub fn capture_still_stage5_fast(
        &mut self,
        job: &Stage5FastJob,
    ) -> Result<Stage5FastReport, String> {
        let y_arm = 0x3000_0000 + (job.src_y_mn103 & 0x0FFF_FFFF);
        let is_line_yuv422 = job.fmt == 1 && job.src_uv_mn103 == 0;
        let y_bytes_len =
            (job.y_stride as usize) * (job.height as usize) * if is_line_yuv422 { 2 } else { 1 };
        let y_init: Vec<u8> = match &job.y_init {
            Some(buf) => {
                assert_eq!(buf.len(), y_bytes_len);
                buf.clone()
            }
            None => {
                let mut buf = vec![0u8; y_bytes_len];
                if is_line_yuv422 {
                    for r in 0..job.height as usize {
                        let y_off = (r * 2) * (job.y_stride as usize);
                        for c in 0..job.y_stride as usize {
                            buf[y_off + c] = ((r * 3 + c) & 0xFF) as u8;
                        }
                    }
                } else {
                    for r in 0..job.height as usize {
                        let y_off = r * (job.y_stride as usize);
                        for c in 0..job.y_stride as usize {
                            buf[y_off + c] = ((r * 3 + c) & 0xFF) as u8;
                        }
                    }
                }
                buf
            }
        };
        self.arm
            .mem_write(y_arm as u64, &y_init)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(y_arm, y_bytes_len as u32);

        let unlock_len = if job.width >= 2000 {
            0x00FA_0000
        } else {
            0x0020_0000
        };
        {
            let mut s = self.state.borrow_mut();
            s.memprot
                .set_range_locked(job.src_y_mn103, unlock_len, job.lock_firewall);
            if job.src_uv_mn103 != 0 {
                s.memprot
                    .set_range_locked(job.src_uv_mn103, unlock_len, job.lock_firewall);
            }
            s.memprot.set_range_locked(0x9300_0000, 0x0020_0000, true);
        }

        let msg_addr = 0x700F_6000u32;
        let job_addr = 0x700F_6100u32;
        let mut job_buf = vec![0u8; 64];
        job_buf[12..16].copy_from_slice(&job.src_y_mn103.to_le_bytes());
        job_buf[16..20].copy_from_slice(&job.src_uv_mn103.to_le_bytes());
        job_buf[24..28].copy_from_slice(&job.width.to_le_bytes());
        job_buf[28..32].copy_from_slice(&job.height.to_le_bytes());
        job_buf[40..44].copy_from_slice(&job.y_stride.to_le_bytes());
        job_buf[48..52].copy_from_slice(&job.fmt.to_le_bytes());
        job_buf[52..56].copy_from_slice(&job.uv_stride.to_le_bytes());
        let mut msg_buf = Vec::with_capacity(12);
        msg_buf.extend_from_slice(&0u32.to_le_bytes());
        msg_buf.extend_from_slice(&job.msg_id.to_le_bytes());
        msg_buf.extend_from_slice(&job_addr.to_le_bytes());

        let active_bank_bytes = self
            .arm
            .mem_read(ipc_layout::ACTIVE_BANK_ARM_ADDR as u64, 4)
            .map_err(|e| e.to_string())?;

        let build_spec = |still_desc: Vec<u8>, mmio: Vec<u8>| -> Am33StepSpec {
            let mut s = Am33StepSpec {
                extra_maps: vec![
                    (0x93F0_1000, 0x0000_1000),
                    (0xB000_0000, 0x0100_0000),
                    (
                        UniPhierMemprotFirewall::MMIO_BASE,
                        UniPhierMemprotFirewall::MMIO_SIZE as u32,
                    ),
                ],
                ..Default::default()
            };
            s.mem_writes
                .insert(UniPhierMemprotFirewall::MMIO_BASE, mmio);
            s.mem_writes.insert(
                IPC_CLASS2_MASK_ADDR,
                job.ipc_class2_mask.to_le_bytes().to_vec(),
            );
            s.mem_writes.insert(
                ipc_layout::ACTIVE_BANK_MN103_ADDR,
                active_bank_bytes.clone(),
            );
            s.mem_writes
                .insert(ipc_layout::STILL_DESC_MN103_BASE, still_desc);
            s.mem_writes.insert(msg_addr, msg_buf.clone());
            s.mem_writes.insert(job_addr, job_buf.clone());
            s.dumps
                .insert("desc".to_string(), (ipc_layout::STILL_DESC_MN103_BASE, 64));
            s.dumps
                .insert("ipc_pkt".to_string(), (ipc_layout::IPC_PKT_MN103_BASE, 12));
            s.dumps.insert(
                "mmio".to_string(),
                (
                    UniPhierMemprotFirewall::MMIO_BASE,
                    UniPhierMemprotFirewall::MMIO_SIZE,
                ),
            );
            s.dumps.insert("stack".to_string(), (0x700E_FF80, 0x100));
            s
        };

        let mut unlock_report = MemprotTransitionReport::default();
        let mut relock_report = MemprotTransitionReport::default();
        let desc_bytes: Vec<u8>;
        let ipc_pkt_bytes: Vec<u8>;
        let saved_regs: [u32; 10];
        let saved_stack: Vec<u8>;
        let phase1_stop: String;
        let phase1_steps: u64;

        if !job.bypass_mn103_unlock {
            let prev_desc = self
                .arm
                .mem_read(ipc_layout::STILL_DESC_ARM_BASE as u64, 64)
                .map_err(|e| e.to_string())?;
            let mut still_desc_init = vec![0u8; 64];
            still_desc_init[32..44].copy_from_slice(&prev_desc[32..44]);
            still_desc_init[60..64].copy_from_slice(&prev_desc[60..64]);
            let mmio_in = self.state.borrow().memprot.export_am33_mmio_page(9);
            let mut p1 = build_spec(still_desc_init, mmio_in);
            p1.regs.insert(REG_A0, msg_addr);
            p1.regs.insert(REG_SP, 0x700F_0000);
            p1.regs.insert(REG_PC, MN103_STILL_JPEG40_CALL_SITE);
            p1.stops.insert(MN103_IPC_SEND, "ipc_send".to_string());
            p1.stops
                .insert(MN103_TASK27_SEND_MSG, "bypassed_arm".to_string());
            let r1 = self.am33.run(&p1)?;
            phase1_stop = r1.stop.clone();
            phase1_steps = r1.steps;

            if r1.stop == "bypassed_arm" {
                let d1_desc = &r1.dumps["desc"];
                self.arm
                    .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, d1_desc)
                    .map_err(|e| e.to_string())?;
                self.state
                    .borrow_mut()
                    .cache
                    .mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
                let mut desc_words = [0u32; 16];
                for (i, dst) in desc_words.iter_mut().enumerate() {
                    *dst = u32::from_le_bytes(d1_desc[i * 4..(i + 1) * 4].try_into().unwrap());
                }
                let y_locked_after = self.is_memprot_locked(job.src_y_mn103);
                let pool10_still_locked = self.is_memprot_locked(0x9300_0000);
                return Ok(Stage5FastReport {
                    am33_phase1_stop: phase1_stop,
                    am33_phase1_steps: phase1_steps,
                    arm_status: None,
                    done_magic: 0,
                    stages: 0,
                    changed_bytes: 0,
                    unlock_report,
                    relock_report,
                    phase3_stop: "skipped".to_string(),
                    phase3_steps: 0,
                    desc_words,
                    y_locked_after,
                    pool10_still_locked,
                    y_after: y_init,
                });
            }
            if r1.stop != "ipc_send" {
                return Err(format!("Unexpected Phase 1 stop: {}", r1.stop));
            }
            assert_eq!(r1.registers[REG_D0], 0x8013);
            assert_eq!(r1.registers[REG_D1], 12);
            assert_eq!(r1.registers[REG_A0], ipc_layout::IPC_PKT_MN103_BASE);
            assert_eq!(r1.registers[REG_A1], 0);
            let pkt = &r1.dumps["ipc_pkt"];
            assert_eq!(
                [
                    u32::from_le_bytes(pkt[0..4].try_into().unwrap()),
                    u32::from_le_bytes(pkt[4..8].try_into().unwrap()),
                    u32::from_le_bytes(pkt[8..12].try_into().unwrap()),
                ],
                [11, 0, 0]
            );
            assert_eq!(
                u32::from_le_bytes(r1.dumps["desc"][0..4].try_into().unwrap()),
                ipc_layout::MAGIC_YC51
            );
            unlock_report = self
                .state
                .borrow_mut()
                .memprot
                .apply_am33_mmio_dump(&r1.dumps["mmio"], 9);
            desc_bytes = r1.dumps["desc"].clone();
            ipc_pkt_bytes = pkt.clone();
            saved_regs = r1.registers;
            saved_stack = r1.dumps["stack"].clone();
        } else {
            let mut d = vec![0u8; 64];
            for (i, w) in [
                ipc_layout::MAGIC_YC51,
                job.src_y_mn103,
                job.y_stride,
                job.width,
                job.height,
                job.fmt,
                1u32,
            ]
            .into_iter()
            .enumerate()
            {
                d[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
            }
            d[48..52].copy_from_slice(&job.src_uv_mn103.to_le_bytes());
            d[52..56].copy_from_slice(&job.uv_stride.to_le_bytes());
            let fx_flag = self
                .arm
                .mem_read((ipc_layout::STILL_DESC_ARM_BASE + 60) as u64, 4)
                .map_err(|e| e.to_string())?;
            d[60..64].copy_from_slice(&fx_flag);
            desc_bytes = d;
            let mut pkt = Vec::with_capacity(12);
            pkt.extend_from_slice(&11u32.to_le_bytes());
            pkt.extend_from_slice(&0u32.to_le_bytes());
            pkt.extend_from_slice(&0u32.to_le_bytes());
            ipc_pkt_bytes = pkt;
            saved_regs = [0u32; 10];
            saved_stack = Vec::new();
            phase1_stop = "bypassed_mn103".to_string();
            phase1_steps = 0;
        }

        // Phase 2: ARM `gm1_ipc_native_callback(&[11, 0, 0], 12)`.
        self.arm
            .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, &desc_bytes)
            .map_err(|e| e.to_string())?;
        self.state
            .borrow_mut()
            .cache
            .mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
        let (arm_status, desc_after_arm) = if job.ipc_send_rc >= 0 {
            let arm_ipc_ring_stack = 0x0041_E000u32;
            self.arm
                .mem_write(arm_ipc_ring_stack as u64, &ipc_pkt_bytes)
                .map_err(|e| e.to_string())?;
            let status = self
                .call_arm(self.fn_ipc_native_cb, arm_ipc_ring_stack, 12, 0, 0)
                .map_err(|e| e.to_string())?;
            self.state.borrow_mut().cache.check_dma_read(
                "mn103_still_desc",
                ipc_layout::STILL_DESC_ARM_BASE,
                64,
            );
            let after = self
                .arm
                .mem_read(ipc_layout::STILL_DESC_ARM_BASE as u64, 64)
                .map_err(|e| e.to_string())?;
            (Some(status), after)
        } else {
            (None, desc_bytes.clone())
        };
        let done_magic = u32::from_le_bytes(desc_after_arm[28..32].try_into().unwrap());
        let stages = u32::from_le_bytes(desc_after_arm[56..60].try_into().unwrap());

        // Phase 3: AM33-2 returns from `MN103_IPC_SEND` with `d0 = ipc_send_rc` and reaches `0x7bd30807`.
        let mut phase3_stop = "skipped".to_string();
        let mut phase3_steps = 0u64;
        let mut final_desc = desc_after_arm.clone();
        if !job.bypass_mn103_unlock {
            let mmio_p3 = self.state.borrow().memprot.export_am33_mmio_page(9);
            let mut p3 = build_spec(desc_after_arm, mmio_p3);
            p3.mem_writes.insert(0x700E_FF80, saved_stack);
            p3.mem_writes.insert(
                MN103_IPC_SEND,
                vec![0x80, (job.ipc_send_rc & 0xFF) as u8, 0xDF, 0xF0, 0x18],
            );
            for (idx, &val) in saved_regs.iter().enumerate().take(9) {
                p3.regs.insert(idx, val);
            }
            p3.regs.insert(REG_PC, MN103_IPC_SEND);
            p3.stops
                .insert(MN103_TASK27_SEND_MSG, "reached_jpeg_dma".to_string());
            let r3 = self.am33.run(&p3)?;
            phase3_stop = r3.stop.clone();
            phase3_steps = r3.steps;
            if phase3_stop != "reached_jpeg_dma" {
                return Err(format!("Phase 3 failed to reach 0x7bd30807: {phase3_stop}"));
            }
            if r3.registers[REG_SP] != 0x700E_FFF8 {
                return Err(format!(
                    "Stack imbalance entering 0x7bd30807: got SP=0x{:08x}, expected 0x700efff8",
                    r3.registers[REG_SP]
                ));
            }
            final_desc = r3.dumps["desc"].clone();
            self.arm
                .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, &final_desc)
                .map_err(|e| e.to_string())?;
            self.state
                .borrow_mut()
                .cache
                .mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
            relock_report = self
                .state
                .borrow_mut()
                .memprot
                .apply_am33_mmio_dump(&r3.dumps["mmio"], 9);
        }

        let y_after = self
            .arm
            .mem_read(y_arm as u64, y_bytes_len)
            .map_err(|e| e.to_string())?;
        let changed_bytes = y_init
            .iter()
            .zip(y_after.iter())
            .filter(|(a, b)| a != b)
            .count();
        let mut desc_words = [0u32; 16];
        for (i, dst) in desc_words.iter_mut().enumerate() {
            *dst = u32::from_le_bytes(final_desc[i * 4..(i + 1) * 4].try_into().unwrap());
        }
        let y_locked_after = self.is_memprot_locked(job.src_y_mn103);
        let pool10_still_locked = self.is_memprot_locked(0x9300_0000);
        Ok(Stage5FastReport {
            am33_phase1_stop: phase1_stop,
            am33_phase1_steps: phase1_steps,
            arm_status,
            done_magic,
            stages,
            changed_bytes,
            unlock_report,
            relock_report,
            phase3_stop,
            phase3_steps,
            desc_words,
            y_locked_after,
            pool10_still_locked,
            y_after,
        })
    }
}
