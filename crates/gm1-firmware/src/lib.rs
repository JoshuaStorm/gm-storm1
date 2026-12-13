#![cfg_attr(target_os = "none", no_std)]

//! `#![no_std]` ARMv7-A C-ABI entry points, cache flush, OSD renderer, and LUT runtime for DMC-GM1.

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

use core::mem::MaybeUninit;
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
    apply_mode_b_yuyv, bake_working_lut, HybridIspLut, LutParams, RESIDUAL_SIZE, SHAPER_LEN,
};
use gm1_lut::{
    adapt_cloned_neural_head, apply_date_stamp_yuyv, apply_glitch_rack_yuyv, apply_glitch_yuyv,
    apply_grain_yuyv, apply_halation_yuyv, apply_light_leak_yuyv, apply_mode_b17_yuyv,
    apply_neural_look_yuyv, apply_retro_dither_yuyv, downsample_33_to_17, extract_oklab_stats_yuyv,
    synthesize_color_clone_lut33_into, DateStampMode, GlitchConfig, GlitchMode, GrainAlgorithm,
    GrainConfig, GrainSize, GrainStrength, HalationMode, LightLeakMode, Lut3DQ12, NeuralLookMode,
    OklabStats, RetroDitherMode, StampDate, L1_LUT_ENTRIES, WORKING_LUT_ENTRIES, WORKING_LUT_SIZE,
};
use gm1_ui_core::{
    ActiveScreen, HardwareEvent, PhysicalButton, ShellMode, UiController, UiSideEffect,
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
}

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
};

/// Static `#![no_std]` runtime state stored in `.bss` (`LUT_ARENA` at `0x13000000`).
struct FirmwareRuntime {
    initialized: bool,
    ui: UiController,
    base_lut_33: [[u16; 3]; WORKING_LUT_ENTRIES],
    /// +1 padding entry ensures ARMv7 NEON 8-byte `vld1.16` loads stay strictly in-bounds at index 35,936.
    working_lut_33: [[u16; 3]; WORKING_LUT_ENTRIES + 1],
    base_hybrid: HybridIspLut,
    preview_hybrid: HybridIspLut,
}

static mut RUNTIME: MaybeUninit<FirmwareRuntime> = MaybeUninit::uninit();
static mut RUNTIME_READY: bool = false;

unsafe fn runtime_mut() -> &'static mut FirmwareRuntime {
    if !RUNTIME_READY {
        let ptr = addr_of_mut!(RUNTIME) as *mut FirmwareRuntime;
        (*ptr).ui = UiController::default();
        (*ptr)
            .ui
            .set_catalog(&["STANDARD", "KODAK_2383", "TEAL_ORANGE"]);
        let _ = Lut3DQ12::init_identity(WORKING_LUT_SIZE, &mut (*ptr).base_lut_33);
        core::ptr::copy_nonoverlapping(
            (*ptr).base_lut_33.as_ptr(),
            (*ptr).working_lut_33.as_mut_ptr(),
            WORKING_LUT_ENTRIES,
        );
        (*ptr).base_hybrid.init_identity();
        (*ptr).preview_hybrid.init_identity();
        (*ptr).initialized = true;
        RUNTIME_READY = true;
    }
    &mut *(addr_of_mut!(RUNTIME) as *mut FirmwareRuntime)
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
            let end4 = end.saturating_sub(DCACHE_LINE_BYTES * 3);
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

/// Zero-allocation `embedded-graphics` `DrawTarget` over a `720×480` ARGB8888 OSD framebuffer
/// with fast `fill_solid` row-slice fills and per-row dirty tracking for minimal `DCCMVAC` cleans.
struct OsdArgb8888Target<'a> {
    fb: &'a mut [u32],
    drawn_pixels: u32,
    /// 480-bit dirty-row mask (15 × 32 rows) so `DCCMVAC` only cleans modified OSD strips.
    dirty_rows: [u32; 15],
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
        while y < OSD_HEIGHT as usize {
            let word = self.dirty_rows[y >> 5];
            if word == 0 {
                y = (y & !31) + 32;
                continue;
            }
            if (word & (1u32 << (y & 31))) == 0 {
                y += 1;
                continue;
            }
            let start_y = y;
            while y < OSD_HEIGHT as usize && (self.dirty_rows[y >> 5] & (1u32 << (y & 31))) != 0 {
                y += 1;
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
        if x0 >= 0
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
        let x0 = area.top_left.x.max(0) as u32;
        let y0 = area.top_left.y.max(0) as u32;
        let x1 =
            (area.top_left.x as i64 + area.size.width as i64).clamp(0, OSD_WIDTH as i64) as u32;
        let y1 =
            (area.top_left.y as i64 + area.size.height as i64).clamp(0, OSD_HEIGHT as i64) as u32;
        if x0 >= x1 || y0 >= y1 {
            return Ok(());
        }
        let argb = Self::pack_argb(color);
        let span = (x1 - x0) as usize;
        for y in y0..y1 {
            let start = (y * OSD_WIDTH + x0) as usize;
            #[cfg(all(target_arch = "arm", target_os = "none"))]
            unsafe {
                Self::fill_u32_neon(self.fb.as_mut_ptr().add(start), span, argb);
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
    if dst_shaper.is_null() || dst_residual.is_null() {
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
/// - bits `[2..3]`: active_screen (`0` = LiveViewHud, `1` = LutQuickMenu, `2` = LutEditorScreen)
/// - bits `[8..15]`: side_effect code (`0` = None, `1` = OSD unsuppressed, `2` = OSD suppressed, `3` = LUT changed, `4` = Save)
/// - bits `[16..31]`: current ISO value
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_on_input_event")]
pub extern "C" fn gm1_on_input_event(event_kind: u32, arg0: i32, arg1: i32) -> u32 {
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

    // SAFETY: Single-threaded RTOS UI hook / deterministic Unicorn execution.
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
    };
    let eff_bits: u32 = match eff {
        UiSideEffect::None => 0,
        UiSideEffect::SetStockOsdSuppressed(false) => 1,
        UiSideEffect::SetStockOsdSuppressed(true) => 2,
        UiSideEffect::LutSelectionChanged { .. } | UiSideEffect::LutParamsChanged => 3,
        UiSideEffect::SaveCustomLutAndConfig { .. } => 4,
        UiSideEffect::CloneLookRequested => 5,
    };
    let iso_bits = rt.ui.exposure.iso as u32;

    shell_bits | (screen_bits << 2) | (eff_bits << 8) | (iso_bits << 16)
}

/// Renders the current `UiViewModel` into a `720×480` ARGB8888 OSD framebuffer and cleans D-cache.
/// Returns the number of drawn OSD pixels (`0` when `StockFallbackMode` is active).
///
/// # Safety
/// `fb_argb8888` must point to `720 * 480` writable `u32` pixels (`1,382,400` bytes).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_render_osd_frame")]
pub unsafe extern "C" fn gm1_render_osd_frame(fb_argb8888: *mut u32) -> u32 {
    if fb_argb8888.is_null() {
        return 0;
    }
    let rt = runtime_mut();
    let vm = rt.ui.view_model();
    let len = (OSD_WIDTH * OSD_HEIGHT) as usize;
    let fb = core::slice::from_raw_parts_mut(fb_argb8888, len);
    let mut target = OsdArgb8888Target {
        fb,
        drawn_pixels: 0,
        dirty_rows: [0u32; 15],
    };
    let _ = MinimalHighContrastTheme.render(&vm, &mut target);
    if target.drawn_pixels > 0 {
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
    if yuyv_ptr.is_null() || len < 4 {
        return 1;
    }
    let rt = runtime_mut();
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_mode_b_yuyv(&rt.working_lut_33, buf);
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
    0
}

/// Static `.bss` L1-cache-resident `17³` LUT (`29,478 B`, fits inside Cortex-A9's 32 KiB L1 D-cache).
static mut WORKING_LUT_17: [[u16; 3]; L1_LUT_ENTRIES] = [[0; 3]; L1_LUT_ENTRIES];

/// Applies the L1-cache-resident `17³` Q12 tetrahedral LUT (`ModeB17_L1Cache`) in-place to a
/// pre-JPEG YUYV buffer and cleans D-cache.
///
/// # Safety
/// `yuyv_ptr` must point to `len` writable bytes (a multiple of 4).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_apply_mode_b17_yuyv")]
pub unsafe extern "C" fn gm1_apply_mode_b17_yuyv(yuyv_ptr: *mut u8, len: usize) -> u32 {
    if yuyv_ptr.is_null() || len < 4 {
        return 1;
    }
    let rt = runtime_mut();
    let lut_17 = &mut *addr_of_mut!(WORKING_LUT_17);
    downsample_33_to_17(&rt.working_lut_33[..WORKING_LUT_ENTRIES], lut_17);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_mode_b17_yuyv(lut_17, buf);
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
    if dst_shaper.is_null() || dst_residual.is_null() {
        return 1;
    }
    let rt = runtime_mut();
    let params = LutParams {
        opacity_pct,
        contrast,
        ..LutParams::default()
    };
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
    if yuyv_ptr.is_null() || width < 2 || height == 0 {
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
    if yuyv_ptr.is_null() || width < 2 || height < 2 {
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
    if yuyv_ptr.is_null() || width < 2 || height < 2 {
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
    if yuyv_ptr.is_null() || width < 4 || height < 4 {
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
    if yuyv_ptr.is_null() || width < 4 || height < 4 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    let mut rack = runtime_mut().ui.active_slot().params.glitch_rack;
    if enabled_mask != 0 {
        rack.enabled_mask = (enabled_mask & gm1_lut::GlitchRack::MASK_ALL as u32) as u16;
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
    if yuyv_ptr.is_null() || width < 2 || height < 2 {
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
    if yuyv_ptr.is_null() || len < 16 {
        return 1;
    }
    let buf = core::slice::from_raw_parts(yuyv_ptr, len);
    let stats = extract_oklab_stats_yuyv(buf);
    let rt = runtime_mut();
    synthesize_color_clone_lut33_into(
        OklabStats::neutral_baseline(),
        stats,
        &mut rt.working_lut_33[..WORKING_LUT_ENTRIES],
    );
    rt.base_hybrid
        .solve_from_33_into(&rt.working_lut_33[..WORKING_LUT_ENTRIES]);
    adapt_cloned_neural_head(stats);
    0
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
    if yuyv_ptr.is_null() || width < 4 || height < 4 {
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
    if yuyv_ptr.is_null() || width < 64 || height < 48 {
        return 1;
    }
    let len = width.saturating_mul(height).saturating_mul(2);
    let buf = core::slice::from_raw_parts_mut(yuyv_ptr, len);
    apply_date_stamp_yuyv(
        buf,
        width,
        height,
        DateStampMode::from_u8(mode_code as u8),
        StampDate::default(),
    );
    Armv7CacheControl.clean_dcache_range(yuyv_ptr as *const u8, len);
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
    if dst_shaper.is_null() || dst_residual.is_null() {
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
/// stock `FUN_0001371c` hitbox (`x ∈ [132, 510], y ∈ [389, 431]`) when in `StockFallbackMode`.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_hook_touch_hitbox")]
pub extern "C" fn gm1_hook_touch_hitbox(x: i32, y: i32) -> u32 {
    let rt = unsafe { runtime_mut() };
    if rt.ui.shell_mode == ShellMode::StockFallbackMode {
        return u32::from((132..=510).contains(&x) && (389..=431).contains(&y));
    }
    let _ = gm1_on_input_event(3, x, y);
    1
}

/// Trampoline hook for stock `FUN_00026b1a` (`0x00026b1a` Thumb-2 `arm - make yc` pre-JPEG YUV).
/// Applies `ModeB` LUT grading + `DCCMVAC` when `CustomShellActive`, or passes through untouched
/// when in `StockFallbackMode`.
///
/// # Safety
/// `yuyv_ptr` must point to `len` writable bytes in the ARM SDRAM window (`0x30000000..`).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_hook_pre_jpeg_yuv")]
pub unsafe extern "C" fn gm1_hook_pre_jpeg_yuv(yuyv_ptr: *mut u8, len: usize) -> u32 {
    let rt = runtime_mut();
    if rt.ui.shell_mode == ShellMode::StockFallbackMode {
        return 0;
    }
    gm1_process_yuv_capture(yuyv_ptr, len)
}

/// C-ABI entry hook invoked from firmware trampoline. Initializes static runtime state.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_storm1_entry")]
pub extern "C" fn gm1_storm1_entry() -> u32 {
    // SAFETY: Single-threaded initialization entry point.
    let _ = unsafe { runtime_mut() };
    DISPATCH_MAGIC
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    #[test]
    fn test_all_c_abi_firmware_hooks_null_guards_and_screens_on_host() {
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
        // Stock FUN_0001371c hitbox: inside [132..=510] x [389..=431] -> 1, outside -> 0
        assert_eq!(gm1_hook_touch_hitbox(300, 400), 1);
        assert_eq!(gm1_hook_touch_hitbox(10, 10), 0);

        // Restore CustomShellActive
        let st_back = gm1_on_input_event(1, 7, 0);
        assert_eq!(st_back & 0x3, 0);
    }
}
