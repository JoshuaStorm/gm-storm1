//! Zero-allocation `#![no_std]` circuit-bend & datamosh glitch suite for GM-STORM1.
//!
//! Operates in-place on both `YUYV` (`ModeB`/`ModeC` still capture and ARMv7-A live view)
//! and `RGB888` (`gm1-sim` live preview and full-res RAW still export) with zero heap
//! allocation and minimal stack footprint (<= 512 B on ARMv7-A).

/// Selectable circuit-bend / datamosh glitch mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GlitchMode {
    /// Clean image — bit-exact no-op.
    #[default]
    Off = 0,
    /// YUYV chroma-byte desync & analog composite phase bleed across fault bands.
    ChromaBend = 1,
    /// ADC bit-crush, shorted data-pin MSB XOR solarization, and stuck-bit scanlines.
    BitBend = 2,
    /// Horizontal sync-loss slab tearing, wavy tracking drift, and held-edge smear.
    SyncTear = 3,
    /// Thresholded vertical luminance pixel-sorting ("melting" highlights/midtones).
    PixelSort = 4,
    /// 16×16 macroblock displacement & luma/chroma block header desync.
    BlockMosh = 5,
}

impl GlitchMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ChromaBend,
            2 => Self::BitBend,
            3 => Self::SyncTear,
            4 => Self::PixelSort,
            5 => Self::BlockMosh,
            _ => Self::Off,
        }
    }

    pub const fn cycle(self, delta: i8) -> Self {
        let idx = (self as i8 + delta).rem_euclid(6) as u8;
        Self::from_u8(idx)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::ChromaBend => "CHROMA BEND",
            Self::BitBend => "BIT BEND",
            Self::SyncTear => "SYNC TEAR",
            Self::PixelSort => "PIXEL SORT",
            Self::BlockMosh => "BLOCK MOSH",
        }
    }
}

/// Individual layer in the modular signal-chain Glitch Rack (ordered in execution sequence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GlitchLayer {
    /// Stage 1: Thresholded vertical luminance pixel-sorting.
    PixelSort = 0,
    /// Stage 2: 16×16 macroblock displacement & luma/chroma desync.
    BlockMosh = 1,
    /// Stage 3: Horizontal sync-loss slab tearing & tracking slip.
    SyncTear = 2,
    /// Stage 4: ADC bit-crush, MSB XOR solarization, and pin faults.
    BitBend = 3,
    /// Stage 5: YUYV chroma-byte phase desync & composite bleed.
    ChromaBend = 4,
}

impl GlitchLayer {
    pub const ALL: [Self; 5] = [
        Self::PixelSort,
        Self::BlockMosh,
        Self::SyncTear,
        Self::BitBend,
        Self::ChromaBend,
    ];

    pub const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Self {
        Self::ALL[idx % 5]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PixelSort => "PIXEL SORT",
            Self::BlockMosh => "BLOCK MOSH",
            Self::SyncTear => "SYNC TEAR",
            Self::BitBend => "BIT BEND",
            Self::ChromaBend => "CHROMA BEND",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::PixelSort => "SORT",
            Self::BlockMosh => "MOSH",
            Self::SyncTear => "TEAR",
            Self::BitBend => "BIT",
            Self::ChromaBend => "CHRM",
        }
    }

    pub const fn to_mode(self) -> GlitchMode {
        match self {
            Self::PixelSort => GlitchMode::PixelSort,
            Self::BlockMosh => GlitchMode::BlockMosh,
            Self::SyncTear => GlitchMode::SyncTear,
            Self::BitBend => GlitchMode::BitBend,
            Self::ChromaBend => GlitchMode::ChromaBend,
        }
    }
}

/// Multi-layer modular circuit-bend / datamosh rack (`#![no_std]`, zero heap allocation).
/// Active layers execute sequentially in physical signal-chain order:
/// `PIXEL SORT -> BLOCK MOSH -> SYNC TEAR -> BIT BEND -> CHROMA BEND`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlitchRack {
    /// 5-bit bitmask of enabled layers (`GlitchLayer::bit`). `0` = bypass.
    pub enabled_mask: u8,
    /// Per-layer intensity (`0..=100` in 5% steps), indexed by `GlitchLayer::index()`.
    pub amounts: [u8; 5],
    /// Deterministic glitch pattern seed (rerollable in the Glitch Rack UI).
    pub seed: u16,
}

impl Default for GlitchRack {
    fn default() -> Self {
        Self {
            enabled_mask: 0,
            amounts: [55; 5],
            seed: 0x1337,
        }
    }
}

impl GlitchRack {
    #[inline]
    pub const fn is_active(&self) -> bool {
        (self.enabled_mask & 0x1F) != 0
    }

    #[inline]
    pub const fn is_layer_on(&self, layer: GlitchLayer) -> bool {
        (self.enabled_mask & layer.bit()) != 0
    }

    #[inline]
    pub fn toggle_layer(&mut self, layer: GlitchLayer) {
        self.enabled_mask ^= layer.bit();
    }

    #[inline]
    pub fn set_layer(&mut self, layer: GlitchLayer, enabled: bool, amount: u8) {
        if enabled {
            self.enabled_mask |= layer.bit();
        } else {
            self.enabled_mask &= !layer.bit();
        }
        self.amounts[layer.index()] = amount.min(100);
    }

    #[inline]
    pub const fn active_count(&self) -> u8 {
        (self.enabled_mask & 0x1F).count_ones() as u8
    }

    #[inline]
    pub fn clear(&mut self) {
        self.enabled_mask = 0;
    }

    /// Advances the deterministic seed via SplitMix32 for instant pattern rerolls.
    #[inline]
    pub fn reroll_seed(&mut self) {
        let next = hash32((self.seed as u32).wrapping_add(1));
        self.seed = ((next ^ (next >> 16)) & 0xFFFF) as u16;
        if self.seed == 0 {
            self.seed = 0x1337;
        }
    }

    #[inline]
    pub fn clamp(&mut self) {
        self.enabled_mask &= 0x1F;
        for a in &mut self.amounts {
            *a = (*a).min(100);
        }
    }
}

/// Applies all enabled layers in `rack` sequentially in signal-chain order to an `RGB888` buffer.
pub fn apply_glitch_rack_rgb8(rgb: &mut [u8], width: usize, height: usize, rack: GlitchRack) {
    if !rack.is_active() || width < 4 || height < 4 || rgb.len() < width * height * 3 {
        return;
    }
    for layer in GlitchLayer::ALL {
        if rack.is_layer_on(layer) {
            let amt = rack.amounts[layer.index()];
            if amt > 0 {
                let salted =
                    (rack.seed as u32) ^ ((layer.index() as u32).wrapping_mul(0x9E37_79B9));
                apply_glitch_rgb8(
                    rgb,
                    width,
                    height,
                    GlitchConfig {
                        mode: layer.to_mode(),
                        intensity_pct: amt,
                        seed: salted,
                    },
                );
            }
        }
    }
}

/// Applies all enabled layers in `rack` sequentially in signal-chain order to a `YUYV` buffer.
pub fn apply_glitch_rack_yuyv(yuyv: &mut [u8], width: usize, height: usize, rack: GlitchRack) {
    if !rack.is_active()
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    for layer in GlitchLayer::ALL {
        if rack.is_layer_on(layer) {
            let amt = rack.amounts[layer.index()];
            if amt > 0 {
                let salted =
                    (rack.seed as u32) ^ ((layer.index() as u32).wrapping_mul(0x9E37_79B9));
                apply_glitch_yuyv(
                    yuyv,
                    width,
                    height,
                    GlitchConfig {
                        mode: layer.to_mode(),
                        intensity_pct: amt,
                        seed: salted,
                    },
                );
            }
        }
    }
}

/// Configuration for a single circuit-bend / glitch pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlitchConfig {
    pub mode: GlitchMode,
    /// Effect intensity `0..=100` (default `55` when active).
    pub intensity_pct: u8,
    /// Deterministic frame/shot seed so live view can jitter or stay locked per shot.
    pub seed: u32,
}

impl Default for GlitchConfig {
    fn default() -> Self {
        Self {
            mode: GlitchMode::Off,
            intensity_pct: 55,
            seed: 1337,
        }
    }
}

/// Fast deterministic SplitMix32 hash (zero divisions, `#![no_std]`-safe).
#[inline(always)]
const fn hash32(mut x: u32) -> u32 {
    x = x.wrapping_add(0x9E37_79B9);
    x = (x ^ (x >> 16)).wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 13)).wrapping_mul(0xC2B2_AE35);
    x ^ (x >> 16)
}

#[inline(always)]
fn rgb_to_yuv_u8(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let r = r as i32;
    let g = g as i32;
    let b = b as i32;
    let y = ((77 * r + 150 * g + 29 * b + 128) >> 8).clamp(0, 255) as u8;
    let u = (((-43 * r - 85 * g + 128 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
    let v = (((128 * r - 107 * g - 21 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
    (y, u, v)
}

#[inline(always)]
fn yuv_to_rgb_u8(y: u8, u: u8, v: u8) -> (u8, u8, u8) {
    let y = y as i32;
    let u = u as i32 - 128;
    let v = v as i32 - 128;
    let r = (y + ((359 * v + 128) >> 8)).clamp(0, 255) as u8;
    let g = (y - ((88 * u + 183 * v + 128) >> 8)).clamp(0, 255) as u8;
    let b = (y + ((454 * u + 128) >> 8)).clamp(0, 255) as u8;
    (r, g, b)
}

#[inline(always)]
const fn luma_rgb_u8(r: u8, g: u8, b: u8) -> u8 {
    ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8
}

/// Applies the selected circuit-bend / datamosh glitch mode in-place to an `RGB888` buffer.
pub fn apply_glitch_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: GlitchConfig) {
    if cfg.mode == GlitchMode::Off
        || cfg.intensity_pct == 0
        || width < 4
        || height < 4
        || rgb.len() < width * height * 3
    {
        return;
    }
    let amt = cfg.intensity_pct.min(100) as usize;
    match cfg.mode {
        GlitchMode::Off => {}
        GlitchMode::ChromaBend => glitch_chroma_bend_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::BitBend => glitch_bit_bend_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::SyncTear => glitch_sync_tear_rgb8(rgb, width, height, amt, cfg.seed),
        GlitchMode::PixelSort => glitch_pixel_sort_rgb8(rgb, width, height, amt),
        GlitchMode::BlockMosh => glitch_block_mosh_rgb8(rgb, width, height, amt, cfg.seed),
    }
}

/// Applies the selected circuit-bend / datamosh glitch mode in-place to a `YUYV` buffer.
pub fn apply_glitch_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GlitchConfig) {
    if cfg.mode == GlitchMode::Off
        || cfg.intensity_pct == 0
        || width < 4
        || height < 4
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    let amt = cfg.intensity_pct.min(100) as usize;
    match cfg.mode {
        GlitchMode::Off => {}
        GlitchMode::ChromaBend => glitch_chroma_bend_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::BitBend => glitch_bit_bend_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::SyncTear => glitch_sync_tear_yuyv(yuyv, width, height, amt, cfg.seed),
        GlitchMode::PixelSort => glitch_pixel_sort_yuyv(yuyv, width, height, amt),
        GlitchMode::BlockMosh => glitch_block_mosh_yuyv(yuyv, width, height, amt, cfg.seed),
    }
}

// ============================================================================
// 1. CHROMA BEND — YUYV byte-desync, U/V plane drift & phase inversion bands
// ============================================================================

fn glitch_chroma_bend_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 3;
    // Scale horizontal shift proportionally to width so 720px and 2160px match visually
    let base_shift = ((w * (4 + amt / 4)) / 720).max(2);
    let band_h = (h / 28).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x9E37_79B1) ^ seed);
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];

        // Global subtle prism chroma slip + strong fault bands
        let is_fault = (bh & 0xFF) < ((amt as u32 * 135) / 100).max(18);
        let swap_uv = is_fault && ((bh >> 8) & 7) < 3;
        let invert_v = is_fault && ((bh >> 11) & 7) < 2;
        let shift_px = if is_fault {
            base_shift + ((bh >> 16) as usize % (base_shift * 2 + 1))
        } else {
            (base_shift / 3).max(1)
        };
        let dir_right = ((bh >> 14) & 1) == 0;

        // Pass in-place by scanning in the direction that reads un-clobbered source chroma
        if dir_right {
            for x in (0..w).rev() {
                let src_x = x.saturating_sub(shift_px);
                let dp = x * 3;
                let sp = src_x * 3;
                let (cy, _, _) = rgb_to_yuv_u8(row[dp], row[dp + 1], row[dp + 2]);
                let (_, mut su, mut sv) = rgb_to_yuv_u8(row[sp], row[sp + 1], row[sp + 2]);
                if swap_uv {
                    core::mem::swap(&mut su, &mut sv);
                }
                if invert_v {
                    sv = 255u8.saturating_sub(sv);
                }
                if is_fault {
                    // Boost chroma slightly in circuit-fault bands for vivid composite bleed
                    su = ((su as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                    sv = ((sv as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                }
                let (nr, ng, nb) = yuv_to_rgb_u8(cy, su, sv);
                row[dp] = nr;
                row[dp + 1] = ng;
                row[dp + 2] = nb;
            }
        } else {
            for x in 0..w {
                let src_x = (x + shift_px).min(w - 1);
                let dp = x * 3;
                let sp = src_x * 3;
                let (cy, _, _) = rgb_to_yuv_u8(row[dp], row[dp + 1], row[dp + 2]);
                let (_, mut su, mut sv) = rgb_to_yuv_u8(row[sp], row[sp + 1], row[sp + 2]);
                if swap_uv {
                    core::mem::swap(&mut su, &mut sv);
                }
                if invert_v {
                    sv = 255u8.saturating_sub(sv);
                }
                if is_fault {
                    su = ((su as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                    sv = ((sv as i32 - 128) * 5 / 4 + 128).clamp(0, 255) as u8;
                }
                let (nr, ng, nb) = yuv_to_rgb_u8(cy, su, sv);
                row[dp] = nr;
                row[dp + 1] = ng;
                row[dp + 2] = nb;
            }
        }
    }
}

fn glitch_chroma_bend_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 2;
    let pairs = w / 2;
    let base_shift = ((pairs * (4 + amt / 4)) / 360).max(1);
    let band_h = (h / 28).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x9E37_79B1) ^ seed);
        let is_fault = (bh & 0xFF) < ((amt as u32 * 135) / 100).max(18);
        let swap_uv = is_fault && ((bh >> 8) & 7) < 3;
        let invert_v = is_fault && ((bh >> 11) & 7) < 2;
        let shift_p = if is_fault {
            base_shift + ((bh >> 16) as usize % (base_shift * 2 + 1))
        } else {
            (base_shift / 3).max(1)
        };
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        for p in (0..pairs).rev() {
            let sp = p.saturating_sub(shift_p);
            let mut u = row[sp * 4 + 1];
            let mut v = row[sp * 4 + 3];
            if swap_uv {
                core::mem::swap(&mut u, &mut v);
            }
            if invert_v {
                v = 255u8.saturating_sub(v);
            }
            row[p * 4 + 1] = u;
            row[p * 4 + 3] = v;
        }
    }
}

// ============================================================================
// 2. BIT BEND — ADC bit-crush, shorted MSB XOR solarization & pin dropouts
// ============================================================================

fn glitch_bit_bend_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 3;
    // Bit-crush mask: keep top 5 bits at low amt, top 3 bits at high amt
    let shift = if amt >= 75 {
        5u8
    } else if amt >= 40 {
        4u8
    } else {
        3u8
    };
    let mask = !((1u8 << shift) - 1);
    let xor_thresh = (235usize.saturating_sub(amt)).max(115) as u8;
    let band_h = (h / 40).max(1);

    for y in 0..h {
        let bh = hash32(((y / band_h) as u32).wrapping_mul(0x7FEB_352D) ^ seed);
        let pin_fault = (bh & 0xFF) < ((amt as u32 * 55) / 100);
        let pin_xor = if pin_fault {
            0x40u8 >> ((bh >> 8) & 1)
        } else {
            0
        };
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];
        for px in row.chunks_exact_mut(3) {
            let luma = luma_rgb_u8(px[0], px[1], px[2]);
            let mut r = px[0] & mask;
            let mut g = px[1] & mask;
            let mut b = px[2] & mask;
            // Highlight ADC bit-flip solarization (bent data bus MSB wrap)
            if luma > xor_thresh {
                r ^= 0x80;
                b ^= 0x40;
            }
            if pin_fault {
                g ^= pin_xor;
                if (bh & 0x100) != 0 {
                    r |= 0x20;
                }
            }
            px[0] = r;
            px[1] = g;
            px[2] = b;
        }
    }
}

fn glitch_bit_bend_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 2;
    let shift = if amt >= 75 {
        5u8
    } else if amt >= 40 {
        4u8
    } else {
        3u8
    };
    let mask = !((1u8 << shift) - 1);
    let xor_thresh = (235usize.saturating_sub(amt)).max(115) as u8;
    let band_h = (h / 40).max(1);

    for y in 0..h {
        let bh = hash32(((y / band_h) as u32).wrapping_mul(0x7FEB_352D) ^ seed);
        let pin_fault = (bh & 0xFF) < ((amt as u32 * 55) / 100);
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        for pair in row.chunks_exact_mut(4) {
            let y0 = pair[0] & mask;
            let y1 = pair[2] & mask;
            pair[0] = if y0 > xor_thresh { y0 ^ 0x60 } else { y0 };
            pair[2] = if y1 > xor_thresh { y1 ^ 0x60 } else { y1 };
            pair[1] &= mask;
            pair[3] &= mask;
            if y0 > xor_thresh || pin_fault {
                pair[3] ^= 0x40;
            }
        }
    }
}

// ============================================================================
// 3. SYNC TEAR — Horizontal sync-loss slab shifts & held-edge tracking smear
// ============================================================================

fn glitch_sync_tear_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 3;
    let max_shift = ((w * (8 + amt * 2)) / 1000).max(4).min(w / 2);
    let band_h = (h / 24).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x27D4_EB2D) ^ seed);
        let row = &mut rgb[y * row_bytes..y * row_bytes + row_bytes];

        let trigger = (bh & 0xFF) < ((amt as u32 * 140) / 100).max(20);
        if !trigger {
            continue;
        }
        // Optional subtle wavy sub-band offset inside each slab
        let wave = ((y % band_h) as i32 - (band_h as i32 / 2)).unsigned_abs() as usize;
        let raw_shift = ((bh >> 8) as usize % max_shift).saturating_add(wave / 2);
        let shift_px = raw_shift.min(w - 1);
        let shift_bytes = shift_px * 3;

        if ((bh >> 20) & 1) == 0 {
            row.rotate_right(shift_bytes);
        } else {
            row.rotate_left(shift_bytes);
        }

        // Occasional thin held-edge smear line (classic VHS/CCD sync dropout)
        if ((bh >> 22) & 7) == 0 && (y % band_h) < (band_h / 4).max(1) {
            let hold_x = ((bh >> 16) as usize % (w / 2)).max(1);
            let hr = row[hold_x * 3];
            let hg = row[hold_x * 3 + 1];
            let hb = row[hold_x * 3 + 2];
            for x in hold_x..w {
                row[x * 3] = hr;
                row[x * 3 + 1] = hg;
                row[x * 3 + 2] = hb;
            }
        }
    }
}

fn glitch_sync_tear_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let row_bytes = w * 2;
    let pairs = w / 2;
    let max_shift_p = ((pairs * (8 + amt * 2)) / 1000).max(2).min(pairs / 2);
    let band_h = (h / 24).max(2);

    for y in 0..h {
        let band = y / band_h;
        let bh = hash32((band as u32).wrapping_mul(0x27D4_EB2D) ^ seed);
        if (bh & 0xFF) >= ((amt as u32 * 140) / 100).max(20) {
            continue;
        }
        let shift_p = ((bh >> 8) as usize % max_shift_p).min(pairs - 1);
        let shift_bytes = shift_p * 4;
        let row = &mut yuyv[y * row_bytes..y * row_bytes + row_bytes];
        if ((bh >> 20) & 1) == 0 {
            row.rotate_right(shift_bytes);
        } else {
            row.rotate_left(shift_bytes);
        }
    }
}

// ============================================================================
// 4. PIXEL SORT — Thresholded vertical luminance melt (in-place Shell sort)
// ============================================================================

/// In-place vertical column Shell sort on `rgb[y0..y1]` at column `x` by ascending luminance
/// (highlights melt smoothly toward the bottom of each thresholded span). Zero heap allocation.
fn sort_column_span_rgb8(rgb: &mut [u8], w: usize, x: usize, y0: usize, y1: usize) {
    let len = y1.saturating_sub(y0);
    if len < 2 {
        return;
    }
    let mut gap = len / 2;
    while gap > 0 {
        for i in gap..len {
            let dst_idx = ((y0 + i) * w + x) * 3;
            let tr = rgb[dst_idx];
            let tg = rgb[dst_idx + 1];
            let tb = rgb[dst_idx + 2];
            let tk = luma_rgb_u8(tr, tg, tb);
            let mut j = i;
            while j >= gap {
                let prev_idx = ((y0 + j - gap) * w + x) * 3;
                let pk = luma_rgb_u8(rgb[prev_idx], rgb[prev_idx + 1], rgb[prev_idx + 2]);
                if pk <= tk {
                    break;
                }
                let cur_idx = ((y0 + j) * w + x) * 3;
                rgb[cur_idx] = rgb[prev_idx];
                rgb[cur_idx + 1] = rgb[prev_idx + 1];
                rgb[cur_idx + 2] = rgb[prev_idx + 2];
                j -= gap;
            }
            let put_idx = ((y0 + j) * w + x) * 3;
            rgb[put_idx] = tr;
            rgb[put_idx + 1] = tg;
            rgb[put_idx + 2] = tb;
        }
        gap /= 2;
    }
}

fn glitch_pixel_sort_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize) {
    // Wider luminance span and longer max melt length at higher intensity
    let lo_thresh = (165usize.saturating_sub(amt)).max(45) as u8;
    let hi_thresh = (210usize + (amt * 45) / 100).min(255) as u8;
    let max_span = ((h * (12 + amt / 2)) / 100).clamp(8, h);

    for x in 0..w {
        let mut y = 0usize;
        while y < h {
            let p = (y * w + x) * 3;
            let lum = luma_rgb_u8(rgb[p], rgb[p + 1], rgb[p + 2]);
            if lum >= lo_thresh && lum <= hi_thresh {
                let start = y;
                y += 1;
                while y < h && (y - start) < max_span {
                    let q = (y * w + x) * 3;
                    let ql = luma_rgb_u8(rgb[q], rgb[q + 1], rgb[q + 2]);
                    if ql < lo_thresh || ql > hi_thresh {
                        break;
                    }
                    y += 1;
                }
                if y - start >= 3 {
                    sort_column_span_rgb8(rgb, w, x, start, y);
                }
            } else {
                y += 1;
            }
        }
    }
}

fn glitch_pixel_sort_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize) {
    // Sort YUYV macropairs (`[Y0, U, Y1, V]`) vertically by average luma (zero heap allocation)
    let pairs = w / 2;
    let lo_thresh = (165usize.saturating_sub(amt)).max(45) as u8;
    let hi_thresh = (210usize + (amt * 45) / 100).min(255) as u8;
    let max_span = ((h * (12 + amt / 2)) / 100).clamp(8, h);

    for px in 0..pairs {
        let mut y = 0usize;
        while y < h {
            let idx = (y * pairs + px) * 4;
            let lum = ((yuyv[idx] as u16 + yuyv[idx + 2] as u16) >> 1) as u8;
            if lum >= lo_thresh && lum <= hi_thresh {
                let start = y;
                y += 1;
                while y < h && (y - start) < max_span {
                    let q = (y * pairs + px) * 4;
                    let ql = ((yuyv[q] as u16 + yuyv[q + 2] as u16) >> 1) as u8;
                    if ql < lo_thresh || ql > hi_thresh {
                        break;
                    }
                    y += 1;
                }
                let len = y - start;
                if len >= 3 {
                    let mut gap = len / 2;
                    while gap > 0 {
                        for i in gap..len {
                            let di = ((start + i) * pairs + px) * 4;
                            let tmp = [yuyv[di], yuyv[di + 1], yuyv[di + 2], yuyv[di + 3]];
                            let tk = (tmp[0] as u16 + tmp[2] as u16) >> 1;
                            let mut j = i;
                            while j >= gap {
                                let pi = ((start + j - gap) * pairs + px) * 4;
                                let pk = (yuyv[pi] as u16 + yuyv[pi + 2] as u16) >> 1;
                                if pk <= tk {
                                    break;
                                }
                                let ci = ((start + j) * pairs + px) * 4;
                                yuyv[ci] = yuyv[pi];
                                yuyv[ci + 1] = yuyv[pi + 1];
                                yuyv[ci + 2] = yuyv[pi + 2];
                                yuyv[ci + 3] = yuyv[pi + 3];
                                j -= gap;
                            }
                            let put = ((start + j) * pairs + px) * 4;
                            yuyv[put..put + 4].copy_from_slice(&tmp);
                        }
                        gap /= 2;
                    }
                }
            } else {
                y += 1;
            }
        }
    }
}

// ============================================================================
// 5. BLOCK MOSH — 16×16 macroblock displacement & luma/chroma block desync
// ============================================================================

fn glitch_block_mosh_rgb8(rgb: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    // Scale macroblock size proportionally to width (`16px` at `720px`, `48px` at `2160px`)
    let blk = ((w * 16) / 720).clamp(8, 64);
    let cols = w / blk;
    let rows = h / blk;
    if cols < 2 || rows < 2 {
        return;
    }

    let prob = ((amt as u32 * 95) / 100).max(12);
    for by in 0..rows {
        for bx in 0..cols {
            let bh = hash32(
                ((by as u32) << 16)
                    .wrapping_add(bx as u32)
                    .wrapping_mul(0x045D_9F3B)
                    ^ seed,
            );
            if (bh & 0xFF) >= prob {
                continue;
            }
            let dx = (((bh >> 8) & 7) as isize) - 3;
            let dy = (((bh >> 11) & 7) as isize) - 3;
            let sx_b = (bx as isize + dx).clamp(0, cols as isize - 1) as usize;
            let sy_b = (by as isize + dy).clamp(0, rows as isize - 1) as usize;
            if sx_b == bx && sy_b == by {
                continue;
            }
            let chroma_only = ((bh >> 16) & 3) == 0;
            let smear_row = ((bh >> 18) & 7) == 0;
            let dst_x0 = bx * blk;
            let dst_y0 = by * blk;
            let src_x0 = sx_b * blk;
            let src_y0 = sy_b * blk;

            for ly in 0..blk {
                let sy = src_y0 + if smear_row { 0 } else { ly };
                let dy_px = dst_y0 + ly;
                for lx in 0..blk {
                    let sp = (sy * w + src_x0 + lx) * 3;
                    let dp = (dy_px * w + dst_x0 + lx) * 3;
                    if chroma_only {
                        let (cy, _, _) = rgb_to_yuv_u8(rgb[dp], rgb[dp + 1], rgb[dp + 2]);
                        let (_, su, sv) = rgb_to_yuv_u8(rgb[sp], rgb[sp + 1], rgb[sp + 2]);
                        let (nr, ng, nb) = yuv_to_rgb_u8(cy, su, sv);
                        rgb[dp] = nr;
                        rgb[dp + 1] = ng;
                        rgb[dp + 2] = nb;
                    } else {
                        let r = rgb[sp];
                        let g = rgb[sp + 1];
                        let b = rgb[sp + 2];
                        rgb[dp] = r;
                        rgb[dp + 1] = g;
                        rgb[dp + 2] = b;
                    }
                }
            }
        }
    }
}

fn glitch_block_mosh_yuyv(yuyv: &mut [u8], w: usize, h: usize, amt: usize, seed: u32) {
    let blk = (((w * 16) / 720).clamp(8, 64)) & !1;
    let blk_p = (blk / 2).max(2);
    let pairs = w / 2;
    let cols = pairs / blk_p;
    let rows = h / blk;
    if cols < 2 || rows < 2 {
        return;
    }

    let prob = ((amt as u32 * 95) / 100).max(12);
    for by in 0..rows {
        for bx in 0..cols {
            let bh = hash32(
                ((by as u32) << 16)
                    .wrapping_add(bx as u32)
                    .wrapping_mul(0x045D_9F3B)
                    ^ seed,
            );
            if (bh & 0xFF) >= prob {
                continue;
            }
            let dx = (((bh >> 8) & 7) as isize) - 3;
            let dy = (((bh >> 11) & 7) as isize) - 3;
            let sx_b = (bx as isize + dx).clamp(0, cols as isize - 1) as usize;
            let sy_b = (by as isize + dy).clamp(0, rows as isize - 1) as usize;
            if sx_b == bx && sy_b == by {
                continue;
            }
            let chroma_only = ((bh >> 16) & 3) == 0;
            let dst_p0 = bx * blk_p;
            let dst_y0 = by * blk;
            let src_p0 = sx_b * blk_p;
            let src_y0 = sy_b * blk;

            for ly in 0..blk {
                for lp in 0..blk_p {
                    let sp = ((src_y0 + ly) * pairs + src_p0 + lp) * 4;
                    let dp = ((dst_y0 + ly) * pairs + dst_p0 + lp) * 4;
                    if chroma_only {
                        let u = yuyv[sp + 1];
                        let v = yuyv[sp + 3];
                        yuyv[dp + 1] = u;
                        yuyv[dp + 3] = v;
                    } else {
                        let tmp = [yuyv[sp], yuyv[sp + 1], yuyv[sp + 2], yuyv[sp + 3]];
                        yuyv[dp..dp + 4].copy_from_slice(&tmp);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    fn sample_gradient_rgb(w: usize, h: usize) -> vec::Vec<u8> {
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                rgb[i] = (((x * 13) ^ (y * 29)) & 0xFF) as u8;
                rgb[i + 1] = (((h - 1 - y) * 255) / h) as u8;
                rgb[i + 2] = (((x + y) * 127) / (w + h)) as u8;
            }
        }
        rgb
    }

    fn sample_gradient_yuyv(w: usize, h: usize) -> vec::Vec<u8> {
        let mut yuyv = vec![128u8; w * h * 2];
        for y in 0..h {
            for x in (0..w).step_by(2) {
                let i = (y * w + x) * 2;
                yuyv[i] = (((h - 1 - y) * 255) / h) as u8;
                yuyv[i + 1] = (64 + (y * 128) / h) as u8;
                yuyv[i + 2] = (((h - 1 - y) * 255) / h) as u8;
                yuyv[i + 3] = (192 - (x * 128) / w) as u8;
            }
        }
        yuyv
    }

    #[test]
    fn test_all_glitch_modes_modify_rgb_and_yuyv_and_preserve_off() {
        let (w, h) = (64usize, 48usize);
        let base_rgb = sample_gradient_rgb(w, h);
        let base_yuyv = sample_gradient_yuyv(w, h);

        // Off mode is a bit-exact no-op
        let mut off_rgb = base_rgb.clone();
        apply_glitch_rgb8(&mut off_rgb, w, h, GlitchConfig::default());
        assert_eq!(off_rgb, base_rgb);

        let mut off_yuyv = base_yuyv.clone();
        apply_glitch_yuyv(&mut off_yuyv, w, h, GlitchConfig::default());
        assert_eq!(off_yuyv, base_yuyv);

        let modes = [
            GlitchMode::ChromaBend,
            GlitchMode::BitBend,
            GlitchMode::SyncTear,
            GlitchMode::PixelSort,
            GlitchMode::BlockMosh,
        ];
        for mode in modes {
            let cfg = GlitchConfig {
                mode,
                intensity_pct: 65,
                seed: 42,
            };
            let mut rgb = base_rgb.clone();
            apply_glitch_rgb8(&mut rgb, w, h, cfg);
            assert_ne!(rgb, base_rgb, "RGB mode {mode:?} did not modify pixels");

            let mut yuyv = base_yuyv.clone();
            apply_glitch_yuyv(&mut yuyv, w, h, cfg);
            assert_ne!(yuyv, base_yuyv, "YUYV mode {mode:?} did not modify pixels");

            assert_eq!(GlitchMode::from_u8(mode as u8), mode);
            assert!(!mode.label().is_empty());
        }
        assert_eq!(GlitchMode::Off.cycle(1), GlitchMode::ChromaBend);
        assert_eq!(GlitchMode::Off.cycle(-1), GlitchMode::BlockMosh);

        // Multi-layer GlitchRack chains enabled layers and rerolls seed deterministically
        let mut rack = GlitchRack::default();
        assert!(!rack.is_active());
        rack.set_layer(GlitchLayer::PixelSort, true, 50);
        rack.set_layer(GlitchLayer::SyncTear, true, 45);
        rack.set_layer(GlitchLayer::ChromaBend, true, 60);
        assert_eq!(rack.active_count(), 3);
        let mut stacked_rgb = base_rgb.clone();
        apply_glitch_rack_rgb8(&mut stacked_rgb, w, h, rack);
        assert_ne!(stacked_rgb, base_rgb);
        let mut stacked_yuyv = base_yuyv.clone();
        apply_glitch_rack_yuyv(&mut stacked_yuyv, w, h, rack);
        assert_ne!(stacked_yuyv, base_yuyv);
        let s0 = rack.seed;
        rack.reroll_seed();
        assert_ne!(rack.seed, s0);
        rack.clear();
        assert!(!rack.is_active());
    }
}
