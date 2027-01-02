//! `#![no_std]` zero-allocation photographic grain textures and density-responsive
//! emulsion engine (Package 14).
//!
//! Implements all eight named textures (`Silk`, `Pearl`, `DoubleCoat`, `Opal`, `Chrome`,
//! `Velvet`, `Paper`, `Pushed`) with density-dependent grain size, individual tone-response
//! curves, exposure-sensitive clumping, independent chroma dye strength, gentle spatial
//! emulsion variation, resolution-matched scale, clean black/white endpoints, and Boil/Plate.

use crate::grain::{GrainSize, GrainStrength};
use crate::verified_kernels::grain_textures_hash3 as hash3;

/// Eight distinct photographic film/print grain textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainTexture {
    #[default]
    Silk = 0,
    Pearl = 1,
    DoubleCoat = 2,
    Opal = 3,
    Chrome = 4,
    Velvet = 5,
    Paper = 6,
    Pushed = 7,
}

impl GrainTexture {
    pub const ALL: [Self; 8] = [
        Self::Silk,
        Self::Pearl,
        Self::DoubleCoat,
        Self::Opal,
        Self::Chrome,
        Self::Velvet,
        Self::Paper,
        Self::Pushed,
    ];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Pearl,
            2 => Self::DoubleCoat,
            3 => Self::Opal,
            4 => Self::Chrome,
            5 => Self::Velvet,
            6 => Self::Paper,
            7 => Self::Pushed,
            _ => Self::Silk,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Silk => "SILK",
            Self::Pearl => "PEARL",
            Self::DoubleCoat => "DOUBLE COAT",
            Self::Opal => "OPAL",
            Self::Chrome => "CHROME",
            Self::Velvet => "VELVET",
            Self::Paper => "PAPER",
            Self::Pushed => "PUSHED",
        }
    }
}

/// Configuration for density-responsive photographic grain textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrainTextureConfig {
    pub texture: GrainTexture,
    pub strength: GrainStrength,
    pub size: GrainSize,
    /// Independent chroma dye-cloud strength (`0..=100`).
    pub chroma_pct: u8,
    /// Grain-aware micro-edge integration (`0..=100`).
    pub edge_integrate_pct: u8,
    /// Spatial emulsion-density variation (`0..=100`).
    pub spatial_var_pct: u8,
    /// Reference width used to match apparent grain scale between preview (`720`) and full-res stills.
    pub reference_width: u16,
    /// Seed (`0x1337` for Plate, per-frame seed for Boil).
    pub seed: u32,
}

impl Default for GrainTextureConfig {
    fn default() -> Self {
        Self {
            texture: GrainTexture::Silk,
            strength: GrainStrength::Off,
            size: GrainSize::Small,
            chroma_pct: 35,
            edge_integrate_pct: 20,
            spatial_var_pct: 25,
            reference_width: 720,
            seed: 0x1337,
        }
    }
}

#[inline(always)]
fn gauss3(x: u32, y: u32, seed: u32) -> i32 {
    (hash3(x, y, seed)
        + hash3(x.wrapping_add(37), y.wrapping_add(19), seed ^ 0x1B87_3593)
        + hash3(x.wrapping_add(73), y.wrapping_add(41), seed ^ 0x9E37_79B1)
        + hash3(x.wrapping_add(113), y.wrapping_add(67), seed ^ 0x517C_C1B7))
        >> 2
}

/// Evaluates a texture-specific tone-density weight in `0..=256`, strictly tapering
/// to `0` at pure black (`0`) and pure white (`255`) for clean endpoints.
#[inline(always)]
fn density_response(texture: GrainTexture, luma: i32) -> i32 {
    if luma <= 2 || luma >= 253 {
        return 0;
    }
    // Base parabolic bell peaking at midtones
    let bell = (luma * (255 - luma)) >> 6; // 0..=254
    match texture {
        GrainTexture::Silk => (bell * 210) >> 8,
        GrainTexture::Pearl => {
            // Soft pastel mid-high emphasis
            let hi_bias = (luma * 3 + 128) >> 2;
            ((bell * hi_bias) >> 8).min(256)
        }
        GrainTexture::DoubleCoat => bell.min(256),
        GrainTexture::Opal => {
            // Concentrated on skin & warm mid-highlights (luma 100..215)
            let d = (luma - 156).abs();
            (256 - d * 2).max(40).min(bell + 32)
        }
        GrainTexture::Chrome => {
            // Clean shadows for reversal slide, crisp midtones
            if luma < 40 {
                (bell * luma) / 40
            } else {
                (bell * 235) >> 8
            }
        }
        GrainTexture::Velvet => {
            // Concentrated in lower midtones (luma 30..140)
            let sh_bias = ((255 - luma) * 3 + 64) >> 2;
            ((bell * sh_bias) >> 8).min(256)
        }
        GrainTexture::Paper => {
            // Broad print-surface texture across tones, tapering cleanly at endpoints
            (120 + (bell >> 1)).min(256)
        }
        GrainTexture::Pushed => {
            // Pronounced shadow density bite in low light
            let low_boost = ((255 - luma) * 5) >> 2;
            ((bell * low_boost) >> 8).clamp(48, 256)
        }
    }
}

/// Evaluates texture-specific luma & chroma delta (`[d_r, d_g, d_b]`) at `(x, y)`.
#[inline(always)]
fn eval_texture_delta(
    cfg: GrainTextureConfig,
    x: usize,
    y: usize,
    width: usize,
    rgb: [u8; 3],
    edge_delta: i32,
) -> [i32; 3] {
    let luma = (77 * i32::from(rgb[0]) + 150 * i32::from(rgb[1]) + 29 * i32::from(rgb[2])) >> 8;
    let resp = density_response(cfg.texture, luma);
    if resp == 0 {
        return [0, 0, 0];
    }

    // Scale coordinates so apparent grain size matches between preview (720px) and full-res stills
    let ref_w = usize::from(cfg.reference_width.max(64));
    let scale_div = (width / ref_w).max(1);
    let size_div = match cfg.size {
        GrainSize::Small => 1,
        GrainSize::Medium => 2,
        GrainSize::Large => 3,
    };
    let sx = (x / scale_div) as u32;
    let sy = (y / scale_div) as u32;
    let cx = sx / size_div;
    let cy = sy / size_div;

    let fine = gauss3(sx, sy, cfg.seed);
    let cluster = gauss3(cx, cy, cfg.seed ^ 0xA5A5_1234);
    let coarse = gauss3(
        sx / (size_div * 2).max(2),
        sy / (size_div * 2).max(2),
        cfg.seed ^ 0x55AA_7711,
    );

    // Gentle spatial variation in emulsion density (16px blocks)
    let spatial = if cfg.spatial_var_pct > 0 {
        let v = hash3(sx >> 4, sy >> 4, cfg.seed ^ 0x3C3C_0001);
        256 + ((v * i32::from(cfg.spatial_var_pct.min(100))) >> 9)
    } else {
        256
    };

    // Texture-specific structural synthesis
    let (luma_n, chroma_scale) = match cfg.texture {
        GrainTexture::Silk => ((fine * 7 + cluster) >> 3, 12),
        GrainTexture::Pearl => ((fine * 3 + cluster * 5) >> 3, 28),
        GrainTexture::DoubleCoat => {
            // Continuous fine grain + sparse larger clusters triggered by threshold
            let sparse = if coarse.abs() > 36 { coarse } else { 0 };
            ((fine * 5 + sparse * 3) >> 3, 42)
        }
        GrainTexture::Opal => {
            // Delicate dye clouds weighted toward warm/skin tones
            let warm = (i32::from(rgb[0]) - i32::from(rgb[2])).max(0);
            let n = (fine * 4 + cluster * 4) >> 3;
            (n, 55 + (warm >> 3))
        }
        GrainTexture::Chrome => {
            // High-pass crisp reversal micro-grain
            let hp = fine - (cluster >> 1);
            ((hp * 6) >> 3, 18)
        }
        GrainTexture::Velvet => {
            // Softly correlated lower-midtone texture
            ((cluster * 5 + coarse * 3) >> 3, 30)
        }
        GrainTexture::Paper => {
            // Subtle irregular directional print-surface fiber
            let horiz = gauss3(sx / 3, sy, cfg.seed ^ 0x7711_2233);
            let vert = gauss3(sx, sy / 3, cfg.seed ^ 0x1122_7788);
            ((fine * 2 + horiz * 3 + vert * 3) >> 3, 10)
        }
        GrainTexture::Pushed => {
            // Pronounced clumping in shadows with nonlinear bite
            let shadow_clump = if luma < 110 {
                coarse * 5 + cluster * 3
            } else {
                fine * 4 + cluster * 4
            };
            (shadow_clump >> 3, 52)
        }
    };

    let amp = cfg.strength.amplitude();
    // Subtle grain-aware edge integration reduces muddiness on crisp detail
    let edge_mod =
        256 + ((edge_delta.clamp(-32, 32) * i32::from(cfg.edge_integrate_pct.min(100))) >> 7);
    // Calibrated to match GrainStrength::amplitude() (std ~5 luma codes at Fine)
    let base_dl = (luma_n * amp * resp * spatial) >> 21;
    let dl = (base_dl * edge_mod) >> 8;

    let c_amt = (chroma_scale * i32::from(cfg.chroma_pct.min(100)) * amp * resp) >> 19;
    let dc_r = (gauss3(cx, cy, cfg.seed ^ 0x1111_2222) * c_amt) >> 6;
    let dc_b = (gauss3(cx, cy, cfg.seed ^ 0x3333_4444) * c_amt) >> 6;
    let dc_g = -(dc_r + dc_b) >> 2;

    [dl + dc_r, dl + dc_g, dl + dc_b]
}

/// Applies one of the 8 density-responsive grain textures in-place on an RGB888 image.
pub fn apply_grain_texture_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    cfg: GrainTextureConfig,
) {
    if cfg.strength == GrainStrength::Off
        || width == 0
        || height == 0
        || rgb.len() < width * height * 3
    {
        return;
    }
    for y in 0..height {
        let mut prev_l = 128i32;
        for x in 0..width {
            let i = (y * width + x) * 3;
            let p = [rgb[i], rgb[i + 1], rgb[i + 2]];
            let l = (77 * i32::from(p[0]) + 150 * i32::from(p[1]) + 29 * i32::from(p[2])) >> 8;
            let edge = l - prev_l;
            prev_l = l;
            let d = eval_texture_delta(cfg, x, y, width, p, edge);
            rgb[i] = (i32::from(p[0]) + d[0]).clamp(0, 255) as u8;
            rgb[i + 1] = (i32::from(p[1]) + d[1]).clamp(0, 255) as u8;
            rgb[i + 2] = (i32::from(p[2]) + d[2]).clamp(0, 255) as u8;
        }
    }
}

/// Applies one of the 8 density-responsive grain textures in-place on a packed YUYV buffer.
pub fn apply_grain_texture_yuyv(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    cfg: GrainTextureConfig,
) {
    if cfg.strength == GrainStrength::Off
        || width < 2
        || height == 0
        || !width.is_multiple_of(2)
        || yuyv.len() < width * height * 2
    {
        return;
    }
    let ref_w = usize::from(cfg.reference_width.clamp(64, 1024));
    let scale_div = (width / ref_w).max(1);
    let sx_count = width.div_ceil(scale_div);
    if width <= MAX_TEX_IMAGE_W && sx_count <= MAX_TEX_CELLS {
        if let Some(mut lease) = crate::scratch::Lease::acquire() {
            let sc = unsafe { lease.view::<GrainTexScratch>() };
            init_grain_tex_scratch(sc, width, scale_div, cfg);
            let mut state = GrainRowStepper::new(scale_div, cfg);
            let use_edge = cfg.edge_integrate_pct > 0 && scale_div < 4;
            for row in 0..height {
                state.prepare_row(sc, sx_count, cfg);
                let row_slice = &mut yuyv[row * width * 2..(row + 1) * width * 2];
                grade_yuyv_row_cached(
                    row_slice,
                    width,
                    &sc.cells[..sx_count],
                    &sc.col_cell[..width],
                    &sc.resp_lut,
                    &sc.edge_lut,
                    state.is_pushed,
                    state.is_opal,
                    state.chroma_base,
                    use_edge,
                );
            }
        }
    }
}

const MAX_TEX_CELLS: usize = 2048;
const MAX_TEX_IMAGE_W: usize = 4608;

#[derive(Clone, Copy)]
#[repr(C)]
struct TextureCell {
    /// Pre-scaled `(luma_n_hi * amp * spatial) >> 8` (max `±6,400`, fits `i16`).
    scaled_hi: i16,
    /// Pre-scaled `(luma_n_lo * amp * spatial) >> 8` (used by `Pushed` when `Y < 110`).
    scaled_lo: i16,
    /// Pre-scaled BT.601 Cb (`U`) chroma grain unit (fits `i16`).
    du_unit: i16,
    /// Pre-scaled BT.601 Cr (`V`) chroma grain unit (fits `i16`).
    dv_unit: i16,
}

#[repr(C)]
struct GrainTexScratch {
    /// Single-byte (`0..=255`) density response LUT at offset 0 for single-instruction `LDRB [base, y]`.
    resp_lut: [u8; 256],
    /// Precomputed `256 + ((delta.clamp(-32, 32) * edge_pct) >> 7)` indexed by `255 + y - prev_l`.
    edge_lut: [i16; 512],
    cells: [TextureCell; MAX_TEX_CELLS],
    /// Cached vertical fiber noise row for `GrainTexture::Paper` (recomputed only when `sy3` advances).
    vert_row: [i16; MAX_TEX_CELLS],
    col_cell: [u16; MAX_TEX_IMAGE_W],
}
const _: () = assert!(core::mem::size_of::<GrainTexScratch>() <= crate::scratch::BYTES);

#[derive(Clone, Copy)]
struct DivStepper {
    quot: u32,
    rem: u32,
    div: u32,
}

impl DivStepper {
    #[inline(always)]
    const fn new(div: u32) -> Self {
        Self {
            quot: 0,
            rem: 0,
            div,
        }
    }

    #[inline(always)]
    fn step(&mut self) -> u32 {
        let q = self.quot;
        self.rem += 1;
        if self.rem == self.div {
            self.rem = 0;
            self.quot += 1;
        }
        q
    }
}

#[inline(always)]
const fn texture_chroma_base(texture: GrainTexture) -> i32 {
    match texture {
        GrainTexture::Silk => 12,
        GrainTexture::Pearl => 28,
        GrainTexture::DoubleCoat => 42,
        GrainTexture::Opal => 55,
        GrainTexture::Chrome => 18,
        GrainTexture::Velvet => 30,
        GrainTexture::Paper => 10,
        GrainTexture::Pushed => 52,
    }
}

#[inline(never)]
fn init_grain_tex_scratch(
    sc: &mut GrainTexScratch,
    width: usize,
    scale_div: usize,
    cfg: GrainTextureConfig,
) {
    for (l, dst) in sc.resp_lut.iter_mut().enumerate() {
        *dst = density_response(cfg.texture, l as i32).min(255) as u8;
    }
    let edge_pct = i32::from(cfg.edge_integrate_pct.min(100));
    for (idx, dst) in sc.edge_lut.iter_mut().enumerate() {
        let delta = (idx as i32 - 255).clamp(-32, 32);
        *dst = (256 + ((delta * edge_pct) >> 7)) as i16;
    }
    let mut sx_step = DivStepper::new(scale_div as u32);
    for dst in sc.col_cell[..width].iter_mut() {
        *dst = sx_step.step() as u16;
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn fill_texture_row_cells(
    cells: &mut [TextureCell],
    vert_row: &mut [i16],
    refresh_vert: bool,
    cfg: GrainTextureConfig,
    sy: u32,
    cy: u32,
    coarse_y: u32,
    sy3: u32,
) {
    let size_div = match cfg.size {
        GrainSize::Small => 1,
        GrainSize::Medium => 2,
        GrainSize::Large => 3,
    };
    let coarse_div = (size_div * 2).max(2);
    let amp = cfg.strength.amplitude();
    let chroma_base = texture_chroma_base(cfg.texture);
    let is_opal = cfg.texture == GrainTexture::Opal;
    let chroma_amp = if is_opal {
        i32::from(cfg.chroma_pct.min(100)) * amp
    } else {
        (i32::from(cfg.chroma_pct.min(100)) * amp * chroma_base) >> 11
    };
    let need_fine = cfg.texture != GrainTexture::Velvet;
    let need_cluster = !matches!(cfg.texture, GrainTexture::DoubleCoat | GrainTexture::Paper);
    let need_coarse = matches!(
        cfg.texture,
        GrainTexture::DoubleCoat | GrainTexture::Velvet | GrainTexture::Pushed
    );
    let is_paper = cfg.texture == GrainTexture::Paper;
    let spatial_pct = i32::from(cfg.spatial_var_pct.min(100));
    let mut cx_step = DivStepper::new(size_div);
    let mut coarse_x_step = DivStepper::new(coarse_div);
    let mut sx3_step = DivStepper::new(3);
    let mut prev_cx = u32::MAX;
    let mut cluster = 0i32;
    let mut du_unit = 0i16;
    let mut dv_unit = 0i16;
    let mut prev_coarse_x = u32::MAX;
    let mut coarse = 0i32;
    let mut prev_sx3 = u32::MAX;
    let mut horiz = 0i32;
    let mut prev_blk_x = u32::MAX;
    let mut spatial_amp = 256 * amp;

    for (idx, dst) in cells.iter_mut().enumerate() {
        let sx = idx as u32;
        let cx = cx_step.step();
        let coarse_x = coarse_x_step.step();
        let sx3 = sx3_step.step();
        let fine = if need_fine {
            gauss3(sx, sy, cfg.seed)
        } else {
            0
        };
        if cx != prev_cx {
            prev_cx = cx;
            if need_cluster {
                cluster = gauss3(cx, cy, cfg.seed ^ 0xA5A5_1234);
            }
            if chroma_amp != 0 {
                let dc_r_g = gauss3(cx, cy, cfg.seed ^ 0x1111_2222);
                let dc_b_g = gauss3(cx, cy, cfg.seed ^ 0x3333_4444);
                // Direct BT.601 Cb/Cr linear projection of `[dc_r, -(dc_r+dc_b)>>2, dc_b]`.
                let shift = if is_opal { 12 } else { 7 };
                let raw_u = (((-22 * dc_r_g + 149 * dc_b_g) * chroma_amp) >> shift)
                    .clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                    as i16;
                let raw_v = (((155 * dc_r_g + 6 * dc_b_g) * chroma_amp) >> shift)
                    .clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                    as i16;
                // Sub-LSB chroma noise (`|d| < 128` -> `0` at max `r_sum = 510`) would only
                // introduce negative floor-shift bias; zeroing it lets the NV16 span kernel
                // skip chroma plane traffic cleanly on neutral cells.
                du_unit = if !is_opal && raw_u.abs() < 128 {
                    0
                } else {
                    raw_u
                };
                dv_unit = if !is_opal && raw_v.abs() < 128 {
                    0
                } else {
                    raw_v
                };
            }
        }
        if need_coarse && coarse_x != prev_coarse_x {
            prev_coarse_x = coarse_x;
            coarse = gauss3(coarse_x, coarse_y, cfg.seed ^ 0x55AA_7711);
        }
        if is_paper && sx3 != prev_sx3 {
            prev_sx3 = sx3;
            horiz = gauss3(sx3, sy, cfg.seed ^ 0x7711_2233);
        }
        if spatial_pct > 0 {
            let blk_x = sx >> 4;
            if blk_x != prev_blk_x {
                prev_blk_x = blk_x;
                let v = hash3(blk_x, sy >> 4, cfg.seed ^ 0x3C3C_0001);
                spatial_amp = (256 + ((v * spatial_pct) >> 9)) * amp;
            }
        }
        let (luma_n_hi, luma_n_lo) = match cfg.texture {
            GrainTexture::Silk => {
                let n = (fine * 7 + cluster) >> 3;
                (n, n)
            }
            GrainTexture::Pearl => {
                let n = (fine * 3 + cluster * 5) >> 3;
                (n, n)
            }
            GrainTexture::DoubleCoat => {
                let sparse = if coarse.abs() > 36 { coarse } else { 0 };
                let n = (fine * 5 + sparse * 3) >> 3;
                (n, n)
            }
            GrainTexture::Opal => {
                let n = (fine * 4 + cluster * 4) >> 3;
                (n, n)
            }
            GrainTexture::Chrome => {
                let n = ((fine - (cluster >> 1)) * 6) >> 3;
                (n, n)
            }
            GrainTexture::Velvet => {
                let n = (cluster * 5 + coarse * 3) >> 3;
                (n, n)
            }
            GrainTexture::Paper => {
                let vert = if refresh_vert {
                    let v = gauss3(sx, sy3, cfg.seed ^ 0x1122_7788);
                    vert_row[idx] = v as i16;
                    v
                } else {
                    i32::from(vert_row[idx])
                };
                let n = (fine * 2 + horiz * 3 + vert * 3) >> 3;
                (n, n)
            }
            GrainTexture::Pushed => (
                (fine * 4 + cluster * 4) >> 3,
                (coarse * 5 + cluster * 3) >> 3,
            ),
        };
        *dst = TextureCell {
            scaled_hi: ((luma_n_hi * spatial_amp) >> 8)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            scaled_lo: ((luma_n_lo * spatial_amp) >> 8)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            du_unit,
            dv_unit,
        };
    }
}

struct GrainRowStepper {
    sy_step: DivStepper,
    cy_step: DivStepper,
    coarse_y_step: DivStepper,
    sy3_step: DivStepper,
    cached_sy: u32,
    cached_sy3: u32,
    is_pushed: bool,
    is_opal: bool,
    chroma_base: i32,
}

impl GrainRowStepper {
    fn new(scale_div: usize, cfg: GrainTextureConfig) -> Self {
        let size_div = match cfg.size {
            GrainSize::Small => 1,
            GrainSize::Medium => 2,
            GrainSize::Large => 3,
        };
        let coarse_div = (size_div * 2).max(2);
        Self {
            sy_step: DivStepper::new(scale_div as u32),
            cy_step: DivStepper::new(size_div),
            coarse_y_step: DivStepper::new(coarse_div),
            sy3_step: DivStepper::new(3),
            cached_sy: u32::MAX,
            cached_sy3: u32::MAX,
            is_pushed: cfg.texture == GrainTexture::Pushed,
            is_opal: cfg.texture == GrainTexture::Opal,
            chroma_base: texture_chroma_base(cfg.texture),
        }
    }

    #[inline(always)]
    fn prepare_row(&mut self, sc: &mut GrainTexScratch, sx_count: usize, cfg: GrainTextureConfig) {
        let sy = self.sy_step.step();
        if sy != self.cached_sy {
            self.cached_sy = sy;
            let cy = self.cy_step.step();
            let coarse_y = self.coarse_y_step.step();
            let sy3 = self.sy3_step.step();
            let refresh_vert = sy3 != self.cached_sy3;
            self.cached_sy3 = sy3;
            fill_texture_row_cells(
                &mut sc.cells[..sx_count],
                &mut sc.vert_row[..sx_count],
                refresh_vert,
                cfg,
                sy,
                cy,
                coarse_y,
                sy3,
            );
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn eval_yuv_pair_fast(
    y0: u8,
    y1: u8,
    u: u8,
    v: u8,
    c0: &TextureCell,
    c1: &TextureCell,
    resp_ptr: *const u8,
    edge_ptr: *const i16,
    is_pushed: bool,
    is_opal: bool,
    chroma_base: i32,
    use_edge: bool,
    prev_l: &mut i32,
) -> (u8, u8, u8, u8) {
    let yi0 = i32::from(y0);
    let yi1 = i32::from(y1);
    let pl = *prev_l;
    *prev_l = yi1;

    // SAFETY: `y0`, `y1` are `u8` (`0..=255`), `resp_ptr` points to `[u8; 256]`,
    // and `255 + yi - pl` is in `0..=510` (`< 512`, `edge_ptr` points to `[i16; 512]`).
    let r0 = i32::from(unsafe { *resp_ptr.add(yi0 as usize) });
    let r1 = i32::from(unsafe { *resp_ptr.add(yi1 as usize) });
    if (r0 | r1) == 0 {
        return (y0, y1, u, v);
    }

    let sc0 = i32::from(if is_pushed && yi0 < 110 {
        c0.scaled_lo
    } else {
        c0.scaled_hi
    });
    let sc1 = i32::from(if is_pushed && yi1 < 110 {
        c1.scaled_lo
    } else {
        c1.scaled_hi
    });
    let (dl0, dl1) = if use_edge {
        let em0 = i32::from(unsafe { *edge_ptr.add((255 + yi0 - pl) as usize) });
        let em1 = i32::from(unsafe { *edge_ptr.add((255 + yi1 - yi0) as usize) });
        (
            (((sc0 * r0) >> 13) * em0) >> 8,
            (((sc1 * r1) >> 13) * em1) >> 8,
        )
    } else {
        ((sc0 * r0) >> 13, (sc1 * r1) >> 13)
    };
    let ny0 = (yi0 + dl0).clamp(0, 255) as u8;
    let ny1 = (yi1 + dl1).clamp(0, 255) as u8;

    let (du, dv) = if is_opal {
        let c_scale = chroma_base + ((i32::from(v) - i32::from(u)).max(0) >> 2);
        let u0 = (i32::from(c0.du_unit) * c_scale) >> 6;
        let u1 = (i32::from(c1.du_unit) * c_scale) >> 6;
        let v0 = (i32::from(c0.dv_unit) * c_scale) >> 6;
        let v1 = (i32::from(c1.dv_unit) * c_scale) >> 6;
        ((u0 * r0 + u1 * r1) >> 16, (v0 * r0 + v1 * r1) >> 16)
    } else {
        (
            (i32::from(c0.du_unit) * r0 + i32::from(c1.du_unit) * r1) >> 16,
            (i32::from(c0.dv_unit) * r0 + i32::from(c1.dv_unit) * r1) >> 16,
        )
    };
    let nu = (i32::from(u) + du).clamp(0, 255) as u8;
    let nv = (i32::from(v) + dv).clamp(0, 255) as u8;
    (ny0, ny1, nu, nv)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn grade_yuyv_row_cached(
    yuyv_row: &mut [u8],
    width: usize,
    cells: &[TextureCell],
    col_cell: &[u16],
    resp_lut: &[u8; 256],
    edge_lut: &[i16; 512],
    is_pushed: bool,
    is_opal: bool,
    chroma_base: i32,
    use_edge: bool,
) {
    assert!(yuyv_row.len() >= width * 2 && col_cell.len() >= width);
    let mut prev_l = 128i32;
    let yuyv_ptr = yuyv_row.as_mut_ptr();
    let col_ptr = col_cell.as_ptr();
    let cells_ptr = cells.as_ptr();
    let resp_ptr = resp_lut.as_ptr();
    let edge_ptr = edge_lut.as_ptr();
    let pairs = width / 2;
    let mut p = 0usize;
    while p < pairs {
        unsafe {
            let x = p * 2;
            let c0 = &*cells_ptr.add(*col_ptr.add(x) as usize);
            let c1 = &*cells_ptr.add(*col_ptr.add(x + 1) as usize);
            let ptr = yuyv_ptr.add(p * 4);
            let (ny0, ny1, nu, nv) = eval_yuv_pair_fast(
                *ptr,
                *ptr.add(2),
                *ptr.add(1),
                *ptr.add(3),
                c0,
                c1,
                resp_ptr,
                edge_ptr,
                is_pushed,
                is_opal,
                chroma_base,
                use_edge,
                &mut prev_l,
            );
            *ptr = ny0;
            *ptr.add(1) = nu;
            *ptr.add(2) = ny1;
            *ptr.add(3) = nv;
        }
        p += 1;
    }
}

/// Ultra-low-register-pressure cell-span NV16 row kernel for high-res stills (`scale_div >= 4`,
/// even `scale_div` e.g. `4592×3448`, `!is_pushed && !is_opal`): `LDRB [resp_ptr, y]` +
/// `SMULBB` + `USAT` (~14 ARMv7 instructions per pixel pair when chroma is zero).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn grade_nv16_row_hi_res_spans(
    y_row: &mut [u8],
    uv_row: &mut [u8],
    pairs: usize,
    cell_pairs: usize,
    cells: &[TextureCell],
    resp_lut: &[u8; 256],
) {
    let mut yp = y_row.as_mut_ptr();
    let mut cp = uv_row.as_mut_ptr();
    let resp_ptr = resp_lut.as_ptr();
    let mut rem_pairs = pairs;
    for cell in cells {
        if rem_pairs == 0 {
            break;
        }
        let span = cell_pairs.min(rem_pairs);
        rem_pairs -= span;
        let sc = i32::from(cell.scaled_hi);
        let du_u = i32::from(cell.du_unit);
        let dv_u = i32::from(cell.dv_unit);
        let has_chroma = (du_u | dv_u) != 0;
        if sc == 0 && !has_chroma {
            unsafe {
                yp = yp.add(span * 2);
                cp = cp.add(span * 2);
            }
            continue;
        }
        let mut k = 0usize;
        if !has_chroma {
            while k < span {
                unsafe {
                    let yi0 = i32::from(*yp);
                    let yi1 = i32::from(*yp.add(1));
                    let r0 = i32::from(*resp_ptr.add(yi0 as usize));
                    let r1 = i32::from(*resp_ptr.add(yi1 as usize));
                    *yp = (yi0 + ((sc * r0) >> 13)).clamp(0, 255) as u8;
                    *yp.add(1) = (yi1 + ((sc * r1) >> 13)).clamp(0, 255) as u8;
                    yp = yp.add(2);
                }
                k += 1;
            }
            cp = unsafe { cp.add(span * 2) };
        } else {
            while k < span {
                unsafe {
                    let yi0 = i32::from(*yp);
                    let yi1 = i32::from(*yp.add(1));
                    let r0 = i32::from(*resp_ptr.add(yi0 as usize));
                    let r1 = i32::from(*resp_ptr.add(yi1 as usize));
                    *yp = (yi0 + ((sc * r0) >> 13)).clamp(0, 255) as u8;
                    *yp.add(1) = (yi1 + ((sc * r1) >> 13)).clamp(0, 255) as u8;
                    let r_sum = r0 + r1;
                    let du = (du_u * r_sum) >> 16;
                    let dv = (dv_u * r_sum) >> 16;
                    *cp = (i32::from(*cp) + du).clamp(0, 255) as u8;
                    *cp.add(1) = (i32::from(*cp.add(1)) + dv).clamp(0, 255) as u8;
                    yp = yp.add(2);
                    cp = cp.add(2);
                }
                k += 1;
            }
        }
    }
}

/// Applies one of the 8 density-responsive grain textures in-place on an NV16 frame.
#[inline(never)]
pub fn apply_grain_texture_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    cfg: GrainTextureConfig,
) {
    if cfg.strength == GrainStrength::Off
        || width < 2
        || height == 0
        || !width.is_multiple_of(2)
        || y_stride < width
        || uv_stride < width
        || y.len() < y_stride * height
        || uv.len() < uv_stride * height
    {
        return;
    }
    let ref_w = usize::from(cfg.reference_width.clamp(64, 1024));
    let scale_div = (width / ref_w).max(1);
    let sx_count = width.div_ceil(scale_div);
    if width > MAX_TEX_IMAGE_W || sx_count > MAX_TEX_CELLS {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    let sc = unsafe { lease.view::<GrainTexScratch>() };
    init_grain_tex_scratch(sc, width, scale_div, cfg);
    let mut state = GrainRowStepper::new(scale_div, cfg);
    let pairs = width / 2;
    let use_edge = cfg.edge_integrate_pct > 0 && scale_div < 4;
    let use_hi_res_spans =
        !use_edge && scale_div.is_multiple_of(2) && !state.is_pushed && !state.is_opal;
    let cell_pairs = scale_div / 2;
    for row in 0..height {
        state.prepare_row(sc, sx_count, cfg);
        let y_row = &mut y[row * y_stride..row * y_stride + width];
        let uv_row = &mut uv[row * uv_stride..row * uv_stride + width];
        if use_hi_res_spans {
            grade_nv16_row_hi_res_spans(
                y_row,
                uv_row,
                pairs,
                cell_pairs,
                &sc.cells[..sx_count],
                &sc.resp_lut,
            );
            continue;
        }
        let y_ptr = y_row.as_mut_ptr();
        let uv_ptr = uv_row.as_mut_ptr();
        let col_ptr = sc.col_cell.as_ptr();
        let cells_ptr = sc.cells.as_ptr();
        let resp_ptr = sc.resp_lut.as_ptr();
        let edge_ptr = sc.edge_lut.as_ptr();
        let mut prev_l = 128i32;
        let mut p = 0usize;
        while p < pairs {
            unsafe {
                let x = p * 2;
                let c0 = &*cells_ptr.add(*col_ptr.add(x) as usize);
                let c1 = &*cells_ptr.add(*col_ptr.add(x + 1) as usize);
                let yp = y_ptr.add(x);
                let cp = uv_ptr.add(x);
                let (ny0, ny1, nu, nv) = eval_yuv_pair_fast(
                    *yp,
                    *yp.add(1),
                    *cp,
                    *cp.add(1),
                    c0,
                    c1,
                    resp_ptr,
                    edge_ptr,
                    state.is_pushed,
                    state.is_opal,
                    state.chroma_base,
                    use_edge,
                    &mut prev_l,
                );
                *yp = ny0;
                *yp.add(1) = ny1;
                *cp = nu;
                *cp.add(1) = nv;
            }
            p += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    #[test]
    fn trace_and_fine_strengths_sit_strictly_below_weak() {
        assert_eq!(GrainStrength::Off.amplitude(), 0);
        assert!(GrainStrength::Trace.amplitude() > 0);
        assert!(GrainStrength::Trace.amplitude() < GrainStrength::Fine.amplitude());
        assert!(GrainStrength::Fine.amplitude() < GrainStrength::Weak.amplitude());
        assert!(GrainStrength::Weak.amplitude() < GrainStrength::Strong.amplitude());
        assert!(GrainStrength::Strong.amplitude() < GrainStrength::Extra.amplitude());
        // Legacy IDs preserved
        assert_eq!(GrainStrength::from_u8(1), GrainStrength::Weak);
        assert_eq!(GrainStrength::from_u8(2), GrainStrength::Strong);
        assert_eq!(GrainStrength::from_u8(3), GrainStrength::Extra);
        assert_eq!(GrainStrength::from_u8(4), GrainStrength::Trace);
        assert_eq!(GrainStrength::from_u8(5), GrainStrength::Fine);
    }

    #[test]
    fn all_eight_grain_textures_are_distinct_and_preserve_clean_endpoints() {
        let mut mid = vec![128u8; 64 * 48 * 3];
        // Clean black and white endpoints must remain untouched
        let mut endpoints = vec![0u8; 32 * 16 * 3];
        endpoints[32 * 8 * 3..].fill(255);
        let orig_endpoints = endpoints.clone();

        let mut outputs = vec![];
        for tex in GrainTexture::ALL {
            let cfg = GrainTextureConfig {
                texture: tex,
                strength: GrainStrength::Strong,
                size: GrainSize::Medium,
                ..Default::default()
            };
            let mut ep = orig_endpoints.clone();
            apply_grain_texture_rgb8(&mut ep, 32, 16, cfg);
            assert_eq!(
                ep,
                orig_endpoints,
                "{}: endpoints must stay clean",
                tex.label()
            );

            let mut buf = mid.clone();
            apply_grain_texture_rgb8(&mut buf, 64, 48, cfg);
            assert_ne!(buf, mid, "{}: must texture midtones", tex.label());
            outputs.push(buf);
        }
        for i in 0..outputs.len() {
            for j in (i + 1)..outputs.len() {
                assert_ne!(
                    outputs[i],
                    outputs[j],
                    "textures {} and {} must differ",
                    GrainTexture::ALL[i].label(),
                    GrainTexture::ALL[j].label()
                );
            }
        }
        // Boil vs Plate seed behavior
        let plate_cfg = GrainTextureConfig {
            texture: GrainTexture::DoubleCoat,
            strength: GrainStrength::Weak,
            seed: 0x1337,
            ..Default::default()
        };
        let boil_cfg = GrainTextureConfig {
            seed: 42,
            ..plate_cfg
        };
        let mut p1 = mid.clone();
        let mut p2 = mid.clone();
        let mut b1 = mid.clone();
        apply_grain_texture_rgb8(&mut p1, 64, 48, plate_cfg);
        apply_grain_texture_rgb8(&mut p2, 64, 48, plate_cfg);
        apply_grain_texture_rgb8(&mut b1, 64, 48, boil_cfg);
        assert_eq!(p1, p2);
        assert_ne!(p1, b1);

        // YUYV path smoke test
        let mut yuyv = vec![128u8; 64 * 48 * 2];
        apply_grain_texture_yuyv(&mut yuyv, 64, 48, plate_cfg);
        mid.clear();
    }

    #[test]
    fn nv16_cached_cell_fast_path_is_bit_exact_with_yuyv_across_all_textures_and_sizes() {
        // Test both odd `scale_div = 3` (196/64) and even `scale_div = 6` (392/64, including
        // non-multiple-of-6 tail width!) so both `grade_nv16_row_even_spans` and the generic
        // path are verified bit-exact with `apply_grain_texture_yuyv`.
        for &(w, h) in &[(196usize, 74usize), (392, 24)] {
            let ys = w + 12;
            let cs = w + 16;
            let mut src_yuyv = vec![0u8; w * h * 2];
            for r in 0..h {
                for p in 0..w / 2 {
                    let x = p * 2;
                    let i = (r * w + x) * 2;
                    src_yuyv[i] = ((x * 9 + r * 7) % 256) as u8;
                    src_yuyv[i + 1] = ((x * 3 + r * 11 + 40) % 256) as u8;
                    src_yuyv[i + 2] = ((x * 5 + r * 13 + 17) % 256) as u8;
                    src_yuyv[i + 3] = ((x * 7 + r * 17 + 90) % 256) as u8;
                }
            }
            for tex in GrainTexture::ALL {
                for size in [GrainSize::Small, GrainSize::Medium, GrainSize::Large] {
                    let cfg = GrainTextureConfig {
                        texture: tex,
                        strength: GrainStrength::Extra,
                        size,
                        chroma_pct: 65,
                        edge_integrate_pct: 40,
                        spatial_var_pct: 55,
                        reference_width: 64,
                        seed: 0xDEAD_BEEF,
                    };
                    let mut ref_yuyv = src_yuyv.clone();
                    apply_grain_texture_yuyv(&mut ref_yuyv, w, h, cfg);

                    let mut y_plane = vec![0xAAu8; ys * h];
                    let mut uv_plane = vec![0x55u8; cs * h];
                    for r in 0..h {
                        for p in 0..w / 2 {
                            let x = p * 2;
                            let i = (r * w + x) * 2;
                            y_plane[r * ys + x] = src_yuyv[i];
                            y_plane[r * ys + x + 1] = src_yuyv[i + 2];
                            uv_plane[r * cs + x] = src_yuyv[i + 1];
                            uv_plane[r * cs + x + 1] = src_yuyv[i + 3];
                        }
                    }
                    apply_grain_texture_nv16(&mut y_plane, &mut uv_plane, ys, cs, w, h, cfg);
                    for r in 0..h {
                        for p in 0..w / 2 {
                            let x = p * 2;
                            let i = (r * w + x) * 2;
                            assert_eq!(y_plane[r * ys + x], ref_yuyv[i]);
                            assert_eq!(uv_plane[r * cs + x], ref_yuyv[i + 1]);
                            assert_eq!(y_plane[r * ys + x + 1], ref_yuyv[i + 2]);
                            assert_eq!(uv_plane[r * cs + x + 1], ref_yuyv[i + 3]);
                        }
                        assert!(y_plane[r * ys + w..r * ys + ys].iter().all(|&b| b == 0xAA));
                        assert!(uv_plane[r * cs + w..r * cs + cs].iter().all(|&b| b == 0x55));
                    }
                }
            }
        }
    }
}
