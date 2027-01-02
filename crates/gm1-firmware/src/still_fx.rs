//! Pre-JPEG full-resolution NV16 still FX & GlitchRack grading pipeline (`0x331F_ED00`).

#[cfg(target_os = "none")]
use core::mem::MaybeUninit;
#[cfg(target_os = "none")]
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

#[cfg(target_os = "none")]
use crate::{
    disjoint, flush_l1_l2_sdram, invalidate_l1_l2_sdram, translate_osd_fb_addr, DISPATCH_MAGIC,
    IPC_INVALID, STAGE5_STILL_DESC_MAGIC,
};
#[cfg(target_os = "none")]
use gm1_lut::{
    DateStampMode, GrainConfig, GrainStrength, HalationMode, HalationTuning, LightLeakMode,
    LutParams, RetroDitherMode, StampDate,
};
#[cfg(target_os = "none")]
use gm1_ui_core::{ext::SlotExt, ShellMode};

/// Lock-free double-buffered snapshot of active still-FX configuration so `grade_still_nv16`
/// can execute immediately from ARM's hardware GIC IPC handler (`0x00024376`) even when
/// ARM Task 1 holds `RuntimeLease` during an OSD redraw (zero priority-inversion or `BUSY` drop).
#[cfg(target_os = "none")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct StillFxSnapshot {
    any_fx: bool,
    retro: RetroDitherMode,
    params: LutParams,
    ext: SlotExt,
    halation_tuning: HalationTuning,
    freeze_motion: bool,
    iso: u16,
    rtc_date: StampDate,
}

#[cfg(target_os = "none")]
impl StillFxSnapshot {
    fn only_date_stamp(&self) -> bool {
        self.params.date_stamp != DateStampMode::Off
            && self.params.halation == HalationMode::Off
            && self.ext.diffusion_grade == gm1_lut::diffusion::DiffusionGrade::Off
            && self.retro == RetroDitherMode::Off
            && self.ext.grain_texture_strength == GrainStrength::Off
            && self.params.grain_strength == GrainStrength::Off
            && self.params.light_leak == LightLeakMode::Off
            && !self.params.glitch_rack.is_active()
    }
}

#[cfg(target_os = "none")]
static mut STILL_FX_SNAPS: [MaybeUninit<StillFxSnapshot>; 2] =
    [MaybeUninit::uninit(), MaybeUninit::uninit()];
/// `0` = uninitialized (after `.bss` zeroing), `1` = `STILL_FX_SNAPS[0]`, `2` = `STILL_FX_SNAPS[1]`.
#[cfg(target_os = "none")]
static STILL_FX_SNAP_STATE: AtomicU8 = AtomicU8::new(0);
/// `0` = uninitialized, `1` = published `0` to `0x331F_ED3C`, `2` = published `1` to `0x331F_ED3C`.
/// Cached in `.bss` so 50 Hz idle UI polls never pull `STILL_DESC` (`0x331F_ED00`) into L1/L2 cache.
#[cfg(target_os = "none")]
static LAST_PUBLISHED_FX_ACTIVE: AtomicU8 = AtomicU8::new(0);
/// Dedicated Stage 5 non-reentrancy guard (independent of UI `RuntimeLease`).
#[cfg(target_os = "none")]
static STILL_GRADING_IN_USE: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "none")]
static STILL_SHOT_COUNTER: AtomicU32 = AtomicU32::new(0);

#[cfg(target_os = "none")]
struct StillGradingGuard;

#[cfg(target_os = "none")]
impl StillGradingGuard {
    fn acquire() -> Option<Self> {
        STILL_GRADING_IN_USE
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self)
    }
}

#[cfg(target_os = "none")]
impl Drop for StillGradingGuard {
    fn drop(&mut self) {
        STILL_GRADING_IN_USE.store(false, Ordering::Release);
    }
}

/// Fast bulk L1+L2 invalidate for multi-megabyte still buffers (calls stock `0x0003_0AC9` directly
/// without the redundant per-32B-line `DCIMVAC` loop that is only needed for 64 B IPC mailboxes).
#[cfg(target_os = "none")]
#[inline(never)]
unsafe fn invalidate_still_bulk(addr: u32, len: u32) {
    if len == 0 {
        return;
    }
    const UNIPHIER_L2_LINE: u32 = gm1_hal::ipc_layout::UNIPHIER_L2_LINE_BYTES;
    const GM1_STOCK_L1_L2_INV_THUMB: usize = 0x0003_0AC9;
    let l2_start = addr & !(UNIPHIER_L2_LINE - 1);
    let l2_end = addr
        .saturating_add(len)
        .saturating_add(UNIPHIER_L2_LINE - 1)
        & !(UNIPHIER_L2_LINE - 1);
    let l2_len = l2_end.saturating_sub(l2_start);
    let f: unsafe extern "C" fn(u32, u32) = core::mem::transmute(GM1_STOCK_L1_L2_INV_THUMB);
    f(l2_start, l2_len);
}

#[cfg(target_os = "none")]
unsafe fn invalidate_range_chunks(mut addr: u32, mut len: u32) {
    while len > 0 {
        let chunk = len.min(1 << 20);
        invalidate_still_bulk(addr, chunk);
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

#[cfg(target_os = "none")]
fn slot_retro_mode(slot: &gm1_ui_core::CustomSlot) -> RetroDitherMode {
    let by_name = RetroDitherMode::from_recipe_name(slot.lut_name.as_str());
    if by_name != RetroDitherMode::Off {
        return by_name;
    }
    match gm1_lut::FilmRecipe::ALL.get(slot.lut_index as usize) {
        Some(gm1_lut::FilmRecipe::Mac1984Atkinson) => RetroDitherMode::Mac1984Atkinson,
        Some(gm1_lut::FilmRecipe::GameBoy1998) => RetroDitherMode::GameBoy1998,
        _ => RetroDitherMode::Off,
    }
}

/// Returns `true` when GM-STORM1 is active and the active slot has any Stage 5 still FX enabled.
#[cfg(target_os = "none")]
pub(crate) fn slot_has_still_fx(rt: &crate::FirmwareRuntime) -> bool {
    if rt.ui.shell_mode == ShellMode::StockFallbackMode {
        return false;
    }
    let slot = rt.ui.active_slot();
    let params = slot.params;
    let ext = *rt.ui.ext();
    let retro = slot_retro_mode(slot);
    params.halation != HalationMode::Off
        || ext.diffusion_grade != gm1_lut::diffusion::DiffusionGrade::Off
        || retro != RetroDitherMode::Off
        || ext.grain_texture_strength != GrainStrength::Off
        || params.grain_strength != GrainStrength::Off
        || params.light_leak != LightLeakMode::Off
        || params.glitch_rack.is_active()
        || params.date_stamp != DateStampMode::Off
}

#[cfg(target_os = "none")]
fn build_snapshot(rt: &crate::FirmwareRuntime) -> StillFxSnapshot {
    let slot = *rt.ui.active_slot();
    let studio_bytes = &rt.ui.studio().0;
    StillFxSnapshot {
        any_fx: slot_has_still_fx(rt),
        retro: slot_retro_mode(&slot),
        params: slot.params,
        ext: *rt.ui.ext(),
        halation_tuning: HalationTuning::from_studio(studio_bytes),
        freeze_motion: studio_bytes[179] != 0,
        iso: rt.ui.exposure.iso,
        rtc_date: rt.rtc_date,
    }
}

/// Publishes the wait-free `StillFxSnapshot` and updates `STILL_FX_ACTIVE` (`1` = FX active,
/// `0` = zero-lag bypass) in shared SDRAM `0x331F_ED3C` (`0xB31F_ED3C` on MN103) whenever changed.
///
/// Must only be called while holding `RuntimeLease` (or single-threaded in `gm1_cold_start`).
#[cfg(target_os = "none")]
pub(crate) unsafe fn sync_still_fx_active_flag(rt: &crate::FirmwareRuntime) {
    let snap = build_snapshot(rt);
    let state = STILL_FX_SNAP_STATE.load(Ordering::Relaxed);
    let snaps_ptr = core::ptr::addr_of_mut!(STILL_FX_SNAPS) as *mut MaybeUninit<StillFxSnapshot>;
    if state == 0 {
        (*snaps_ptr).write(snap);
        STILL_FX_SNAP_STATE.store(1, Ordering::Release);
    } else {
        let cur = ((state - 1) & 1) as usize;
        if (*snaps_ptr.add(cur)).assume_init_ref() != &snap {
            let next = cur ^ 1;
            (*snaps_ptr.add(next)).write(snap);
            STILL_FX_SNAP_STATE.store(1 + next as u8, Ordering::Release);
        }
    }

    let wanted_pub = 1 + u8::from(snap.any_fx);
    if LAST_PUBLISHED_FX_ACTIVE.load(Ordering::Relaxed) != wanted_pub {
        let flag = u32::from(snap.any_fx);
        invalidate_l1_l2_sdram(gm1_hal::ipc_layout::STILL_DESC_ARM_BASE, 64);
        let ptr = gm1_hal::ipc_layout::STILL_FX_ACTIVE_ARM_ADDR as usize as *mut u32;
        core::ptr::write_volatile(ptr, flag);
        flush_l1_l2_sdram(gm1_hal::ipc_layout::STILL_DESC_ARM_BASE, 64);
        LAST_PUBLISHED_FX_ACTIVE.store(wanted_pub, Ordering::Release);
    }
}

#[cfg(target_os = "none")]
unsafe fn load_snapshot() -> Option<StillFxSnapshot> {
    let state = STILL_FX_SNAP_STATE.load(Ordering::Acquire);
    if state == 0 {
        return None;
    }
    let idx = ((state - 1) & 1) as usize;
    let snaps_ptr = core::ptr::addr_of!(STILL_FX_SNAPS) as *const MaybeUninit<StillFxSnapshot>;
    Some((*snaps_ptr.add(idx)).assume_init_read())
}

#[cfg(target_os = "none")]
#[inline]
fn resolve_motion_seed(freeze_motion: bool, seed: u32) -> u32 {
    if freeze_motion {
        0x1337
    } else {
        seed & 0xFF
    }
}

/// Formats `'YY MM DD` from `StampDate` into 9 ASCII bytes (zero heap allocation).
#[cfg(target_os = "none")]
fn format_y_stamp(date: StampDate) -> [u8; 9] {
    let yy = (date.year % 100) as u8;
    let mm = date.month.clamp(1, 12);
    let dd = date.day.clamp(1, 31);
    [
        b'\'',
        b'0' + (yy / 10),
        b'0' + (yy % 10),
        b' ',
        b'0' + (mm / 10),
        b'0' + (mm % 10),
        b' ',
        b'0' + (dd / 10),
        b'0' + (dd % 10),
    ]
}

#[cfg(target_os = "none")]
fn stamp_glyph_5x7(ch: u8) -> [u8; 7] {
    match ch {
        b'\'' => [
            0b00100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
        ],
        b'0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        b'1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        b'2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        b'3' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110,
        ],
        b'4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        b'5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        b'6' => [
            0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        b'7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        b'8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        b'9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        _ => [0; 7],
    }
}

/// Full-resolution NV16 still effect pipeline on disjoint `Y` and Panasonic signed-`i8` `CbCr` slices.
/// Hardware ISP already applied the active Photo Style `9x9x9` color LUT before JPEG unpack.
#[cfg(target_os = "none")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
unsafe fn stage5_apply_nv16_slices(
    snap: &StillFxSnapshot,
    mut y: &mut [u8],
    mut uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    seed: u32,
) -> u32 {
    if !snap.any_fx {
        return 0;
    }
    let params = snap.params;
    let ext = &snap.ext;
    // Panasonic UniPhier hardware ISP/JPEG stores signed i8 CbCr (0x00 = neutral); convert to
    // standard unsigned u8 (0x80 = neutral) for gm1-lut and flip back before hardware JPEG DMA.
    gm1_lut::nv16::xor_chroma_sign_bit(uv, uv_stride, width, height);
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
            snap.halation_tuning,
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
    if snap.retro != RetroDitherMode::Off {
        gm1_lut::retro::apply_retro_dither_nv16(
            &mut y, &mut uv, y_stride, uv_stride, width, height, snap.retro,
        );
        stages |= 1 << 2;
    }
    if ext.grain_texture_strength != GrainStrength::Off {
        let cfg = ext
            .grain_texture_config_with_dev(resolve_motion_seed(snap.freeze_motion, seed), snap.iso);
        gm1_lut::grain_textures::apply_grain_texture_nv16(
            &mut y, &mut uv, y_stride, uv_stride, width, height, cfg,
        );
        stages |= 1 << 5;
    } else if params.grain_strength != GrainStrength::Off {
        let algo = if params.grain_algo == gm1_lut::GrainAlgorithm::Off {
            gm1_lut::GrainAlgorithm::OrganicHalide
        } else {
            params.grain_algo
        };
        gm1_lut::grain::apply_grain_nv16(
            &mut y,
            &mut uv,
            y_stride,
            uv_stride,
            width,
            height,
            GrainConfig {
                algo,
                strength: params.grain_strength,
                size: params.grain_size,
                seed: resolve_motion_seed(snap.freeze_motion, seed),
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
            snap.rtc_date,
        );
        stages |= 1 << 8;
    }
    gm1_lut::nv16::xor_chroma_sign_bit(uv, uv_stride, width, height);
    stages
}

/// Separate-plane NV16 wrapper (`format == 3` / `src_uv != 0`).
#[cfg(target_os = "none")]
#[allow(clippy::too_many_arguments)]
unsafe fn stage5_apply_nv16_pipeline(
    snap: &StillFxSnapshot,
    y_arm: u32,
    uv_arm: u32,
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    seed: u32,
) -> u32 {
    if !snap.any_fx {
        return 0;
    }
    if snap.only_date_stamp() && width >= 64 && height >= 48 && width.is_multiple_of(2) {
        let strip_y0 = gm1_lut::date_stamp::date_stamp_roi_y0(height).min(height);
        let strip_rows = height - strip_y0;
        if strip_rows > 0 {
            let y_sub_arm = y_arm.wrapping_add((strip_y0 * y_stride) as u32);
            let uv_sub_arm = uv_arm.wrapping_add((strip_y0 * uv_stride) as u32);
            let y_sub_len = (strip_rows * y_stride) as u32;
            let uv_sub_len = (strip_rows * uv_stride) as u32;
            invalidate_range_chunks(y_sub_arm, y_sub_len);
            invalidate_range_chunks(uv_sub_arm, uv_sub_len);
            let y =
                core::slice::from_raw_parts_mut(y_sub_arm as usize as *mut u8, y_sub_len as usize);
            let uv = core::slice::from_raw_parts_mut(
                uv_sub_arm as usize as *mut u8,
                uv_sub_len as usize,
            );
            gm1_lut::date_stamp::apply_date_stamp_nv16_strip_chroma_xor(
                y,
                uv,
                y_stride,
                uv_stride,
                width,
                height,
                strip_y0,
                0x80,
                snap.params.date_stamp,
                snap.rtc_date,
            );
            flush_range_chunks(y_sub_arm, y_sub_len);
            flush_range_chunks(uv_sub_arm, uv_sub_len);
            return 1 << 8;
        }
    }
    let y_len = (y_stride.saturating_mul(height)) as u32;
    let uv_len = (uv_stride.saturating_mul(height)) as u32;
    invalidate_range_chunks(y_arm, y_len);
    invalidate_range_chunks(uv_arm, uv_len);
    let y = core::slice::from_raw_parts_mut(y_arm as usize as *mut u8, y_len as usize);
    let uv = core::slice::from_raw_parts_mut(uv_arm as usize as *mut u8, uv_len as usize);
    let stages = stage5_apply_nv16_slices(snap, y, uv, y_stride, uv_stride, width, height, seed);
    flush_range_chunks(y_arm, y_len);
    flush_range_chunks(uv_arm, uv_len);
    stages
}

/// Grades Panasonic's pre-JPEG still buffer in-place (`0x7bd2e505` -> `MN103_IPC_SEND(0x8013)` ->
/// `IPC_CMD_STAGE5_GRADE_STILL`) completely lock-free with respect to `RuntimeLease`.
#[inline(never)]
#[cfg(target_os = "none")]
pub(crate) unsafe fn grade_still_nv16(desc_arm: u32) -> u32 {
    let Some(_guard) = StillGradingGuard::acquire() else {
        return crate::BUSY;
    };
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

    // Claim the job immediately by clearing "YC51" -> 0 and flushing the 64 B descriptor so
    // ARM Task 1 can never double-enter on the same still pass while we grade.
    core::ptr::write_volatile(d, 0);
    flush_l1_l2_sdram(desc_arm, 64);

    let finish = |status: u32| {
        core::ptr::write_volatile(d, 0);
        core::ptr::write_volatile(d.add(7), DISPATCH_MAGIC);
        core::ptr::write_volatile(d.add(11), status);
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
    const POOL10_GUARD_BASE: usize = 0x3300_0000;
    const POOL10_GUARD_LEN: usize = 0x0020_0000;
    if (y_arm as u64) + (total_bytes as u64) > 0x4000_0000
        || !disjoint(
            y_arm as usize,
            total_bytes,
            POOL10_GUARD_BASE,
            POOL10_GUARD_LEN,
        )
    {
        return finish(3);
    }

    let Some(snap) = load_snapshot() else {
        return finish(4);
    };
    let shot = STILL_SHOT_COUNTER
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(2);
    let seed = shot.wrapping_mul(0x9E37_79B9) ^ (photo_style << 16);

    // Accept both 0x7bd2e505 (0xF8060040/42, formats 0..=3) and 0x7bd2f055 (17/49/56/57)
    // semi-planar YC layouts when src_uv is valid and disjoint from y_arm & pool10/LUT_ARENA.
    let eff_uv_stride = if uv_stride >= width && uv_stride <= 8192 {
        uv_stride
    } else {
        y_stride
    };
    if matches!(format, 0 | 1 | 2 | 3 | 17 | 49 | 56 | 57) && src_uv != 0 && (src_uv & 1) == 0 {
        if let Some(uv_arm) = translate_osd_fb_addr(src_uv) {
            let Some(uv_total) = eff_uv_stride.checked_mul(height) else {
                return finish(3);
            };
            let y_total = match y_stride.checked_mul(height) {
                Some(n) => n,
                None => return finish(3),
            };
            if (uv_arm as u64) + (uv_total as u64) <= 0x4000_0000
                && (y_arm as u64) + (y_total as u64) <= 0x4000_0000
                && disjoint(y_arm as usize, y_total, uv_arm as usize, uv_total)
                && disjoint(
                    uv_arm as usize,
                    uv_total,
                    POOL10_GUARD_BASE,
                    POOL10_GUARD_LEN,
                )
            {
                let stages = stage5_apply_nv16_pipeline(
                    &snap,
                    y_arm,
                    uv_arm,
                    y_stride,
                    eff_uv_stride,
                    width,
                    height,
                    seed,
                );
                core::ptr::write_volatile(d.add(14), stages);
                return finish(0);
            }
        }
    }

    // Panasonic 0x7bd2e505 format == 1 (`in_buf+64 == 2`, `src_uv == 0`): line-interleaved
    // YUV 4:2:2 (`[Y_0, CbCr_0, Y_1, CbCr_1, ...]`, row pitch = 2 * y_stride, signed i8 CbCr).
    // Deinterleave in-place to contiguous NV16, run full FX pipeline, and reinterleave back.
    if format == 1 && src_uv == 0 {
        if !snap.any_fx {
            core::ptr::write_volatile(d.add(14), 0);
            return finish(0);
        }
        if let Some(packed_bytes) = total_bytes.checked_mul(2) {
            if (y_arm as u64) + (packed_bytes as u64) <= 0x4000_0000
                && disjoint(
                    y_arm as usize,
                    packed_bytes,
                    POOL10_GUARD_BASE,
                    POOL10_GUARD_LEN,
                )
            {
                if snap.only_date_stamp() && width >= 64 && height >= 48 && width.is_multiple_of(2)
                {
                    let strip_y0 = gm1_lut::date_stamp::date_stamp_roi_y0(height).min(height);
                    let strip_rows = height - strip_y0;
                    let strip_plane = strip_rows * y_stride;
                    let strip_packed = strip_plane * 2;
                    let strip_arm = y_arm.wrapping_add((strip_y0 * y_stride * 2) as u32);
                    if strip_rows > 0 {
                        invalidate_range_chunks(strip_arm, strip_packed as u32);
                        let strip_buf = core::slice::from_raw_parts_mut(
                            strip_arm as usize as *mut u8,
                            strip_packed,
                        );
                        let mut stages = 0u32;
                        if gm1_lut::nv16::deinterleave_line_yuv422_in_place(
                            strip_buf, y_stride, strip_rows,
                        ) {
                            let (y_plane, uv_plane) = strip_buf.split_at_mut(strip_plane);
                            gm1_lut::date_stamp::apply_date_stamp_nv16_strip_chroma_xor(
                                y_plane,
                                uv_plane,
                                y_stride,
                                y_stride,
                                width,
                                height,
                                strip_y0,
                                0x80,
                                snap.params.date_stamp,
                                snap.rtc_date,
                            );
                            let _ = gm1_lut::nv16::reinterleave_line_yuv422_in_place(
                                strip_buf, y_stride, strip_rows,
                            );
                            stages = 1 << 8;
                        }
                        flush_range_chunks(strip_arm, strip_packed as u32);
                        core::ptr::write_volatile(d.add(14), stages);
                        return finish(0);
                    }
                }
                invalidate_range_chunks(y_arm, packed_bytes as u32);
                let buf = core::slice::from_raw_parts_mut(y_arm as usize as *mut u8, packed_bytes);
                let mut stages = 0u32;
                if gm1_lut::nv16::deinterleave_line_yuv422_in_place(buf, y_stride, height) {
                    let (y_plane, uv_plane) = buf.split_at_mut(total_bytes);
                    stages = stage5_apply_nv16_slices(
                        &snap, y_plane, uv_plane, y_stride, y_stride, width, height, seed,
                    );
                    let _ = gm1_lut::nv16::reinterleave_line_yuv422_in_place(buf, y_stride, height);
                }
                flush_range_chunks(y_arm, packed_bytes as u32);
                core::ptr::write_volatile(d.add(14), stages);
                return finish(0);
            }
        }
    }

    let slot_params = snap.params;
    let ext = &snap.ext;
    let want_stamp = slot_params.date_stamp != DateStampMode::Off;
    let want_grain = slot_params.grain_strength != GrainStrength::Off
        || ext.grain_texture_strength != GrainStrength::Off
        || slot_params.glitch_rack.is_active();
    if !want_stamp && !want_grain {
        core::ptr::write_volatile(d.add(14), 0);
        return finish(0);
    }
    core::ptr::write_volatile(d.add(14), 0xFE);
    let y_base = y_arm as usize as *mut u8;

    // 1. Classic 35mm Film Date Stamp (`'YY MM DD` formatted dynamically from `snap.rtc_date`)
    //    in the bottom-right corner on the Y plane with a dark backing box.
    let stamp = format_y_stamp(snap.rtc_date);
    let scale = (height / 180).clamp(1, 16);
    let char_w = 6 * scale;
    let stamp_w = stamp.len() * char_w;
    let stamp_h = 7 * scale;
    let pad = 2 * scale;
    if want_stamp && width > stamp_w + 16 * scale && height > stamp_h + 12 * scale {
        let sx0 = width - stamp_w - 8 * scale;
        let sy0 = height - stamp_h - 6 * scale;
        let box_y0 = sy0 - pad;
        let box_h = stamp_h + 2 * pad;
        let strip_off = box_y0 * y_stride;
        let strip_bytes = (box_h * y_stride) as u32;
        invalidate_still_bulk(y_arm + strip_off as u32, strip_bytes);
        for by in box_y0..(box_y0 + box_h) {
            let row_ptr = y_base.add(by * y_stride + (sx0 - pad));
            for bx in 0..(stamp_w + 2 * pad) {
                let p = row_ptr.add(bx);
                *p = (*p >> 2).min(48);
            }
        }
        for (ci, &ch) in stamp.iter().enumerate() {
            let bits = stamp_glyph_5x7(ch);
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

    // 2. Fast Y-plane GlitchRack + Grain pass when src_uv is absent or guarded.
    let eff_amp = slot_params
        .grain_strength
        .amplitude()
        .max(ext.grain_texture_strength.amplitude());
    let grain_shift: i32 = if eff_amp >= 20 {
        0 // Strong / Extra: [-16..+15]
    } else if eff_amp >= 7 {
        1 // Fine / Weak: [-8..+7]
    } else if eff_amp > 0 {
        2 // Trace: [-4..+3]
    } else {
        -1
    };
    let glitch_on = slot_params.glitch_rack.is_active();
    let glitch_seed = (slot_params.glitch_rack.seed as u32) ^ 0xA5A5_5A5A;

    if glitch_on && grain_shift < 0 && width > 64 {
        let mut band_y = 0usize;
        while band_y < height {
            let rows = (height - band_y).min(16);
            let band = (band_y >> 4) as u32;
            let bh = band.wrapping_mul(0x27D4_EB2D) ^ glitch_seed;
            if (bh & 3) == 0 {
                let shift = ((bh >> 4) as usize & 0x3F).min(width / 4) & !3;
                if shift > 0 {
                    let strip_off = band_y * y_stride;
                    let strip_bytes = (rows * y_stride) as u32;
                    invalidate_still_bulk(y_arm + strip_off as u32, strip_bytes);
                    for dy in 0..rows {
                        let row_ptr = y_base.add((band_y + dy) * y_stride);
                        let mut x = width - 4;
                        while x >= shift {
                            let v = core::ptr::read_unaligned(row_ptr.add(x - shift).cast::<u32>());
                            core::ptr::write_unaligned(row_ptr.add(x).cast::<u32>(), v);
                            x = x.saturating_sub(4);
                            if x < shift {
                                break;
                            }
                        }
                    }
                    flush_l1_l2_sdram(y_arm + strip_off as u32, strip_bytes);
                }
            }
            band_y += rows;
        }
    } else if grain_shift >= 0 {
        let mut strip_y = 0usize;
        let mut rng = seed | 1;
        while strip_y < height {
            let rows = (height - strip_y).min(256);
            let strip_off = strip_y * y_stride;
            let strip_bytes = (rows * y_stride) as u32;
            invalidate_still_bulk(y_arm + strip_off as u32, strip_bytes);
            for dy in 0..rows {
                let py = strip_y + dy;
                let row_ptr = y_base.add(py * y_stride);
                rng ^= (py as u32).wrapping_mul(0x85EB_CA6B);
                if glitch_on && width > 64 {
                    let band = (py >> 4) as u32;
                    let bh = band.wrapping_mul(0x27D4_EB2D) ^ glitch_seed;
                    if (bh & 3) == 0 {
                        let shift = ((bh >> 4) as usize & 0x3F).min(width / 4) & !3;
                        if shift > 0 {
                            let mut x = width - 4;
                            while x >= shift {
                                let v =
                                    core::ptr::read_unaligned(row_ptr.add(x - shift).cast::<u32>());
                                core::ptr::write_unaligned(row_ptr.add(x).cast::<u32>(), v);
                                x = x.saturating_sub(4);
                                if x < shift {
                                    break;
                                }
                            }
                        }
                    }
                }
                let mut px = 0usize;
                while px + 3 < width {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    let w = core::ptr::read_unaligned(row_ptr.add(px).cast::<u32>());
                    let d0 = (((rng & 0x1F) as i32) - 16) >> grain_shift;
                    let d1 = ((((rng >> 8) & 0x1F) as i32) - 16) >> grain_shift;
                    let d2 = ((((rng >> 16) & 0x1F) as i32) - 16) >> grain_shift;
                    let d3 = ((((rng >> 24) & 0x1F) as i32) - 16) >> grain_shift;
                    let b0 = ((w & 0xFF) as i32 + d0).clamp(0, 255) as u32;
                    let b1 = (((w >> 8) & 0xFF) as i32 + d1).clamp(0, 255) as u32;
                    let b2 = (((w >> 16) & 0xFF) as i32 + d2).clamp(0, 255) as u32;
                    let b3 = (((w >> 24) & 0xFF) as i32 + d3).clamp(0, 255) as u32;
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
    }

    finish(0)
}
