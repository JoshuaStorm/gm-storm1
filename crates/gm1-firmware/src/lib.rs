#![cfg_attr(target_os = "none", no_std)]

//! `#![no_std]` ARMv7-A C-ABI entry points, cache flush, OSD renderer, and LUT runtime for DMC-GM1.

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

mod camera;
pub mod gm1_isp_lut;
mod peaking;
pub mod stage6_hud;
pub use camera::*;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, Ordering};

/// All stateful dispatch entries share scratch space. Never wait for a preempted
/// owner on the camera's RTOS. The caller must retry the whole operation.
pub const BUSY: u32 = 0xffff_fffe;
static IN_USE: AtomicBool = AtomicBool::new(false);
struct RuntimeLease(&'static AtomicBool);
impl RuntimeLease {
    fn acquire() -> Option<Self> {
        Self::try_lock(&IN_USE)
    }
    fn try_lock(flag: &'static AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self(flag))
    }
}
impl Drop for RuntimeLease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn valid_span(ptr: *const u8, len: usize) -> bool {
    !ptr.is_null() && len <= isize::MAX as usize && (ptr as usize).checked_add(len).is_some()
}

fn valid_frame(ptr: *const u8, width: usize, height: usize) -> bool {
    width.is_multiple_of(2)
        && width <= 8192
        && height <= 8192
        && valid_span(ptr, width * height * 2)
}

fn disjoint(a: usize, n: usize, b: usize, m: usize) -> bool {
    match (a.checked_add(n), b.checked_add(m)) {
        (Some(end_a), Some(end_b)) => end_a <= b || end_b <= a,
        _ => false,
    }
}

const OSD_BYTES: usize = OSD_WIDTH as usize * OSD_HEIGHT as usize * 4;
fn valid_osd(ptr: *mut u32) -> bool {
    ptr.is_aligned() && valid_span(ptr.cast(), OSD_BYTES)
}
fn valid_banks(shaper: *mut u16, residual: *mut u16) -> bool {
    !shaper.is_null()
        && !residual.is_null()
        && shaper.is_aligned()
        && residual.is_aligned()
        && disjoint(
            shaper as usize,
            6 * SHAPER_LEN,
            residual as usize,
            6 * RESIDUAL_SIZE.pow(3),
        )
}

use core::ptr::addr_of_mut;

use embedded_graphics_core::{
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Size},
    pixelcolor::Rgb888,
    prelude::RgbColor,
    primitives::{PointsIter, Rectangle},
    Pixel,
};
use gm1_hal::CacheControl;
use gm1_lut::pipeline::{
    apply_mode_b_yuyv, bake_grade_33, bake_working_lut, fit_hybrid_isp_into, HybridIspLut,
    LutParams, RESIDUAL_SIZE, SHAPER_LEN,
};
use gm1_lut::{
    adapt_cloned_neural_head, apply_date_stamp_yuyv, apply_glitch_rack_yuyv, apply_glitch_yuyv,
    apply_grain_yuyv, apply_halation_yuyv, apply_light_leak_yuyv, apply_mode_b17_yuyv,
    apply_neural_look_yuyv, apply_retro_dither_yuyv, downsample_33_to_17, extract_oklab_stats_yuyv,
    generate_recipe_lut_33, load_custom_neural_model, parse_any_lut_into_33,
    synthesize_color_clone_lut33_into, DateStampMode, FilmRecipe, GlitchConfig, GlitchMode,
    GrainAlgorithm, GrainConfig, GrainSize, GrainStrength, HalationMode, LightLeakMode, Lut3DQ12,
    LutEngineMode, NeuralLookMode, OklabStats, RetroDitherMode, StampDate, L1_LUT_ENTRIES,
    WORKING_LUT_ENTRIES, WORKING_LUT_SIZE,
};
use gm1_ui_core::{
    ActiveScreen, FocusPeakingMode, HardwareEvent, PhysicalButton, ShellMode, StormConfig,
    UiController, UiSideEffect, STORM_CFG_BYTES,
};
use gm1_ui_theme::{MinimalHighContrastTheme, ThemeRenderer, OSD_HEIGHT, OSD_WIDTH};

/// ARMv7-A cache line size (32 bytes on Cortex-A9 / ARMv7-A).
pub const DCACHE_LINE_BYTES: usize = 32;

/// Magic signature `"STR1"` at the start of the GM-STORM1 dispatch table.
pub const DISPATCH_MAGIC: u32 = 0x5354_5231;

/// Fixed C-ABI dispatch header placed at the start of `CODE_CAVE` (`0x002d2000`).
#[repr(C)]
pub struct DispatchTable {
    pub magic: u32,
    pub entry: extern "C" fn() -> u32,
    pub clean_dcache: unsafe extern "C" fn(*const u8, usize),
    pub upload_identity_isp_lut: unsafe extern "C" fn(*mut u16, *mut u16) -> u32,
    pub on_input_event: extern "C" fn(u32, i32, i32) -> u32,
    pub render_osd_frame: unsafe extern "C" fn(*mut u32) -> u32,
    pub process_yuv_capture: unsafe extern "C" fn(*mut u8, usize) -> u32,
    pub benchmark_slider_rebake: unsafe extern "C" fn(*mut u16, *mut u16, u8, i8) -> u32,
    pub apply_grain_yuyv: unsafe extern "C" fn(*mut u8, usize, usize, u32) -> u32,
    pub slider_preview_10: unsafe extern "C" fn(*mut u16, *mut u16, u8, i8) -> u32,
    pub hook_touch_hitbox: extern "C" fn(i32, i32) -> u32,
    pub hook_pre_jpeg_yuv: unsafe extern "C" fn(*mut u8, usize) -> u32,
    pub apply_mode_b17_yuyv: unsafe extern "C" fn(*mut u8, usize) -> u32,
    pub apply_halation_yuyv: unsafe extern "C" fn(*mut u8, usize, usize, u32) -> u32,
    pub apply_light_leak_yuyv: unsafe extern "C" fn(*mut u8, usize, usize, u32, u32) -> u32,
    pub apply_glitch_rack_yuyv: unsafe extern "C" fn(*mut u8, usize, usize, u32, u32) -> u32,
    pub apply_retro_dither_yuyv: unsafe extern "C" fn(*mut u8, usize, usize, u32) -> u32,
    pub clone_look_from_yuyv: unsafe extern "C" fn(*const u8, usize) -> u32,
    pub apply_neural_look_yuyv: unsafe extern "C" fn(*mut u8, usize, usize, u32) -> u32,
    pub apply_date_stamp_yuyv: unsafe extern "C" fn(*mut u8, usize, usize, u32) -> u32,
    pub process_still_frame_yuyv: unsafe extern "C" fn(*mut u8, usize, usize) -> u32,
    pub load_config_bytes: unsafe extern "C" fn(*const u8, usize) -> u32,
    pub save_config_bytes: unsafe extern "C" fn(*mut u8, usize) -> u32,
    pub load_lut_file_bytes: unsafe extern "C" fn(*const u8, usize, u32) -> u32,
    pub load_neural_model_bytes: unsafe extern "C" fn(*const u8, usize) -> u32,
    pub sync_camera_telemetry: extern "C" fn(u32, u32, u32) -> u32,
    pub tick_live_view: extern "C" fn() -> u32,
    pub render_focus_peaking_osd: unsafe extern "C" fn(*const u8, *mut u32, usize, usize) -> u32,
    pub update_histogram_yuyv: unsafe extern "C" fn(*const u8, usize, usize) -> u32,
    pub sync_hud_sensors: extern "C" fn(u32, u32, i32) -> u32,
    pub cold_start: unsafe extern "C" fn() -> u32,
    pub live_frame: unsafe extern "C" fn(*const LiveFrame) -> u32,
    pub config_io: unsafe extern "C" fn(Option<ConfigIo>, u32) -> u32,
    pub capture_frame: unsafe extern "C" fn(*const CameraFrame) -> u32,
    pub save_slot: unsafe extern "C" fn(Option<SlotIo>, u32, *mut u8, usize) -> u32,
    pub restore_slot: unsafe extern "C" fn(Option<ConfigIo>, *mut u8, usize) -> u32,
    pub preview_frame: unsafe extern "C" fn(*const CameraFrame) -> u32,
    pub tools_io: unsafe extern "C" fn(Option<ConfigIo>, u32) -> u32,
    pub audio_level: extern "C" fn(u32) -> u32,
    pub bracket: unsafe extern "C" fn(*const CameraFrame, *const CameraFrame, u32) -> u32,
    pub shot_metadata: unsafe extern "C" fn(*mut u8, usize) -> u32,
    pub snap_position: unsafe extern "C" fn(*const u16, usize) -> u32,
    pub capture_to_sink: unsafe extern "C" fn(*const CameraFrame, u32, Option<CaptureSink>) -> u32,
    pub video_hook: unsafe extern "C" fn(
        u32,
        *const CameraFrame,
        Option<VideoFrameSink>,
        *mut VideoStats,
    ) -> u32,
    pub ipc_dispatch: unsafe extern "C" fn(u32, u32) -> u32,
    pub ipc_native_callback: unsafe extern "C" fn(*const u32, u32) -> u32,
}

#[cfg(target_pointer_width = "32")]
const _: () = assert!(core::mem::size_of::<DispatchTable>() == 184);

#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".rodata.gm1_dispatch")]
pub static GM1_DISPATCH: DispatchTable = DispatchTable {
    magic: DISPATCH_MAGIC,
    entry: gm1_storm1_entry,
    clean_dcache: gm1_clean_dcache_range,
    upload_identity_isp_lut: gm1_upload_identity_isp_lut,
    on_input_event: gm1_on_input_event,
    render_osd_frame: gm1_render_osd_frame,
    process_yuv_capture: gm1_process_yuv_capture,
    benchmark_slider_rebake: gm1_benchmark_slider_rebake,
    apply_grain_yuyv: gm1_apply_grain_yuyv,
    slider_preview_10: gm1_slider_preview_10,
    hook_touch_hitbox: gm1_hook_touch_hitbox,
    hook_pre_jpeg_yuv: gm1_hook_pre_jpeg_yuv,
    apply_mode_b17_yuyv: gm1_apply_mode_b17_yuyv,
    apply_halation_yuyv: gm1_apply_halation_yuyv,
    apply_light_leak_yuyv: gm1_apply_light_leak_yuyv,
    apply_glitch_rack_yuyv: gm1_apply_glitch_rack_yuyv,
    apply_retro_dither_yuyv: gm1_apply_retro_dither_yuyv,
    clone_look_from_yuyv: gm1_clone_look_from_yuyv,
    apply_neural_look_yuyv: gm1_apply_neural_look_yuyv,
    apply_date_stamp_yuyv: gm1_apply_date_stamp_yuyv,
    process_still_frame_yuyv: gm1_process_still_frame_yuyv,
    load_config_bytes: gm1_load_config_bytes,
    save_config_bytes: gm1_save_config_bytes,
    load_lut_file_bytes: gm1_load_lut_file_bytes,
    load_neural_model_bytes: gm1_load_neural_model_bytes,
    sync_camera_telemetry: gm1_sync_camera_telemetry,
    tick_live_view: gm1_tick_live_view,
    render_focus_peaking_osd: gm1_render_focus_peaking_osd,
    update_histogram_yuyv: gm1_update_histogram_yuyv,
    sync_hud_sensors: gm1_sync_hud_sensors,
    cold_start: gm1_cold_start,
    live_frame: gm1_live_frame,
    config_io: gm1_config_io,
    capture_frame: gm1_capture_frame,
    save_slot: gm1_save_slot,
    restore_slot: gm1_restore_slot,
    preview_frame: gm1_preview_frame,
    tools_io: gm1_tools_io,
    audio_level: gm1_audio_level,
    bracket: gm1_bracket,
    shot_metadata: gm1_shot_metadata,
    snap_position: gm1_snap_position,
    capture_to_sink: gm1_capture_to_sink,
    video_hook: gm1_video_hook,
    ipc_dispatch: gm1_ipc_dispatch,
    ipc_native_callback: gm1_ipc_native_callback,
};

/// Static `#![no_std]` runtime state stored in `.bss` (`LUT_ARENA` at `0x33100000`, upper 1 MiB of cached ARM view of `pool10`).
struct FirmwareRuntime {
    initialized: bool,
    cached_17: bool,
    lut_17: [[u16; 3]; L1_LUT_ENTRIES],
    ui: UiController,
    base_lut_33: [[u16; 3]; WORKING_LUT_ENTRIES],
    /// +1 padding entry ensures ARMv7 NEON 8-byte `vld1.16` loads stay strictly in-bounds at index 35,936.
    working_lut_33: [[u16; 3]; WORKING_LUT_ENTRIES + 1],
    base_hybrid: HybridIspLut,
    preview_hybrid: HybridIspLut,
    rtc_date: StampDate,
    shot_counter: u32,
    preview_counter: u32,
    history: [gm1_lut::lab::History; 2],
    feedback: [gm1_lut::signal::Feedback; 2],
    sheet: gm1_lut::shooting::Sheet,
    metadata: [u8; gm1_ui_core::shooting::META_BYTES],
    has_metadata: bool,
    last_saved_id: u32,
    slot_baked: bool,
    #[cfg(target_os = "none")]
    stage6_was_open: bool,
    #[cfg(target_os = "none")]
    stage6_hud_mode: bool,
    #[cfg(target_os = "none")]
    stage6_hud_drawn: bool,
    #[cfg(target_os = "none")]
    stage6_hud_last_style: u32,
    #[cfg(target_os = "none")]
    stage6_level_auto_enabled: bool,
    #[cfg(target_os = "none")]
    stage6_last_seq: u32,
    #[cfg(target_os = "none")]
    stage6_redraw_tick: u32,
    #[cfg(target_os = "none")]
    stage6_pending_bake_ticks: u8,
    #[cfg(target_os = "none")]
    stage6_pending_bake_bank: u8,
    #[cfg(target_os = "none")]
    stage6_pending_bake_slot: u8,
    /// Last M-mode translucent preview exposure tint (`VG_sRGBA_8888`; 0 = transparent/none).
    #[cfg(target_os = "none")]
    stage6_preview_tint: u32,
    /// Cooldown ticks (~150 ms) between idle scene-driven preview-tint updates to prevent flicker.
    #[cfg(target_os = "none")]
    stage6_tint_cooldown: u8,
    /// Last observed Stage 5 `cnt_91` (`0x331F_ED28`) so Quick HUD shows a 1-line post-shot status toast.
    #[cfg(target_os = "none")]
    stage5_last_cnt91: u32,
    #[cfg(target_os = "none")]
    isp_recipe_cached_mask: u16,
}

static mut RUNTIME: MaybeUninit<FirmwareRuntime> = MaybeUninit::uninit();
static mut RUNTIME_READY: bool = false;

unsafe fn runtime_mut() -> &'static mut FirmwareRuntime {
    if !RUNTIME_READY {
        let ptr = addr_of_mut!(RUNTIME) as *mut FirmwareRuntime;
        // Initialize all integer arrays (including the NEON padding lane)
        // before forming references. UiController contains nonzero-valid enums.
        ptr.write_bytes(0, 1);
        addr_of_mut!((*ptr).ui).write(UiController::default());
        let mut names = [""; 15];
        for (dst, &recipe) in names.iter_mut().zip(FilmRecipe::ALL.iter()) {
            *dst = recipe.name();
        }
        (*ptr).ui.set_catalog(&names);
        let _ = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut (*ptr).base_lut_33);
        core::ptr::copy_nonoverlapping(
            (*ptr).base_lut_33.as_ptr(),
            (*ptr).working_lut_33.as_mut_ptr(),
            WORKING_LUT_ENTRIES,
        );
        (*ptr).base_hybrid.init_identity();
        (*ptr).preview_hybrid.init_identity();
        (*ptr).rtc_date = StampDate::default();
        (*ptr).shot_counter = 1;
        (*ptr).initialized = true;
        RUNTIME_READY = true;
    }
    &mut *(addr_of_mut!(RUNTIME) as *mut FirmwareRuntime)
}

/// Re-bakes `working_lut_33`, solves `base_hybrid`, and updates `auto_fit_error_q12` for the active slot.
#[inline(never)]
fn rebake_active_slot(rt: &mut FirmwareRuntime, reload_recipe: bool) {
    let slot = *rt.ui.active_slot();
    if reload_recipe && (slot.lut_index as usize) < FilmRecipe::ALL.len() {
        generate_recipe_lut_33(
            FilmRecipe::ALL[slot.lut_index as usize],
            &mut rt.base_lut_33,
        );
    }
    rt.slot_baked = true;
    rt.cached_17 = false;
    let studio = *rt.ui.studio();
    bake_grade_33(
        &rt.base_lut_33,
        None,
        &slot.params,
        &slot.lab,
        &studio.0,
        &mut rt.working_lut_33[..WORKING_LUT_ENTRIES],
    );
    let ext = *rt.ui.ext();
    if ext.film_stock != gm1_lut::film_stock::FilmStock::Off {
        let cfg = ext.film_dev_config(0, rt.ui.exposure.iso);
        gm1_lut::film_stock::apply_film_stock_lut33(
            cfg,
            &mut rt.working_lut_33[..WORKING_LUT_ENTRIES],
        );
    }
    let fit = fit_hybrid_isp_into(
        &rt.working_lut_33[..WORKING_LUT_ENTRIES],
        &mut rt.base_hybrid,
    );
    rt.ui.set_auto_recommend_l1_17(fit.recommend_l1_17);
}

/// ARMv7-A hardware cache controller using `DCCMVAC` + `DSB` + `ISB`.
pub struct Armv7CacheControl;

impl CacheControl for Armv7CacheControl {
    #[inline(never)]
    unsafe fn clean_dcache_range(&self, addr: *const u8, len: usize) {
        if len == 0 {
            return;
        }
        #[cfg(target_arch = "arm")]
        {
            let mut cur = (addr as usize) & !(DCACHE_LINE_BYTES - 1);
            let end = (addr as usize).saturating_add(len);
            // The unrolled loop advances by 128 in an ARM register. Leave
            // the last group to the saturating tail if that advance would wrap.
            let end4 = end
                .saturating_sub(DCACHE_LINE_BYTES * 3)
                .min(usize::MAX - (DCACHE_LINE_BYTES * 4 - 1));
            while cur < end4 {
                // 4x unrolled DCCMVAC (128 bytes per branch) to minimize loop overhead.
                core::arch::asm!(
                    "mcr p15, 0, {0}, c7, c10, 1",
                    "add {0}, {0}, #32",
                    "mcr p15, 0, {0}, c7, c10, 1",
                    "add {0}, {0}, #32",
                    "mcr p15, 0, {0}, c7, c10, 1",
                    "add {0}, {0}, #32",
                    "mcr p15, 0, {0}, c7, c10, 1",
                    "add {0}, {0}, #32",
                    inout(reg) cur,
                    options(nostack, preserves_flags)
                );
            }
            while cur < end {
                // DCCMVAC: Clean data cache line by MVA to Point of Coherency
                core::arch::asm!(
                    "mcr p15, 0, {0}, c7, c10, 1",
                    in(reg) cur,
                    options(nostack, preserves_flags)
                );
                cur = cur.saturating_add(DCACHE_LINE_BYTES);
            }
            core::arch::asm!("dsb", "isb", options(nostack, preserves_flags));
        }
        #[cfg(not(target_arch = "arm"))]
        {
            let _ = (addr, len);
        }
    }
}

/// Live Panasonic LCD plane specification (16-bit ARGB4444 or 32-bit ARGB8888) used by Stage 6.
#[derive(Clone, Copy)]
struct LivePlaneSpec {
    fb_ptr: *mut u8,
    w: usize,
    h: usize,
    stride: usize,
    bpp: usize,
}

impl LivePlaneSpec {
    /// Hardware-verified DMC-GM1 32-bit LCD OSD pixel format (proven from `STORM1_row440.DMP`):
    /// OpenVG `VG_sRGBA_8888` (`0xRR_GG_BB_AA`, little-endian bytes `[A, B, G, R]`, `A=0` transparent).
    #[inline(always)]
    fn pack_rgba8888(c: Rgb888) -> u32 {
        ((c.r() as u32) << 24) | ((c.g() as u32) << 16) | ((c.b() as u32) << 8) | 0xFF
    }

    /// Hardware-verified DMC-GM1 16-bit LCD OSD format 23 (`0x40000000`): `A8I8`
    /// (`(alpha << 8) | clut_index`), mapped to silicon-verified GM1 GUI CLUT entries:
    /// - `0xFF` = white, `0xB0` = amber/gold, `0x0F` = light grey, `0x1F` = mid grey,
    ///   `0xE0` = dark charcoal grey, `0x00` = dark red.
    #[inline(always)]
    fn pack_a8i8(c: Rgb888) -> u16 {
        let (r, g, b) = (c.r(), c.g(), c.b());
        if r >= 220 && g >= 220 && b >= 220 {
            0xFFFF // crisp white
        } else if r >= 180 && g >= 120 && b < 110 {
            0xFFB0 // hardware-verified amber/gold
        } else if r >= 180 && g < 100 && b < 100 {
            0xFF00 // hardware-verified dark red
        } else {
            let luma = ((r as u16 * 77 + g as u16 * 150 + b as u16 * 29) >> 8) as u8;
            if luma >= 145 {
                0xFF0F // lightest grey (cyan/bright text)
            } else if luma >= 75 {
                0xFF1F // lighter grey (borders & muted text)
            } else {
                0xE8E0 // sleek translucent dark charcoal (panel/bar bg)
            }
        }
    }

    #[inline(always)]
    unsafe fn put_pixel(&self, x: u32, y: u32, c: Rgb888) {
        let dx = if self.w == OSD_WIDTH as usize || self.w == (OSD_WIDTH as usize + 2) {
            x as usize
        } else {
            (x as usize * self.w) / (OSD_WIDTH as usize)
        };
        let dy = if self.h == OSD_HEIGHT as usize {
            y as usize
        } else {
            (y as usize * self.h) / (OSD_HEIGHT as usize)
        };
        if dx < self.w && dy < self.h {
            let off = dy * self.stride + dx * self.bpp;
            if self.bpp == 4 {
                core::ptr::write_unaligned(
                    self.fb_ptr.add(off).cast::<u32>(),
                    Self::pack_rgba8888(c),
                );
            } else {
                core::ptr::write_unaligned(self.fb_ptr.add(off).cast::<u16>(), Self::pack_a8i8(c));
            }
        }
    }
}

/// Zero-allocation `embedded-graphics` `DrawTarget` over a `720×480` ARGB8888 OSD framebuffer
/// (or Panasonic's live 16-bit ARGB4444 / 32-bit ARGB8888 LCD plane via `live`), sharing a
/// single monomorphization of `MinimalHighContrastTheme::render` to save ~25 KiB of code cave.
struct OsdArgb8888Target<'a> {
    fb: &'a mut [u32],
    live: Option<LivePlaneSpec>,
    drawn_pixels: u32,
    /// 480-bit dirty-row mask (15 × 32 rows) so `DCCMVAC` only cleans modified OSD strips.
    dirty_rows: [u32; 15],
    /// When true on same-screen live redraws, skips full-height panel background clears
    /// (`>= 320x460`) so rows/values overwrite in place with zero blank-panel flicker.
    skip_full_panel_fill: bool,
}

impl OsdArgb8888Target<'_> {
    #[inline(always)]
    fn mark_row_dirty(&mut self, y: u32) {
        let word = (y >> 5) as usize;
        if word < self.dirty_rows.len() {
            self.dirty_rows[word] |= 1u32 << (y & 31);
        }
    }

    #[inline(always)]
    fn pack_argb(c: Rgb888) -> u32 {
        0xFF00_0000 | ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | (c.b() as u32)
    }

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    #[inline(always)]
    unsafe fn fill_u32_neon(mut dst: *mut u32, mut count: usize, val: u32) {
        if count >= 16 {
            let blocks16 = count >> 4;
            count &= 15;
            core::arch::asm!(
                ".fpu neon",
                "vdup.32 q0, {val}",
                "vdup.32 q1, {val}",
                "2:",
                "vst1.32 {{d0, d1, d2, d3}}, [{dst}]!",
                "vst1.32 {{d0, d1, d2, d3}}, [{dst}]!",
                "subs {rem}, {rem}, #1",
                "bne 2b",
                dst = inout(reg) dst,
                rem = inout(reg) blocks16 => _,
                val = in(reg) val,
                options(nostack),
            );
        }
        if count >= 8 {
            count -= 8;
            core::arch::asm!(
                ".fpu neon",
                "vdup.32 q0, {val}",
                "vdup.32 q1, {val}",
                "vst1.32 {{d0, d1, d2, d3}}, [{dst}]!",
                dst = inout(reg) dst,
                val = in(reg) val,
                options(nostack),
            );
        }
        while count > 0 {
            dst.write(val);
            dst = dst.add(1);
            count -= 1;
        }
    }

    unsafe fn flush_dirty_rows(&self, fb_base: *const u8) {
        let row_bytes = (OSD_WIDTH as usize) * 4;
        let mut y = 0usize;
        // Consume entire runs in each dirty mask, merging across word boundaries.
        while y < OSD_HEIGHT as usize {
            let word = self.dirty_rows[y / 32] >> (y % 32);
            if word == 0 {
                y = (y / 32 + 1) * 32;
                continue;
            }
            y += word.trailing_zeros() as usize;
            let start_y = y;
            while y < OSD_HEIGHT as usize {
                let rest = self.dirty_rows[y / 32] >> (y % 32);
                let run = rest.trailing_ones() as usize;
                y += run;
                if run == 0 || !y.is_multiple_of(32) {
                    break;
                }
            }
            Armv7CacheControl
                .clean_dcache_range(fb_base.add(start_y * row_bytes), (y - start_y) * row_bytes);
        }
    }
}

impl OriginDimensions for OsdArgb8888Target<'_> {
    fn size(&self) -> Size {
        Size::new(OSD_WIDTH, OSD_HEIGHT)
    }
}

impl DrawTarget for OsdArgb8888Target<'_> {
    type Color = Rgb888;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        if let Some(live) = self.live {
            let mut count = 0u32;
            for Pixel(pt, c) in pixels {
                let x = pt.x as u32;
                let y = pt.y as u32;
                if x < OSD_WIDTH && y < OSD_HEIGHT {
                    unsafe { live.put_pixel(x, y, c) };
                    count += 1;
                }
            }
            self.drawn_pixels = self.drawn_pixels.saturating_add(count);
            return Ok(());
        }
        let fb_ptr = self.fb.as_mut_ptr();
        let mut count = 0u32;
        for Pixel(pt, c) in pixels {
            let x = pt.x as u32;
            let y = pt.y as u32;
            if x < OSD_WIDTH && y < OSD_HEIGHT {
                let idx = (y * OSD_WIDTH + x) as usize;
                // SAFETY: `x < OSD_WIDTH` and `y < OSD_HEIGHT`, `self.fb.len() == OSD_WIDTH * OSD_HEIGHT`.
                unsafe {
                    *fb_ptr.add(idx) = Self::pack_argb(c);
                }
                self.dirty_rows[(y >> 5) as usize] |= 1u32 << (y & 31);
                count += 1;
            }
        }
        self.drawn_pixels = self.drawn_pixels.saturating_add(count);
        Ok(())
    }

    fn fill_contiguous<I>(&mut self, area: &Rectangle, colors: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Self::Color>,
    {
        let x0 = area.top_left.x;
        let y0 = area.top_left.y;
        let w = area.size.width as i32;
        let h = area.size.height as i32;
        if self.live.is_none()
            && x0 >= 0
            && y0 >= 0
            && x0 + w <= OSD_WIDTH as i32
            && y0 + h <= OSD_HEIGHT as i32
            && w > 0
            && h > 0
        {
            let fb_ptr = self.fb.as_mut_ptr();
            let mut iter = colors.into_iter();
            let mut count = 0u32;
            let mut row_ptr = unsafe { fb_ptr.add((y0 as u32 * OSD_WIDTH + x0 as u32) as usize) };
            for dy in 0..h {
                let y = (y0 + dy) as u32;
                self.dirty_rows[(y >> 5) as usize] |= 1u32 << (y & 31);
                let mut dst = row_ptr;
                for _ in 0..w as usize {
                    if let Some(c) = iter.next() {
                        // SAFETY: clipped inside `0..OSD_WIDTH` × `0..OSD_HEIGHT`.
                        unsafe {
                            dst.write(Self::pack_argb(c));
                            dst = dst.add(1);
                        }
                        count += 1;
                    } else {
                        self.drawn_pixels = self.drawn_pixels.saturating_add(count);
                        return Ok(());
                    }
                }
                row_ptr = unsafe { row_ptr.add(OSD_WIDTH as usize) };
            }
            self.drawn_pixels = self.drawn_pixels.saturating_add(count);
            return Ok(());
        }
        self.draw_iter(area.points().zip(colors).map(|(pt, c)| Pixel(pt, c)))
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        if self.skip_full_panel_fill && area.size.height >= 460 && area.size.width >= 320 {
            return Ok(());
        }
        let x0 = area.top_left.x.max(0) as u32;
        let y0 = area.top_left.y.max(0) as u32;
        let x1 =
            (area.top_left.x as i64 + area.size.width as i64).clamp(0, OSD_WIDTH as i64) as u32;
        let y1 =
            (area.top_left.y as i64 + area.size.height as i64).clamp(0, OSD_HEIGHT as i64) as u32;
        if x0 >= x1 || y0 >= y1 {
            return Ok(());
        }
        if let Some(live) = self.live {
            let fast_1to1 = (live.w == OSD_WIDTH as usize || live.w == OSD_WIDTH as usize + 2)
                && live.h == OSD_HEIGHT as usize;
            let (dx0, dx1, dy0, dy1) = if fast_1to1 {
                (
                    x0 as usize,
                    (x1 as usize).min(live.w),
                    y0 as usize,
                    (y1 as usize).min(live.h),
                )
            } else {
                (
                    (x0 as usize * live.w) / (OSD_WIDTH as usize),
                    ((x1 as usize * live.w) / (OSD_WIDTH as usize)).min(live.w),
                    (y0 as usize * live.h) / (OSD_HEIGHT as usize),
                    ((y1 as usize * live.h) / (OSD_HEIGHT as usize)).min(live.h),
                )
            };
            if dx0 < dx1 && dy0 < dy1 {
                if live.bpp == 4 {
                    let rgba = LivePlaneSpec::pack_rgba8888(color);
                    let aligned = (live.fb_ptr as usize & 3) == 0 && (live.stride & 3) == 0;
                    for dy in dy0..dy1 {
                        let row = unsafe { live.fb_ptr.add(dy * live.stride) };
                        if aligned {
                            let slice = unsafe {
                                core::slice::from_raw_parts_mut(row.cast::<u32>(), live.w)
                            };
                            slice[dx0..dx1].fill(rgba);
                        } else {
                            for dx in dx0..dx1 {
                                unsafe {
                                    core::ptr::write_unaligned(row.add(dx * 4).cast::<u32>(), rgba);
                                }
                            }
                        }
                    }
                } else {
                    let px = LivePlaneSpec::pack_a8i8(color);
                    for dy in dy0..dy1 {
                        let row = unsafe { live.fb_ptr.add(dy * live.stride) };
                        for dx in dx0..dx1 {
                            unsafe {
                                core::ptr::write_unaligned(row.add(dx * 2).cast::<u16>(), px);
                            }
                        }
                    }
                }
                self.drawn_pixels = self
                    .drawn_pixels
                    .saturating_add(((dx1 - dx0) * (dy1 - dy0)) as u32);
            }
            return Ok(());
        }
        let argb = Self::pack_argb(color);
        let span = (x1 - x0) as usize;
        for y in y0..y1 {
            let start = (y * OSD_WIDTH + x0) as usize;
            #[cfg(all(target_arch = "arm", target_os = "none"))]
            unsafe {
                if span == 4 {
                    let p = self.fb.as_mut_ptr().add(start);
                    p.write(argb);
                    p.add(1).write(argb);
                    p.add(2).write(argb);
                    p.add(3).write(argb);
                } else {
                    Self::fill_u32_neon(self.fb.as_mut_ptr().add(start), span, argb);
                }
            }
            #[cfg(not(all(target_arch = "arm", target_os = "none")))]
            {
                self.fb[start..start + span].fill(argb);
            }
            self.mark_row_dirty(y);
        }
        self.drawn_pixels = self
            .drawn_pixels
            .saturating_add((x1 - x0).saturating_mul(y1 - y0));
        Ok(())
    }
}

fn decode_button(code: i32) -> Option<PhysicalButton> {
    match code {
        0 => Some(PhysicalButton::DpadUp),
        1 => Some(PhysicalButton::DpadDown),
        2 => Some(PhysicalButton::DpadLeft),
        3 => Some(PhysicalButton::DpadRight),
        4 => Some(PhysicalButton::MenuSet),
        5 => Some(PhysicalButton::Display),
        6 => Some(PhysicalButton::Playback),
        7 => Some(PhysicalButton::Fn1),
        8 => Some(PhysicalButton::Fn2QMenu),
        9 => Some(PhysicalButton::RearDialPush),
        10 => Some(PhysicalButton::ShutterHalfPress),
        _ => None,
    }
}

/// C-ABI cache clean wrapper for firmware trampoline callers.
///
/// # Safety
/// `addr` must point to valid mapped memory of at least `len` bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_clean_dcache_range")]
pub unsafe extern "C" fn gm1_clean_dcache_range(addr: *const u8, len: usize) {
    Armv7CacheControl.clean_dcache_range(addr, len);
}

/// Populates the 3 × 256 1D shaper registers and 10×10×10 residual ISP LUT buffer in RAM,
/// then issues `DCCMVAC` + `DSB` + `ISB` over both regions.
///
/// # Safety
/// - `dst_shaper` must point to `3 * 256` writable `u16`s (`1,536` bytes).
/// - `dst_residual` must point to `10 * 10 * 10 * 3` writable `u16`s (`6,000` bytes).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_upload_identity_isp_lut")]
pub unsafe extern "C" fn gm1_upload_identity_isp_lut(
    dst_shaper: *mut u16,
    dst_residual: *mut u16,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_banks(dst_shaper, dst_residual) {
        return 1;
    }
    let shaper_ref = &mut *(dst_shaper as *mut [[u16; SHAPER_LEN]; 3]);
    let residual_ref =
        &mut *(dst_residual as *mut [[[[u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE]);
    let rt = runtime_mut();
    rt.base_hybrid
        .upload_to_isp(&Armv7CacheControl, shaper_ref, residual_ref);
    0
}

/// C-ABI input event router invoked from the GM1 button/dial/touch RTOS message queue.
///
/// - `event_kind`: `0` = ButtonPress(arg0), `1` = ButtonHold(arg0), `2` = RearDial(arg0),
///   `3` = TouchPoint(arg0=x, arg1=y).
///
/// Returns packed state word:
/// - bits `[0..1]`: shell_mode (`0` = CustomShellActive, `1` = StockFallbackMode)
/// - bits `[2..4]`: active_screen (`0` = LiveViewHud, `1` = LutQuickMenu, `2` = LutEditorScreen)
/// - bits `[5..7]`: zero-based custom slot for save requests
/// - bits `[8..15]`: side_effect code (`0` = None, `1` = OSD unsuppressed, `2` = OSD suppressed, `3` = LUT changed, `4` = Save)
/// - bits `[16..31]`: current ISO value
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_on_input_event")]
pub extern "C" fn gm1_on_input_event(event_kind: u32, arg0: i32, arg1: i32) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    route_input(event_kind, arg0, arg1)
}
/// Optional external envelope. The platform supplies a normalized 0–255 value.
#[no_mangle]
pub extern "C" fn gm1_audio_level(level: u32) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let Ok(level) = u8::try_from(level) else {
        return u32::MAX;
    };
    unsafe { runtime_mut() }.ui.audio_level = level;
    0
}
fn route_input(event_kind: u32, arg0: i32, arg1: i32) -> u32 {
    let event = match event_kind {
        0 => match decode_button(arg0) {
            Some(b) => HardwareEvent::ButtonPress(b),
            None => return 0xFFFF_FFFF,
        },
        1 => match decode_button(arg0) {
            Some(b) => HardwareEvent::ButtonHold(b),
            None => return 0xFFFF_FFFF,
        },
        2 => HardwareEvent::RearDial(arg0.clamp(-128, 127) as i8),
        3 => HardwareEvent::TouchPoint {
            x: arg0.clamp(0, OSD_WIDTH as i32) as u16,
            y: arg1.clamp(0, OSD_HEIGHT as i32) as u16,
        },
        _ => return 0xFFFF_FFFF,
    };

    // SAFETY: The dispatch lease excludes reentry.
    let rt = unsafe { runtime_mut() };
    let eff = rt.ui.handle_event(event);

    let shell_bits: u32 = match rt.ui.shell_mode {
        ShellMode::CustomShellActive => 0,
        ShellMode::StockFallbackMode => 1,
    };
    let screen_bits: u32 = match rt.ui.active_screen {
        ActiveScreen::LiveViewHud => 0,
        ActiveScreen::LutQuickMenu => 1,
        ActiveScreen::LutEditorScreen => 2,
        ActiveScreen::StartupSplash => 3,
        ActiveScreen::GlitchRackScreen => 4,
        ActiveScreen::AnalogLab => 5,
        ActiveScreen::Studio => 6,
    };
    let mut slot_bits = 0;
    let eff_bits: u32 = match eff {
        UiSideEffect::None => 0,
        UiSideEffect::SetStockOsdSuppressed(false) => 1,
        UiSideEffect::SetStockOsdSuppressed(true) => 2,
        UiSideEffect::LutSelectionChanged { .. } => {
            rebake_active_slot(rt, true);
            3
        }
        UiSideEffect::LutParamsChanged => {
            rebake_active_slot(rt, false);
            3
        }
        UiSideEffect::SaveCustomLutAndConfig { slot } => {
            rt.ui.status_toast = gm1_ui_core::FixedName::new("SAVE REQUESTED");
            slot_bits = u32::from(slot) << 5;
            4
        }
        UiSideEffect::CloneLookRequested => 5,
    };
    let iso_bits = rt.ui.exposure.iso as u32;

    shell_bits | (screen_bits << 2) | slot_bits | (eff_bits << 8) | (iso_bits << 16)
}

/// Renders the current `UiViewModel` into a `720×480` ARGB8888 OSD framebuffer and cleans D-cache.
/// Returns the number of drawn OSD pixels (`0` when `StockFallbackMode` is active).
///
/// # Safety
/// `fb_argb8888` must point to `720 * 480` writable `u32` pixels (`1,382,400` bytes).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_render_osd_frame")]
pub unsafe extern "C" fn gm1_render_osd_frame(fb_argb8888: *mut u32) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return 0;
    };
    render_osd_frame(fb_argb8888, true)
}
unsafe fn render_osd_frame(fb_argb8888: *mut u32, flush: bool) -> u32 {
    if !valid_osd(fb_argb8888) {
        return 0;
    }
    let rt = runtime_mut();
    let vm = rt.ui.view_model();
    let len = (OSD_WIDTH * OSD_HEIGHT) as usize;
    let fb = core::slice::from_raw_parts_mut(fb_argb8888, len);
    let mut target = OsdArgb8888Target {
        fb,
        live: None,
        drawn_pixels: 0,
        dirty_rows: [0u32; 15],
        skip_full_panel_fill: false,
    };
    let _ = MinimalHighContrastTheme.render(&vm, &mut target);
    if flush && target.drawn_pixels > 0 {
        target.flush_dirty_rows(fb_argb8888 as *const u8);
    }
    target.drawn_pixels
}

/// Runs `ModeB_SoftwareNeon` Q12 tetrahedral interpolation in-place on a pre-JPEG YUYV buffer
/// and cleans D-cache.
///
/// # Safety
/// `yuyv_ptr` must point to `len` writable bytes (multiple of 4).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_process_yuv_capture")]
pub unsafe extern "C" fn gm1_process_yuv_capture(yuyv_ptr: *mut u8, len: usize) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    process_yuv(yuyv_ptr, len)
}
unsafe fn process_yuv(yuyv_ptr: *mut u8, len: usize) -> u32 {
    if !valid_span(yuyv_ptr, len) || !len.is_multiple_of(4) || len < 4 {
        return 1;
    }
    let rt = runtime_mut();
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_mode_b_yuyv(&rt.working_lut_33, buf);
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

impl FirmwareRuntime {
    fn apply_17(&mut self, buf: &mut [u8]) {
        if !self.cached_17 {
            downsample_33_to_17(
                &self.working_lut_33[..WORKING_LUT_ENTRIES],
                &mut self.lut_17,
            );
            self.cached_17 = true;
        }
        apply_mode_b17_yuyv(&self.lut_17, buf);
    }
}

/// Applies the L1-cache-resident `17³` Q12 tetrahedral LUT (`ModeB17_L1Cache`) in-place to a
/// pre-JPEG YUYV buffer and cleans D-cache.
///
/// # Safety
/// `yuyv_ptr` must point to `len` writable bytes (a multiple of 4).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_mode_b17_yuyv")]
pub unsafe extern "C" fn gm1_apply_mode_b17_yuyv(yuyv_ptr: *mut u8, len: usize) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_span(yuyv_ptr, len) || !len.is_multiple_of(4) || len < 4 {
        return 1;
    }
    let rt = runtime_mut();
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    rt.apply_17(buf);
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Realistic LUT slider-tick workflow: re-bakes `working_lut_33` with new opacity/contrast,
/// solves `ModeA_HybridIsp` (1D shaper + 10³ residual), uploads to ISP RAM, and cleans D-cache.
///
/// # Safety
/// - `dst_shaper` must point to `3 * 256` writable `u16`s (`1,536` bytes).
/// - `dst_residual` must point to `10 * 10 * 10 * 3` writable `u16`s (`6,000` bytes).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_benchmark_slider_rebake")]
pub unsafe extern "C" fn gm1_benchmark_slider_rebake(
    dst_shaper: *mut u16,
    dst_residual: *mut u16,
    opacity_pct: u8,
    contrast: i8,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_banks(dst_shaper, dst_residual) {
        return 1;
    }
    let rt = runtime_mut();
    let params = LutParams {
        opacity_pct,
        contrast,
        ..LutParams::default()
    };
    rt.cached_17 = false;
    bake_working_lut(
        &rt.base_lut_33,
        None,
        &params,
        &mut rt.working_lut_33[..WORKING_LUT_ENTRIES],
    );
    rt.preview_hybrid
        .solve_from_33_into(&rt.working_lut_33[..WORKING_LUT_ENTRIES]);
    let shaper_ref = &mut *(dst_shaper as *mut [[u16; SHAPER_LEN]; 3]);
    let residual_ref =
        &mut *(dst_residual as *mut [[[[u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE]);
    rt.preview_hybrid
        .upload_to_isp(&Armv7CacheControl, shaper_ref, residual_ref);
    0
}

/// Applies Fuji-style film grain in-place to a YUYV buffer and cleans D-cache.
///
/// `packed_cfg`: bits `[0..7]` = `GrainAlgorithm`, `[8..15]` = `GrainStrength`,
/// `[16..23]` = `GrainSize`, `[24..31]` = seed.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_grain_yuyv")]
pub unsafe extern "C" fn gm1_apply_grain_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    packed_cfg: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 2 || height == 0 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    let cfg = GrainConfig {
        algo: GrainAlgorithm::from_u8((packed_cfg & 0xFF) as u8),
        strength: GrainStrength::from_u8(((packed_cfg >> 8) & 0xFF) as u8),
        size: GrainSize::from_u8(((packed_cfg >> 16) & 0xFF) as u8),
        seed: (packed_cfg >> 24) & 0xFF,
    };
    apply_grain_yuyv(buf, width, height, cfg);
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Applies dual-scale exponential IIR analog film halation in-place to a YUYV buffer and cleans D-cache.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_halation_yuyv")]
pub unsafe extern "C" fn gm1_apply_halation_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    mode_code: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 2 || height < 2 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_halation_yuyv(buf, width, height, HalationMode::from_u8(mode_code as u8));
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Applies a procedural analog film-door light leak in-place to a YUYV buffer and cleans D-cache.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_light_leak_yuyv")]
pub unsafe extern "C" fn gm1_apply_light_leak_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    mode_code: u32,
    seed: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 2 || height < 2 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_light_leak_yuyv(
        buf,
        width,
        height,
        LightLeakMode::from_u8(mode_code as u8),
        seed,
    );
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Applies a zero-allocation circuit-bend / datamosh glitch mode in-place to a YUYV buffer
/// and cleans D-cache.
///
/// `packed_cfg`: bits `[0..7]` = `GlitchMode`, `[8..15]` = `intensity_pct` (`0..=100`),
/// `[16..31]` = deterministic seed.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_glitch_yuyv")]
pub unsafe extern "C" fn gm1_apply_glitch_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    packed_cfg: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 4 || height < 4 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    let cfg = GlitchConfig {
        mode: GlitchMode::from_u8((packed_cfg & 0xFF) as u8),
        intensity_pct: ((packed_cfg >> 8) & 0xFF) as u8,
        seed: (packed_cfg >> 16) & 0xFFFF,
    };
    apply_glitch_yuyv(buf, width, height, cfg);
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Applies the active slot's multi-layer `GlitchRack` in signal-chain order to a YUYV buffer
/// and cleans D-cache.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_glitch_rack_yuyv")]
pub unsafe extern "C" fn gm1_apply_glitch_rack_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    enabled_mask: u32,
    seed: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 4 || height < 4 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    let mut rack = runtime_mut().ui.active_slot().params.glitch_rack;
    if enabled_mask != 0 {
        rack.enabled_mask = enabled_mask & gm1_lut::GlitchRack::MASK_ALL;
    }
    if seed != 0 {
        rack.seed = (seed & 0xFFFF) as u16;
    }
    apply_glitch_rack_yuyv(buf, width, height, rack);
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Applies retro hardware dithering (`1 = MAC_1984_1BIT`, `2 = GAMEBOY_1998`) in-place to YUYV.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_retro_dither_yuyv")]
pub unsafe extern "C" fn gm1_apply_retro_dither_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    mode_code: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 2 || height < 2 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_retro_dither_yuyv(
        buf,
        width,
        height,
        RetroDitherMode::from_u8(mode_code as u8),
    );
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Live in-camera `COLOR CLONE`: extracts Oklab stats from a live `YUYV` frame, synthesizes
/// a new `33³` Q12 LUT in `RUNTIME.working_lut_33`, solves `base_hybrid` for `0 ms` ISP,
/// and adapts the `Cloned` spatial neural head.
///
/// # Safety
/// `yuyv_ptr` must point to `len` readable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_clone_look_from_yuyv")]
pub unsafe extern "C" fn gm1_clone_look_from_yuyv(yuyv_ptr: *const u8, len: usize) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_span(yuyv_ptr, len) || !len.is_multiple_of(4) || len < 16 {
        return 1;
    }
    let buf = core::slice::from_raw_parts(yuyv_ptr, len);
    clone_look(buf);
    0
}

unsafe fn clone_look(buf: &[u8]) {
    let stats = extract_oklab_stats_yuyv(buf);
    let rt = runtime_mut();
    synthesize_color_clone_lut33_into(OklabStats::neutral_baseline(), stats, &mut rt.base_lut_33);
    rebake_active_slot(rt, false);
    adapt_cloned_neural_head(stats);
    rt.ui.active_slot_mut().lut_name = gm1_ui_core::FixedName::new("CLONED_LOOK");
    rt.ui.status_toast = gm1_ui_core::FixedName::new("LOOK CLONED");
}

/// Applies the isolated HDRnet `int8` spatial Neural Look in-place to a `YUYV` buffer.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_neural_look_yuyv")]
pub unsafe extern "C" fn gm1_apply_neural_look_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    mode_code: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 4 || height < 4 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_neural_look_yuyv(buf, width, height, NeuralLookMode::from_u8(mode_code as u8));
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Applies the 1990s analog quartz-date LED stamp with red-orange film halation in-place to YUYV.
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_date_stamp_yuyv")]
pub unsafe extern "C" fn gm1_apply_date_stamp_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    mode_code: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_frame(yuyv_ptr, width, height) || width < 64 || height < 48 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    let dt = runtime_mut().rtc_date;
    apply_date_stamp_yuyv(
        buf,
        width,
        height,
        DateStampMode::from_u8(mode_code as u8),
        dt,
    );
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Unified bare-metal still capture pipeline invoked on full-resolution YUYV before JPEG encoding.
/// Orchestrates all active slot effects in physical signal-chain order with a single `DCCMVAC` clean:
/// `Halation -> LUT (AutoHybrid/17³/33³) -> RetroDither -> NeuralLook -> Grain -> LightLeak -> GlitchRack -> DateStamp`.
///
/// Returns a bitmask of stages executed (`0` when `StockFallbackMode` is active, `0xFFFF_FFFF` on invalid args).
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` writable bytes (`width` even).
#[no_mangle]
#[cfg_attr(
    target_os = "none",
    link_section = ".text.gm1_process_still_frame_yuyv"
)]
pub unsafe extern "C" fn gm1_process_still_frame_yuyv(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    process_frame(yuyv_ptr, width, height, true, None)
}
unsafe fn process_frame(
    yuyv_ptr: *mut u8,
    width: usize,
    height: usize,
    shutter: bool,
    sink: Option<(u32, CaptureSink)>,
) -> u32 {
    if !valid_frame(yuyv_ptr, width, height) || width < 4 || height < 4 || !width.is_multiple_of(2)
    {
        return 0xFFFF_FFFF;
    }
    let rt = runtime_mut();
    if rt.ui.shell_mode == ShellMode::StockFallbackMode {
        return 0;
    }
    if !rt.slot_baked {
        rebake_active_slot(rt, true);
    }
    if sink.is_some_and(|(id, _)| id <= rt.last_saved_id) {
        return u32::MAX;
    }
    if shutter && rt.ui.studio().locked() {
        return gm1_ui_core::shooting::BLOCKED;
    }
    if !shutter && rt.ui.preview_quality == gm1_lut::lab::Quality::Live {
        rt.history[0].reset();
        rt.feedback[0].reset();
        return 0;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    let mut slot = *rt.ui.active_slot();
    let mut params = slot.params;
    let counter = if shutter {
        &mut rt.shot_counter
    } else {
        &mut rt.preview_counter
    };
    let shot_seed = *counter;
    *counter = counter.wrapping_add(1);
    if shutter {
        rt.has_metadata = rt.ui.studio().0[gm1_ui_core::studio::Studio::SIDECAR] != 0;
        if rt.has_metadata {
            rt.ui.metadata(shot_seed, &mut rt.metadata);
        }
    }
    slot.lab.modulate(
        &mut params.glitch_rack,
        buf,
        true,
        rt.ui.lab_inputs(shot_seed, shutter),
    );
    let mut stages = 0u32;
    let ext = *rt.ui.ext();

    // 1. Analog highlight halation
    if params.halation != HalationMode::Off {
        gm1_lut::apply_halation_yuyv_tuned(
            buf,
            width,
            height,
            params.halation,
            gm1_lut::HalationTuning::from_studio(&rt.ui.studio().0),
        );
        stages |= 1 << 0;
    }

    // 1b. Optical diffusion filter (pre-LUT, bypassed at Off)
    if ext.diffusion_grade != gm1_lut::diffusion::DiffusionGrade::Off {
        gm1_lut::diffusion::apply_diffusion_yuyv(
            buf,
            width,
            height,
            ext.diffusion_profile,
            ext.diffusion_grade,
        );
        stages |= 1 << 16;
    }

    // 1c. Vintage lens optical character (pre-LUT, bypassed at Off)
    if ext.lens_profile != gm1_lut::lens::LensProfile::Off {
        gm1_lut::lens::apply_lens_profile_yuyv(
            buf,
            width,
            height,
            ext.lens_config(rt.ui.exposure.aperture_tenths),
        );
        stages |= 1 << 17;
    }

    // 2. Software 3D LUT is capture-only. Live preview always uses the hardware ISP
    //    ModeA_HybridIsp fit; `ModeB` / `ModeB17` never run in preview.
    let use_17 = shutter
        && (matches!(slot.engine_mode, LutEngineMode::ModeB17_L1Cache)
            || (slot.engine_mode == LutEngineMode::AutoHybrid && rt.ui.auto_recommend_l1_17));
    let use_33 = shutter
        && matches!(
            slot.engine_mode,
            LutEngineMode::ModeB_SoftwareNeon | LutEngineMode::ModeC_DualPipeline
        );
    if use_17 {
        rt.apply_17(buf);
        stages |= 1 << 1;
    } else if use_33 {
        apply_mode_b_yuyv(&rt.working_lut_33, buf);
        stages |= 1 << 2;
    }

    if gm1_lut::local::apply(&rt.ui.studio().0, buf, width, height, true) {
        stages |= 1 << 11;
    }
    // 3. Retro hardware dithering (auto-detected from recipe name)
    if ext.grain_texture_strength != GrainStrength::Off {
        gm1_lut::grain_textures::apply_grain_texture_yuyv(
            buf,
            width,
            height,
            ext.grain_texture_config_with_dev(
                gm1_lut::motion_seed(&rt.ui.studio().0, shot_seed),
                rt.ui.exposure.iso,
            ),
        );
        stages |= 1 << 5;
    } else if params.grain_strength != GrainStrength::Off {
        apply_grain_yuyv(
            buf,
            width,
            height,
            GrainConfig {
                algo: params.grain_algo,
                strength: params.grain_strength,
                size: params.grain_size,
                seed: gm1_lut::motion_seed(&rt.ui.studio().0, shot_seed),
            },
        );
        stages |= 1 << 5;
    }

    // 6. Analog light leak
    if params.light_leak != LightLeakMode::Off {
        apply_light_leak_yuyv(buf, width, height, params.light_leak, shot_seed);
        stages |= 1 << 6;
    }

    // 7. 14-stage modular Glitch Rack (legacy) + 6-stage ExtremeRack (packed YUYV)
    if params.glitch_rack.is_active() {
        apply_glitch_rack_yuyv(buf, width, height, params.glitch_rack);
        stages |= 1 << 7;
    }
    let extreme = ext.extreme_rack();
    if extreme.is_active() {
        extreme.apply_yuyv_with_seed(buf, width, height, shot_seed);
        stages |= 1 << 7;
    }

    let applied = if !shutter && rt.ui.preview_quality == gm1_lut::lab::Quality::Enhanced {
        slot.lab.enhanced(
            buf,
            (width, height),
            true,
            rt.ui.film_frame(shot_seed),
            &mut rt.history[0],
        )
    } else {
        slot.lab.process(
            buf,
            (width, height),
            true,
            rt.ui.film_frame(shot_seed),
            Some(&mut rt.history[shutter as usize]),
        )
    };
    if rt.feedback[shutter as usize].apply(
        &rt.ui.studio().0,
        buf,
        (width, height),
        true,
        rt.ui.signal_input(shot_seed),
    ) {
        stages |= 1 << 12;
    }
    if applied {
        stages |= 1 << 9;
    }

    // 8. 1990s Quartz-Date LED stamp with synced RTC timestamp
    if params.date_stamp != DateStampMode::Off {
        apply_date_stamp_yuyv(buf, width, height, params.date_stamp, rt.rtc_date);
        stages |= 1 << 8;
    }

    // Publish roll state and the contact sheet only after the primary is durable.
    // The legacy path retains its original immediate consumption semantics.
    if let Some((id, write)) = sink {
        Armv7CacheControl.clean_dcache_range(buf.as_ptr(), len);
        let snapshot = if rt.has_metadata {
            rt.metadata.as_ptr()
        } else {
            core::ptr::null()
        };
        match write(id, buf.as_ptr(), len, snapshot) {
            1 => {}
            2 => stages |= OPTIONAL_FAILED,
            _ => {
                rt.shot_counter = shot_seed;
                rt.has_metadata = false;
                // Failed pixels must not feed back into the next exposure.
                rt.history[1].reset();
                rt.feedback[1].reset();
                rt.ui.finish_capture_progress();
                rt.ui.status_toast = gm1_ui_core::FixedName::new("SAVE FAILED");
                return PRIMARY_FAILED;
            }
        }
        rt.last_saved_id = id;
        stages |= PRIMARY_SAVED;
    }
    if applied && shutter && rt.ui.advance_roll() {
        stages |= 1 << 10;
    }

    if shutter && rt.ui.studio().limit() > 0 {
        rt.sheet.record(
            rt.ui.config.active_slot,
            rt.ui.studio().generation(),
            width,
            height,
            |i| {
                let j = i / 2 * 4;
                gm1_lut::glitch::yuv_to_rgb_u8(buf[i * 2], buf[j + 1], buf[j + 3]).into()
            },
        );
        rt.ui.studio_mut().expose();
        stages |= 1 << 13;
    }
    if shutter {
        rt.ui.finish_capture_progress();
    }
    if stages & OPTIONAL_FAILED != 0 {
        rt.ui.status_toast = gm1_ui_core::FixedName::new("PARTIAL SAVE");
    }
    if stages != 0 && sink.is_none() {
        Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    }
    stages
}

/// Decodes a `512 B` `STORM1_CFG.BIN` buffer read from SD, applies it, and re-bakes the active slot.
/// Returns `0` on success, `1` on invalid magic/version/CRC32.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_load_config_bytes")]
pub unsafe extern "C" fn gm1_load_config_bytes(ptr: *const u8, len: usize) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    load_config_bytes(ptr, len)
}
unsafe fn load_config_bytes(ptr: *const u8, len: usize) -> u32 {
    if !valid_span(ptr, len) || len < STORM_CFG_BYTES {
        return 1;
    }
    let slice = core::slice::from_raw_parts(ptr, len);
    if slice.starts_with(&gm1_ui_core::ext::EXT_MAGIC) {
        if let Some(ext) = gm1_ui_core::ext::ExtToolkit::decode(&slice[..STORM_CFG_BYTES]) {
            let rt = runtime_mut();
            rt.ui.ext = ext;
            0
        } else {
            1
        }
    } else if let Some(cfg) = StormConfig::decode(slice) {
        let rt = runtime_mut();
        rt.ui.load_config(cfg);
        rebake_active_slot(rt, true);
        0
    } else {
        1
    }
}

/// Encodes the active `StormConfig` (`512 B` with IEEE CRC32) into `out_ptr` and cleans D-cache.
/// Returns `512` (`STORM_CFG_BYTES`) on success, `0` on invalid pointer/length.
///
/// # Safety
/// `out_ptr` must point to at least `max_len` writable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_save_config_bytes")]
pub unsafe extern "C" fn gm1_save_config_bytes(out_ptr: *mut u8, max_len: usize) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return 0;
    };
    save_config_bytes(out_ptr, max_len)
}
unsafe fn save_config_bytes(out_ptr: *mut u8, max_len: usize) -> u32 {
    if !valid_span(out_ptr, STORM_CFG_BYTES) || max_len < STORM_CFG_BYTES {
        return 0;
    }
    let rt = runtime_mut();
    let encoded = rt.ui.config.encode();
    let dst = core::slice::from_raw_parts_mut(out_ptr, STORM_CFG_BYTES);
    dst.copy_from_slice(&encoded);
    Armv7CacheControl.clean_dcache_range(out_ptr as *const u8, STORM_CFG_BYTES);
    STORM_CFG_BYTES as u32
}

/// Parses a UTF-8 `.cube` (`ext_code=0`), `.vlt` (`1`), or `.3dl` (`2`) file buffer read from SD
/// into scratch, publishes a complete `base_lut_33`, bakes `working_lut_33`, and solves `base_hybrid`.
/// Returns `0` on success, `1` on invalid UTF-8 or parse error.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_load_lut_file_bytes")]
pub unsafe extern "C" fn gm1_load_lut_file_bytes(ptr: *const u8, len: usize, ext_code: u32) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_span(ptr, len) || len < 8 {
        return 1;
    }
    let raw = core::slice::from_raw_parts(ptr, len);
    let Ok(text) = core::str::from_utf8(raw) else {
        return 1;
    };
    let ext = match ext_code {
        1 => "vlt",
        2 => "3dl",
        0 => "cube",
        _ => return 1,
    };
    let rt = runtime_mut();
    if parse_any_lut_into_33(ext, text, &mut rt.base_lut_33).is_err() {
        return 1;
    }
    rebake_active_slot(rt, false);
    0
}

/// Loads a `"GMN1"` (`1,880 B`) custom neural look `.nn` file buffer read from SD.
/// Returns `0` on success, `1` on invalid header/length.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_load_neural_model_bytes")]
pub unsafe extern "C" fn gm1_load_neural_model_bytes(ptr: *const u8, len: usize) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_span(ptr, len) || len < 8 {
        return 1;
    }
    let raw = core::slice::from_raw_parts(ptr, len);
    if load_custom_neural_model(raw) {
        0
    } else {
        1
    }
}

/// Synchronizes live GM1 camera telemetry (AE exposure, lens focal length, focus distance, and RTC)
/// into `FirmwareRuntime` for the HUD, Hyperfocal DOF bar, and Quartz-Date stamp.
///
/// - `exposure_packed`: `[0..15]` = `shutter_denom`, `[16..23]` = `aperture_tenths`, `[24..31]` = `ev_thirds` (i8).
/// - `lens_focus_packed`: `[0..15]` = `iso`, `[16..23]` = `lens_focal_mm`, `[24..31]` = `focus_dist_dm` (`1..255` = `0.1m..25.5m`).
/// - `rtc_packed`: `[0..6]` = `year - 2000`, `[7..10]` = `month`, `[11..15]` = `day`, `[16..20]` = `hour`, `[21..26]` = `minute`.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_sync_camera_telemetry")]
pub extern "C" fn gm1_sync_camera_telemetry(
    exposure_packed: u32,
    lens_focus_packed: u32,
    rtc_packed: u32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    sync_camera_telemetry(exposure_packed, lens_focus_packed, rtc_packed)
}
fn sync_camera_telemetry(exposure_packed: u32, lens_focus_packed: u32, rtc_packed: u32) -> u32 {
    // SAFETY: The dispatch lease excludes reentry.
    let rt = unsafe { runtime_mut() };
    if exposure_packed != 0 {
        let shutter = (exposure_packed & 0xFFFF) as u16;
        let aperture = ((exposure_packed >> 16) & 0xFF) as u16;
        let ev = ((exposure_packed >> 24) & 0xFF) as i8;
        if shutter > 0 {
            rt.ui.exposure.shutter_denom = shutter;
        }
        if aperture > 0 {
            rt.ui.exposure.aperture_tenths = aperture;
        }
        rt.ui.exposure.ev_thirds = ev.clamp(-9, 9);
    }
    if lens_focus_packed != 0 {
        let iso = (lens_focus_packed & 0xFFFF) as u16;
        let focal = ((lens_focus_packed >> 16) & 0xFF) as u16;
        let dist_dm = ((lens_focus_packed >> 24) & 0xFF) as u16;
        if iso >= 100 {
            rt.ui.exposure.iso = iso;
        }
        if (7..=255).contains(&focal) {
            rt.ui.zone_focus.focal_len_mm = focal as u8;
        }
        if dist_dm > 0 {
            rt.ui.zone_focus.focus_dist_dm = dist_dm;
        }
    }
    if rtc_packed != 0 {
        let year = 2000 + (rtc_packed & 0x7F) as u16;
        let month = ((rtc_packed >> 7) & 0x0F).clamp(1, 12) as u8;
        let day = ((rtc_packed >> 11) & 0x1F).clamp(1, 31) as u8;
        let hour = ((rtc_packed >> 16) & 0x1F).min(23) as u8;
        let minute = ((rtc_packed >> 21) & 0x3F).min(59) as u8;
        rt.rtc_date = StampDate {
            year,
            month,
            day,
            hour,
            minute,
        };
    }
    0
}

/// Per-frame live-view tick: advances the 16-bit `StartupSplash` animation and Glitch Rack `DRIFT`.
/// Returns bit `0` = splash still active, bit `1` = live drift mutated glitch seed.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_tick_live_view")]
pub extern "C" fn gm1_tick_live_view() -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return 0;
    };
    tick_live_view()
}
fn tick_live_view() -> u32 {
    // SAFETY: The dispatch lease excludes reentry.
    let rt = unsafe { runtime_mut() };
    let mut flags = 0u32;
    if rt.ui.tick_splash() {
        flags |= 1;
    }
    if rt.ui.tick_live_drift() {
        flags |= 2;
    }
    flags
}

/// Renders edge-detect Sobel manual Focus Peaking from a live-view `YUYV` frame into the `720×480`
/// ARGB8888 OSD buffer and cleans modified cache lines. Returns the count of highlighted edge pixels.
///
/// # Safety
/// - `yuyv_ptr` must point to `width * height * 2` readable bytes.
/// - `fb_argb8888` must point to `720 * 480` writable `u32` pixels.
#[no_mangle]
#[cfg_attr(
    target_os = "none",
    link_section = ".text.gm1_render_focus_peaking_osd"
)]
pub unsafe extern "C" fn gm1_render_focus_peaking_osd(
    yuyv_ptr: *const u8,
    fb_argb8888: *mut u32,
    width: usize,
    height: usize,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return 0;
    };
    render_focus_peaking_osd(yuyv_ptr, fb_argb8888, width, height, true)
}
unsafe fn render_focus_peaking_osd(
    yuyv_ptr: *const u8,
    fb_argb8888: *mut u32,
    width: usize,
    height: usize,
    flush: bool,
) -> u32 {
    if !valid_frame(yuyv_ptr, width, height)
        || !valid_osd(fb_argb8888)
        || !disjoint(
            yuyv_ptr as usize,
            width * height * 2,
            fb_argb8888 as usize,
            OSD_BYTES,
        )
        || width < 4
        || height < 4
    {
        return 0;
    }
    let rt = runtime_mut();
    if rt.ui.shell_mode == ShellMode::StockFallbackMode
        || rt.ui.focus_peaking == FocusPeakingMode::Off
    {
        return 0;
    }
    let peak_argb: u32 = match rt.ui.focus_peaking {
        FocusPeakingMode::Off => return 0,
        FocusPeakingMode::Cyan => 0xFF00_F0FF,
        FocusPeakingMode::Amber => 0xFFFF_AA00,
        FocusPeakingMode::Red => 0xFFFF_2828,
    };
    let yuyv =
        core::slice::from_raw_parts(yuyv_ptr, width.saturating_mul(height).saturating_mul(2));
    let fb = core::slice::from_raw_parts_mut(fb_argb8888, (OSD_WIDTH * OSD_HEIGHT) as usize);
    let hits = peaking::paint(yuyv, fb, width, height, peak_argb);
    if flush && hits > 0 {
        Armv7CacheControl.clean_dcache_range(
            fb_argb8888 as *const u8,
            (OSD_WIDTH * OSD_HEIGHT) as usize * 4,
        );
    }
    hits
}

#[inline(always)]
fn live_histogram(yuyv: &[u8], width: usize, height: usize) -> ([u8; 16], bool, bool) {
    let mut counts = [0u32; 16];
    let mut shadows = 0u32;
    let mut highlights = 0u32;
    let stride = width * 2;
    let step = stride * 4;
    let limit = stride * height;
    let mut off = 0usize;
    while off < limit {
        let row = &yuyv[off..off + stride];
        let mut i = 0usize;
        while i < row.len() {
            let luma = row[i];
            counts[(luma >> 4) as usize] += 1;
            if luma <= 4 {
                shadows += 1;
            } else if luma >= 248 {
                highlights += 1;
            }
            i += 8;
        }
        off += step;
    }
    let mut max_bin = 1u32;
    let mut b = 0usize;
    while b < 16 {
        let c = counts[b];
        if c > max_bin {
            max_bin = c;
        }
        b += 1;
    }
    let mut bins = [0u8; 16];
    b = 0;
    while b < 16 {
        bins[b] = ((counts[b] * 64) / max_bin) as u8;
        b += 1;
    }
    let total = (height.div_ceil(4) * width.div_ceil(4)) as u32;
    let clip_thresh = (total / 100).max(1);
    let shadow_clip = shadows >= clip_thresh;
    let highlight_clip = highlights >= clip_thresh;
    (bins, shadow_clip, highlight_clip)
}

/// Computes a 16-bin live luma histogram + shadow/highlight clipping flags directly from a
/// live-view `YUYV` frame (4×4 strided sampling, `< 0.5 ms` on Cortex-A9, `0 B` heap) and updates
/// `UiController` for the HUD histogram widget.
///
/// Returns bit `0` = `shadow_clipping`, bit `1` = `highlight_clipping` (`0xFFFF_FFFF` on null/bad args).
///
/// # Safety
/// `yuyv_ptr` must point to `width * height * 2` readable bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_update_histogram_yuyv")]
pub unsafe extern "C" fn gm1_update_histogram_yuyv(
    yuyv_ptr: *const u8,
    width: usize,
    height: usize,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    update_histogram_yuyv(yuyv_ptr, width, height)
}
unsafe fn update_histogram_yuyv(yuyv_ptr: *const u8, width: usize, height: usize) -> u32 {
    if !valid_frame(yuyv_ptr, width, height) || width < 4 || height < 4 {
        return 0xFFFF_FFFF;
    }
    let yuyv =
        core::slice::from_raw_parts(yuyv_ptr, width.saturating_mul(height).saturating_mul(2));
    let (bins, shadow_clip, highlight_clip) = live_histogram(yuyv, width, height);
    runtime_mut()
        .ui
        .update_histogram(bins, shadow_clip, highlight_clip);
    u32::from(shadow_clip) | (u32::from(highlight_clip) << 1)
}

/// Synchronizes live battery percentage (`0..=100`), remaining SD shots, and accelerometer roll angle
/// (`roll_tenths_deg` in `-450..=+450` = `-45.0°..+45.0°`) into the Live View HUD.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_sync_hud_sensors")]
pub extern "C" fn gm1_sync_hud_sensors(
    battery_pct: u32,
    remaining_shots: u32,
    roll_tenths_deg: i32,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    sync_hud_sensors(battery_pct, remaining_shots, roll_tenths_deg)
}
fn sync_hud_sensors(battery_pct: u32, remaining_shots: u32, roll_tenths_deg: i32) -> u32 {
    // SAFETY: The dispatch lease excludes reentry.
    let rt = unsafe { runtime_mut() };
    rt.ui.update_hud_sensors(
        battery_pct.min(100) as u8,
        remaining_shots.min(u16::MAX as u32) as u16,
        roll_tenths_deg.clamp(-450, 450) as i16,
    );
    0
}

/// Fast incremental 10³-only live slider preview (sub-millisecond dial response).
///
/// # Safety
/// - `dst_shaper` must point to `3 * 256` writable `u16`s (`1,536` bytes).
/// - `dst_residual` must point to `10 * 10 * 10 * 3` writable `u16`s (`6,000` bytes).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_slider_preview_10")]
pub unsafe extern "C" fn gm1_slider_preview_10(
    dst_shaper: *mut u16,
    dst_residual: *mut u16,
    opacity_pct: u8,
    contrast: i8,
) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    if !valid_banks(dst_shaper, dst_residual) {
        return 1;
    }
    let rt = runtime_mut();
    let params = LutParams {
        opacity_pct,
        contrast,
        ..LutParams::default()
    };
    rt.base_hybrid
        .apply_fast_slider_preview(&params, &mut rt.preview_hybrid);
    let shaper_ref = &mut *(dst_shaper as *mut [[u16; SHAPER_LEN]; 3]);
    let residual_ref =
        &mut *(dst_residual as *mut [[[[u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE]);
    rt.preview_hybrid
        .upload_to_isp(&Armv7CacheControl, shaper_ref, residual_ref);
    0
}

/// Trampoline hook for stock `FUN_0001371c` (`0x0001371c` Thumb-2 touch hitbox).
/// Routes `(x, y)` to GM-STORM1 when `CustomShellActive`, or transparently evaluates the exact
/// stock `FUN_0001371c` hitbox (`x ∈ [132, 509], y ∈ [390, 430]`) when in `StockFallbackMode`.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_hook_touch_hitbox")]
pub extern "C" fn gm1_hook_touch_hitbox(x: i32, y: i32) -> u32 {
    let stock = u32::from((132..=509).contains(&x) && (390..=430).contains(&y));
    let Some(_lease) = RuntimeLease::acquire() else {
        return stock;
    };
    let rt = unsafe { runtime_mut() };
    if rt.ui.shell_mode == ShellMode::StockFallbackMode {
        return stock;
    }
    let _ = route_input(3, x, y);
    1
}

/// Legacy length-only software LUT callback. Use gm1_capture_frame for camera stills.
/// Applies `ModeB` LUT grading + `DCCMVAC` when `CustomShellActive`, or passes through untouched
/// when in `StockFallbackMode`.
///
/// # Safety
/// `yuyv_ptr` must point to `len` writable bytes in the ARM SDRAM window (`0x30000000..`).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_hook_pre_jpeg_yuv")]
pub unsafe extern "C" fn gm1_hook_pre_jpeg_yuv(yuyv_ptr: *mut u8, len: usize) -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let rt = runtime_mut();
    if rt.ui.shell_mode == ShellMode::StockFallbackMode {
        return 0;
    }
    if !rt.slot_baked {
        rebake_active_slot(rt, true);
    }
    process_yuv(yuyv_ptr, len)
}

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
const UNIPHIER_L2_LINE_BYTES: u32 = 128;

/// Invalidates `[addr..addr+len)` in both Cortex-A9 L1 D-cache and Panasonic's UniPhier L2
/// cache (`0x612c0000`) so ARM sees fresh writes made by MN103 or DMA in physical SDRAM.
#[inline(never)]
unsafe fn invalidate_l1_l2_sdram(addr: u32, len: u32) {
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
unsafe fn flush_l1_l2_sdram(addr: u32, len: u32) {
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

/// Dedicated 20 KiB shared ARM<->MN103 ISP LUT bank + IPC mailbox at the top of `LUT_ARENA`,
/// strictly above `.bss` (`0x3310_0000..~0x331F_0000`) and below `movie_pool1` (`0x3320_0000`):
/// - `0x331F_B000..0x331F_E600` (MN103 `0xB31F_B000`): 6 pre-baked GM1 9x9x9 ISP tables (`0x900` B stride)
/// - `0x331F_F000..0x3320_0000` (MN103 `0xB31F_F000`): IPC reply mailbox `[status, STR1]` + dynamic table
pub const STAGE3B_ISP_BANK_ARM_BASE: u32 = 0x331F_B000;

/// Dedicated 32 KiB 15-recipe `9×9×9` ISP LUT payload cache in upper `LUT_ARENA`
/// (`0x331F_0000..0x331F_8034`), strictly above `.bss` (`< 0x331E_FC00`) and below
/// `STAGE3B_ISP_BANK_ARM_BASE` (`0x331F_B000`), keeping `.bss` >= 64 KiB below 1 MiB.
pub const STAGE6_RECIPE_CACHE_ARM_BASE: u32 = 0x331F_0000;

#[cfg(target_os = "none")]
#[inline(always)]
unsafe fn stage6_recipe_cache_slot(
    lut_idx: usize,
) -> &'static mut [u8; gm1_isp_lut::GM1_ISP_LUT_PAYLOAD_BYTES] {
    let addr = STAGE6_RECIPE_CACHE_ARM_BASE
        + (lut_idx as u32) * (gm1_isp_lut::GM1_ISP_LUT_PAYLOAD_BYTES as u32);
    &mut *(addr as usize as *mut [u8; gm1_isp_lut::GM1_ISP_LUT_PAYLOAD_BYTES])
}
pub const STAGE3B_ISP_BANK_MN103_BASE: u32 = 0xB31F_B000;
pub const STAGE3B_ISP_BANK_STRIDE: u32 = 0x900;
pub const STAGE3B_ISP_BANK_RECIPES: [FilmRecipe; 6] = [
    FilmRecipe::Kodak2383,     // Photo Style 1 (Vivid)
    FilmRecipe::ClassicChrome, // Photo Style 2 (Natural)
    FilmRecipe::AcrosMono,     // Photo Style 3 (Monochrome)
    FilmRecipe::Cinestill800T, // Photo Style 4 (Scenery)
    FilmRecipe::Portra400,     // Photo Style 5 (Portrait)
    FilmRecipe::GameBoy1998,   // Photo Style 6 (Custom)
];

/// Initialize the raw payload before enabling any callbacks.
/// # Safety
/// The platform must exclusively reserve the arena, use an external stack,
/// and keep all workers and interrupts out until this function returns.
#[no_mangle]
pub unsafe extern "C" fn gm1_cold_start() -> u32 {
    #[cfg(target_os = "none")]
    {
        unsafe extern "C" {
            static mut __bss_start: u8;
            static mut __bss_end: u8;
        }
        let start = addr_of_mut!(__bss_start);
        let bytes = addr_of_mut!(__bss_end) as usize - start as usize;
        start.write_bytes(0, bytes);
        let mbox = IPC_MAILBOX_ARM_BASE as *mut u8;
        mbox.write_bytes(0, 64);
        flush_l1_l2_sdram(IPC_MAILBOX_ARM_BASE, 64);
        let s5_buf = STAGE5_STILL_DESC_ARM_BASE as *mut u8;
        s5_buf.write_bytes(0, 64);
        flush_l1_l2_sdram(STAGE5_STILL_DESC_ARM_BASE, 64);
        let s6_buf = STAGE6_INPUT_MBOX_ARM_BASE as *mut u8;
        s6_buf.write_bytes(0, 64);
        flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
    }
    let res = gm1_storm1_entry();
    #[cfg(target_os = "none")]
    {
        // Stage 3b: pre-bake 6 GM-STORM1 recipes into 0x331F_B000..0x331F_E600 (0x900 stride)
        // directly at the 9x9x9 hardware ISP grid nodes (< 5 ms) and flush through Panasonic's
        // stock 0x0003_0AF3 L1 + UniPhier L2 clean-invalidate so MN103 switches live across
        // Photo Styles 1..6 at 60 fps with zero latency.
        let rt = runtime_mut();
        for (idx, &recipe) in STAGE3B_ISP_BANK_RECIPES.iter().enumerate() {
            let off = (idx as u32) * STAGE3B_ISP_BANK_STRIDE;
            let arm_dst = (STAGE3B_ISP_BANK_ARM_BASE + off) as usize
                as *mut [u8; gm1_isp_lut::GM1_ISP_LUT_BYTES];
            let mn103_dst = STAGE3B_ISP_BANK_MN103_BASE + off;
            let dst_ref = &mut *arm_dst;
            gm1_isp_lut::pack_gm1_isp_lut_recipe_9x9x9(recipe, 100, 0, 0, dst_ref, mn103_dst);
            if let Some(r_idx) = FilmRecipe::ALL.iter().position(|&r| r == recipe) {
                stage6_recipe_cache_slot(r_idx)
                    .copy_from_slice(&dst_ref[gm1_isp_lut::GM1_ISP_LUT_HEADER_BYTES..]);
                rt.isp_recipe_cached_mask |= 1u16 << r_idx;
            }
        }
        // Leave Slot 0 (Kodak2383) active (lazy-baked on first ModeB frame) and mark ready with STR1.
        rt.ui.config.active_slot = 0;
        // Hide unhooked hardware telemetry widgets until real GM1 sensors are wired.
        rt.ui.level_enabled = false;
        rt.ui.focus_point.visible = false;
        rt.ui.histogram_bins = [0; 16];
        rt.ui.battery_pct = 0;
        rt.ui.remaining_shots = 0;
        rt.slot_baked = false;
        rt.cached_17 = false;
        let reply = IPC_MAILBOX_ARM_BASE as *mut u32;
        reply.write_volatile(0);
        reply.add(1).write_volatile(DISPATCH_MAGIC);
        // Publish active GM-STORM1 slot bank (0..5; 0xFF = Stock bypass) to 0x331F_F01C.
        publish_active_bank(rt);
        // Flush ONLY the 6 ISP LUT banks (0x331F_B000..0x331F_E600) and the 64 B IPC reply
        // mailbox (0x331F_F000) — NEVER flush across 0x331F_EC40 (OSD1), which MN103 populates!
        flush_l1_l2_sdram(STAGE3B_ISP_BANK_ARM_BASE, 6 * STAGE3B_ISP_BANK_STRIDE);
        flush_l1_l2_sdram(IPC_MAILBOX_ARM_BASE, 64);
    }
    res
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
const IPC_INVALID: u32 = u32::MAX;
/// Dedicated 64-byte Stage 6 physical button/dial input mailbox (`0x331F_ECC0`, MN103 `0xB31F_ECC0`),
/// strictly on its own 64 B cache line disjoint from Stage 4b (`0x331F_EC40`) and Stage 5 (`0x331F_EC80`):
/// `[shell_active: u32, key_code: u32, key_seq: u32, swallow_scratch: u32]`.
pub const STAGE6_INPUT_MBOX_ARM_BASE: u32 = 0x331F_ECC0;
/// Stage 6 mbox word 13/14 handshake for in-UI `A:\STORM1.CFG` persistence.
#[cfg(target_os = "none")]
const STAGE6_SAVE_REQ_MAGIC: u32 = 0x3135_5653; // "SV51"
#[cfg(target_os = "none")]
const STAGE6_SAVE_ACK_OK: u32 = 0x4B4F_5653; // "SVOK"
#[cfg(target_os = "none")]
const STAGE6_SAVE_ACK_ERR: u32 = 0x5245_5653; // "SVER"
/// Dedicated 512-byte Stage 4a `STORM1_CFG.BIN` staging buffer strictly above the 6-recipe bank
/// (`0x331F_B000..0x331F_E600`) and strictly below the IPC mailbox (`0x331F_F000..0x3320_0000`).
pub const STAGE4A_CFG_ARM_BASE: u32 = 0x331F_EA00;
/// Dedicated 4 KiB MN103<->ARM IPC mailbox at the top of `LUT_ARENA`, strictly above `.bss`
/// (`0x3310_0000..~0x331F_0000`) and below `movie_pool1` (`0x3320_0000`):
/// - ARM WBWA view (flushed via stock `0x0003_0AF3` L1 + UniPhier L2 clean-invalidate): `0x331F_F000`
/// - MN103 uncached view: `0xB31F_F000..0xB320_0000`
pub const IPC_MAILBOX_ARM_BASE: u32 = 0x331F_F000;
/// Active GM-STORM1 ISP/Stage-5 bank word (`0..=5` = active slot bank, `0xFF` = StockFallbackMode),
/// read by MN103 Stage 3b (`0xB31F_F01C`) and Stage 5 so Panasonic's Photo Style never overrides GM-STORM1.
pub const STAGE3B_ACTIVE_BANK_ARM_ADDR: u32 = 0x331F_F01C;

#[cfg(target_os = "none")]
unsafe fn publish_active_bank(rt: &FirmwareRuntime) {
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
    // Validate magic "STM1", version 1, and IEEE CRC32 in-place with ZERO 512B stack decode copy
    // so we stay strictly inside ARM ring_poll (0x00024281)'s 4 KiB stack and finish in < 5 ms!
    if raw[0..4] != *b"STM1" || raw[4] != 1 {
        return 1;
    }
    let stored_crc = u32::from_le_bytes([raw[508], raw[509], raw[510], raw[511]]);
    if gm1_ui_core::crc32_ieee(&raw[..508]) != stored_crc {
        return 1;
    }
    let active_slot = (raw[5] as usize).min(gm1_ui_core::CUSTOM_SLOT_COUNT - 1);
    let rt = runtime_mut();
    rt.ui.config.active_slot = active_slot as u8;
    for (idx, slot) in rt.ui.config.slots.iter_mut().enumerate() {
        let pos = 16 + idx * 80;
        let lut_index = raw[pos];
        let p = pos + 26;
        let opacity_pct = raw[p].min(100);
        let contrast = raw[p + 1] as i8;
        let saturation = raw[p + 4] as i8;
        let engine_mode = gm1_lut::LutEngineMode::from_u8(raw[p + 10]);
        slot.lut_index = lut_index;
        slot.params.opacity_pct = opacity_pct;
        slot.params.contrast = contrast;
        slot.params.saturation = saturation;
        slot.engine_mode = engine_mode;
        #[cfg(target_os = "none")]
        if (lut_index as usize) < FilmRecipe::ALL.len() {
            let bank_off = (idx as u32) * STAGE3B_ISP_BANK_STRIDE;
            let arm_dst = (STAGE3B_ISP_BANK_ARM_BASE + bank_off) as usize
                as *mut [u8; gm1_isp_lut::GM1_ISP_LUT_BYTES];
            let mn103_dst = STAGE3B_ISP_BANK_MN103_BASE + bank_off;
            gm1_isp_lut::pack_gm1_isp_lut_recipe_9x9x9(
                FilmRecipe::ALL[lut_index as usize],
                opacity_pct,
                contrast,
                saturation,
                &mut *arm_dst,
                mn103_dst,
            );
        }
    }
    // Mark working_lut_33 dirty so ModeB still capture lazily re-bakes if needed.
    rt.slot_baked = false;
    rt.cached_17 = false;
    #[cfg(target_os = "none")]
    {
        flush_l1_l2_sdram(STAGE3B_ISP_BANK_ARM_BASE, 6 * STAGE3B_ISP_BANK_STRIDE);
        publish_active_bank(rt);
    }
    0
}

/// Dedicated 40-byte Stage 4b live `AVIO_PLANE_SetGfxDisplaySource` descriptor staging buffer
/// (`[magic="OSD1", output, plane, src_addr, stride, x, y, w, h, photo_style]`), strictly above
/// `STORM1.CFG` (`0x331F_EA00..0x331F_EC00`) and below the IPC mailbox (`0x331F_F000`).
pub const STAGE4B_OSD_DESC_ARM_BASE: u32 = 0x331F_EC40;
const STAGE4B_OSD_DESC_MAGIC: u32 = 0x4F53_4431; // "OSD1"

const fn translate_osd_fb_addr(raw_addr: u32) -> Option<u32> {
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
pub const STAGE5_STILL_DESC_ARM_BASE: u32 = 0x331F_ED00;
#[cfg(target_os = "none")]
const STAGE5_STILL_DESC_MAGIC: u32 = 0x5943_3531; // "YC51"

#[cfg(target_os = "none")]
unsafe fn invalidate_range_chunks(mut addr: u32, mut len: u32) {
    while len > 0 {
        let chunk = len.min(1 << 20);
        invalidate_l1_l2_sdram(addr, chunk);
        addr = addr.wrapping_add(chunk);
        len -= chunk;
    }
}

#[cfg(target_os = "none")]
unsafe fn flush_range_chunks(mut addr: u32, mut len: u32) {
    while len > 0 {
        let chunk = len.min(1 << 20);
        flush_l1_l2_sdram(addr, chunk);
        addr = addr.wrapping_add(chunk);
        len -= chunk;
    }
}

/// Full-resolution NV16 still effect pipeline (Y plane + interleaved UV plane).
/// Hardware ISP already applied the active Photo Style `9x9x9` color LUT before JPEG unpack.
#[cfg(target_os = "none")]
unsafe fn stage5_apply_nv16_pipeline(
    y_arm: u32,
    uv_arm: u32,
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    photo_style: u32,
    seed: u32,
) -> u32 {
    let rt = runtime_mut();
    let _ = photo_style;
    // Always grade using GM-STORM1's own active slot (decoupled from Panasonic's stock Photo Style).
    let slot = *rt.ui.active_slot();
    let params = slot.params;
    let ext = *rt.ui.ext();
    let any_fx = params.halation != HalationMode::Off
        || ext.diffusion_grade != gm1_lut::diffusion::DiffusionGrade::Off
        || ext.lens_profile != gm1_lut::lens::LensProfile::Off
        || ext.grain_texture_strength != GrainStrength::Off
        || params.grain_strength != GrainStrength::Off
        || params.light_leak != LightLeakMode::Off
        || params.glitch_rack.is_active()
        || params.date_stamp != DateStampMode::Off;
    if !any_fx {
        return 0;
    }
    let y_len = (y_stride.saturating_mul(height)) as u32;
    let uv_len = (uv_stride.saturating_mul(height)) as u32;
    invalidate_range_chunks(y_arm, y_len);
    invalidate_range_chunks(uv_arm, uv_len);
    let y_base = y_arm as usize as *mut u8;
    let uv_base = uv_arm as usize as *mut u8;
    let mut y = core::slice::from_raw_parts_mut(y_base, y_len as usize);
    let mut uv = core::slice::from_raw_parts_mut(uv_base, uv_len as usize);
    let mut stages = 0u32;

    if params.halation != HalationMode::Off {
        gm1_lut::halation::apply_halation_nv16_tuned(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            params.halation,
            gm1_lut::HalationTuning::from_studio(&rt.ui.studio().0),
        );
        stages |= 1 << 0;
    }
    if ext.diffusion_grade != gm1_lut::diffusion::DiffusionGrade::Off {
        gm1_lut::diffusion::apply_diffusion_nv16(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            ext.diffusion_profile,
            ext.diffusion_grade,
        );
        stages |= 1 << 16;
    }
    if ext.lens_profile != gm1_lut::lens::LensProfile::Off {
        gm1_lut::lens::apply_lens_profile_nv16(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            ext.lens_config(rt.ui.exposure.aperture_tenths),
        );
        stages |= 1 << 17;
    }
    if ext.grain_texture_strength != GrainStrength::Off {
        let cfg = ext.grain_texture_config_with_dev(
            gm1_lut::motion_seed(&rt.ui.studio().0, seed),
            rt.ui.exposure.iso,
        );
        gm1_lut::grain_textures::apply_grain_texture_nv16(
            &mut y, &mut uv, y_stride, uv_stride, width, height, cfg,
        );
        stages |= 1 << 5;
    } else if params.grain_strength != GrainStrength::Off {
        gm1_lut::grain::apply_grain_nv16(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            GrainConfig {
                algo: params.grain_algo,
                strength: params.grain_strength,
                size: params.grain_size,
                seed: gm1_lut::motion_seed(&rt.ui.studio().0, seed),
            },
        );
        stages |= 1 << 5;
    }
    if params.light_leak != LightLeakMode::Off {
        gm1_lut::light_leak::apply_light_leak_nv16(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            params.light_leak,
            seed,
        );
        stages |= 1 << 6;
    }
    if params.glitch_rack.is_active() {
        gm1_lut::nv16::apply_glitch_rack_nv16(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            params.glitch_rack,
        );
        stages |= 1 << 7;
    }
    if params.date_stamp != DateStampMode::Off {
        gm1_lut::date_stamp::apply_date_stamp_nv16(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            params.date_stamp,
            rt.rtc_date,
        );
        stages |= 1 << 8;
    }
    flush_range_chunks(y_arm, y_len);
    flush_range_chunks(uv_arm, uv_len);
    stages
}

/// Applies organic midtone-weighted 35mm luma film grain and a crisp bottom-right `'26 12 28`
/// film date stamp directly in-place onto Panasonic's full-res 8-bit luma `Y` plane before
/// hardware JPEG compression (`0x7bd554ca` -> `0x7bd2eb49`).
#[inline(never)]
#[cfg(target_os = "none")]
unsafe fn stage5_grade_still_luma(desc_arm: u32) -> u32 {
    invalidate_l1_l2_sdram(desc_arm, 64);
    let d = desc_arm as usize as *mut u32;
    if core::ptr::read_volatile(d) != STAGE5_STILL_DESC_MAGIC {
        return IPC_INVALID;
    }
    let src_y = core::ptr::read_volatile(d.add(1));
    let y_stride = core::ptr::read_volatile(d.add(2)) as usize;
    let width = core::ptr::read_volatile(d.add(3)) as usize;
    let height = core::ptr::read_volatile(d.add(4)) as usize;
    let format = core::ptr::read_volatile(d.add(5)) & 0xFFFF;
    let photo_style = core::ptr::read_volatile(d.add(6));
    let src_uv = core::ptr::read_volatile(d.add(12));
    let uv_stride = core::ptr::read_volatile(d.add(13)) as usize;

    let finish = |status: u32| {
        core::ptr::write_volatile(d, 0);
        core::ptr::write_volatile(d.add(7), DISPATCH_MAGIC);
        core::ptr::write_volatile(d.add(11), status); // 0x331FECAC: live diagnostic status
        flush_l1_l2_sdram(desc_arm, 64);
        status
    };

    if !(64..=6000).contains(&width)
        || !(64..=4500).contains(&height)
        || y_stride < width
        || y_stride > 8192
    {
        return finish(1);
    }
    let Some(y_arm) = translate_osd_fb_addr(src_y) else {
        return finish(2);
    };
    let Some(total_bytes) = height.checked_mul(y_stride) else {
        return finish(3);
    };
    if (y_arm as u64) + (total_bytes as u64) > 0x4000_0000 {
        return finish(3);
    }

    let Some(_lease) = RuntimeLease::acquire() else {
        return finish(4);
    };
    let rt = runtime_mut();
    rt.shot_counter = rt.shot_counter.wrapping_add(1);
    let seed = rt.shot_counter.wrapping_mul(0x9E37_79B9) ^ (photo_style << 16);

    // 0x7bd2f055 accepts all three GM1 YC semi-planar job formats (17/49/57) with the same
    // two-plane pointer/stride layout (Y + interleaved UV). Accept all three so config-driven
    // FX/GlitchRack works regardless of which YC flavor the capture pipeline selected.
    if matches!(format, 17 | 49 | 57)
        && src_uv != 0
        && uv_stride >= width
        && uv_stride <= 8192
        && (src_uv & 1) == 0
    {
        if let Some(uv_arm) = translate_osd_fb_addr(src_uv) {
            let Some(uv_total) = uv_stride.checked_mul(height) else {
                return finish(3);
            };
            let y_total = match y_stride.checked_mul(height) {
                Some(n) => n,
                None => return finish(3),
            };
            if (uv_arm as u64) + (uv_total as u64) <= 0x4000_0000
                && (y_arm as u64) + (y_total as u64) <= 0x4000_0000
                && disjoint(y_arm as usize, y_total, uv_arm as usize, uv_total)
            {
                let stages = stage5_apply_nv16_pipeline(
                    y_arm,
                    uv_arm,
                    y_stride,
                    uv_stride,
                    width,
                    height,
                    photo_style,
                    seed,
                );
                core::ptr::write_volatile(d.add(14), stages);
                return finish(0);
            }
        }
    }

    core::ptr::write_volatile(d.add(14), 0xFF);
    let y_base = y_arm as usize as *mut u8;

    // 1. Classic 35mm Film Date Stamp (`'26 12 28`) FIRST (< 1 ms!) in the bottom-right corner
    //    on the Y plane with a dark backing box so it is crisp on both bright and dark scenes.
    const STAMP: &[u8] = b"'26 12 28";
    let scale = (height / 180).clamp(1, 16);
    let char_w = 6 * scale;
    let stamp_w = STAMP.len() * char_w;
    let stamp_h = 7 * scale;
    let pad = 2 * scale;
    if width > stamp_w + 16 * scale && height > stamp_h + 12 * scale {
        let sx0 = width - stamp_w - 8 * scale;
        let sy0 = height - stamp_h - 6 * scale;
        let box_y0 = sy0 - pad;
        let box_h = stamp_h + 2 * pad;
        let strip_off = box_y0 * y_stride;
        let strip_bytes = (box_h * y_stride) as u32;
        invalidate_l1_l2_sdram(y_arm + strip_off as u32, strip_bytes);
        for by in box_y0..(box_y0 + box_h) {
            let row_ptr = y_base.add(by * y_stride + (sx0 - pad));
            for bx in 0..(stamp_w + 2 * pad) {
                let p = row_ptr.add(bx);
                *p = (*p >> 2).min(48);
            }
        }
        for (ci, &ch) in STAMP.iter().enumerate() {
            let bits: [u8; 7] = match ch {
                b'\'' => [
                    0b00100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
                ],
                b'1' => [
                    0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
                ],
                b'2' => [
                    0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
                ],
                b'6' => [
                    0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110,
                ],
                b'8' => [
                    0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
                ],
                _ => [0; 7],
            };
            let cx = sx0 + ci * char_w;
            for (gy, &row_mask) in bits.iter().enumerate() {
                for gx in 0..5usize {
                    if (row_mask & (1 << (4 - gx))) != 0 {
                        for dy in 0..scale {
                            let py = sy0 + gy * scale + dy;
                            let row_ptr = y_base.add(py * y_stride + cx + gx * scale);
                            for dx in 0..scale {
                                *row_ptr.add(dx) = 248;
                            }
                        }
                    }
                }
            }
        }
        flush_l1_l2_sdram(y_arm + strip_off as u32, strip_bytes);
    }

    // 2. Fast 4-pixel-per-step organic 35mm luma grain in 64-row cache-coherent strips
    //    (~120 ms @ 16 MP on Cortex-A9), skipping the bottom-right stamp box.
    let mut strip_y = 0usize;
    let mut rng = seed | 1;
    while strip_y < height {
        let rows = (height - strip_y).min(64);
        let strip_off = strip_y * y_stride;
        let strip_bytes = (rows * y_stride) as u32;
        invalidate_l1_l2_sdram(y_arm + strip_off as u32, strip_bytes);
        for dy in 0..rows {
            let py = strip_y + dy;
            let row_ptr = y_base.add(py * y_stride);
            rng ^= (py as u32).wrapping_mul(0x85EB_CA6B);
            let mut px = 0usize;
            while px + 3 < width {
                // Fast xorshift32 produces 4 signed [-16, +15] luma grain deltas at once.
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                let w = core::ptr::read_unaligned(row_ptr.add(px).cast::<u32>());
                let b0 = ((w & 0xFF) as i32 + (((rng & 0x1F) as i32) - 16)).clamp(0, 255) as u32;
                let b1 = (((w >> 8) & 0xFF) as i32 + ((((rng >> 8) & 0x1F) as i32) - 16))
                    .clamp(0, 255) as u32;
                let b2 = (((w >> 16) & 0xFF) as i32 + ((((rng >> 16) & 0x1F) as i32) - 16))
                    .clamp(0, 255) as u32;
                let b3 = (((w >> 24) & 0xFF) as i32 + ((((rng >> 24) & 0x1F) as i32) - 16))
                    .clamp(0, 255) as u32;
                core::ptr::write_unaligned(
                    row_ptr.add(px).cast::<u32>(),
                    b0 | (b1 << 8) | (b2 << 16) | (b3 << 24),
                );
                px += 4;
            }
        }
        flush_l1_l2_sdram(y_arm + strip_off as u32, strip_bytes);
        strip_y += rows;
    }

    finish(0)
}

/// Reads the live `"OSD1"` display descriptor (`0x331F_EC40`) written by MN103's Stage 4b hook
/// and returns `(fb_arm, w, h, stride, bpp, photo_style)` if valid.
#[cfg(target_os = "none")]
unsafe fn read_live_osd_plane() -> Option<(u32, usize, usize, usize, usize, u32)> {
    invalidate_l1_l2_sdram(STAGE4B_OSD_DESC_ARM_BASE, 64);
    let d = STAGE4B_OSD_DESC_ARM_BASE as usize as *const u32;
    let magic = core::ptr::read_volatile(d);
    let output = core::ptr::read_volatile(d.add(1));
    let src_addr = core::ptr::read_volatile(d.add(3));
    let stride = core::ptr::read_volatile(d.add(4)) as usize;
    let w = core::ptr::read_volatile(d.add(7)) as usize;
    let h = core::ptr::read_volatile(d.add(8)) as usize;
    let photo_style = core::ptr::read_volatile(d.add(9));
    if magic != STAGE4B_OSD_DESC_MAGIC
        || output != 0
        || !(160..=1280).contains(&w)
        || !(120..=960).contains(&h)
        || stride > 4096
        || stride < w * 2
    {
        return None;
    }
    let bpp = if stride >= w * 4 { 4 } else { 2 };
    let fb_arm = translate_osd_fb_addr(src_addr)?;
    let total_bytes = h.checked_mul(stride)?;
    if (fb_arm as u64) + (total_bytes as u64) > 0x4000_0000 {
        return None;
    }
    Some((fb_arm, w, h, stride, bpp, photo_style))
}

/// Bakes (or copies from the 15-recipe cache) the active `9×9×9` GM1 hardware ISP LUT into
/// `STAGE3B_ISP_BANK_ARM_BASE + target_bank * 0x900` and flushes L1+L2.
#[cfg(target_os = "none")]
unsafe fn stage6_commit_isp_bank(rt: &mut FirmwareRuntime, target_bank: usize, slot_idx: usize) {
    if target_bank >= 6 || slot_idx >= 5 {
        return;
    }
    let slot = rt.ui.config.slots[slot_idx];
    let lut_idx = slot.lut_index as usize;
    if lut_idx >= FilmRecipe::ALL.len() {
        return;
    }
    let bank_off = (target_bank as u32) * STAGE3B_ISP_BANK_STRIDE;
    let arm_dst = (STAGE3B_ISP_BANK_ARM_BASE + bank_off) as usize
        as *mut [u8; gm1_isp_lut::GM1_ISP_LUT_BYTES];
    let mn103_dst = STAGE3B_ISP_BANK_MN103_BASE + bank_off;
    let is_default_params =
        slot.params.opacity_pct == 100 && slot.params.contrast == 0 && slot.params.saturation == 0;
    let dst_ref = &mut *arm_dst;
    if is_default_params && (rt.isp_recipe_cached_mask & (1u16 << lut_idx)) != 0 {
        gm1_isp_lut::pack_gm1_isp_lut_from_cached_payload(
            stage6_recipe_cache_slot(lut_idx),
            dst_ref,
            mn103_dst,
        );
    } else {
        gm1_isp_lut::pack_gm1_isp_lut_recipe_9x9x9(
            FilmRecipe::ALL[lut_idx],
            slot.params.opacity_pct,
            slot.params.contrast,
            slot.params.saturation,
            dst_ref,
            mn103_dst,
        );
        if is_default_params {
            stage6_recipe_cache_slot(lut_idx)
                .copy_from_slice(&dst_ref[gm1_isp_lut::GM1_ISP_LUT_HEADER_BYTES..]);
            rt.isp_recipe_cached_mask |= 1u16 << lut_idx;
        }
    }
    flush_l1_l2_sdram(
        STAGE3B_ISP_BANK_ARM_BASE + bank_off,
        STAGE3B_ISP_BANK_STRIDE,
    );
    publish_active_bank(rt);
}

/// Fills `[x0..x1) × [y0..y1)` of a live OSD plane with a `VG_sRGBA_8888` word (or clears
/// transparent on 16-bit A8I8 planes). Used for M-mode preview exposure tinting and gauge clears.
#[cfg(target_os = "none")]
unsafe fn fill_live_rect_argb(
    fb_ptr: *mut u8,
    w: usize,
    h: usize,
    stride: usize,
    bpp: usize,
    mut x0: usize,
    mut y0: usize,
    mut x1: usize,
    mut y1: usize,
    argb: u32,
) {
    if fb_ptr.is_null() || (bpp != 2 && bpp != 4) || stride < w * bpp {
        return;
    }
    x0 = x0.min(w);
    x1 = x1.min(w);
    y0 = y0.min(h);
    y1 = y1.min(h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    if bpp == 4 {
        let aligned4 = (fb_ptr as usize & 3) == 0 && (stride & 3) == 0;
        for y in y0..y1 {
            let row = fb_ptr.add(y * stride);
            if aligned4 && (x0 & 3) == 0 && (x1 & 3) == 0 {
                let slice = core::slice::from_raw_parts_mut(row.add(x0 * 4).cast::<u32>(), x1 - x0);
                slice.fill(argb);
            } else {
                for x in x0..x1 {
                    core::ptr::write_unaligned(row.add(x * 4).cast::<u32>(), argb);
                }
            }
        }
    } else if argb == 0 {
        for y in y0..y1 {
            fb_ptr
                .add(y * stride + x0 * 2)
                .write_bytes(0, (x1 - x0) * 2);
        }
    }
}

#[cfg(target_os = "none")]
unsafe fn stage6_request_config_save(rt: &mut FirmwareRuntime) {
    let encoded = rt.ui.config.encode();
    let dst = STAGE4A_CFG_ARM_ADDR as usize as *mut u8;
    core::ptr::copy_nonoverlapping(encoded.as_ptr(), dst, STORM_CFG_BYTES);
    flush_l1_l2_sdram(STAGE4A_CFG_ARM_ADDR, STORM_CFG_BYTES as u32);
    let mbox = STAGE6_INPUT_MBOX_ARM_BASE as *mut u32;
    core::ptr::write_volatile(mbox.add(13), STAGE6_SAVE_REQ_MAGIC);
    flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
    rt.ui.status_toast = gm1_ui_core::FixedName::new("SAVE REQUESTED");
}

/// Stage 6 interactive shell step: consumes physical button/dial events from MN103's Stage 6
/// input mailbox (`0x331F_ECC0`), drives `UiController`, live-rebakes the active `9×9×9` GM1
/// hardware ISP LUT bank (`< 0.05 ms` cached / debounced), and renders `MinimalHighContrastTheme`
/// directly into Panasonic's live LCD framebuffer (`0x331F_EC40`).
#[inline(never)]
#[cfg(target_os = "none")]
unsafe fn stage6_poll_step() -> u32 {
    invalidate_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
    let mbox = STAGE6_INPUT_MBOX_ARM_BASE as usize as *mut u32;
    let shell_active = core::ptr::read_volatile(mbox);
    let key_code = core::ptr::read_volatile(mbox.add(1));
    let key_seq = core::ptr::read_volatile(mbox.add(2));
    let save_ack = core::ptr::read_volatile(mbox.add(14));

    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let rt = runtime_mut();
    let mut save_ack_changed = false;
    if save_ack == STAGE6_SAVE_ACK_OK || save_ack == STAGE6_SAVE_ACK_ERR {
        let ok = save_ack == STAGE6_SAVE_ACK_OK;
        rt.ui.mark_save_result(rt.ui.config.active_slot, ok);
        core::ptr::write_volatile(mbox.add(14), 0);
        flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
        save_ack_changed = true;
    }

    if shell_active == 0 {
        // Pass-through hardware key-code probe (`--key-probe` writes "PROB" at mbox[11]):
        // renders a non-blocking 28px top-left diagnostic strip with live key seq, latest key,
        // last 4 key codes, and live OSD buffer address (`fb_arm >> 16`).
        if core::ptr::read_volatile(mbox.add(11)) == 0x5052_4F42 {
            if let Some((fb_arm, w, h, stride, bpp, _)) = read_live_osd_plane() {
                let hex = b"0123456789ABCDEF";
                let mut line = *b"S:00 K:0000 [00 00 00 00] B:0000";
                line[2] = hex[((key_seq >> 4) & 0xF) as usize];
                line[3] = hex[(key_seq & 0xF) as usize];
                let k16 = key_code & 0xFFFF;
                line[7] = hex[((k16 >> 12) & 0xF) as usize];
                line[8] = hex[((k16 >> 8) & 0xF) as usize];
                line[9] = hex[((k16 >> 4) & 0xF) as usize];
                line[10] = hex[(k16 & 0xF) as usize];
                for i in 0..4usize {
                    let s = key_seq.wrapping_sub(4 - i as u32);
                    let v = if key_seq as usize + i >= 4 {
                        core::ptr::read_volatile(mbox.add(3 + (s as usize & 7))) & 0xFF
                    } else {
                        0
                    };
                    let p = 13 + i * 3;
                    line[p] = hex[((v >> 4) & 0xF) as usize];
                    line[p + 1] = hex[(v & 0xF) as usize];
                }
                let b16 = (fb_arm >> 16) & 0xFFFF;
                line[28] = hex[((b16 >> 12) & 0xF) as usize];
                line[29] = hex[((b16 >> 8) & 0xF) as usize];
                line[30] = hex[((b16 >> 4) & 0xF) as usize];
                line[31] = hex[(b16 & 0xF) as usize];
                let text = core::str::from_utf8_unchecked(&line);
                gm1_ui_theme::render_key_probe_strip(
                    fb_arm as usize as *mut u8,
                    w,
                    h,
                    stride,
                    bpp,
                    text,
                );
                flush_l1_l2_sdram(fb_arm, (28 * stride) as u32);
                return 1;
            }
            return 0;
        }
        if rt.stage6_pending_bake_ticks > 0 {
            rt.stage6_pending_bake_ticks = 0;
            stage6_commit_isp_bank(
                rt,
                rt.stage6_pending_bake_bank as usize,
                rt.stage6_pending_bake_slot as usize,
            );
        }
        if rt.stage6_was_open || rt.stage6_hud_drawn {
            rt.stage6_was_open = false;
            rt.stage6_hud_mode = false;
            rt.stage6_hud_drawn = false;
            rt.stage6_preview_tint = 0;
            rt.ui.hud_density = gm1_ui_core::HudDensity::Full;
            rt.ui.active_screen = ActiveScreen::LiveViewHud;
            if let Some((fb_arm, w, h, stride, bpp, _)) = read_live_osd_plane() {
                gm1_ui_theme::clear_live_plane_transparent(
                    fb_arm as usize as *mut u8,
                    w,
                    h,
                    stride,
                    bpp,
                );
                flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
            }
        }
        return 0;
    }

    let Some((fb_arm, w, h, stride, bpp, _photo_style)) = read_live_osd_plane() else {
        return 0;
    };

    // shell_active == 2: GM-STORM1 Live View HUD (`DISP.` from stock Live View) — renders a
    // transparent-center HUD (top film-recipe/slot/battery bar + bottom exposure triangle) that
    // mirrors live MN103 AE telemetry (`0x70267f84` TV, `0x70267f86` AV, `0x70267f88` SV).
    // Rear Dial/shutter go straight to stock (real exposure changes); MENU/SET and the D-pad are
    // yielded to stock by the MN103 hook. Only `DISP.` (0x09) reaches this ring: it cycles density
    // and, past `Clean`, hands Live View back to stock (see `stage6_hud::DISP_EXITS_TO_STOCK`).
    if shell_active == 2 {
        let ae_ptr = (STAGE4B_OSD_DESC_ARM_BASE + 40) as usize as *const u32;
        let ae_tv_av = core::ptr::read_volatile(ae_ptr);
        let ae_sv = core::ptr::read_volatile(ae_ptr.add(1));
        let ae_lens_av = core::ptr::read_volatile(ae_ptr.add(2));
        let ae_meta = core::ptr::read_volatile(ae_ptr.add(3));
        let ae_manual_tv_av = core::ptr::read_volatile(ae_ptr.add(4));
        let ae_level = core::ptr::read_volatile(ae_ptr.add(5));
        let mut level_changed = false;
        let mut level_roll_next = rt.ui.roll_tenths_deg;
        if let Some(roll) = stage6_hud::decode_level_roll_tenths(ae_meta, ae_level) {
            if !rt.stage6_level_auto_enabled {
                rt.stage6_level_auto_enabled = true;
                rt.ui.level_enabled = true;
                level_roll_next = roll;
                level_changed = true;
            } else if rt.ui.level_enabled
                && stage6_hud::level_redraw_needed(rt.ui.roll_tenths_deg, roll)
            {
                level_roll_next = roll;
                level_changed = true;
            }
        }
        let active_slot_u32 = rt.ui.config.active_slot as u32;
        let mut full_clear = !rt.stage6_hud_drawn
            || rt.stage6_was_open
            || rt.stage6_hud_last_style != active_slot_u32;
        let mut hud_key_handled = false;
        let mut exit_to_stock = false;
        let mut publish_focus = false;
        if full_clear {
            rt.stage6_last_seq = key_seq;
            if !rt.stage6_hud_drawn {
                // Fresh HUD entry: start on Shutter (None) and publish focus=0 to MN103.
                rt.ui.direct_focus = gm1_ui_core::DirectControlFocus::None;
                publish_focus = true;
            }
        } else if key_seq != rt.stage6_last_seq {
            let pending = key_seq.wrapping_sub(rt.stage6_last_seq).min(8);
            let start_seq = key_seq.wrapping_sub(pending);
            rt.stage6_last_seq = key_seq;
            rt.ui.shell_mode = ShellMode::CustomShellActive;
            rt.ui.active_screen = ActiveScreen::LiveViewHud;
            for step in 0..pending {
                let slot_seq = start_seq.wrapping_add(step);
                let ring_val = core::ptr::read_volatile(mbox.add(3 + (slot_seq as usize & 7)));
                let raw_code = if ring_val != 0 { ring_val } else { key_code };
                if (raw_code >> 16) == 2 {
                    continue;
                }
                match raw_code & 0xFFFF {
                    9 => match stage6_hud::disp_next_density(rt.ui.hud_density) {
                        Some(next) => {
                            rt.ui.hud_density = next;
                            hud_key_handled = true;
                            full_clear = true;
                        }
                        None => {
                            exit_to_stock = true;
                            break;
                        }
                    },
                    3 => {
                        let _ = rt
                            .ui
                            .handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadLeft));
                        hud_key_handled = true;
                        publish_focus = true;
                    }
                    4 => {
                        let _ = rt
                            .ui
                            .handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadRight));
                        hud_key_handled = true;
                        publish_focus = true;
                    }
                    5 => {
                        let _ = rt
                            .ui
                            .handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadUp));
                        hud_key_handled = true;
                    }
                    6 => {
                        let _ = rt
                            .ui
                            .handle_event(HardwareEvent::ButtonPress(PhysicalButton::DpadDown));
                        hud_key_handled = true;
                    }
                    _ => {}
                }
            }
        }
        if publish_focus {
            core::ptr::write_volatile(mbox.add(12), stage6_hud::focus_to_mbox(rt.ui.direct_focus));
            flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
        }
        if exit_to_stock {
            core::ptr::write_volatile(mbox, 0);
            flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
            rt.stage6_hud_mode = false;
            rt.stage6_hud_drawn = false;
            rt.stage6_preview_tint = 0;
            rt.ui.hud_density = gm1_ui_core::HudDensity::Full;
            gm1_ui_theme::clear_live_plane_transparent(
                fb_arm as usize as *mut u8,
                w,
                h,
                stride,
                bpp,
            );
            flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
            return 0;
        }
        // Apply the resolved hardware exposure readouts unconditionally and redraw only when a
        // displayed value actually changes. Raw live AE meter jitter (e.g. in manual mode) must
        // never cause idle full-HUD redraws or drop an update when focus changes on the same tick.
        let (ss_opt, ap_opt, iso_opt, ev_opt) =
            stage6_hud::resolve_hud_exposure(ae_tv_av, ae_sv, ae_lens_av, ae_meta, ae_manual_tv_av);
        let mut exposure_changed = false;
        if let Some(ss) = ss_opt {
            if rt.ui.exposure.shutter_denom != ss {
                exposure_changed = true;
            }
            rt.ui.exposure.shutter_denom = ss;
        }
        if let Some(ap) = ap_opt {
            if rt.ui.exposure.aperture_tenths != ap {
                exposure_changed = true;
            }
            rt.ui.exposure.aperture_tenths = ap;
        }
        if let Some(iso) = iso_opt {
            if rt.ui.exposure.iso != iso {
                exposure_changed = true;
            }
            rt.ui.exposure.iso = iso;
        }
        if let Some(ev) = ev_opt {
            if rt.ui.exposure.ev_thirds != ev {
                exposure_changed = true;
            }
            rt.ui.exposure.ev_thirds = ev;
        }
        let raw_tint = if bpp == 4 {
            stage6_hud::m_mode_preview_tint(ae_tv_av, ae_sv, ae_meta, ae_manual_tv_av)
        } else {
            0
        };
        if rt.stage6_tint_cooldown > 0 {
            rt.stage6_tint_cooldown -= 1;
        }
        let sign_or_clear = raw_tint != rt.stage6_preview_tint
            && (raw_tint == 0
                || (rt.stage6_preview_tint != 0
                    && (raw_tint & 0xFFFF_FF00) != (rt.stage6_preview_tint & 0xFFFF_FF00)));
        let tint_changed = if full_clear || exposure_changed || hud_key_handled || sign_or_clear {
            raw_tint != rt.stage6_preview_tint
        } else if rt.stage6_tint_cooldown == 0 {
            stage6_hud::preview_tint_changed(rt.stage6_preview_tint, raw_tint)
        } else {
            false
        };
        if tint_changed {
            rt.stage6_preview_tint = raw_tint;
            rt.stage6_tint_cooldown = 15;
        }
        let mut save_ack_changed = save_ack_changed;
        invalidate_l1_l2_sdram(STAGE5_STILL_DESC_ARM_BASE, 64);
        let s5 = STAGE5_STILL_DESC_ARM_BASE as *const u32;
        let s5_cnt91 = core::ptr::read_volatile(s5.add(10));
        if s5_cnt91 != rt.stage5_last_cnt91 {
            rt.stage5_last_cnt91 = s5_cnt91;
            let st = core::ptr::read_volatile(s5.add(11)) & 0xF;
            let fmt = core::ptr::read_volatile(s5.add(5)) & 0xFF;
            let stg = core::ptr::read_volatile(s5.add(14)) & 0xFF;
            let yhi = (core::ptr::read_volatile(s5.add(1)) >> 16) & 0xFFFF;
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            let msg: [u8; 15] = [
                b'S',
                HEX[st as usize],
                b' ',
                b'F',
                HEX[((fmt >> 4) & 0xF) as usize],
                HEX[(fmt & 0xF) as usize],
                b' ',
                b'G',
                HEX[((stg >> 4) & 0xF) as usize],
                HEX[(stg & 0xF) as usize],
                b' ',
                HEX[((yhi >> 12) & 0xF) as usize],
                HEX[((yhi >> 8) & 0xF) as usize],
                HEX[((yhi >> 4) & 0xF) as usize],
                HEX[(yhi & 0xF) as usize],
            ];
            if let Ok(s) = core::str::from_utf8(&msg) {
                rt.ui.status_toast = gm1_ui_core::FixedName::new(s);
                save_ack_changed = true;
            }
        }
        let hud_needs_draw = full_clear
            || exposure_changed
            || level_changed
            || hud_key_handled
            || save_ack_changed
            || tint_changed;
        rt.stage6_hud_mode = true;
        rt.stage6_was_open = false;
        if hud_needs_draw {
            rt.stage6_hud_drawn = true;
            rt.stage6_hud_last_style = active_slot_u32;
            if level_changed || full_clear {
                rt.ui.roll_tenths_deg = level_roll_next;
            }
            rt.ui.shell_mode = ShellMode::CustomShellActive;
            rt.ui.active_screen = ActiveScreen::LiveViewHud;
            let fb_ptr = fb_arm as usize as *mut u8;
            if full_clear {
                fill_live_rect_argb(fb_ptr, w, h, stride, bpp, 0, 0, w, h, raw_tint);
            } else if tint_changed {
                // Only tint the visible viewfinder window so active HUD bars never flicker during
                // live M-mode exposure tint updates, while matching full_clear pixel-for-pixel.
                let (ty0, ty1) = match rt.ui.hud_density {
                    gm1_ui_core::HudDensity::Full => (44usize.min(h), h.saturating_sub(58)),
                    gm1_ui_core::HudDensity::Minimal | gm1_ui_core::HudDensity::Clean => (0, h),
                };
                fill_live_rect_argb(fb_ptr, w, h, stride, bpp, 0, ty0, w, ty1, raw_tint);
            } else if level_changed && w >= 436 && h >= 286 {
                // Clear only the center horizon gauge bounding box (286..434, 196..284) to the
                // current preview tint (transparent normally) so tilted bar segments never ghost.
                fill_live_rect_argb(fb_ptr, w, h, stride, bpp, 286, 196, 434, 286, raw_tint);
            }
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
                skip_full_panel_fill: !full_clear,
            };
            let vm = rt.ui.view_model();
            let _ = MinimalHighContrastTheme.render(&vm, &mut target);
            flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
            return target.drawn_pixels;
        }
        return 1;
    }

    let mut need_render = false;
    let was_open = rt.stage6_was_open;
    let prev_screen = rt.ui.active_screen;
    let prev_tab = rt.ui.editor_tab;

    if !rt.stage6_was_open {
        rt.stage6_was_open = true;
        rt.stage6_last_seq = key_seq;
        rt.stage6_redraw_tick = 0;
        rt.stage6_pending_bake_ticks = 0;
        rt.ui.shell_mode = ShellMode::CustomShellActive;
        rt.ui.active_screen = ActiveScreen::LutQuickMenu;
        need_render = true;
    } else if key_seq != rt.stage6_last_seq {
        let pending = key_seq.wrapping_sub(rt.stage6_last_seq).min(8);
        let start_seq = key_seq.wrapping_sub(pending);
        rt.stage6_last_seq = key_seq;
        for step in 0..pending {
            let slot_seq = start_seq.wrapping_add(step);
            let ring_val = core::ptr::read_volatile(mbox.add(3 + (slot_seq as usize & 7)));
            let raw_code = if ring_val != 0 { ring_val } else { key_code };
            // Upper 16 bits of GM1 key_code: 0 = press, 1 = hold-repeat, 2 = release (0x40214c94).
            let key_state = raw_code >> 16;
            if key_state == 2 {
                continue;
            }
            let key = raw_code & 0xFFFF;
            // Ignore hold-repeat on action/toggle buttons so a slightly long press never
            // double-toggles MENU/SET or immediately closes Q.MENU/DISP.!
            if key_state == 1 && (matches!(key, 7..=10) || key == 0x25) {
                continue;
            }
            // Silicon-verified DMC-GM1 raw physical keys at 0x4014e707:
            // Q.MENU (0x25 / 0x0A) toggles GM-STORM1 (Back to Quick Menu from Editor, Close from Quick Menu);
            // Playback=0x08 (and DISP=0x09) are always instant close/escape.
            let is_qmenu_back = key == 0x0A || key == 0x25;
            let close_shell = key == 8
                || key == 9
                || (is_qmenu_back && rt.ui.active_screen == ActiveScreen::LutQuickMenu);
            if close_shell {
                if rt.stage6_pending_bake_ticks > 0 {
                    rt.stage6_pending_bake_ticks = 0;
                    stage6_commit_isp_bank(
                        rt,
                        rt.stage6_pending_bake_bank as usize,
                        rt.stage6_pending_bake_slot as usize,
                    );
                }
                let next_mode = if key == 8 || !rt.stage6_hud_mode {
                    rt.stage6_hud_mode = false;
                    rt.stage6_hud_drawn = false;
                    rt.stage6_preview_tint = 0;
                    0u32
                } else {
                    rt.stage6_hud_drawn = false;
                    2u32
                };
                core::ptr::write_volatile(mbox, next_mode);
                flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
                rt.stage6_was_open = false;
                rt.ui.active_screen = ActiveScreen::LiveViewHud;
                gm1_ui_theme::clear_live_plane_transparent(
                    fb_arm as usize as *mut u8,
                    w,
                    h,
                    stride,
                    bpp,
                );
                flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
                return 0;
            }
            if is_qmenu_back {
                rt.ui.active_screen = ActiveScreen::LutQuickMenu;
                need_render = true;
            } else {
                let ev = match key {
                    3 => Some(HardwareEvent::ButtonPress(PhysicalButton::DpadLeft)),
                    4 => Some(HardwareEvent::ButtonPress(PhysicalButton::DpadRight)),
                    5 => Some(HardwareEvent::ButtonPress(PhysicalButton::DpadUp)),
                    6 => Some(HardwareEvent::ButtonPress(PhysicalButton::DpadDown)),
                    7 => Some(HardwareEvent::ButtonPress(PhysicalButton::MenuSet)),
                    14 => Some(HardwareEvent::RearDial(-1)),
                    15 => Some(HardwareEvent::RearDial(1)),
                    _ => None,
                };
                if let Some(event) = ev {
                    let eff = rt.ui.handle_event(event);
                    if matches!(eff, UiSideEffect::SaveCustomLutAndConfig { .. }) {
                        stage6_request_config_save(rt);
                    }
                    if rt.ui.active_screen == ActiveScreen::LiveViewHud {
                        if rt.stage6_pending_bake_ticks > 0 {
                            rt.stage6_pending_bake_ticks = 0;
                            stage6_commit_isp_bank(
                                rt,
                                rt.stage6_pending_bake_bank as usize,
                                rt.stage6_pending_bake_slot as usize,
                            );
                        }
                        core::ptr::write_volatile(mbox, 0);
                        flush_l1_l2_sdram(STAGE6_INPUT_MBOX_ARM_BASE, 64);
                        rt.stage6_was_open = false;
                        rt.stage6_preview_tint = 0;
                        gm1_ui_theme::clear_live_plane_transparent(
                            fb_arm as usize as *mut u8,
                            w,
                            h,
                            stride,
                            bpp,
                        );
                        flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
                        return 0;
                    }
                    if matches!(
                        eff,
                        UiSideEffect::LutSelectionChanged { .. } | UiSideEffect::LutParamsChanged
                    ) {
                        let slot_idx = rt.ui.config.active_slot as usize;
                        let target_bank = slot_idx;
                        if target_bank < 5 {
                            publish_active_bank(rt);
                            let slot = rt.ui.config.slots[slot_idx];
                            let lut_idx = slot.lut_index as usize;
                            let cache_hit = lut_idx < FilmRecipe::ALL.len()
                                && slot.params.opacity_pct == 100
                                && slot.params.contrast == 0
                                && slot.params.saturation == 0
                                && (rt.isp_recipe_cached_mask & (1u16 << lut_idx)) != 0;
                            if cache_hit {
                                rt.stage6_pending_bake_ticks = 0;
                                stage6_commit_isp_bank(rt, target_bank, slot_idx);
                            } else {
                                // Debounce uncached/custom ISP bake (~150 ms) so dial scrolling
                                // never blocks UI redraws.
                                rt.stage6_pending_bake_bank = target_bank as u8;
                                rt.stage6_pending_bake_slot = slot_idx as u8;
                                rt.stage6_pending_bake_ticks = 15;
                            }
                        }
                        rt.slot_baked = false;
                        rt.cached_17 = false;
                    }
                    need_render = true;
                }
            }
        }
    }

    rt.stage6_redraw_tick = rt.stage6_redraw_tick.wrapping_add(1);
    if save_ack_changed {
        need_render = true;
    }

    if need_render {
        let fb_ptr = fb_arm as usize as *mut u8;
        let split_x = w / 2;
        let same_screen_and_tab =
            was_open && prev_screen == rt.ui.active_screen && prev_tab == rt.ui.editor_tab;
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
            skip_full_panel_fill: same_screen_and_tab,
        };
        let aligned4 = (fb_ptr as usize & 3) == 0 && (stride & 3) == 0;
        // Clear full framebuffer ONLY on initial open or screen transitions (e.g. Editor -> Quick Menu).
        // Skipping the 1.38 MB pre-wipe on same-screen value/cursor edits prevents L2 write-back
        // evictions from flashing a blank violet panel to the live 60 Hz LCD before text redraws!
        if !was_open || prev_screen != rt.ui.active_screen {
            for y in 0..h {
                let row = fb_ptr.add(y * stride);
                if bpp == 4 {
                    // Fill left half (x = 0..split_x) with VG_sRGBA_8888 0x0000_0000 (alpha=0,
                    // 100% undimmed transparent Live View!), and fill right panel with deep violet.
                    if aligned4 {
                        let pixels = core::slice::from_raw_parts_mut(row.cast::<u32>(), w);
                        pixels[..split_x].fill(0x0000_0000);
                        pixels[split_x..w].fill(0x1E18_36F0);
                    } else {
                        for x in 0..split_x {
                            core::ptr::write_unaligned(row.add(x * 4).cast::<u32>(), 0x0000_0000);
                        }
                        for x in split_x..w {
                            core::ptr::write_unaligned(row.add(x * 4).cast::<u32>(), 0x1E18_36F0);
                        }
                    }
                } else {
                    row.write_bytes(0, split_x * bpp);
                    for x in split_x..w {
                        core::ptr::write_unaligned(row.add(x * 2).cast::<u16>(), 0xE8E0);
                    }
                }
            }
        }
        let vm = rt.ui.view_model();
        let _ = MinimalHighContrastTheme.render(&vm, &mut target);
        // Single UniPhier L2 range flush (avoids 480x per-row L2 sync barriers on hardware!).
        flush_l1_l2_sdram(fb_arm, (h * stride) as u32);
        return target.drawn_pixels;
    } else if rt.stage6_pending_bake_ticks > 0 {
        rt.stage6_pending_bake_ticks -= 1;
        if rt.stage6_pending_bake_ticks == 0 {
            stage6_commit_isp_bank(
                rt,
                rt.stage6_pending_bake_bank as usize,
                rt.stage6_pending_bake_slot as usize,
            );
        }
    }
    1
}

#[cfg(not(target_os = "none"))]
unsafe fn stage6_poll_step() -> u32 {
    0
}

#[inline(never)]
unsafe fn ipc_render_osd_buffer(arm_addr: u32) -> u32 {
    if arm_addr == STAGE4B_OSD_DESC_ARM_BASE {
        invalidate_l1_l2_sdram(arm_addr, 40);
        let d = arm_addr as usize as *const u32;
        let magic = core::ptr::read_volatile(d);
        let output = core::ptr::read_volatile(d.add(1));
        let src_addr = core::ptr::read_volatile(d.add(3));
        let stride = core::ptr::read_volatile(d.add(4)) as usize;
        let w = core::ptr::read_volatile(d.add(7)) as usize;
        let h = core::ptr::read_volatile(d.add(8)) as usize;
        let photo_style = core::ptr::read_volatile(d.add(9));
        if magic != STAGE4B_OSD_DESC_MAGIC
            || output != 0
            || !(160..=1280).contains(&w)
            || !(120..=960).contains(&h)
            || stride > 4096
            || stride < w * 2
        {
            return IPC_INVALID;
        }
        let bpp = if stride >= w * 4 { 4 } else { 2 };
        let Some(fb_arm) = translate_osd_fb_addr(src_addr) else {
            return IPC_INVALID;
        };
        let Some(total_bytes) = h.checked_mul(stride) else {
            return IPC_INVALID;
        };
        if (fb_arm as u64) + (total_bytes as u64) > 0x4000_0000 {
            return IPC_INVALID;
        }
        let Some(_lease) = RuntimeLease::acquire() else {
            return BUSY;
        };
        let rt = runtime_mut();
        let (style_label, recipe_label) = match photo_style {
            1..=5 => {
                let idx = (photo_style - 1) as usize;
                let lut_idx = rt.ui.config.slots[idx].lut_index as usize;
                let recipe_name = if lut_idx < FilmRecipe::ALL.len() {
                    FilmRecipe::ALL[lut_idx].name()
                } else {
                    "CUSTOM"
                };
                let s_lbl = match photo_style {
                    1 => "S1",
                    2 => "S2",
                    3 => "S3",
                    4 => "S4",
                    _ => "S5",
                };
                (s_lbl, recipe_name)
            }
            6 => ("C6", "GAMEBOY 1998"),
            _ => return 0,
        };
        let bar_bytes = (h.min(gm1_ui_theme::LIVE_HUD_BANNER_HEIGHT) * stride) as u32;
        // Stage 5 live diagnostic telemetry on the crisp top HUD banner (zero heap):
        // shows hit counts for Task 27 jobs 0xF8060090 (90), 0x00021090 (21), 0xF8060091 (91),
        // plus last src_y hex, width, and status from 0x331FEC80..0x331FECAF.
        let mut diag_buf = [0u8; 48];
        let diag_label: &str = {
            invalidate_l1_l2_sdram(STAGE5_STILL_DESC_ARM_BASE, 64);
            let s5 = STAGE5_STILL_DESC_ARM_BASE as *const u32;
            let c90 = core::ptr::read_volatile(s5.add(8)) & 0xF;
            let c21 = core::ptr::read_volatile(s5.add(9)) & 0xF;
            let c91 = core::ptr::read_volatile(s5.add(10)) & 0xF;
            let st = core::ptr::read_volatile(s5.add(11)) & 0xF;
            let sy = core::ptr::read_volatile(s5.add(1));
            let sw = core::ptr::read_volatile(s5.add(3));
            if c90 != 0 || c21 != 0 || c91 != 0 {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                let mut pos = 0usize;
                let mut push = |b: u8| {
                    if pos < diag_buf.len() {
                        diag_buf[pos] = b;
                        pos += 1;
                    }
                };
                for &b in b"90:" {
                    push(b);
                }
                push(HEX[c90 as usize]);
                for &b in b" 21:" {
                    push(b);
                }
                push(HEX[c21 as usize]);
                for &b in b" 91:" {
                    push(b);
                }
                push(HEX[c91 as usize]);
                for &b in b" Y:" {
                    push(b);
                }
                for shift in (0..8).rev() {
                    push(HEX[((sy >> (shift * 4)) & 0xF) as usize]);
                }
                for &b in b" W:" {
                    push(b);
                }
                for shift in (0..4).rev() {
                    push(HEX[((sw >> (shift * 4)) & 0xF) as usize]);
                }
                for &b in b" S:" {
                    push(b);
                }
                push(HEX[st as usize]);
                core::str::from_utf8(&diag_buf[..pos]).unwrap_or(recipe_label)
            } else {
                recipe_label
            }
        };
        let drawn = gm1_ui_theme::render_live_hud_banner(
            fb_arm as usize as *mut u8,
            w,
            h,
            stride,
            bpp,
            style_label,
            diag_label,
        );
        if drawn > 0 {
            flush_l1_l2_sdram(fb_arm, bar_bytes);
        }
        return drawn;
    }

    let dst = arm_addr as usize as *mut u32;
    if !valid_osd(dst) || !camera::external(dst.cast(), OSD_BYTES) {
        return IPC_INVALID;
    }
    let drawn = gm1_render_osd_frame(dst);
    if drawn != BUSY {
        flush_l1_l2_sdram(arm_addr, OSD_BYTES as u32);
    }
    drawn
}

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
            publish_active_bank(rt);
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
            publish_active_bank(rt);
            arg
        }
        IPC_CMD_EXPORT_GM1_ISP_LUT => {
            let Some(arm_addr) = translate_mn103_to_arm_sdram(arg) else {
                return IPC_INVALID;
            };
            let off = arm_addr & 0x0FFF_FFFF;
            let Some(end_off) = off.checked_add(gm1_isp_lut::GM1_ISP_LUT_BYTES as u32) else {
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
            let out = &mut *(arm_addr as usize as *mut [u8; gm1_isp_lut::GM1_ISP_LUT_BYTES]);
            gm1_isp_lut::pack_gm1_isp_lut(&rt.working_lut_33, out, arg);
            flush_l1_l2_sdram(arm_addr, gm1_isp_lut::GM1_ISP_LUT_BYTES as u32);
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
        IPC_CMD_STAGE5_GRADE_STILL => stage5_grade_still_luma(STAGE5_STILL_DESC_ARM_BASE),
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
/// Stock GM1 `03_armcode` `os_sleep_ms(uint32_t ms)` Thumb entry (`0x000e1d1e | 1`):
/// computes `(ms + 9) / 10` ticks, invokes µITRON `dly_tsk` (`0x001a76ac`), and returns `0`.
#[cfg(target_os = "none")]
const GM1_STOCK_OS_SLEEP_MS_THUMB: u32 = 0x000E_1D1F;
/// MN103 Stage 4a checkpoint word (`0xB31FF020` uncached -> `0x331FF020` cached ARM).
#[cfg(target_os = "none")]
const STAGE4A_CKPT_ARM_ADDR: u32 = 0x331F_F020;
/// MN103 Stage 4a 512-byte `A:\STORM1.CFG` staging buffer (`0xB31FEA00` -> `0x331FEA00`).
#[cfg(target_os = "none")]
const STAGE4A_CFG_ARM_ADDR: u32 = 0x331F_EA00;
/// Generic MN103 -> ARM SDRAM command mailbox (`0xB31FF024` -> `0x331FF024`):
/// `[cmd: u32, arg: u32, reply_mn103: u32, req_seq: u32]`.
#[cfg(target_os = "none")]
const SDRAM_CMD_MBOX_ARM_ADDR: u32 = 0x331F_F024;

/// Background 20 Hz µITRON Task 1 mailbox poller entered after stock `0x0000a040` (`act_tsk(47)`).
///
/// Sleeps via stock `0x000e1d1f` (`os_sleep_ms` -> `dly_tsk`), invalidates `0x331FF020..0x331FF040`
/// via stock `0x0003_0AC9`, and services:
/// 1. Stage 4a `A:\STORM1.CFG` reload (`*(0x331FF020) == 5` -> re-bake 5 ISP banks -> `6`), and
/// 2. Generic MN103 -> ARM SDRAM command mailbox at `0x331FF024` (`[cmd, arg, reply_mn103, seq]`).
#[inline(never)]
#[cfg(target_os = "none")]
unsafe fn task1_mailbox_loop() -> u32 {
    let sleep_ms: unsafe extern "C" fn(u32) -> u32 =
        core::mem::transmute(GM1_STOCK_OS_SLEEP_MS_THUMB as usize);
    let mut last_seq: u32 = 0;
    let mut splash_frame: u8 = 0;
    let mut splash_active = false;
    let mut splash_done = false;

    // Poll immediately (~20 ms after cold boot) so the GM-STORM1 startup splash appears right
    // as the LCD backlight turns on, before Live View pops up.
    if sleep_ms(20) != 0 {
        return 0;
    }

    loop {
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

        // 3. Stage 5 pre-JPEG full-res still grading: MN103 writes "YC51" at 0xB31FEC80
        //    right before hardware JPEG encode (0x7bd554ca -> 0x7bd2eb49) and waits for STR1.
        invalidate_l1_l2_sdram(STAGE5_STILL_DESC_ARM_BASE, 64);
        if core::ptr::read_volatile(STAGE5_STILL_DESC_ARM_BASE as *const u32)
            == STAGE5_STILL_DESC_MAGIC
        {
            stage5_grade_still_luma(STAGE5_STILL_DESC_ARM_BASE);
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

/// Native GM1 `03_armcode` IPC callback adapter (dispatch word 45).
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

/// C-ABI entry hook invoked from firmware trampoline. Initializes static runtime state.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_storm1_entry")]
pub extern "C" fn gm1_storm1_entry() -> u32 {
    let Some(_lease) = RuntimeLease::acquire() else {
        return 0;
    };
    // SAFETY: The dispatch lease excludes reentry.
    let _ = unsafe { runtime_mut() };
    DISPATCH_MAGIC
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn signal_fixed_point_arm_fixture() {
        use gm1_ui_core::studio::{Studio, Toolkit};
        let mut cfg = StormConfig::default();
        cfg.slots[0].engine_mode = LutEngineMode::ModeA_HybridIsp;
        let mut tools = Toolkit::default();
        let s = &mut tools.0[0];
        s.0[Studio::CAMERA_PROFILE] = 0;
        s.0[110] = 0;
        s.0[121] = 2;
        s.0[134] = 2;
        s.0[135] = 10;
        s.0[136] = 1;
        s.0[137] = 2;
        s.0[138] = 3;
        s.0[139] = 8;
        s.0[140] = 2;
        s.0[141] = 3;
        s.0[142] = 8;
        s.0[143] = 4;
        let mut frames = Vec::new();
        let mut state = gm1_lut::signal::Feedback::default();
        for frame in 0..2u32 {
            let mut input = vec![0u8; 96 * 48 * 2];
            for y in 0..48usize {
                for x in (0..96usize).step_by(2) {
                    let i = (y * 96 + x) * 2;
                    input[i] = ((x * 7 + y * 5 + frame as usize * 19) % 256) as u8;
                    input[i + 1] = (80 + (x + frame as usize * 3) % 96) as u8;
                    input[i + 2] = ((x * 11 + y * 3 + 50 + frame as usize * 13) % 256) as u8;
                    input[i + 3] = (170 - (y + frame as usize * 5) % 120) as u8;
                }
            }
            let mut output = input.clone();
            assert!(state.apply(
                &s.0,
                &mut output,
                (96, 48),
                true,
                gm1_lut::signal::Input {
                    frame: gm1_lut::lab::Frame {
                        seed: frame,
                        slot: 0,
                        shot: 0,
                    },
                    audio: 0,
                },
            ));
            frames.push((input, output));
        }
        if let Some(path) = std::env::var_os("GM1_SIGNAL_FIXTURES") {
            let mut file = Vec::new();
            file.extend_from_slice(&cfg.encode());
            file.extend_from_slice(&tools.encode());
            for (input, output) in frames {
                file.extend_from_slice(&(input.len() as u32).to_le_bytes());
                file.extend_from_slice(&input);
                file.extend_from_slice(&output);
            }
            std::fs::write(path, file).unwrap();
        }
    }

    #[test]
    fn proof_layout_offsets_match_rust() {
        use core::mem::{offset_of, size_of};
        let p = size_of::<usize>();
        assert_eq!(size_of::<DispatchTable>(), 46 * p);
        macro_rules! offsets {
            ($ty:ty, $($field:ident => $off:expr),* $(,)?) => {
                $(assert_eq!(offset_of!($ty, $field), $off, stringify!($ty.$field));)*
            };
        }
        offsets!(DispatchTable,
            magic => 0, entry => p, clean_dcache => 2 * p, upload_identity_isp_lut => 3 * p,
            on_input_event => 4 * p, render_osd_frame => 5 * p, process_yuv_capture => 6 * p,
            benchmark_slider_rebake => 7 * p, apply_grain_yuyv => 8 * p,
            slider_preview_10 => 9 * p, hook_touch_hitbox => 10 * p,
            hook_pre_jpeg_yuv => 11 * p, apply_mode_b17_yuyv => 12 * p,
            apply_halation_yuyv => 13 * p, apply_light_leak_yuyv => 14 * p,
            apply_glitch_rack_yuyv => 15 * p, apply_retro_dither_yuyv => 16 * p,
            clone_look_from_yuyv => 17 * p, apply_neural_look_yuyv => 18 * p,
            apply_date_stamp_yuyv => 19 * p, process_still_frame_yuyv => 20 * p,
            load_config_bytes => 21 * p, save_config_bytes => 22 * p,
            load_lut_file_bytes => 23 * p, load_neural_model_bytes => 24 * p,
            sync_camera_telemetry => 25 * p, tick_live_view => 26 * p,
            render_focus_peaking_osd => 27 * p, update_histogram_yuyv => 28 * p,
            sync_hud_sensors => 29 * p, cold_start => 30 * p, live_frame => 31 * p,
            config_io => 32 * p, capture_frame => 33 * p, save_slot => 34 * p,
            restore_slot => 35 * p, preview_frame => 36 * p, tools_io => 37 * p,
            audio_level => 38 * p, bracket => 39 * p, shot_metadata => 40 * p,
            snap_position => 41 * p, capture_to_sink => 42 * p, video_hook => 43 * p,
            ipc_dispatch => 44 * p, ipc_native_callback => 45 * p,
        );
        assert_eq!(size_of::<CameraFrame>(), 5 * p + 8);
        offsets!(CameraFrame,
            data => 0, bytes => p, width => 2 * p, height => 3 * p,
            stride => 4 * p, format => 5 * p, owner => 5 * p + 4,
        );
        let live_unaligned = 5 * p + 8 + p + p + 9 * 4;
        assert_eq!(size_of::<LiveFrame>(), live_unaligned.div_ceil(p) * p);
        offsets!(LiveFrame,
            frame => 0, overlay => 5 * p + 8, overlay_bytes => 5 * p + 8 + p,
            exposure => 5 * p + 8 + 2 * p, lens => 5 * p + 8 + 2 * p + 4,
            rtc => 5 * p + 8 + 2 * p + 8, battery => 5 * p + 8 + 2 * p + 12,
            shots => 5 * p + 8 + 2 * p + 16, roll => 5 * p + 8 + 2 * p + 20,
            event => 5 * p + 8 + 2 * p + 24, arg0 => 5 * p + 8 + 2 * p + 28,
            arg1 => 5 * p + 8 + 2 * p + 32,
        );
        assert_eq!(size_of::<gm1_ui_core::studio::Studio>(), 180);
        assert_eq!(size_of::<gm1_ui_core::studio::Toolkit>(), 5 * 180);
        assert_eq!(STORM_CFG_BYTES, 512);
        assert_eq!((OSD_WIDTH, OSD_HEIGHT), (720, 480));
        assert_eq!(OSD_BYTES, 720 * 480 * 4);
        assert_eq!(
            (DCACHE_LINE_BYTES, SHAPER_LEN, RESIDUAL_SIZE),
            (32, 256, 10)
        );
        assert_eq!((WORKING_LUT_SIZE, gm1_lut::L1_LUT_SIZE), (33, 17));
        assert_eq!((WORKING_LUT_ENTRIES, L1_LUT_ENTRIES), (35937, 4913));
        assert_eq!(WORKING_LUT_ENTRIES + 1, 35938);
        assert_eq!(gm1_ui_core::shooting::META_BYTES, 1044);
        assert_eq!(gm1_ui_core::CUSTOM_SLOT_COUNT, 5);
        assert_eq!(BASE_BYTES, 35937 * 6 + 12);
        assert_eq!(SLOT_SNAPSHOT_BYTES, 431256);
        // Disk offsets mirror Runtime.lean: config_slot_bounds, lab_sector, studio_sector.
        for slot in 0..5usize {
            assert!(16 + slot * 80 + 26 + 42 <= 508);
            assert!(16 + slot * 80 + 68 + 12 <= 416);
            assert!(416 + slot * 18 + 18 <= 506);
            let roll = if slot == 4 { 506 } else { 8 + 2 * slot };
            assert!(roll + 2 <= 508);
            assert!(8 + slot * 90 + 179 / 2 < 508);
        }
    }

    #[test]
    fn grade_pipeline_arm_fixture() {
        use gm1_ui_core::studio::{Studio, Toolkit};
        const CUBE: &str =
            "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let mut base = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        gm1_lut::parse_any_lut_into_33("cube", CUBE, &mut base).unwrap();
        let mut cfg = StormConfig::default();
        cfg.slots[0].engine_mode = LutEngineMode::ModeB_SoftwareNeon;
        cfg.slots[0].params.opacity_pct = 85;
        cfg.slots[0].params.contrast = 12;
        cfg.slots[0].lab.set(0, 1);
        let mut tools = Toolkit::default();
        tools.0[0].0[Studio::TONE_CONTRAST] = 12;
        tools.0[0].0[Studio::TONE_WARMTH] = 10;
        tools.0[0].0[Studio::NEGATIVE] = 1;
        tools.0[0].0[Studio::KEY_HUE] = 4;
        tools.0[0].0[Studio::KEY_WIDTH] = 6;
        tools.0[0].0[Studio::REPLACE_HUE] = 3;
        tools.0[0].0[Studio::REPLACE_MIX] = 9;
        tools.0[0].0[Studio::ISOLATION] = 5;
        tools.0[0].0[Studio::SKIN_PROTECT] = 2;
        tools.0[0].0[Studio::CAMERA_PROFILE] = 2;
        let mut working = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        gm1_lut::bake_grade_33(
            &base,
            None,
            &cfg.slots[0].params,
            &cfg.slots[0].lab,
            &tools.0[0].0,
            &mut working,
        );
        let mut input = vec![0u8; 96 * 48 * 2];
        for y in 0..48usize {
            for x in (0..96usize).step_by(2) {
                let i = (y * 96 + x) * 2;
                input[i] = ((x * 5 + y * 3) % 256) as u8;
                input[i + 1] = (96 + x) as u8;
                input[i + 2] = ((x * 7 + y * 11 + 40) % 256) as u8;
                input[i + 3] = (160 - y) as u8;
            }
        }
        let mut output = input.clone();
        gm1_lut::pipeline::apply_mode_b_yuyv(&working, &mut output);
        if let Some(path) = std::env::var_os("GM1_GRADE_FIXTURES") {
            let mut file = Vec::new();
            file.extend_from_slice(&(CUBE.len() as u32).to_le_bytes());
            file.extend_from_slice(CUBE.as_bytes());
            file.extend_from_slice(&cfg.encode());
            file.extend_from_slice(&tools.encode());
            file.extend_from_slice(&(input.len() as u32).to_le_bytes());
            file.extend_from_slice(&input);
            file.extend_from_slice(&output);
            std::fs::write(path, file).unwrap();
        }
    }

    #[test]
    fn test_all_c_abi_firmware_hooks_null_guards_and_screens_on_host() {
        {
            let _owner = RuntimeLease::acquire().unwrap();
            std::thread::spawn(|| {
                assert_eq!(gm1_on_input_event(2, 1, 0), BUSY);
                assert_eq!(gm1_sync_hud_sensors(1, 2, 3), BUSY);
                assert_eq!(gm1_storm1_entry(), 0);
            })
            .join()
            .unwrap();
        }
        let mut scratch = [0u32; 16];
        let frame = scratch.as_mut_ptr().cast();
        unsafe {
            assert_eq!(
                gm1_process_still_frame_yuyv(frame, usize::MAX - 1, 8),
                u32::MAX
            );
            assert_eq!(
                gm1_render_focus_peaking_osd(frame, scratch.as_mut_ptr(), 4, 4),
                0
            );
            assert_eq!(gm1_upload_identity_isp_lut(frame.cast(), frame.cast()), 1);
            assert_eq!(gm1_process_yuv_capture(frame, 5), 1);
        }
        // 1. Entry magic & cache clean wrapper
        assert_eq!(gm1_storm1_entry(), DISPATCH_MAGIC);
        let dummy = [0u8; 64];
        unsafe { gm1_clean_dcache_range(dummy.as_ptr(), dummy.len()) };

        // 2. Null-pointer guards on all pointer-taking C-ABI entry points
        unsafe {
            assert_eq!(
                gm1_upload_identity_isp_lut(core::ptr::null_mut(), core::ptr::null_mut()),
                1
            );
            assert_eq!(gm1_render_osd_frame(core::ptr::null_mut()), 0);
            assert_eq!(gm1_process_yuv_capture(core::ptr::null_mut(), 16), 1);
            assert_eq!(
                gm1_benchmark_slider_rebake(core::ptr::null_mut(), core::ptr::null_mut(), 100, 0),
                1
            );
            assert_eq!(gm1_apply_grain_yuyv(core::ptr::null_mut(), 16, 16, 1), 1);
            assert_eq!(
                gm1_slider_preview_10(core::ptr::null_mut(), core::ptr::null_mut(), 100, 0),
                1
            );
        }

        // 3. Valid ISP shaper + 10^3 residual upload, slider preview, and full 33^3 rebake
        let mut shaper = vec![0u16; 3 * SHAPER_LEN];
        let mut residual = vec![0u16; RESIDUAL_SIZE * RESIDUAL_SIZE * RESIDUAL_SIZE * 3];
        unsafe {
            assert_eq!(
                gm1_upload_identity_isp_lut(shaper.as_mut_ptr(), residual.as_mut_ptr()),
                0
            );
            assert_eq!(shaper[SHAPER_LEN - 1], gm1_lut::Q12_ONE);
            assert_eq!(
                gm1_slider_preview_10(shaper.as_mut_ptr(), residual.as_mut_ptr(), 80, 15),
                0
            );
            assert_eq!(
                gm1_benchmark_slider_rebake(shaper.as_mut_ptr(), residual.as_mut_ptr(), 85, 10),
                0
            );
        }

        // 4. Input event router: all button codes (0..=10), invalid code, dial, touch, invalid kind
        assert_eq!(gm1_on_input_event(99, 0, 0), 0xFFFF_FFFF);
        assert_eq!(gm1_on_input_event(0, 999, 0), 0xFFFF_FFFF);
        assert_eq!(gm1_on_input_event(1, 999, 0), 0xFFFF_FFFF);
        for code in 0..=10 {
            let _ = gm1_on_input_event(0, code, 0);
        }
        let _ = gm1_on_input_event(2, 1, 0); // RearDial +1
        let _ = gm1_on_input_event(3, 360, 240); // TouchPoint

        // 5. OSD render across LiveView, QuickMenu, Editor, StartupSplash, and StockFallbackMode
        let mut fb = vec![0u32; (OSD_WIDTH * OSD_HEIGHT) as usize];
        // Ensure LiveViewHud
        let _ = gm1_on_input_event(0, 6, 0);
        let live_px = unsafe { gm1_render_osd_frame(fb.as_mut_ptr()) };
        assert!(live_px > 0);

        // Quick Menu
        let st_qm = gm1_on_input_event(0, 8, 0);
        assert_eq!((st_qm >> 2) & 0x3, 1);
        assert!(unsafe { gm1_render_osd_frame(fb.as_mut_ptr()) } > 0);

        // LUT Editor
        let st_ed = gm1_on_input_event(0, 4, 0);
        assert_eq!((st_ed >> 2) & 0x3, 2);
        assert!(unsafe { gm1_render_osd_frame(fb.as_mut_ptr()) } > 0);

        // StartupSplash
        unsafe { runtime_mut().ui.start_splash() };
        let st_sp = gm1_on_input_event(2, 0, 0);
        assert_eq!((st_sp >> 2) & 0x3, 3);
        assert_eq!(
            unsafe { gm1_render_osd_frame(fb.as_mut_ptr()) },
            OSD_WIDTH * OSD_HEIGHT
        );
        // Shutter half-press (code 10) instant-dismisses splash
        let st_dismiss = gm1_on_input_event(0, 10, 0);
        assert_eq!((st_dismiss >> 2) & 0x3, 0);

        // 6. YUV capture, pre-JPEG hook, grain, and touch hitbox (CustomShellActive vs StockFallbackMode)
        let mut yuyv = vec![128u8; 32 * 8 * 2];
        assert_eq!(
            unsafe { gm1_hook_pre_jpeg_yuv(yuyv.as_mut_ptr(), yuyv.len()) },
            0
        );
        assert_eq!(
            unsafe { gm1_apply_mode_b17_yuyv(core::ptr::null_mut(), yuyv.len()) },
            1
        );
        assert_eq!(
            unsafe { gm1_apply_mode_b17_yuyv(yuyv.as_mut_ptr(), yuyv.len()) },
            0
        );
        unsafe {
            assert!(runtime_mut().cached_17);
            assert_eq!(
                gm1_benchmark_slider_rebake(shaper.as_mut_ptr(), residual.as_mut_ptr(), 85, 10),
                0
            );
            assert!(!runtime_mut().cached_17);
            assert_eq!(gm1_apply_mode_b17_yuyv(yuyv.as_mut_ptr(), yuyv.len()), 0);
            let rt = runtime_mut();
            assert!(rt.cached_17);
            rebake_active_slot(rt, false);
            assert!(!rt.cached_17);
        }
        let packed_grain = 1u32 | (2 << 8) | (42 << 24);
        assert_eq!(
            unsafe { gm1_apply_grain_yuyv(yuyv.as_mut_ptr(), 32, 8, packed_grain) },
            0
        );
        assert_eq!(
            unsafe { gm1_apply_halation_yuyv(core::ptr::null_mut(), 32, 8, 2) },
            1
        );
        assert_eq!(
            unsafe { gm1_apply_halation_yuyv(yuyv.as_mut_ptr(), 32, 8, 2) },
            0
        );
        assert_eq!(
            unsafe { gm1_apply_light_leak_yuyv(core::ptr::null_mut(), 32, 8, 1, 42) },
            1
        );
        assert_eq!(
            unsafe { gm1_apply_light_leak_yuyv(yuyv.as_mut_ptr(), 32, 8, 1, 42) },
            0
        );
        assert_eq!(
            unsafe { gm1_apply_glitch_yuyv(core::ptr::null_mut(), 32, 8, 1 | (60 << 8)) },
            1
        );
        assert_eq!(
            unsafe { gm1_apply_glitch_yuyv(yuyv.as_mut_ptr(), 32, 8, 1 | (60 << 8) | (42 << 16)) },
            0
        );
        assert_eq!(
            unsafe { gm1_apply_glitch_rack_yuyv(core::ptr::null_mut(), 32, 8, 0x15, 42) },
            1
        );
        assert_eq!(
            unsafe { gm1_apply_glitch_rack_yuyv(yuyv.as_mut_ptr(), 32, 8, 0x15, 42) },
            0
        );
        assert_eq!(gm1_hook_touch_hitbox(200, 400), 1);

        // Toggle StockFallbackMode (ButtonHold Fn1 = kind 1, code 7)
        let st_fb = gm1_on_input_event(1, 7, 0);
        assert_eq!(st_fb & 0x3, 1);
        assert_eq!(unsafe { gm1_render_osd_frame(fb.as_mut_ptr()) }, 0);
        assert_eq!(
            unsafe { gm1_hook_pre_jpeg_yuv(yuyv.as_mut_ptr(), yuyv.len()) },
            0
        );
        assert_eq!(
            unsafe { gm1_apply_mode_b17_yuyv(core::ptr::null_mut(), yuyv.len()) },
            1
        );
        assert_eq!(
            unsafe { gm1_apply_mode_b17_yuyv(yuyv.as_mut_ptr(), yuyv.len()) },
            0
        );
        // Stock FUN_0001371c hitbox: inside [132..=509] x [390..=430] -> 1, outside -> 0
        assert_eq!(gm1_hook_touch_hitbox(300, 400), 1);
        assert_eq!(gm1_hook_touch_hitbox(10, 10), 0);

        // Restore CustomShellActive
        let st_back = gm1_on_input_event(1, 7, 0);
        assert_eq!(st_back & 0x3, 0);

        // 7. New Day-1 hardware bridge hooks: telemetry + RTC, live tick, SD config/LUT/.nn, unified still pipeline, focus peaking
        let exp_packed = 500u32 | (17u32 << 16) | ((-2i8 as u8 as u32) << 24);
        let lens_packed = 800u32 | (20u32 << 16) | (25u32 << 24); // ISO 800, 20mm, 2.5m
        let rtc_packed = 26u32 | (12u32 << 7) | (13u32 << 11) | (19u32 << 16) | (55u32 << 21);
        assert_eq!(
            gm1_sync_camera_telemetry(exp_packed, lens_packed, rtc_packed),
            0
        );
        unsafe {
            let rt = runtime_mut();
            assert_eq!(rt.ui.exposure.shutter_denom, 500);
            assert_eq!(rt.ui.exposure.aperture_tenths, 17);
            assert_eq!(rt.ui.exposure.iso, 800);
            assert_eq!(rt.ui.zone_focus.focal_len_mm, 20);
            assert_eq!(rt.ui.zone_focus.focus_dist_dm, 25);
            assert_eq!(rt.rtc_date.year, 2026);
            assert_eq!(rt.rtc_date.day, 13);
            assert_eq!(rt.rtc_date.minute, 55);
        }

        // Tick live view (splash + glitch drift)
        unsafe {
            let rt = runtime_mut();
            rt.ui.start_splash();
            rt.ui.active_slot_mut().params.glitch_rack.set_layer(
                gm1_lut::GlitchLayer::WaveFold,
                true,
                50,
            );
            rt.ui.active_slot_mut().params.glitch_rack.live_drift = true;
        }
        let tick_flags = gm1_tick_live_view();
        assert_eq!(tick_flags & 3, 3);
        let _ = gm1_on_input_event(0, 10, 0); // dismiss splash

        // SD config save -> load round-trip + invalid guard
        let mut cfg_bytes = [0u8; STORM_CFG_BYTES];
        assert_eq!(
            unsafe { gm1_save_config_bytes(core::ptr::null_mut(), STORM_CFG_BYTES) },
            0
        );
        assert_eq!(
            unsafe { gm1_save_config_bytes(cfg_bytes.as_mut_ptr(), STORM_CFG_BYTES) },
            STORM_CFG_BYTES as u32
        );
        assert_eq!(
            unsafe { gm1_load_config_bytes(cfg_bytes.as_ptr(), STORM_CFG_BYTES) },
            0
        );
        cfg_bytes[0] ^= 0xFF;
        assert_eq!(
            unsafe { gm1_load_config_bytes(cfg_bytes.as_ptr(), STORM_CFG_BYTES) },
            1
        );

        // SD .cube LUT load + invalid guard
        let mini_cube = b"LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        assert_eq!(
            unsafe { gm1_load_lut_file_bytes(mini_cube.as_ptr(), mini_cube.len(), 0) },
            0
        );
        let base = unsafe { runtime_mut().base_lut_33.to_vec() };
        let working = unsafe { runtime_mut().working_lut_33.to_vec() };
        for (format, bytes) in [
            (0, &b"LUT_3D_SIZE 33\n1 0 0\n0 1 0\n"[..]),
            (1, b"LUT_3D_SIZE 2\n4095 0 0\n"),
            (2, b"1023 0 0\n"),
            (3, mini_cube),
        ] {
            assert_eq!(
                unsafe { gm1_load_lut_file_bytes(bytes.as_ptr(), bytes.len(), format) },
                1
            );
            unsafe {
                let rt = runtime_mut();
                assert_eq!(rt.base_lut_33.as_slice(), base);
                rebake_active_slot(rt, false);
                assert_eq!(rt.working_lut_33.as_slice(), working);
            }
        }
        assert_eq!(
            unsafe { gm1_load_lut_file_bytes(b"BAD_FILE".as_ptr(), 8, 0) },
            1
        );
        assert_eq!(
            unsafe { gm1_load_neural_model_bytes(b"BAD_MODEL".as_ptr(), 9) },
            1
        );

        // Unified bare-metal still capture pipeline (all FX enabled on 64x48 YUYV)
        unsafe {
            let rt = runtime_mut();
            let slot = rt.ui.active_slot_mut();
            slot.engine_mode = LutEngineMode::ModeB17_L1Cache;
            slot.params.halation = HalationMode::Subtle;
            slot.params.grain_strength = GrainStrength::Weak;
            slot.params.light_leak = LightLeakMode::LeftWarm;
            slot.params.date_stamp = DateStampMode::Quartz90s;
            slot.params.neural_look = NeuralLookMode::GoldenHour;
            rt.ui.focus_peaking = FocusPeakingMode::Cyan;
        }
        let mut still_yuyv = vec![32u8; 64 * 48 * 2];
        for y in 0..48usize {
            for x in (0..64usize).step_by(2) {
                let i = (y * 64 + x) * 2;
                let luma = if x >= 32 { 230 } else { 24 };
                still_yuyv[i] = luma;
                still_yuyv[i + 1] = 128;
                still_yuyv[i + 2] = luma;
                still_yuyv[i + 3] = 128;
            }
        }
        let peak_hits =
            unsafe { gm1_render_focus_peaking_osd(still_yuyv.as_ptr(), fb.as_mut_ptr(), 64, 48) };
        assert!(
            peak_hits > 20,
            "expected focus peaking edges, got {peak_hits}"
        );

        let stages = unsafe { gm1_process_still_frame_yuyv(still_yuyv.as_mut_ptr(), 64, 48) };
        assert_ne!(stages, 0xFFFF_FFFF);
        assert!(
            (stages & (1 << 0)) != 0
                && (stages & (1 << 1)) != 0
                && (stages & (1 << 5)) != 0
                && (stages & (1 << 8)) != 0,
            "expected halation + 17^3 LUT + grain + date stamp stages, got 0x{stages:x}"
        );
        assert_eq!(
            unsafe { gm1_process_still_frame_yuyv(core::ptr::null_mut(), 64, 48) },
            0xFFFF_FFFF
        );

        // 8. Live YUYV histogram feed + battery/remaining-shots/horizon level telemetry sync
        assert_eq!(gm1_sync_hud_sensors(18, 95, -25), 0);
        unsafe {
            let rt = runtime_mut();
            assert_eq!(rt.ui.battery_pct, 18);
            assert_eq!(rt.ui.remaining_shots, 95);
            assert_eq!(rt.ui.roll_tenths_deg, -25);
        }
        unsafe { camera::check_slot_worker() };
        unsafe { camera::check_look_persistence() };
        unsafe { camera::check_shared_grade_parity() };
        let hist_flags = unsafe { gm1_update_histogram_yuyv(still_yuyv.as_ptr(), 64, 48) };
        assert_ne!(hist_flags, 0xFFFF_FFFF);
        assert_eq!(
            unsafe { gm1_update_histogram_yuyv(core::ptr::null(), 64, 48) },
            0xFFFF_FFFF
        );
        assert_eq!(
            unsafe { gm1_ipc_dispatch(IPC_CMD_COLD_START, 0) },
            DISPATCH_MAGIC
        );
        assert_eq!(unsafe { gm1_ipc_dispatch(IPC_CMD_SELECT_SLOT, 3) }, 3);
        assert_eq!(unsafe { runtime_mut().ui.config.active_slot }, 3);
        assert_eq!(
            unsafe { gm1_ipc_dispatch(IPC_CMD_SELECT_SLOT, 15) },
            IPC_INVALID
        );
        assert_eq!(unsafe { gm1_ipc_dispatch(IPC_CMD_SET_FALLBACK, 1) }, 1);
        assert_eq!(
            unsafe { runtime_mut().ui.shell_mode },
            ShellMode::StockFallbackMode
        );
        assert_eq!(unsafe { gm1_ipc_dispatch(IPC_CMD_SET_FALLBACK, 0) }, 0);
        assert_eq!(
            unsafe { runtime_mut().ui.shell_mode },
            ShellMode::CustomShellActive
        );
        assert_eq!(
            unsafe { gm1_ipc_dispatch(IPC_CMD_SET_FALLBACK, 2) },
            IPC_INVALID
        );
    }

    #[test]
    fn ipc_dispatch_allowlist_and_address_translation() {
        assert_eq!(translate_mn103_to_arm_sdram(0x1400_0040), Some(0x3400_0040));
        assert_eq!(translate_mn103_to_arm_sdram(0x9400_0040), Some(0x3400_0040));
        assert_eq!(translate_mn103_to_arm_sdram(0x3320_0000), Some(0x3320_0000));
        // Dedicated Stage 4a config staging buffer (`0xB31F_EA00`) and 4 KiB IPC mailbox
        // (`0xB31F_F000`) at top of LUT_ARENA map to ARM WBWA `0x331F_EA00..0x3320_0000`
        // (flushed/invalidated via stock `0x0003_0AF3` / `0x0003_0AC9` L1 + UniPhier L2 helpers).
        assert_eq!(translate_mn103_to_arm_sdram(0xB31F_EA00), Some(0x331F_EA00));
        assert_eq!(translate_mn103_to_arm_sdram(0xB31F_F000), Some(0x331F_F000));
        assert_eq!(translate_mn103_to_arm_sdram(0xB31F_F040), Some(0x331F_F040));
        // Reject null, low RAM, unaligned, NOR/MMIO, and protected pool10 (0x3300_0000..0x331F_EA00)
        assert_eq!(translate_mn103_to_arm_sdram(0), None);
        assert_eq!(translate_mn103_to_arm_sdram(0x002d_2000), None);
        assert_eq!(translate_mn103_to_arm_sdram(0x1400_0002), None);
        assert_eq!(translate_mn103_to_arm_sdram(0x4176_0000), None);
        assert_eq!(translate_mn103_to_arm_sdram(0x1300_0000), None);
        assert_eq!(translate_mn103_to_arm_sdram(0x1310_0040), None);
        assert_eq!(translate_mn103_to_arm_sdram(0x3300_0040), None);
        assert_eq!(translate_mn103_to_arm_sdram(0x331F_E9FC), None);

        unsafe {
            assert_eq!(gm1_ipc_dispatch(IPC_CMD_PING, 0), DISPATCH_MAGIC);
            assert_eq!(gm1_ipc_dispatch(99, 0), IPC_INVALID);
            assert_eq!(gm1_ipc_dispatch(IPC_CMD_LIVE_FRAME, 0), IPC_INVALID);
            assert_eq!(
                gm1_ipc_dispatch(IPC_CMD_RELOAD_STAGE3B_CONFIG, 0),
                IPC_INVALID
            );
            assert_eq!(
                gm1_ipc_dispatch(IPC_CMD_RELOAD_STAGE3B_CONFIG, 0xB31F_FF00),
                IPC_INVALID
            );
            assert_eq!(gm1_ipc_dispatch(IPC_CMD_RENDER_OSD_BUFFER, 0), IPC_INVALID);
            assert_eq!(
                gm1_ipc_dispatch(IPC_CMD_RENDER_OSD_BUFFER, 0xB31F_F000),
                IPC_INVALID
            );
            assert_eq!(
                gm1_ipc_dispatch(IPC_CMD_CAPTURE_FRAME, 0x1310_0040),
                IPC_INVALID
            );
            assert_eq!(
                gm1_ipc_dispatch(IPC_CMD_PREVIEW_FRAME, 0x1400_0002),
                IPC_INVALID
            );
            let ping_pkt = [IPC_CMD_PING, 0u32];
            assert_eq!(
                gm1_ipc_native_callback(ping_pkt.as_ptr(), 8),
                DISPATCH_MAGIC
            );
            assert_eq!(gm1_ipc_native_callback(ping_pkt.as_ptr(), 4), IPC_INVALID);
            assert_eq!(gm1_ipc_native_callback(core::ptr::null(), 8), IPC_INVALID);
        }
    }
}
