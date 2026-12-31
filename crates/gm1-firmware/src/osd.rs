//! Live LCD OSD plane target (`LivePlaneSpec`, `OsdArgb8888Target`) and interactive HUD/menu
//! renderer (`stage6_poll_step`, `ipc_render_osd_buffer`).

use crate::{
    camera, flush_l1_l2_sdram, gm1_render_osd_frame, invalidate_l1_l2_sdram, runtime_mut,
    translate_osd_fb_addr, valid_osd, Armv7CacheControl, RuntimeLease, BUSY, IPC_INVALID,
    OSD_BYTES, STAGE4B_OSD_DESC_ARM_BASE, STAGE4B_OSD_DESC_MAGIC, STAGE5_STILL_DESC_ARM_BASE,
};
#[cfg(target_os = "none")]
use crate::{
    hud, isp_lut, publish_active_bank, stage6_recipe_cache_slot, FirmwareRuntime,
    STAGE3B_ISP_BANK_ARM_BASE, STAGE3B_ISP_BANK_MN103_BASE, STAGE3B_ISP_BANK_STRIDE,
    STAGE4A_CFG_ARM_ADDR, STAGE6_INPUT_MBOX_ARM_BASE, STAGE6_SAVE_ACK_ERR, STAGE6_SAVE_ACK_OK,
    STAGE6_SAVE_REQ_MAGIC,
};
use embedded_graphics_core::draw_target::DrawTarget;
use embedded_graphics_core::geometry::{OriginDimensions, Size};
use embedded_graphics_core::pixelcolor::{Rgb888, RgbColor};
use embedded_graphics_core::primitives::{PointsIter, Rectangle};
use embedded_graphics_core::Pixel;
use gm1_hal::CacheControl;
use gm1_lut::FilmRecipe;
#[cfg(target_os = "none")]
use gm1_ui_core::{
    ActiveScreen, HardwareEvent, PhysicalButton, ShellMode, UiSideEffect, STORM_CFG_BYTES,
};
#[cfg(target_os = "none")]
use gm1_ui_theme::{MinimalHighContrastTheme, ThemeRenderer};
use gm1_ui_theme::{OSD_HEIGHT, OSD_WIDTH};

/// Live Panasonic LCD plane specification (16-bit ARGB4444 or 32-bit ARGB8888) used by Stage 6.
#[derive(Clone, Copy)]
pub(crate) struct LivePlaneSpec {
    pub(crate) fb_ptr: *mut u8,
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) stride: usize,
    pub(crate) bpp: usize,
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
pub(crate) struct OsdArgb8888Target<'a> {
    pub(crate) fb: &'a mut [u32],
    pub(crate) live: Option<LivePlaneSpec>,
    pub(crate) drawn_pixels: u32,
    /// 480-bit dirty-row mask (15 × 32 rows) so `DCCMVAC` only cleans modified OSD strips.
    pub(crate) dirty_rows: [u32; 15],
    /// When true on same-screen live redraws, skips full-height panel background clears
    /// (`>= 320x460`) so rows/values overwrite in place with zero blank-panel flicker.
    pub(crate) skip_full_panel_fill: bool,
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
    pub(crate) unsafe fn fill_u32_neon(mut dst: *mut u32, mut count: usize, val: u32) {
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

    pub(crate) unsafe fn flush_dirty_rows(&self, fb_base: *const u8) {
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

/// Reads the live `"OSD1"` display descriptor (`0x331F_EC40`) written by MN103's Stage 4b hook
/// and returns `(fb_arm, w, h, stride, bpp, photo_style)` if valid.
#[cfg(target_os = "none")]
pub(crate) unsafe fn read_live_osd_plane() -> Option<(u32, usize, usize, usize, usize, u32)> {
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
    let arm_dst =
        (STAGE3B_ISP_BANK_ARM_BASE + bank_off) as usize as *mut [u8; isp_lut::GM1_ISP_LUT_BYTES];
    let mn103_dst = STAGE3B_ISP_BANK_MN103_BASE + bank_off;
    let is_default_params =
        slot.params.opacity_pct == 100 && slot.params.contrast == 0 && slot.params.saturation == 0;
    let dst_ref = &mut *arm_dst;
    if is_default_params && (rt.isp_recipe_cached_mask & (1u16 << lut_idx)) != 0 {
        isp_lut::pack_gm1_isp_lut_from_cached_payload(
            stage6_recipe_cache_slot(lut_idx),
            dst_ref,
            mn103_dst,
        );
    } else {
        isp_lut::pack_gm1_isp_lut_recipe_9x9x9(
            FilmRecipe::ALL[lut_idx],
            slot.params.opacity_pct,
            slot.params.contrast,
            slot.params.saturation,
            dst_ref,
            mn103_dst,
        );
        if is_default_params {
            stage6_recipe_cache_slot(lut_idx)
                .copy_from_slice(&dst_ref[isp_lut::GM1_ISP_LUT_HEADER_BYTES..]);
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
pub(crate) unsafe fn stage6_poll_step() -> u32 {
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
    // and, past `Clean`, hands Live View back to stock (see `hud::DISP_EXITS_TO_STOCK`).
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
        if let Some(roll) = hud::decode_level_roll_tenths(ae_meta, ae_level) {
            if !rt.stage6_level_auto_enabled {
                rt.stage6_level_auto_enabled = true;
                rt.ui.level_enabled = true;
                level_roll_next = roll;
                level_changed = true;
            } else if rt.ui.level_enabled && hud::level_redraw_needed(rt.ui.roll_tenths_deg, roll) {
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
                    9 => match hud::disp_next_density(rt.ui.hud_density) {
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
            core::ptr::write_volatile(mbox.add(12), hud::focus_to_mbox(rt.ui.direct_focus));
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
            hud::resolve_hud_exposure(ae_tv_av, ae_sv, ae_lens_av, ae_meta, ae_manual_tv_av);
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
            hud::m_mode_preview_tint(ae_tv_av, ae_sv, ae_meta, ae_manual_tv_av)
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
            hud::preview_tint_changed(rt.stage6_preview_tint, raw_tint)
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
        let s5_c90 = core::ptr::read_volatile(s5.add(8));
        let s5_c21 = core::ptr::read_volatile(s5.add(9));
        let s5_c91 = core::ptr::read_volatile(s5.add(10));
        let s5_total = s5_c90.wrapping_add(s5_c21).wrapping_add(s5_c91);
        if full_clear || s5_total != rt.stage5_last_cnt91 {
            rt.stage5_last_cnt91 = s5_total;
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            let msg: [u8; 15] = if s5_c91 != 0 {
                let st = core::ptr::read_volatile(s5.add(11)) & 0xF;
                let fmt = core::ptr::read_volatile(s5.add(5)) & 0xFF;
                let stg = core::ptr::read_volatile(s5.add(14)) & 0xFF;
                let yhi = (core::ptr::read_volatile(s5.add(1)) >> 16) & 0xFFFF;
                [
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
                ]
            } else {
                [
                    b'9',
                    b'0',
                    b':',
                    HEX[(s5_c90 & 0xF) as usize],
                    b' ',
                    b'2',
                    b'1',
                    b':',
                    HEX[(s5_c21 & 0xF) as usize],
                    b' ',
                    b'9',
                    b'1',
                    b':',
                    HEX[(s5_c91 & 0xF) as usize],
                    b' ',
                ]
            };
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
pub(crate) unsafe fn stage6_poll_step() -> u32 {
    0
}

#[inline(never)]
pub(crate) unsafe fn ipc_render_osd_buffer(arm_addr: u32) -> u32 {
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
