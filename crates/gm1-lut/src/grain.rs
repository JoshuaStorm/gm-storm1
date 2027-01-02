//! `#![no_std]` Fuji-style & analog film grain simulation (`FastHashLuma`, `OrganicHalide`,
//! `BlueNoiseDither`, `HalideCoprime`, `ColorDyeCloud`).
//!
//! Uses true Central-Limit-Theorem Gaussian noise + isotropic separable `[1, 2, 1]` band-pass
//! filtering over four pairwise-coprime seamless luma tiles (`37×37`, `47×47`, `53×53`, `61×61`,
//! joint period `5,622,187 × 5,622,187` px) and dual coprime chroma dye tiles (`41/59` U,
//! `43/61` V). Four-tile luma averaging suppresses periodic aliasing while variance-calibrated
//! kernels avoid integer clipping and preserve Small < Medium < Large spatial grain scale.
//! Authentic density curves peak in midtones / Zone III–V and taper cleanly to zero in specular
//! highlights. Accelerated by 8-pixel ARMv7-A NEON YUYV kernels.

use crate::verified_kernels::{
    grain_hash_2d_i8 as hash_2d_i8, grain_pair_avg as pair_avg, grain_quad_avg as quad_avg,
};
/// Selectable film grain simulation algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainAlgorithm {
    #[default]
    Off = 0,
    /// Crisp Gaussian micro-grain (Small) or light isotropic grain (Large); Fuji Acros style.
    FastHashLuma = 1,
    /// Multi-scale band-pass silver-halide clumping; Fuji Classic Chrome / Tri-X style.
    OrganicHalide = 2,
    /// True 64×64 high-pass blue-noise grain (zero checkerboard); silky low-ISO micro-texture.
    BlueNoiseDither = 3,
    /// Zero-tiling dual-coprime (`64×64` + `53×53`, `3,392×3,392` period) silver-halide grain
    /// with asymmetric Zone III–V negative-film density curve; Fuji Superia / Tri-X accuracy.
    HalideCoprime = 4,
    /// True 3-layer color negative emulsion: coprime silver-halide luma + softer, weakly
    /// correlated chroma (`U`/`V`) dye clouds; Kodak Portra 400 / Fuji Pro 400H accuracy.
    ColorDyeCloud = 5,
    /// Crisp tabular T-grain: high-frequency micro-crystal structure with restrained midtone
    /// clumping; Fuji Acros / modern Kodak T-Max style.
    TabularTGrain = 6,
    /// Coarse print/scan grain: heavier clumped texture with nonlinear density bite;
    /// darkroom print and high-ISO scan character.
    PrintScanGrain = 7,
    /// Empirically calibrated Fujifilm X-Processor 5 (X-T30 III) grain replica derived from
    /// pixel-exact `(Grain - Off)` in-camera RAW conversion pairs: isotropic band-pass
    /// negative-ring micro-clumps (`Small`) and 2× organic clumps (`Large`), strictly achromatic.
    FujiXTrans = 8,
    /// Newson-style Stochastic Poisson Boolean micro-crystal grain: scatters discrete circular
    /// silver-halide crystal disks with Boolean overlap saturation onto coprime seamless tiles.
    PoissonBoolean = 9,
    /// Oriented anisotropic Gabor-wavelet grain: directional micro-filament / tabular crystal
    /// and vintage film-gate scanner texture breaking isotropic digital static.
    AnisoGabor = 10,
    /// Multi-layer color-negative Tri-Pack CMY emulsion: physically distinct dye-cloud scales
    /// per layer (coarsest yellow/blue top `U` layer, finer cyan/red bottom `V` layer, crisp `Y`).
    TripackCmy = 11,
}

impl GrainAlgorithm {
    pub const ALL: [Self; 12] = [
        Self::Off,
        Self::FastHashLuma,
        Self::OrganicHalide,
        Self::BlueNoiseDither,
        Self::HalideCoprime,
        Self::ColorDyeCloud,
        Self::TabularTGrain,
        Self::PrintScanGrain,
        Self::FujiXTrans,
        Self::PoissonBoolean,
        Self::AnisoGabor,
        Self::TripackCmy,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::FastHashLuma,
            2 => Self::OrganicHalide,
            3 => Self::BlueNoiseDither,
            4 => Self::HalideCoprime,
            5 => Self::ColorDyeCloud,
            6 => Self::TabularTGrain,
            7 => Self::PrintScanGrain,
            8 => Self::FujiXTrans,
            9 => Self::PoissonBoolean,
            10 => Self::AnisoGabor,
            11 => Self::TripackCmy,
            _ => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::FastHashLuma => "HASH",
            Self::OrganicHalide => "HALIDE",
            Self::BlueNoiseDither => "BLUE",
            Self::HalideCoprime => "HALIDE+",
            Self::ColorDyeCloud => "DYECLOUD",
            Self::TabularTGrain => "T-GRAIN",
            Self::PrintScanGrain => "PRINT",
            Self::FujiXTrans => "FUJI-X",
            Self::PoissonBoolean => "POISSON",
            Self::AnisoGabor => "GABOR",
            Self::TripackCmy => "TRIPACK",
        }
    }
}

/// Fuji-style grain strength (`Off`, `Trace`, `Fine`, `Weak`, `Strong`, `Extra`).
/// Preserves legacy serialized IDs (`0=Off, 1=Weak, 2=Strong, 3=Extra`) and adds
/// subtle `Trace = 4` and `Fine = 5` levels below `Weak`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainStrength {
    #[default]
    Off = 0,
    Weak = 1,
    Strong = 2,
    Extra = 3,
    Trace = 4,
    Fine = 5,
}

impl GrainStrength {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Weak,
        Self::Strong,
        Self::Extra,
        Self::Trace,
        Self::Fine,
    ];

    /// Strength levels ordered monotonically from lightest to heaviest.
    pub const ORDERED: [Self; 6] = [
        Self::Off,
        Self::Trace,
        Self::Fine,
        Self::Weak,
        Self::Strong,
        Self::Extra,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Weak,
            2 => Self::Strong,
            3 => Self::Extra,
            4 => Self::Trace,
            5 => Self::Fine,
            _ => Self::Off,
        }
    }

    pub fn amplitude(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Trace => 4,
            Self::Fine => 7,
            Self::Weak => 11,
            Self::Strong => 22,
            Self::Extra => 32,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Trace => "TRACE",
            Self::Fine => "FINE",
            Self::Weak => "WEAK",
            Self::Strong => "STRONG",
            Self::Extra => "EXTRA",
        }
    }
}

/// Fuji-style grain particle size (`Small`, `Large`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainSize {
    #[default]
    Small = 0,
    Large = 1,
    Medium = 2,
}

impl GrainSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Large,
            2 => Self::Medium,
            _ => Self::Small,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "SMALL",
            Self::Medium => "MEDIUM",
            Self::Large => "LARGE",
        }
    }
}

/// Chooses the grain seed from the Studio motion mode (`179`): `0` = animated Boil,
/// non-zero = locked Plate using the simulator's historical fixed seed.
pub fn motion_seed(settings: &[u8; 180], frame_seed: u32) -> u32 {
    if settings[179] != 0 {
        0x1337
    } else {
        frame_seed & 0xFF
    }
}

/// Grain configuration passed to YUYV/RGB888 processors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GrainConfig {
    pub algo: GrainAlgorithm,
    pub strength: GrainStrength,
    pub size: GrainSize,
    pub seed: u32,
}

/// Approximate Gaussian random variate (`σ ≈ 74`, centered at 0) by summing 4 independent
/// uniform integer hashes (Central Limit Theorem) — eliminates harsh salt-and-pepper outliers.
#[inline(always)]
fn gauss_2d_i16(x: u32, y: u32, seed: u32) -> i16 {
    let s0 = y.wrapping_mul(0x85EB_CA77).wrapping_add(seed);
    let s1 = y.wrapping_mul(0xC2B2_AE3D).wrapping_add(seed ^ 0x1B87_3593);
    let s2 = (y ^ 0x5A)
        .wrapping_mul(0x27D4_EB2D)
        .wrapping_add(seed ^ 0x9E37_79B1);
    let s3 = (y.wrapping_add(19))
        .wrapping_mul(0x1656_67B1)
        .wrapping_add(seed ^ 0x517C_C1B7);
    let sum = hash_2d_i8(x, s0)
        + hash_2d_i8(x.wrapping_add(37), s1)
        + hash_2d_i8(x.wrapping_add(73), s2)
        + hash_2d_i8(x.wrapping_add(113), s3);
    (sum >> 1) as i16
}

/// Reusable scratch buffers for tile generation (`g0`, `b1`, `b2`, separable blur `tmp`,
/// and output `i8` tile). Placed in `.bss` on bare-metal ARMv7-A to keep every C-ABI
/// call-chain stack strictly under the DMC-GM1 RTOS stack budget (< 8 KiB).
#[repr(C)]
struct GrainTileScratch {
    g0: [i16; 4096],
    b1: [i16; 4096],
    b2: [i16; 4096],
    tmp: [i16; 4096],
    out: [i8; 4096],
}
const _: () = assert!(core::mem::size_of::<GrainTileScratch>() == 36864);

impl GrainTileScratch {
    const fn zeroed() -> Self {
        Self {
            g0: [0; 4096],
            b1: [0; 4096],
            b2: [0; 4096],
            tmp: [0; 4096],
            out: [0; 4096],
        }
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
const TILE_PAD: usize = 16;
/// Four pairwise-coprime luma tile dimensions. Combining four independent smoothed
/// tiles shrinks the residual repeat correlation from `1.0` (single `64×64` tile) and
/// `0.5` (old dual-coprime average) to `0.25`, while the joint period is the product
/// `37 × 47 × 53 × 61 = 5,622,187` pixels in both axes — larger than any GM1 frame.
const LUMA_DIMS: [usize; 4] = [37, 47, 53, 61];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const LUMA_STRIDES: [usize; 4] = [
    LUMA_DIMS[0] + TILE_PAD,
    LUMA_DIMS[1] + TILE_PAD,
    LUMA_DIMS[2] + TILE_PAD,
    LUMA_DIMS[3] + TILE_PAD,
];
const LUMA_LENS: [usize; 4] = [
    LUMA_DIMS[0] * LUMA_DIMS[0],
    LUMA_DIMS[1] * LUMA_DIMS[1],
    LUMA_DIMS[2] * LUMA_DIMS[2],
    LUMA_DIMS[3] * LUMA_DIMS[3],
];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const LUMA_PADDED_LENS: [usize; 4] = [
    LUMA_DIMS[0] * LUMA_STRIDES[0],
    LUMA_DIMS[1] * LUMA_STRIDES[1],
    LUMA_DIMS[2] * LUMA_STRIDES[2],
    LUMA_DIMS[3] * LUMA_STRIDES[3],
];
const CHROMA_U_DIMS: [usize; 2] = [41, 59];
const CHROMA_U_LENS: [usize; 2] = [
    CHROMA_U_DIMS[0] * CHROMA_U_DIMS[0],
    CHROMA_U_DIMS[1] * CHROMA_U_DIMS[1],
];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CHROMA_U_STRIDES: [usize; 2] = [CHROMA_U_DIMS[0] + TILE_PAD, CHROMA_U_DIMS[1] + TILE_PAD];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CHROMA_U_PADDED_LENS: [usize; 2] = [
    CHROMA_U_DIMS[0] * CHROMA_U_STRIDES[0],
    CHROMA_U_DIMS[1] * CHROMA_U_STRIDES[1],
];
const CHROMA_V_DIMS: [usize; 2] = [43, 61];
const CHROMA_V_LENS: [usize; 2] = [
    CHROMA_V_DIMS[0] * CHROMA_V_DIMS[0],
    CHROMA_V_DIMS[1] * CHROMA_V_DIMS[1],
];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CHROMA_V_STRIDES: [usize; 2] = [CHROMA_V_DIMS[0] + TILE_PAD, CHROMA_V_DIMS[1] + TILE_PAD];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CHROMA_V_PADDED_LENS: [usize; 2] = [
    CHROMA_V_DIMS[0] * CHROMA_V_STRIDES[0],
    CHROMA_V_DIMS[1] * CHROMA_V_STRIDES[1],
];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const LUMA_OFFSETS: [usize; 4] = [
    0,
    LUMA_PADDED_LENS[0],
    LUMA_PADDED_LENS[0] + LUMA_PADDED_LENS[1],
    LUMA_PADDED_LENS[0] + LUMA_PADDED_LENS[1] + LUMA_PADDED_LENS[2],
];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const LUMA_END: usize =
    LUMA_PADDED_LENS[0] + LUMA_PADDED_LENS[1] + LUMA_PADDED_LENS[2] + LUMA_PADDED_LENS[3];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CHROMA_U_OFFSETS: [usize; 2] = [LUMA_END, LUMA_END + CHROMA_U_PADDED_LENS[0]];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CHROMA_V_OFFSETS: [usize; 2] = [
    LUMA_END + CHROMA_U_PADDED_LENS[0] + CHROMA_U_PADDED_LENS[1],
    LUMA_END + CHROMA_U_PADDED_LENS[0] + CHROMA_U_PADDED_LENS[1] + CHROMA_V_PADDED_LENS[0],
];
#[cfg(all(target_arch = "arm", target_os = "none"))]
const TILE_DATA_LEN: usize = LUMA_END
    + CHROMA_U_PADDED_LENS[0]
    + CHROMA_U_PADDED_LENS[1]
    + CHROMA_V_PADDED_LENS[0]
    + CHROMA_V_PADDED_LENS[1];
const MAX_TILE_SIDE: usize = 64;
const MAX_TILE_LEN: usize = MAX_TILE_SIDE * MAX_TILE_SIDE;

/// Single separable periodic `[1, 2, 1] / 4` isotropic 3×3 Gaussian blur pass over an `N×N` tile.
fn blur_tile_pass(
    n: usize,
    src: &[i16; MAX_TILE_LEN],
    tmp: &mut [i16; MAX_TILE_LEN],
    dst: &mut [i16; MAX_TILE_LEN],
) {
    if n > 1 {
        for y in 0..n {
            let r = y * n;
            let mut l = src[r + n - 1] as i32;
            let mut c = src[r] as i32;
            let mut ri = src[r + 1] as i32;
            tmp[r] = ((l + (c << 1) + ri + 2) >> 2) as i16;
            for x in 1..n - 1 {
                l = c;
                c = ri;
                ri = src[r + x + 1] as i32;
                tmp[r + x] = ((l + (c << 1) + ri + 2) >> 2) as i16;
            }
            l = c;
            c = ri;
            ri = src[r] as i32;
            tmp[r + n - 1] = ((l + (c << 1) + ri + 2) >> 2) as i16;
        }
        for y in 0..n {
            let ru = if y == 0 { n - 1 } else { y - 1 };
            let rc = y;
            let rd = if y + 1 == n { 0 } else { y + 1 };
            let up = ru * n;
            let cp = rc * n;
            let dp = rd * n;
            for x in 0..n {
                let u = tmp[up + x] as i32;
                let c = tmp[cp + x] as i32;
                let d = tmp[dp + x] as i32;
                dst[cp + x] = ((u + (c << 1) + d + 2) >> 2) as i16;
            }
        }
    } else {
        tmp[..n].copy_from_slice(&src[..n]);
        dst[..n].copy_from_slice(&src[..n]);
    }
}

/// Builds a seamless `N×N` film grain tile into `sc.out[..N*N]`.
///
/// All sizes are variance-calibrated to avoid integer clipping (which previously created
/// harsh salt-and-pepper aliasing at Extra strength) and to make spatial correlation increase
/// cleanly from Small -> Medium -> Large.
fn build_grain_tile_into(
    n: usize,
    algo: GrainAlgorithm,
    size: GrainSize,
    seed: u32,
    sc: &mut GrainTileScratch,
) {
    let n2 = n * n;
    let s = seed.wrapping_mul(0xC2B2_AE3D);
    for y in 0..n as u32 {
        let r = (y as usize) * n;
        for x in 0..n as u32 {
            sc.g0[r + x as usize] = gauss_2d_i16(x, y, s);
        }
    }

    match (algo, size) {
        (GrainAlgorithm::Off, _) => {
            sc.out[..n2].fill(0);
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Small) => {
            for i in 0..n2 {
                sc.out[i] = ((sc.g0[i] as i32 * 3) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Medium) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..n2 {
                let v = (sc.g0[i] as i32 * 5 + sc.b1[i] as i32 * 3) >> 3;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Large) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..n2 {
                sc.out[i] = ((sc.b1[i] as i32 * 3) >> 1).clamp(-127, 127) as i8;
            }
        }
        (
            GrainAlgorithm::OrganicHalide
            | GrainAlgorithm::HalideCoprime
            | GrainAlgorithm::ColorDyeCloud,
            GrainSize::Small,
        ) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..n2 {
                let v = (sc.g0[i] as i32 * 5 + sc.b1[i] as i32) >> 3;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (
            GrainAlgorithm::OrganicHalide
            | GrainAlgorithm::HalideCoprime
            | GrainAlgorithm::ColorDyeCloud,
            GrainSize::Medium,
        ) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let v = (sc.b1[i] as i32 * 5 + sc.b2[i] as i32 * 3) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (
            GrainAlgorithm::OrganicHalide
            | GrainAlgorithm::HalideCoprime
            | GrainAlgorithm::ColorDyeCloud,
            GrainSize::Large,
        ) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let v = (sc.b2[i] as i32 * 7 + sc.b1[i] as i32 * 2) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Small) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..n2 {
                let hp = (sc.g0[i] as i32 - sc.b1[i] as i32) * 7;
                sc.out[i] = (hp >> 3).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Medium) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let hp = sc.g0[i] as i32 - sc.b1[i] as i32;
                let dog = sc.b1[i] as i32 - sc.b2[i] as i32;
                sc.out[i] = ((hp * 3 + dog * 3) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Large) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let dog = (sc.b1[i] as i32 - sc.b2[i] as i32) * 7;
                sc.out[i] = (dog >> 1).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TabularTGrain, GrainSize::Small) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..n2 {
                let v = (sc.g0[i] as i32 * 7 - sc.b1[i] as i32 * 3) >> 3;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TabularTGrain, GrainSize::Medium) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..n2 {
                let v = (sc.g0[i] as i32 * 3 + sc.b1[i] as i32 * 5) >> 3;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TabularTGrain, GrainSize::Large) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let band = sc.b1[i] as i32 - sc.b2[i] as i32;
                let v = (sc.b1[i] as i32 + band * 3) >> 1;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::PrintScanGrain, GrainSize::Small) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let clump = sc.b2[i] as i32;
                let bite = if clump > 10 {
                    10
                } else if clump < -10 {
                    -10
                } else {
                    0
                };
                let v = clump * 3 - sc.b1[i] as i32 + bite;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::PrintScanGrain, GrainSize::Medium) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let v = (sc.b2[i] as i32 * 2 + sc.b1[i] as i32) >> 1;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::PrintScanGrain, GrainSize::Large) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            blur_tile_pass(n, &sc.b2, &mut sc.tmp, &mut sc.g0);
            for i in 0..n2 {
                let coarse = sc.g0[i] as i32;
                let mid = sc.b2[i] as i32;
                let v = mid * 2 + coarse;
                let s = if v > 24 {
                    12
                } else if v < -24 {
                    -12
                } else {
                    0
                };
                let out = ((v * 3) >> 2) + (s >> 1);
                sc.out[i] = out.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FujiXTrans, GrainSize::Small) => {
            // Calibrated to Fujifilm X-T30 III Weak/Strong + Small differential pairs:
            // band-pass negative-ring micro-clump (R1 ≈ +0.21, R2 ≈ -0.10, PSD ≈ 0.42/0.39/0.19).
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let v = (sc.g0[i] as i32 * 2 + sc.b1[i] as i32 * 8 - sc.b2[i] as i32 * 7) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FujiXTrans, GrainSize::Medium) => {
            // Calibrated midpoint between Fuji Small and Fuji Large (R1 ≈ +0.48).
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            blur_tile_pass(n, &sc.b2, &mut sc.tmp, &mut sc.g0);
            for i in 0..n2 {
                let v = (sc.b1[i] as i32 * 3 + sc.b2[i] as i32 * 5 - sc.g0[i] as i32 * 4) >> 1;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FujiXTrans, GrainSize::Large) => {
            // Calibrated to Fujifilm X-T30 III Weak/Strong + Large differential pairs:
            // 2× band-pass clump (R1 ≈ +0.73, R2 ≈ +0.26, R4 ≈ -0.06, PSD ≈ 0.81/0.18/0.01).
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            blur_tile_pass(n, &sc.b2, &mut sc.tmp, &mut sc.g0);
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.g0);
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.g0);
            for i in 0..n2 {
                // 7/8 gain matches Fuji Strong+Large exact 9.1 RMS while Strong+Small stays at 18.3.
                let v = (sc.b2[i] as i32 * 14 - sc.g0[i] as i32 * 7) >> 3;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::PoissonBoolean, size) => {
            // Newson-style Stochastic Poisson Boolean micro-crystal model:
            // scatter discrete circular silver-halide crystal disks on the N×N torus with
            // Boolean overlap saturation, then zero-mean normalize into [-127, 127].
            sc.b1[..n2].fill(0);
            let (count, max_r, gain) = match size {
                GrainSize::Small => (n2 / 4, 1i32, 34i32),
                GrainSize::Medium => (n2 / 7, 2i32, 36i32),
                GrainSize::Large => (n2 / 12, 3i32, 38i32),
            };
            let mut rng = s ^ 0x9E37_79B9;
            for _ in 0..count {
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let cx = ((rng >> 16) as usize % n) as i32;
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let cy = ((rng >> 16) as usize % n) as i32;
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                // Log-normal-like discrete crystal radius distribution weighted toward smaller disks.
                let r = if max_r == 1 {
                    if (rng >> 24) < 160 {
                        0
                    } else {
                        1
                    }
                } else {
                    let pick = (rng >> 24) & 7;
                    if pick < 3 {
                        1
                    } else if pick < 6 {
                        (max_r - 1).max(1)
                    } else {
                        max_r
                    }
                };
                let r2 = r * r + r;
                for dy in -r..=r {
                    let wy = (cy + dy).rem_euclid(n as i32) as usize;
                    let row = wy * n;
                    for dx in -r..=r {
                        let d2 = dx * dx + dy * dy;
                        if d2 <= r2 {
                            let wx = (cx + dx).rem_euclid(n as i32) as usize;
                            // Soft circular core vs edge weight for crisp crystal boundaries.
                            let w: i16 = if d2 <= (r * r) { 2 } else { 1 };
                            sc.b1[row + wx] = (sc.b1[row + wx] + w).min(8);
                        }
                    }
                }
            }
            let mut sum = 0i32;
            for &v in sc.b1.iter().take(n2) {
                sum += v as i32;
            }
            let mean = sum / n2 as i32;
            for i in 0..n2 {
                let v = (sc.b1[i] as i32 - mean) * gain;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::AnisoGabor, size) => {
            // Oriented anisotropic Gabor-wavelet / directional tabular-crystal & film-gate
            // micro-texture: wide horizontal carrier smoothing + vertical band-pass modulation.
            for y in 0..n {
                let r = y * n;
                for x in 0..n {
                    let xm2 = if x >= 2 { x - 2 } else { x + n - 2 };
                    let xm1 = if x == 0 { n - 1 } else { x - 1 };
                    let xp1 = if x + 1 == n { 0 } else { x + 1 };
                    let xp2 = if x + 2 >= n { x + 2 - n } else { x + 2 };
                    let h_val = match size {
                        GrainSize::Small => {
                            (sc.g0[r + xm1] as i32
                                + (sc.g0[r + x] as i32) * 2
                                + sc.g0[r + xp1] as i32)
                                >> 2
                        }
                        GrainSize::Medium => {
                            (sc.g0[r + xm2] as i32
                                + (sc.g0[r + xm1] as i32) * 2
                                + (sc.g0[r + x] as i32) * 3
                                + (sc.g0[r + xp1] as i32) * 2
                                + sc.g0[r + xp2] as i32)
                                / 9
                        }
                        GrainSize::Large => {
                            // Band-limited 5-tap horizontal Gabor carrier (prevents DC streaking).
                            ((sc.g0[r + xm1] as i32) * 3
                                + (sc.g0[r + x] as i32) * 4
                                + (sc.g0[r + xp1] as i32) * 3
                                - sc.g0[r + xm2] as i32
                                - sc.g0[r + xp2] as i32)
                                >> 3
                        }
                    };
                    sc.tmp[r + x] = h_val as i16;
                }
            }
            for y in 0..n {
                let ym1 = if y == 0 { n - 1 } else { y - 1 };
                let yp1 = if y + 1 == n { 0 } else { y + 1 };
                let rc = y * n;
                let ru = ym1 * n;
                let rd = yp1 * n;
                for x in 0..n {
                    let c = sc.tmp[rc + x] as i32;
                    let u = sc.tmp[ru + x] as i32;
                    let d = sc.tmp[rd + x] as i32;
                    let v = match size {
                        // Crisp vertical Gabor side-lobes accentuate horizontal micro-filaments.
                        GrainSize::Small => (c * 5 - u - d) >> 2,
                        GrainSize::Medium => (c * 6 - u - d) >> 2,
                        GrainSize::Large => (c * 4 + u + d) >> 2,
                    };
                    sc.out[rc + x] = v.clamp(-127, 127) as i8;
                }
            }
        }
        (GrainAlgorithm::TripackCmy, GrainSize::Small) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..n2 {
                let v = (sc.g0[i] as i32 * 5 + sc.b1[i] as i32 * 2) >> 3;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TripackCmy, GrainSize::Medium) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let v = (sc.b1[i] as i32 * 5 + sc.b2[i] as i32 * 3) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TripackCmy, GrainSize::Large) => {
            blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..n2 {
                let v = (sc.b2[i] as i32 * 7 + sc.b1[i] as i32 * 2) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
    }
}

/// Builds a chroma dye-cloud tile into `sc.out[..N*N]` with configurable blur `passes` (`1..=3`),
/// enabling multi-layer Tri-Pack emulsions (coarser yellow/blue `U` top layer vs finer cyan/red `V`).
fn build_dye_chroma_into(
    n: usize,
    size: GrainSize,
    passes: u8,
    seed: u32,
    sc: &mut GrainTileScratch,
) {
    let n2 = n * n;
    let s = seed.wrapping_mul(0x27D4_EB2D) ^ 0x3C6E_F372;
    for y in 0..n as u32 {
        let r = (y as usize) * n;
        for x in 0..n as u32 {
            sc.g0[r + x as usize] = gauss_2d_i16(x, y, s);
        }
    }
    blur_tile_pass(n, &sc.g0, &mut sc.tmp, &mut sc.b1);
    let src = if passes <= 1 {
        &sc.b1
    } else if passes == 2 {
        blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
        &sc.b2
    } else {
        blur_tile_pass(n, &sc.b1, &mut sc.tmp, &mut sc.b2);
        blur_tile_pass(n, &sc.b2, &mut sc.tmp, &mut sc.b1);
        &sc.b1
    };
    let gain_num = if passes >= 3 {
        3
    } else if passes == 1 {
        1
    } else {
        2
    };
    for i in 0..n2 {
        let base = src[i] as i32 * gain_num;
        let v = match size {
            GrainSize::Large => (base * 5) >> 2,
            GrainSize::Medium => (base * 9) >> 3,
            GrainSize::Small => base,
        };
        sc.out[i] = v.clamp(-127, 127) as i8;
    }
}

const LUMA_SALTS: [u32; 4] = [0x0000_0000, 0x1B87_3593, 0x9E37_79B1, 0x517C_C1B7];
const CHROMA_U_SALTS: [u32; 2] = [0x3C6E_F372, 0x85EB_CA77];
const CHROMA_V_SALTS: [u32; 2] = [0xA5A5_5A5A, 0xC2B2_AE3D];

/// Owned host-side tile set (used by the simulator/RGB path and unit tests).
struct HostGrainTiles {
    luma: [[i8; MAX_TILE_LEN]; 4],
    chroma_u: [[i8; MAX_TILE_LEN]; 2],
    chroma_v: [[i8; MAX_TILE_LEN]; 2],
}

#[inline]
fn uses_chroma_tiles(algo: GrainAlgorithm) -> bool {
    matches!(
        algo,
        GrainAlgorithm::ColorDyeCloud | GrainAlgorithm::TripackCmy
    )
}

#[inline]
fn chroma_blur_passes(algo: GrainAlgorithm) -> (u8, u8) {
    match algo {
        // Real tri-pack color negative: coarsest yellow/blue top layer (U=3 passes),
        // finer cyan/red bottom layer (V=1 pass).
        GrainAlgorithm::TripackCmy => (3, 1),
        _ => (2, 2),
    }
}

fn build_host_tiles(algo: GrainAlgorithm, size: GrainSize, seed: u32) -> HostGrainTiles {
    let mut out = HostGrainTiles {
        luma: [[0; MAX_TILE_LEN]; 4],
        chroma_u: [[0; MAX_TILE_LEN]; 2],
        chroma_v: [[0; MAX_TILE_LEN]; 2],
    };
    let mut sc = GrainTileScratch::zeroed();
    fill_host_tiles_into(&mut out, &mut sc, algo, size, seed);
    out
}

fn fill_host_tiles_into(
    out: &mut HostGrainTiles,
    sc: &mut GrainTileScratch,
    algo: GrainAlgorithm,
    size: GrainSize,
    seed: u32,
) {
    build_grain_tile_into(37, algo, size, seed ^ LUMA_SALTS[0], sc);
    out.luma[0][..LUMA_LENS[0]].copy_from_slice(&sc.out[..LUMA_LENS[0]]);
    build_grain_tile_into(47, algo, size, seed ^ LUMA_SALTS[1], sc);
    out.luma[1][..LUMA_LENS[1]].copy_from_slice(&sc.out[..LUMA_LENS[1]]);
    build_grain_tile_into(53, algo, size, seed ^ LUMA_SALTS[2], sc);
    out.luma[2][..LUMA_LENS[2]].copy_from_slice(&sc.out[..LUMA_LENS[2]]);
    build_grain_tile_into(61, algo, size, seed ^ LUMA_SALTS[3], sc);
    out.luma[3][..LUMA_LENS[3]].copy_from_slice(&sc.out[..LUMA_LENS[3]]);
    if uses_chroma_tiles(algo) {
        let (u_passes, v_passes) = chroma_blur_passes(algo);
        build_dye_chroma_into(41, size, u_passes, seed ^ CHROMA_U_SALTS[0], sc);
        out.chroma_u[0][..CHROMA_U_LENS[0]].copy_from_slice(&sc.out[..CHROMA_U_LENS[0]]);
        build_dye_chroma_into(59, size, u_passes, seed ^ CHROMA_U_SALTS[1], sc);
        out.chroma_u[1][..CHROMA_U_LENS[1]].copy_from_slice(&sc.out[..CHROMA_U_LENS[1]]);
        build_dye_chroma_into(43, size, v_passes, seed ^ CHROMA_V_SALTS[0], sc);
        out.chroma_v[0][..CHROMA_V_LENS[0]].copy_from_slice(&sc.out[..CHROMA_V_LENS[0]]);
        build_dye_chroma_into(61, size, v_passes, seed ^ CHROMA_V_SALTS[1], sc);
        out.chroma_v[1][..CHROMA_V_LENS[1]].copy_from_slice(&sc.out[..CHROMA_V_LENS[1]]);
    }
}

/// The curve used by `HalideCoprime`, `ColorDyeCloud`, `PoissonBoolean`, and `TripackCmy`
/// is the asymmetric negative-film response; the remaining algorithms retain the symmetric bell.
#[inline]
fn uses_asymmetric_curve(algo: GrainAlgorithm) -> bool {
    matches!(
        algo,
        GrainAlgorithm::HalideCoprime
            | GrainAlgorithm::ColorDyeCloud
            | GrainAlgorithm::PoissonBoolean
            | GrainAlgorithm::TripackCmy
    )
}

/// Amplitude compensation for four-tile averaging (std is half of one tile).
#[inline]
fn quad_amplitude(algo: GrainAlgorithm, amp: i32) -> i32 {
    if algo == GrainAlgorithm::FujiXTrans {
        // Calibrated directly to Fujifilm X-T30 III Weak/Strong RMS (8.7 / 17.7 Small, 4.5 / 8.8 Large),
        // staying strictly <= 124 so ARMv7-A paths never overflow signed `i8`.
        ((amp * 15) >> 2).min(124)
    } else if uses_asymmetric_curve(algo) {
        (amp * 31) >> 4
    } else {
        amp * 2
    }
}

/// Builds a 256-entry Fujifilm X-Processor 5 flat-plateau grain density LUT:
/// preserves full shadow/midtone grain through Zone I–VI, tapers gently across highlights,
/// and rolls off cleanly to `0` at pure black (`0`) and specular white (`>= 253`).
#[inline]
fn build_fuji_plateau_lut(amp: i32) -> [u16; 256] {
    // At amplitude 16 the verified scale returns the unscaled 8-bit weight.
    const WEIGHTS: [u8; 256] = {
        let mut values = [0; 256];
        let mut i = 0;
        while i < 256 {
            values[i] = crate::verified_kernels::grain_fuji_plateau_scale(i as u8, 16) as u8;
            i += 1;
        }
        values
    };
    let amp = amp.clamp(0, u16::MAX as i32) as u32;
    let mut lut = [0u16; 256];
    for (slot, &weight) in lut.iter_mut().zip(WEIGHTS.iter()) {
        *slot = ((amp * u32::from(weight)) >> 4) as u16;
    }
    lut
}

/// Builds a 256-entry authentic film-density response LUT:
/// `bell(y) = (y * (255 - y)) >> 6` peaks at midtones (`254` at `Y=128`) and tapers cleanly
/// to `0` in pure shadows (`Y=0`) and specular highlights (`Y=255`) so skies/sunstars stay clean.
#[inline]
fn build_luma_scale_lut(amp: i32) -> [u16; 256] {
    let mut lut = [0u16; 256];
    let amp_u16 = amp.clamp(0, u16::MAX as i32) as u16;
    for (y, slot) in lut.iter_mut().enumerate() {
        *slot = crate::verified_kernels::grain_luma_bell_scale(y as u8, amp_u16);
    }
    lut
}

/// Builds a 256-entry asymmetric negative-film density LUT peaking in Zone III–V (`Y ≈ 60–120`)
/// and rolling off smoothly to `0` in deep shadows (`Y=0`) and specular highlights (`Y=255`).
/// Matches the ARMv7-A NEON `asym(y) = (bell(y) * (64 + ((255 - y) >> 1))) >> 7` curve exactly.
#[inline]
fn build_asymmetric_film_lut(amp: i32) -> [u16; 256] {
    let mut lut = [0u16; 256];
    let amp_u16 = amp.clamp(0, u16::MAX as i32) as u16;
    for (y, slot) in lut.iter_mut().enumerate() {
        *slot = crate::verified_kernels::grain_asym_film_scale(y as u8, amp_u16);
    }
    lut
}

#[cfg(not(all(target_arch = "arm", target_os = "none")))]
#[inline(always)]
fn add_delta_u8(val: u8, g: i32, scale_lut: &[u16; 256]) -> u8 {
    // SAFETY: `val` is `u8` (0..=255), always in bounds of `scale_lut: [u16; 256]`.
    let scale = unsafe { *scale_lut.get_unchecked(val as usize) } as i32;
    (val as i32 + ((g * scale) >> 11)).clamp(0, 255) as u8
}

#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
const fn phase_table<const N: usize, const STEP: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    let mut i = 0usize;
    while i < N {
        out[i] = ((i + STEP) % N) as u8;
        i += 1;
    }
    out
}

#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE16_37: [u8; 37] = phase_table::<37, 16>();
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE16_47: [u8; 47] = phase_table::<47, 16>();
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE16_53: [u8; 53] = phase_table::<53, 16>();
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE16_61: [u8; 61] = phase_table::<61, 16>();
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE8_41: [u8; 41] = phase_table::<41, 8>();
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE8_59: [u8; 59] = phase_table::<59, 8>();
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE8_43: [u8; 43] = phase_table::<43, 8>();
#[cfg(any(all(target_arch = "arm", target_os = "none"), test))]
static PHASE8_61: [u8; 61] = phase_table::<61, 8>();

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
fn advance_phase16(a: &mut usize, b: &mut usize, c: &mut usize, d: &mut usize) {
    // SAFETY: each coordinate is always in `0..DIM` after wrapping.
    *a = unsafe { *PHASE16_37.get_unchecked(*a) } as usize;
    *b = unsafe { *PHASE16_47.get_unchecked(*b) } as usize;
    *c = unsafe { *PHASE16_53.get_unchecked(*c) } as usize;
    *d = unsafe { *PHASE16_61.get_unchecked(*d) } as usize;
}

/// Advances a tile coordinate by `step`, wrapping once (dimensions are all > step).
#[inline(always)]
fn step_tx(tx: &mut usize, step: usize, dim: usize) {
    *tx += step;
    if *tx >= dim {
        *tx -= dim;
    }
}

#[inline(always)]
fn advance4(a: &mut usize, b: &mut usize, c: &mut usize, d: &mut usize, step: usize) {
    step_tx(a, step, LUMA_DIMS[0]);
    step_tx(b, step, LUMA_DIMS[1]);
    step_tx(c, step, LUMA_DIMS[2]);
    step_tx(d, step, LUMA_DIMS[3]);
}

/// ARMv7-A NEON 8-pixel (16-byte YUYV) four-coprime luma kernel with symmetric bell response.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 16 writable bytes.
/// - Each noise pointer must point to at least 8 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_8px_quad_bell_neon(
    yuyv_ptr: *mut u8,
    n0: *const i8,
    n1: *const i8,
    n2: *const i8,
    n3: *const i8,
    amp: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1}}, [{yuyv}]",
        "vld1.8 {{d2}}, [{n0}]",
        "vld1.8 {{d3}}, [{n1}]",
        "vld1.8 {{d4}}, [{n2}]",
        "vld1.8 {{d5}}, [{n3}]",
        "vhadd.s8 d2, d2, d3",
        "vhadd.s8 d4, d4, d5",
        "vhadd.s8 d2, d2, d4",
        "vdup.8 d6, {amp}",
        "vmvn d3, d0",
        "vmull.u8 q2, d0, d3",
        "vshr.u16 q2, q2, #6",
        "vshl.i16 q2, q2, #7",
        "vmull.s8 q1, d2, d6",
        "vqdmulh.s16 q1, q1, q2",
        "vshr.s16 q1, q1, #7",
        "vmovl.u8 q2, d0",
        "vadd.i16 q2, q2, q1",
        "vqmovun.s16 d0, q2",
        "vst2.8 {{d0, d1}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        n0 = in(reg) n0,
        n1 = in(reg) n1,
        n2 = in(reg) n2,
        n3 = in(reg) n3,
        amp = in(reg) amp,
        options(nostack),
    );
}

/// ARMv7-A NEON 16-pixel (32-byte YUYV) four-coprime luma kernel with symmetric bell response.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 32 writable bytes.
/// - Each noise pointer must point to at least 16 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_16px_quad_bell_neon(
    yuyv_ptr: *mut u8,
    n0: *const i8,
    n1: *const i8,
    n2: *const i8,
    n3: *const i8,
    amp: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        "vld1.8 {{q8}}, [{n0}]",
        "vld1.8 {{q9}}, [{n1}]",
        "vld1.8 {{q12}}, [{n2}]",
        "vld1.8 {{q13}}, [{n3}]",
        "vhadd.s8 q8, q8, q9",
        "vhadd.s8 q12, q12, q13",
        "vhadd.s8 q8, q8, q12",
        "vdup.8 d24, {amp}",
        "vmvn q9, q0",
        // Lower 8 pixels (d0)
        "vmull.u8 q2, d0, d18",
        "vshr.u16 q2, q2, #6",
        "vshl.i16 q2, q2, #7",
        "vmull.s8 q3, d16, d24",
        "vqdmulh.s16 q3, q3, q2",
        "vshr.s16 q3, q3, #7",
        "vmovl.u8 q2, d0",
        "vadd.i16 q2, q2, q3",
        "vqmovun.s16 d0, q2",
        // Upper 8 pixels (d1)
        "vmull.u8 q2, d1, d19",
        "vshr.u16 q2, q2, #6",
        "vshl.i16 q2, q2, #7",
        "vmull.s8 q3, d17, d24",
        "vqdmulh.s16 q3, q3, q2",
        "vshr.s16 q3, q3, #7",
        "vmovl.u8 q2, d1",
        "vadd.i16 q2, q2, q3",
        "vqmovun.s16 d1, q2",
        "vst2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        n0 = in(reg) n0,
        n1 = in(reg) n1,
        n2 = in(reg) n2,
        n3 = in(reg) n3,
        amp = in(reg) amp,
        options(nostack),
    );
}

/// ARMv7-A NEON 8-pixel (16-byte YUYV) four-coprime kernel with asymmetric Zone III–V response.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 16 writable bytes.
/// - Each noise pointer must point to at least 8 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_8px_quad_asym_neon(
    yuyv_ptr: *mut u8,
    n0: *const i8,
    n1: *const i8,
    n2: *const i8,
    n3: *const i8,
    amp: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1}}, [{yuyv}]",
        "vld1.8 {{d2}}, [{n0}]",
        "vld1.8 {{d3}}, [{n1}]",
        "vld1.8 {{d4}}, [{n2}]",
        "vld1.8 {{d5}}, [{n3}]",
        "vhadd.s8 d2, d2, d3",
        "vhadd.s8 d4, d4, d5",
        "vhadd.s8 d2, d2, d4",
        "vdup.8 d6, {amp}",
        "vmull.s8 q1, d2, d6",
        "vmvn d3, d0",
        "vmull.u8 q2, d0, d3",
        "vshr.u16 q2, q2, #6",
        "vshr.u8 d3, d3, #1",
        "vmov.u8 d6, #64",
        "vadd.u8 d3, d3, d6",
        "vmovl.u8 q3, d3",
        "vmul.u16 q2, q2, q3",
        "vshr.u16 q2, q2, #7",
        "vshl.i16 q2, q2, #6",
        "vqdmulh.s16 q1, q1, q2",
        "vshr.s16 q1, q1, #6",
        "vmovl.u8 q2, d0",
        "vadd.i16 q2, q2, q1",
        "vqmovun.s16 d0, q2",
        "vst2.8 {{d0, d1}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        n0 = in(reg) n0,
        n1 = in(reg) n1,
        n2 = in(reg) n2,
        n3 = in(reg) n3,
        amp = in(reg) amp,
        options(nostack),
    );
}

/// ARMv7-A NEON 16-pixel (32-byte YUYV) four-coprime kernel with asymmetric Zone III–V response.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 32 writable bytes.
/// - Each noise pointer must point to at least 16 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_16px_quad_asym_neon(
    yuyv_ptr: *mut u8,
    n0: *const i8,
    n1: *const i8,
    n2: *const i8,
    n3: *const i8,
    amp: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        "vld1.8 {{q8}}, [{n0}]",
        "vld1.8 {{q9}}, [{n1}]",
        "vld1.8 {{q12}}, [{n2}]",
        "vld1.8 {{q13}}, [{n3}]",
        "vhadd.s8 q8, q8, q9",
        "vhadd.s8 q12, q12, q13",
        "vhadd.s8 q8, q8, q12",
        "vdup.8 d24, {amp}",
        "vmvn q9, q0",
        "vshr.u8 q10, q9, #1",
        "vmov.u8 q11, #64",
        "vadd.u8 q10, q10, q11",
        // Lower 8 pixels
        "vmull.s8 q2, d16, d24",
        "vmull.u8 q3, d0, d18",
        "vshr.u16 q3, q3, #6",
        "vmovl.u8 q11, d20",
        "vmul.u16 q3, q3, q11",
        "vshr.u16 q3, q3, #7",
        "vshl.i16 q3, q3, #6",
        "vqdmulh.s16 q2, q2, q3",
        "vshr.s16 q2, q2, #6",
        "vmovl.u8 q3, d0",
        "vadd.i16 q3, q3, q2",
        "vqmovun.s16 d0, q3",
        // Upper 8 pixels
        "vmull.s8 q2, d17, d24",
        "vmull.u8 q3, d1, d19",
        "vshr.u16 q3, q3, #6",
        "vmovl.u8 q11, d21",
        "vmul.u16 q3, q3, q11",
        "vshr.u16 q3, q3, #7",
        "vshl.i16 q3, q3, #6",
        "vqdmulh.s16 q2, q2, q3",
        "vshr.s16 q2, q2, #6",
        "vmovl.u8 q3, d1",
        "vadd.i16 q3, q3, q2",
        "vqmovun.s16 d1, q3",
        "vst2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        n0 = in(reg) n0,
        n1 = in(reg) n1,
        n2 = in(reg) n2,
        n3 = in(reg) n3,
        amp = in(reg) amp,
        options(nostack),
    );
}

/// ARMv7-A NEON 8-pixel (16-byte YUYV) four-coprime `ColorDyeCloud` kernel: averaged luma
/// grain plus independent U/V chroma dye-cloud layers.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 16 writable bytes.
/// - `n0..n3` must each point to at least 8 readable `i8` bytes.
/// - `u0`/`u1`/`v0`/`v1` must each point to at least 4 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
unsafe fn apply_grain_yuyv_8px_quad_dye_neon(
    yuyv_ptr: *mut u8,
    n0: *const i8,
    n1: *const i8,
    n2: *const i8,
    n3: *const i8,
    u0: *const i8,
    u1: *const i8,
    v0: *const i8,
    v1: *const i8,
    amp_luma: i32,
    amp_chroma: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1}}, [{yuyv}]",
        "vld1.8 {{d2}}, [{n0}]",
        "vld1.8 {{d3}}, [{n1}]",
        "vld1.8 {{d4}}, [{n2}]",
        "vld1.8 {{d5}}, [{n3}]",
        "vhadd.s8 d2, d2, d3",
        "vhadd.s8 d4, d4, d5",
        "vhadd.s8 d2, d2, d4",
        "vdup.8 d6, {amp_l}",
        "vmull.s8 q1, d2, d6",
        "vmvn d3, d0",
        "vmull.u8 q2, d0, d3",
        "vshr.u16 q2, q2, #6",
        "vshr.u8 d3, d3, #1",
        "vmov.u8 d6, #64",
        "vadd.u8 d3, d3, d6",
        "vmovl.u8 q3, d3",
        "vmul.u16 q2, q2, q3",
        "vshr.u16 q2, q2, #7",
        "vshl.i16 q2, q2, #6",
        "vmov q8, q2",
        "vqdmulh.s16 q1, q1, q2",
        "vshr.s16 q1, q1, #6",
        "vmovl.u8 q2, d0",
        "vadd.i16 q2, q2, q1",
        "vqmovun.s16 d0, q2",
        "vld1.32 {{d2[0]}}, [{u0}]",
        "vld1.32 {{d3[0]}}, [{u1}]",
        "vhadd.s8 d2, d2, d3",
        "vld1.32 {{d3[0]}}, [{v0}]",
        "vld1.32 {{d4[0]}}, [{v1}]",
        "vhadd.s8 d3, d3, d4",
        "vzip.8 d2, d3",
        "vdup.8 d6, {amp_c}",
        "vmull.s8 q1, d2, d6",
        "vqdmulh.s16 q1, q1, q8",
        "vshr.s16 q1, q1, #6",
        "vmovl.u8 q2, d1",
        "vadd.i16 q2, q2, q1",
        "vqmovun.s16 d1, q2",
        "vst2.8 {{d0, d1}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        n0 = in(reg) n0,
        n1 = in(reg) n1,
        n2 = in(reg) n2,
        n3 = in(reg) n3,
        u0 = in(reg) u0,
        u1 = in(reg) u1,
        v0 = in(reg) v0,
        v1 = in(reg) v1,
        amp_l = in(reg) amp_luma,
        amp_c = in(reg) amp_chroma,
        options(nostack),
    );
}

/// ARMv7-A NEON 16-pixel (32-byte YUYV) four-coprime `ColorDyeCloud` kernel.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 32 writable bytes.
/// - `n0..n3` must each point to at least 16 readable `i8` bytes.
/// - `u0`/`u1`/`v0`/`v1` must each point to at least 8 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
unsafe fn apply_grain_yuyv_16px_quad_dye_neon(
    yuyv_ptr: *mut u8,
    n0: *const i8,
    n1: *const i8,
    n2: *const i8,
    n3: *const i8,
    u0: *const i8,
    u1: *const i8,
    v0: *const i8,
    v1: *const i8,
    amp_luma: i32,
    amp_chroma: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        "vld1.8 {{q8}}, [{n0}]",
        "vld1.8 {{q9}}, [{n1}]",
        "vld1.8 {{q12}}, [{n2}]",
        "vld1.8 {{q13}}, [{n3}]",
        "vhadd.s8 q8, q8, q9",
        "vhadd.s8 q12, q12, q13",
        "vhadd.s8 q8, q8, q12",
        "vld1.8 {{d26}}, [{u0}]",
        "vld1.8 {{d27}}, [{u1}]",
        "vhadd.s8 d26, d26, d27",
        "vld1.8 {{d28}}, [{v0}]",
        "vld1.8 {{d29}}, [{v1}]",
        "vhadd.s8 d27, d28, d29",
        "vzip.8 d26, d27",
        "vdup.8 d24, {amp_l}",
        "vdup.8 d25, {amp_c}",
        "vmvn q9, q0",
        "vshr.u8 q10, q9, #1",
        "vmov.u8 q11, #64",
        "vadd.u8 q10, q10, q11",
        // Lower 8 pixels: luma (d0) + chroma (d2)
        "vmull.s8 q2, d16, d24",
        "vmull.u8 q3, d0, d18",
        "vshr.u16 q3, q3, #6",
        "vmovl.u8 q11, d20",
        "vmul.u16 q3, q3, q11",
        "vshr.u16 q3, q3, #7",
        "vshl.i16 q3, q3, #6",
        "vqdmulh.s16 q2, q2, q3",
        "vshr.s16 q2, q2, #6",
        "vmovl.u8 q11, d0",
        "vadd.i16 q11, q11, q2",
        "vqmovun.s16 d0, q11",
        "vmull.s8 q2, d26, d25",
        "vqdmulh.s16 q2, q2, q3",
        "vshr.s16 q2, q2, #6",
        "vmovl.u8 q11, d2",
        "vadd.i16 q11, q11, q2",
        "vqmovun.s16 d2, q11",
        // Upper 8 pixels: luma (d1) + chroma (d3)
        "vmull.s8 q2, d17, d24",
        "vmull.u8 q3, d1, d19",
        "vshr.u16 q3, q3, #6",
        "vmovl.u8 q11, d21",
        "vmul.u16 q3, q3, q11",
        "vshr.u16 q3, q3, #7",
        "vshl.i16 q3, q3, #6",
        "vqdmulh.s16 q2, q2, q3",
        "vshr.s16 q2, q2, #6",
        "vmovl.u8 q11, d1",
        "vadd.i16 q11, q11, q2",
        "vqmovun.s16 d1, q11",
        "vmull.s8 q2, d27, d25",
        "vqdmulh.s16 q2, q2, q3",
        "vshr.s16 q2, q2, #6",
        "vmovl.u8 q11, d3",
        "vadd.i16 q11, q11, q2",
        "vqmovun.s16 d3, q11",
        "vst2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        n0 = in(reg) n0,
        n1 = in(reg) n1,
        n2 = in(reg) n2,
        n3 = in(reg) n3,
        u0 = in(reg) u0,
        u1 = in(reg) u1,
        v0 = in(reg) v0,
        v1 = in(reg) v1,
        amp_l = in(reg) amp_luma,
        amp_c = in(reg) amp_chroma,
        options(nostack),
    );
}

/// Static pre-padded four-coprime grain tile cache in `.bss` (`LUT_ARENA`).
/// Padded row tails keep every 16-byte NEON load in bounds without duplicating whole rows.
#[cfg(all(target_arch = "arm", target_os = "none"))]
struct GrainTileCache {
    valid: bool,
    algo: u8,
    size: u8,
    seed: u32,
    data: [i8; TILE_DATA_LEN],
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
static mut GRAIN_CACHE: GrainTileCache = GrainTileCache {
    valid: false,
    algo: 0,
    size: 0,
    seed: 0,
    data: [0; TILE_DATA_LEN],
};

#[cfg(all(target_arch = "arm", target_os = "none"))]
const _: () = assert!(core::mem::size_of::<GrainTileCache>() <= 27_628);

#[cfg(all(target_arch = "arm", target_os = "none"))]
fn fill_padded_tile(dst: &mut [i8], src: &[i8], dim: usize) {
    let stride = dim + TILE_PAD;
    for y in 0..dim {
        let row = &src[y * dim..(y + 1) * dim];
        let out = &mut dst[y * stride..(y + 1) * stride];
        out[..dim].copy_from_slice(row);
        out[dim..dim + TILE_PAD].copy_from_slice(&row[..TILE_PAD]);
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
unsafe fn cached_grain_tiles(
    cfg: GrainConfig,
    lease: &mut crate::scratch::Lease,
) -> &GrainTileCache {
    let cache = &mut *core::ptr::addr_of_mut!(GRAIN_CACHE);
    let sc = lease.view::<GrainTileScratch>();
    let a = cfg.algo as u8;
    let s = cfg.size as u8;
    if !cache.valid || cache.algo != a || cache.size != s || cache.seed != cfg.seed {
        build_grain_tile_into(37, cfg.algo, cfg.size, cfg.seed ^ LUMA_SALTS[0], sc);
        fill_padded_tile(
            &mut cache.data[LUMA_OFFSETS[0]..LUMA_OFFSETS[0] + LUMA_PADDED_LENS[0]],
            &sc.out[..LUMA_LENS[0]],
            LUMA_DIMS[0],
        );
        build_grain_tile_into(47, cfg.algo, cfg.size, cfg.seed ^ LUMA_SALTS[1], sc);
        fill_padded_tile(
            &mut cache.data[LUMA_OFFSETS[1]..LUMA_OFFSETS[1] + LUMA_PADDED_LENS[1]],
            &sc.out[..LUMA_LENS[1]],
            LUMA_DIMS[1],
        );
        build_grain_tile_into(53, cfg.algo, cfg.size, cfg.seed ^ LUMA_SALTS[2], sc);
        fill_padded_tile(
            &mut cache.data[LUMA_OFFSETS[2]..LUMA_OFFSETS[2] + LUMA_PADDED_LENS[2]],
            &sc.out[..LUMA_LENS[2]],
            LUMA_DIMS[2],
        );
        build_grain_tile_into(61, cfg.algo, cfg.size, cfg.seed ^ LUMA_SALTS[3], sc);
        fill_padded_tile(
            &mut cache.data[LUMA_OFFSETS[3]..LUMA_OFFSETS[3] + LUMA_PADDED_LENS[3]],
            &sc.out[..LUMA_LENS[3]],
            LUMA_DIMS[3],
        );
        if uses_chroma_tiles(cfg.algo) {
            let (u_passes, v_passes) = chroma_blur_passes(cfg.algo);
            build_dye_chroma_into(41, cfg.size, u_passes, cfg.seed ^ CHROMA_U_SALTS[0], sc);
            fill_padded_tile(
                &mut cache.data[CHROMA_U_OFFSETS[0]..CHROMA_U_OFFSETS[0] + CHROMA_U_PADDED_LENS[0]],
                &sc.out[..CHROMA_U_LENS[0]],
                CHROMA_U_DIMS[0],
            );
            build_dye_chroma_into(59, cfg.size, u_passes, cfg.seed ^ CHROMA_U_SALTS[1], sc);
            fill_padded_tile(
                &mut cache.data[CHROMA_U_OFFSETS[1]..CHROMA_U_OFFSETS[1] + CHROMA_U_PADDED_LENS[1]],
                &sc.out[..CHROMA_U_LENS[1]],
                CHROMA_U_DIMS[1],
            );
            build_dye_chroma_into(43, cfg.size, v_passes, cfg.seed ^ CHROMA_V_SALTS[0], sc);
            fill_padded_tile(
                &mut cache.data[CHROMA_V_OFFSETS[0]..CHROMA_V_OFFSETS[0] + CHROMA_V_PADDED_LENS[0]],
                &sc.out[..CHROMA_V_LENS[0]],
                CHROMA_V_DIMS[0],
            );
            build_dye_chroma_into(61, cfg.size, v_passes, cfg.seed ^ CHROMA_V_SALTS[1], sc);
            fill_padded_tile(
                &mut cache.data[CHROMA_V_OFFSETS[1]..CHROMA_V_OFFSETS[1] + CHROMA_V_PADDED_LENS[1]],
                &sc.out[..CHROMA_V_LENS[1]],
                CHROMA_V_DIMS[1],
            );
        }
        cache.algo = a;
        cache.size = s;
        cache.seed = cfg.seed;
        cache.valid = true;
    }
    &*core::ptr::addr_of!(GRAIN_CACHE)
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn tile_row_ptr(
    cache: &GrainTileCache,
    offset: usize,
    stride: usize,
    dim: usize,
    y: usize,
) -> *const i8 {
    cache.data.as_ptr().add(offset + (y % dim) * stride)
}

/// ARMv7-A YUYV luma grain over four coprime tiles.
#[cfg(all(target_arch = "arm", target_os = "none"))]
fn apply_luma_rows_arm<const ASYM: bool>(
    yuyv: &mut [u8],
    row_bytes: usize,
    height: usize,
    cache: &GrainTileCache,
    amp: i32,
) {
    for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let p0 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[0], LUMA_STRIDES[0], LUMA_DIMS[0], y) };
        let p1 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[1], LUMA_STRIDES[1], LUMA_DIMS[1], y) };
        let p2 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[2], LUMA_STRIDES[2], LUMA_DIMS[2], y) };
        let p3 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[3], LUMA_STRIDES[3], LUMA_DIMS[3], y) };
        let mut tx0 = 0usize;
        let mut tx1 = 0usize;
        let mut tx2 = 0usize;
        let mut tx3 = 0usize;
        let mut off = 0usize;
        let n32 = row.len() & !31;
        while off < n32 {
            unsafe {
                if ASYM {
                    apply_grain_yuyv_16px_quad_asym_neon(
                        row.as_mut_ptr().add(off),
                        p0.add(tx0),
                        p1.add(tx1),
                        p2.add(tx2),
                        p3.add(tx3),
                        amp,
                    );
                } else {
                    apply_grain_yuyv_16px_quad_bell_neon(
                        row.as_mut_ptr().add(off),
                        p0.add(tx0),
                        p1.add(tx1),
                        p2.add(tx2),
                        p3.add(tx3),
                        amp,
                    );
                }
            }
            off += 32;
            advance_phase16(&mut tx0, &mut tx1, &mut tx2, &mut tx3);
        }
        let n16 = row.len() & !15;
        if off < n16 {
            unsafe {
                if ASYM {
                    apply_grain_yuyv_8px_quad_asym_neon(
                        row.as_mut_ptr().add(off),
                        p0.add(tx0),
                        p1.add(tx1),
                        p2.add(tx2),
                        p3.add(tx3),
                        amp,
                    );
                } else {
                    apply_grain_yuyv_8px_quad_bell_neon(
                        row.as_mut_ptr().add(off),
                        p0.add(tx0),
                        p1.add(tx1),
                        p2.add(tx2),
                        p3.add(tx3),
                        amp,
                    );
                }
            }
            off += 16;
            advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 8);
        }
        if off < row.len() {
            let amp_u16 = amp.clamp(0, u16::MAX as i32) as u16;
            for pair in row[off..].as_chunks_mut::<4>().0 {
                let g0 = unsafe {
                    quad_avg(
                        *p0.add(tx0) as i32,
                        *p1.add(tx1) as i32,
                        *p2.add(tx2) as i32,
                        *p3.add(tx3) as i32,
                    )
                };
                advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 1);
                let g1 = unsafe {
                    quad_avg(
                        *p0.add(tx0) as i32,
                        *p1.add(tx1) as i32,
                        *p2.add(tx2) as i32,
                        *p3.add(tx3) as i32,
                    )
                };
                advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 1);
                let s0 = if ASYM {
                    crate::verified_kernels::grain_asym_film_scale(pair[0], amp_u16)
                } else {
                    crate::verified_kernels::grain_luma_bell_scale(pair[0], amp_u16)
                } as i32;
                let s1 = if ASYM {
                    crate::verified_kernels::grain_asym_film_scale(pair[2], amp_u16)
                } else {
                    crate::verified_kernels::grain_luma_bell_scale(pair[2], amp_u16)
                } as i32;
                pair[0] = (pair[0] as i32 + ((g0 * s0) >> 11)).clamp(0, 255) as u8;
                pair[2] = (pair[2] as i32 + ((g1 * s1) >> 11)).clamp(0, 255) as u8;
            }
        }
    }
}

/// ARMv7-A NEON 16-pixel (32-byte YUYV) four-coprime `FujiXTrans` luma kernel.
///
/// Computes the exact 4-segment concave Fujifilm X-Processor 5 flat-plateau density weight
/// `w(y) = grain_fuji_plateau_scale(y, 16)` in parallel across all 16 pixels via pointwise
/// `vmin.u8` of 4 linear bounds + `vceq #0`/`vbic` zero endpoint, proven bit-exact for all
/// `y: BitVec 8` in `formal/Gm1Formal/GrainNeon.lean`. Uses only caller-saved NEON registers
/// (`q0..q3`, `q8..q15`; never touches callee-saved `d8..d15` / `q4..q7`).
///
/// # Safety
/// - `yuyv_ptr` must point to at least 32 writable bytes.
/// - Each noise pointer must point to at least 16 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_16px_quad_fuji_neon(
    yuyv_ptr: *mut u8,
    n0: *const i8,
    n1: *const i8,
    n2: *const i8,
    n3: *const i8,
    amp: i32,
) {
    let c4552: u32 = 4552;
    let c28399: u32 = 28399;
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        "vld1.8 {{q8}}, [{n0}]",
        "vld1.8 {{q9}}, [{n1}]",
        "vld1.8 {{q12}}, [{n2}]",
        "vld1.8 {{q13}}, [{n3}]",
        "vhadd.s8 q8, q8, q9",
        "vhadd.s8 q12, q12, q13",
        "vhadd.s8 q8, q8, q12",
        "vdup.8 d24, {amp}",
        "vdup.16 q14, {c4552}",
        "vdup.16 q15, {c28399}",
        // L1(y) = min(255, 165 + ((y * 90) >> 6)) -> q9
        "vmov.u8 d25, #90",
        "vmull.u8 q2, d0, d25",
        "vqshrn.u16 d18, q2, #6",
        "vmull.u8 q2, d1, d25",
        "vqshrn.u16 d19, q2, #6",
        "vmov.u8 q10, #165",
        "vqadd.u8 q9, q9, q10",
        // L2(y) = 255 - vqdmulh.s16(vqsub.u8(y, 64), 4552) -> min into q9
        "vmov.u8 q10, #64",
        "vqsub.u8 q10, q0, q10",
        "vmovl.u8 q2, d20",
        "vqdmulh.s16 q2, q2, q14",
        "vmovl.u8 q3, d21",
        "vqdmulh.s16 q3, q3, q14",
        "vmovn.i16 d20, q2",
        "vmovn.i16 d21, q3",
        "vmvn q10, q10",
        "vmin.u8 q9, q9, q10",
        // L3(y) = 255 - (vqsub.u16(vqsub.u8(y, 184) * 27, 8) >> 5) -> min into q9
        "vmov.u8 q10, #184",
        "vqsub.u8 q10, q0, q10",
        "vmov.u8 d26, #27",
        "vmov.i16 q11, #8",
        "vmull.u8 q2, d20, d26",
        "vqsub.u16 q2, q2, q11",
        "vshrn.i16 d20, q2, #5",
        "vmull.u8 q2, d21, d26",
        "vqsub.u16 q2, q2, q11",
        "vshrn.i16 d21, q2, #5",
        "vmvn q10, q10",
        "vmin.u8 q9, q9, q10",
        // L4(y) = clamp(vqdmulh.s16(min(255 - y, 19) << 4, 28399), 0, 255) -> min into q9
        "vmvn q10, q0",
        "vmov.u8 q11, #19",
        "vmin.u8 q10, q10, q11",
        "vshll.u8 q2, d20, #4",
        "vqdmulh.s16 q2, q2, q15",
        "vqmovun.s16 d20, q2",
        "vshll.u8 q3, d21, #4",
        "vqdmulh.s16 q3, q3, q15",
        "vqmovun.s16 d21, q3",
        "vmin.u8 q9, q9, q10",
        // Zero endpoint at y == 0 (y == 255 is already 0 via L4)
        "vceq.i8 q10, q0, #0",
        "vbic q9, q9, q10",
        // Lower 8 pixels (d0, noise d16, weight d18)
        "vshll.u8 q2, d18, #7",
        "vmull.s8 q3, d16, d24",
        "vqdmulh.s16 q3, q3, q2",
        "vshr.s16 q3, q3, #7",
        "vmovl.u8 q2, d0",
        "vadd.i16 q2, q2, q3",
        "vqmovun.s16 d0, q2",
        // Upper 8 pixels (d1, noise d17, weight d19)
        "vshll.u8 q2, d19, #7",
        "vmull.s8 q3, d17, d24",
        "vqdmulh.s16 q3, q3, q2",
        "vshr.s16 q3, q3, #7",
        "vmovl.u8 q2, d1",
        "vadd.i16 q2, q2, q3",
        "vqmovun.s16 d1, q2",
        "vst2.8 {{d0, d1, d2, d3}}, [{yuyv}]",
        yuyv = in(reg) yuyv_ptr,
        n0 = in(reg) n0,
        n1 = in(reg) n1,
        n2 = in(reg) n2,
        n3 = in(reg) n3,
        amp = in(reg) amp,
        c4552 = in(reg) c4552,
        c28399 = in(reg) c28399,
        options(nostack),
    );
}

/// ARMv7-A YUYV luma grain using the dedicated Fujifilm flat-plateau density curve.
/// Processes 16 pixels per phase wrap (`advance_phase16`) via the formally verified
/// `apply_grain_yuyv_16px_quad_fuji_neon` SIMD kernel, falling back to direct
/// `grain_fuji_plateau_scale` evaluation only for any trailing `< 16`-pixel remainder.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(never)]
fn apply_luma_rows_fuji_arm(
    yuyv: &mut [u8],
    row_bytes: usize,
    height: usize,
    cache: &GrainTileCache,
    amp: i32,
) {
    for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let p0 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[0], LUMA_STRIDES[0], LUMA_DIMS[0], y) };
        let p1 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[1], LUMA_STRIDES[1], LUMA_DIMS[1], y) };
        let p2 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[2], LUMA_STRIDES[2], LUMA_DIMS[2], y) };
        let p3 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[3], LUMA_STRIDES[3], LUMA_DIMS[3], y) };
        let mut tx0 = 0usize;
        let mut tx1 = 0usize;
        let mut tx2 = 0usize;
        let mut tx3 = 0usize;
        let mut off = 0usize;
        let n32 = row.len() & !31;
        while off < n32 {
            // SAFETY: tile rows have >= 16-byte wraparound padding past LUMA_DIMS[k],
            // and `off + 32 <= row.len()`.
            unsafe {
                apply_grain_yuyv_16px_quad_fuji_neon(
                    row.as_mut_ptr().add(off),
                    p0.add(tx0),
                    p1.add(tx1),
                    p2.add(tx2),
                    p3.add(tx3),
                    amp,
                );
            }
            off += 32;
            advance_phase16(&mut tx0, &mut tx1, &mut tx2, &mut tx3);
        }
        // The same wrap padding covers every remaining luma in this row (< 16 pixels).
        if off < row.len() {
            let amp_u16 = amp.clamp(0, u16::MAX as i32) as u16;
            for (k, yp) in row[off..].iter_mut().step_by(2).enumerate() {
                // SAFETY: k < 16 and each phase is in bounds before the padded tail.
                let g = unsafe {
                    quad_avg(
                        *p0.add(tx0 + k) as i32,
                        *p1.add(tx1 + k) as i32,
                        *p2.add(tx2 + k) as i32,
                        *p3.add(tx3 + k) as i32,
                    )
                };
                let scale = crate::verified_kernels::grain_fuji_plateau_scale(*yp, amp_u16) as i32;
                *yp = (*yp as i32 + ((g * scale) >> 11)).clamp(0, 255) as u8;
            }
        }
    }
}

/// ARMv7-A YUYV `ColorDyeCloud` grain over four luma tiles plus dual U/V chroma tiles.
#[cfg(all(target_arch = "arm", target_os = "none"))]
fn apply_dye_rows_arm(
    yuyv: &mut [u8],
    row_bytes: usize,
    height: usize,
    cache: &GrainTileCache,
    amp_luma: i32,
    amp_chroma: i32,
) {
    for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let p0 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[0], LUMA_STRIDES[0], LUMA_DIMS[0], y) };
        let p1 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[1], LUMA_STRIDES[1], LUMA_DIMS[1], y) };
        let p2 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[2], LUMA_STRIDES[2], LUMA_DIMS[2], y) };
        let p3 = unsafe { tile_row_ptr(cache, LUMA_OFFSETS[3], LUMA_STRIDES[3], LUMA_DIMS[3], y) };
        let pu0 = unsafe {
            tile_row_ptr(
                cache,
                CHROMA_U_OFFSETS[0],
                CHROMA_U_STRIDES[0],
                CHROMA_U_DIMS[0],
                y,
            )
        };
        let pu1 = unsafe {
            tile_row_ptr(
                cache,
                CHROMA_U_OFFSETS[1],
                CHROMA_U_STRIDES[1],
                CHROMA_U_DIMS[1],
                y,
            )
        };
        let pv0 = unsafe {
            tile_row_ptr(
                cache,
                CHROMA_V_OFFSETS[0],
                CHROMA_V_STRIDES[0],
                CHROMA_V_DIMS[0],
                y,
            )
        };
        let pv1 = unsafe {
            tile_row_ptr(
                cache,
                CHROMA_V_OFFSETS[1],
                CHROMA_V_STRIDES[1],
                CHROMA_V_DIMS[1],
                y,
            )
        };
        let mut tx0 = 0usize;
        let mut tx1 = 0usize;
        let mut tx2 = 0usize;
        let mut tx3 = 0usize;
        let mut txu0 = 0usize;
        let mut txu1 = 0usize;
        let mut txv0 = 0usize;
        let mut txv1 = 0usize;
        let mut off = 0usize;
        let n32 = row.len() & !31;
        while off < n32 {
            unsafe {
                apply_grain_yuyv_16px_quad_dye_neon(
                    row.as_mut_ptr().add(off),
                    p0.add(tx0),
                    p1.add(tx1),
                    p2.add(tx2),
                    p3.add(tx3),
                    pu0.add(txu0),
                    pu1.add(txu1),
                    pv0.add(txv0),
                    pv1.add(txv1),
                    amp_luma,
                    amp_chroma,
                );
            }
            off += 32;
            advance_phase16(&mut tx0, &mut tx1, &mut tx2, &mut tx3);
            txu0 = unsafe { *PHASE8_41.get_unchecked(txu0) } as usize;
            txu1 = unsafe { *PHASE8_59.get_unchecked(txu1) } as usize;
            txv0 = unsafe { *PHASE8_43.get_unchecked(txv0) } as usize;
            txv1 = unsafe { *PHASE8_61.get_unchecked(txv1) } as usize;
        }
        let n16 = row.len() & !15;
        if off < n16 {
            unsafe {
                apply_grain_yuyv_8px_quad_dye_neon(
                    row.as_mut_ptr().add(off),
                    p0.add(tx0),
                    p1.add(tx1),
                    p2.add(tx2),
                    p3.add(tx3),
                    pu0.add(txu0),
                    pu1.add(txu1),
                    pv0.add(txv0),
                    pv1.add(txv1),
                    amp_luma,
                    amp_chroma,
                );
            }
            off += 16;
            advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 8);
            step_tx(&mut txu0, 4, CHROMA_U_DIMS[0]);
            step_tx(&mut txu1, 4, CHROMA_U_DIMS[1]);
            step_tx(&mut txv0, 4, CHROMA_V_DIMS[0]);
            step_tx(&mut txv1, 4, CHROMA_V_DIMS[1]);
        }
        if off < row.len() {
            let amp_l = amp_luma.clamp(0, u16::MAX as i32) as u16;
            let amp_c = amp_chroma.clamp(0, u16::MAX as i32) as u16;
            for pair in row[off..].as_chunks_mut::<4>().0 {
                let y0 = pair[0];
                let y1 = pair[2];
                let g0 = unsafe {
                    quad_avg(
                        *p0.add(tx0) as i32,
                        *p1.add(tx1) as i32,
                        *p2.add(tx2) as i32,
                        *p3.add(tx3) as i32,
                    )
                };
                advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 1);
                let g1 = unsafe {
                    quad_avg(
                        *p0.add(tx0) as i32,
                        *p1.add(tx1) as i32,
                        *p2.add(tx2) as i32,
                        *p3.add(tx3) as i32,
                    )
                };
                advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 1);
                let sy0 = crate::verified_kernels::grain_asym_film_scale(y0, amp_l) as i32;
                let sy1 = crate::verified_kernels::grain_asym_film_scale(y1, amp_l) as i32;
                let sc0 = crate::verified_kernels::grain_asym_film_scale(y0, amp_c) as i32;
                let sc1 = crate::verified_kernels::grain_asym_film_scale(y1, amp_c) as i32;
                pair[0] = (y0 as i32 + ((g0 * sy0) >> 11)).clamp(0, 255) as u8;
                pair[2] = (y1 as i32 + ((g1 * sy1) >> 11)).clamp(0, 255) as u8;
                let cu = (pair_avg(unsafe { *pu0.add(txu0) as i32 }, unsafe {
                    *pu1.add(txu1) as i32
                }) * sc0)
                    >> 11;
                let cv = (pair_avg(unsafe { *pv0.add(txv0) as i32 }, unsafe {
                    *pv1.add(txv1) as i32
                }) * sc1)
                    >> 11;
                step_tx(&mut txu0, 1, CHROMA_U_DIMS[0]);
                step_tx(&mut txu1, 1, CHROMA_U_DIMS[1]);
                step_tx(&mut txv0, 1, CHROMA_V_DIMS[0]);
                step_tx(&mut txv1, 1, CHROMA_V_DIMS[1]);
                pair[1] = (pair[1] as i32 + cu).clamp(0, 255) as u8;
                pair[3] = (pair[3] as i32 + cv).clamp(0, 255) as u8;
            }
        }
    }
}

/// Host YUYV grain path using the same four luma tiles (and dual U/V chroma tiles for DyeCloud).
#[cfg(not(all(target_arch = "arm", target_os = "none")))]
fn apply_grain_yuyv_host(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    cfg: GrainConfig,
    amp_luma: i32,
) {
    let row_bytes = width * 2;
    let tiles = build_host_tiles(cfg.algo, cfg.size, cfg.seed);
    let asym = uses_asymmetric_curve(cfg.algo);
    let scale_y = if cfg.algo == GrainAlgorithm::FujiXTrans {
        build_fuji_plateau_lut(amp_luma)
    } else if asym {
        build_asymmetric_film_lut(amp_luma)
    } else {
        build_luma_scale_lut(amp_luma)
    };
    let is_dye = uses_chroma_tiles(cfg.algo);
    let amp_chroma = ((cfg.strength.amplitude().max(8) >> 2) * 11) >> 3;
    let scale_c = build_asymmetric_film_lut(amp_chroma.max(2));
    for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let r0 = &tiles.luma[0][(y % LUMA_DIMS[0]) * LUMA_DIMS[0]..][..LUMA_DIMS[0]];
        let r1 = &tiles.luma[1][(y % LUMA_DIMS[1]) * LUMA_DIMS[1]..][..LUMA_DIMS[1]];
        let r2 = &tiles.luma[2][(y % LUMA_DIMS[2]) * LUMA_DIMS[2]..][..LUMA_DIMS[2]];
        let r3 = &tiles.luma[3][(y % LUMA_DIMS[3]) * LUMA_DIMS[3]..][..LUMA_DIMS[3]];
        let ru0 =
            &tiles.chroma_u[0][(y % CHROMA_U_DIMS[0]) * CHROMA_U_DIMS[0]..][..CHROMA_U_DIMS[0]];
        let ru1 =
            &tiles.chroma_u[1][(y % CHROMA_U_DIMS[1]) * CHROMA_U_DIMS[1]..][..CHROMA_U_DIMS[1]];
        let rv0 =
            &tiles.chroma_v[0][(y % CHROMA_V_DIMS[0]) * CHROMA_V_DIMS[0]..][..CHROMA_V_DIMS[0]];
        let rv1 =
            &tiles.chroma_v[1][(y % CHROMA_V_DIMS[1]) * CHROMA_V_DIMS[1]..][..CHROMA_V_DIMS[1]];
        let mut tx0 = 0usize;
        let mut tx1 = 0usize;
        let mut tx2 = 0usize;
        let mut tx3 = 0usize;
        let mut txu0 = 0usize;
        let mut txu1 = 0usize;
        let mut txv0 = 0usize;
        let mut txv1 = 0usize;
        for pair in row.as_chunks_mut::<4>().0 {
            let y0 = pair[0];
            let y1 = pair[2];
            let g0 = quad_avg(
                r0[tx0] as i32,
                r1[tx1] as i32,
                r2[tx2] as i32,
                r3[tx3] as i32,
            );
            advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 1);
            let g1 = quad_avg(
                r0[tx0] as i32,
                r1[tx1] as i32,
                r2[tx2] as i32,
                r3[tx3] as i32,
            );
            advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 1);
            pair[0] = add_delta_u8(y0, g0, &scale_y);
            pair[2] = add_delta_u8(y1, g1, &scale_y);
            if is_dye {
                let u = pair_avg(ru0[txu0] as i32, ru1[txu1] as i32);
                let v = pair_avg(rv0[txv0] as i32, rv1[txv1] as i32);
                let cu = (u * scale_c[y0 as usize] as i32) >> 11;
                let cv = (v * scale_c[y1 as usize] as i32) >> 11;
                pair[1] = (pair[1] as i32 + cu).clamp(0, 255) as u8;
                pair[3] = (pair[3] as i32 + cv).clamp(0, 255) as u8;
                step_tx(&mut txu0, 1, CHROMA_U_DIMS[0]);
                step_tx(&mut txu1, 1, CHROMA_U_DIMS[1]);
                step_tx(&mut txv0, 1, CHROMA_V_DIMS[0]);
                step_tx(&mut txv1, 1, CHROMA_V_DIMS[1]);
            }
        }
    }
}

/// Applies film grain in-place to a packed YUYV (`YUV422`) buffer.
pub fn apply_grain_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width < 2 || height == 0 {
        return;
    }
    let amp_luma = quad_amplitude(cfg.algo, amp);

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        let row_bytes = width * 2;
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        let cache = unsafe { cached_grain_tiles(cfg, &mut lease) };
        let asym = uses_asymmetric_curve(cfg.algo);
        if uses_chroma_tiles(cfg.algo) {
            let amp_chroma = (((amp >> 2).max(2)) * 11) >> 3;
            apply_dye_rows_arm(yuyv, row_bytes, height, cache, amp_luma, amp_chroma);
        } else if cfg.algo == GrainAlgorithm::FujiXTrans {
            apply_luma_rows_fuji_arm(yuyv, row_bytes, height, cache, amp_luma);
        } else if asym {
            apply_luma_rows_arm::<true>(yuyv, row_bytes, height, cache, amp_luma);
        } else {
            apply_luma_rows_arm::<false>(yuyv, row_bytes, height, cache, amp_luma);
        }
        return;
    }

    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        apply_grain_yuyv_host(yuyv, width, height, cfg, amp_luma);
    }
}

#[repr(C)]
struct Nv16GrainScratch {
    tiles: HostGrainTiles,
    build: GrainTileScratch,
}
const _: () = assert!(core::mem::size_of::<Nv16GrainScratch>() <= crate::scratch::BYTES);

/// Applies film grain in-place to an NV16 frame (`Y` plane + interleaved `UV` plane).
pub fn apply_grain_nv16(
    y: &mut [u8],
    uv: &mut [u8],
    y_stride: usize,
    uv_stride: usize,
    width: usize,
    height: usize,
    cfg: GrainConfig,
) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off
        || amp == 0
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
    let amp_luma = quad_amplitude(cfg.algo, amp);
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    // SAFETY: all fields are padding-free integer arrays initialized before reading.
    let holder = unsafe { lease.view::<Nv16GrainScratch>() };
    fill_host_tiles_into(
        &mut holder.tiles,
        &mut holder.build,
        cfg.algo,
        cfg.size,
        cfg.seed,
    );
    let tiles = &holder.tiles;
    let asym = uses_asymmetric_curve(cfg.algo);
    let scale_y = if cfg.algo == GrainAlgorithm::FujiXTrans {
        build_fuji_plateau_lut(amp_luma)
    } else if asym {
        build_asymmetric_film_lut(amp_luma)
    } else {
        build_luma_scale_lut(amp_luma)
    };
    let is_dye = uses_chroma_tiles(cfg.algo);
    let amp_chroma = ((cfg.strength.amplitude().max(8) >> 2) * 11) >> 3;
    let scale_c = build_asymmetric_film_lut(amp_chroma.max(2));
    let scale_y_ptr = scale_y.as_ptr();
    let scale_c_ptr = scale_c.as_ptr();
    let pairs = width / 2;
    let y_base = y.as_mut_ptr();
    let uv_base = uv.as_mut_ptr();
    for row in 0..height {
        let r0 = tiles.luma[0][(row % LUMA_DIMS[0]) * LUMA_DIMS[0]..].as_ptr();
        let r1 = tiles.luma[1][(row % LUMA_DIMS[1]) * LUMA_DIMS[1]..].as_ptr();
        let r2 = tiles.luma[2][(row % LUMA_DIMS[2]) * LUMA_DIMS[2]..].as_ptr();
        let r3 = tiles.luma[3][(row % LUMA_DIMS[3]) * LUMA_DIMS[3]..].as_ptr();
        let mut yp = unsafe { y_base.add(row * y_stride) };
        let mut tx0 = 0usize;
        let mut tx1 = 0usize;
        let mut tx2 = 0usize;
        let mut tx3 = 0usize;
        let mut rem_px = width;
        // Chunk-span luma loop: amortizes tile wrap checks across ~12 contiguous pixels with zero bounds checks.
        while rem_px > 0 {
            let chunk = rem_px
                .min(LUMA_DIMS[0] - tx0)
                .min(LUMA_DIMS[1] - tx1)
                .min(LUMA_DIMS[2] - tx2)
                .min(LUMA_DIMS[3] - tx3);
            unsafe {
                let p0 = r0.add(tx0);
                let p1 = r1.add(tx1);
                let p2 = r2.add(tx2);
                let p3 = r3.add(tx3);
                let mut i = 0usize;
                while i + 1 < chunk {
                    let g0 = (i32::from(*p0.add(i))
                        + i32::from(*p1.add(i))
                        + i32::from(*p2.add(i))
                        + i32::from(*p3.add(i))
                        + 2)
                        >> 2;
                    let g1 = (i32::from(*p0.add(i + 1))
                        + i32::from(*p1.add(i + 1))
                        + i32::from(*p2.add(i + 1))
                        + i32::from(*p3.add(i + 1))
                        + 2)
                        >> 2;
                    let y0 = i32::from(*yp.add(i));
                    let y1 = i32::from(*yp.add(i + 1));
                    let sy0 = i32::from(*scale_y_ptr.add(y0 as usize));
                    let sy1 = i32::from(*scale_y_ptr.add(y1 as usize));
                    *yp.add(i) = (y0 + ((g0 * sy0) >> 11)).clamp(0, 255) as u8;
                    *yp.add(i + 1) = (y1 + ((g1 * sy1) >> 11)).clamp(0, 255) as u8;
                    i += 2;
                }
                if i < chunk {
                    let g = (i32::from(*p0.add(i))
                        + i32::from(*p1.add(i))
                        + i32::from(*p2.add(i))
                        + i32::from(*p3.add(i))
                        + 2)
                        >> 2;
                    let yv = i32::from(*yp.add(i));
                    let sy = i32::from(*scale_y_ptr.add(yv as usize));
                    *yp.add(i) = (yv + ((g * sy) >> 11)).clamp(0, 255) as u8;
                }
                yp = yp.add(chunk);
            }
            rem_px -= chunk;
            tx0 += chunk;
            if tx0 == LUMA_DIMS[0] {
                tx0 = 0;
            }
            tx1 += chunk;
            if tx1 == LUMA_DIMS[1] {
                tx1 = 0;
            }
            tx2 += chunk;
            if tx2 == LUMA_DIMS[2] {
                tx2 = 0;
            }
            tx3 += chunk;
            if tx3 == LUMA_DIMS[3] {
                tx3 = 0;
            }
        }
        if is_dye {
            let ru0 = tiles.chroma_u[0][(row % CHROMA_U_DIMS[0]) * CHROMA_U_DIMS[0]..].as_ptr();
            let ru1 = tiles.chroma_u[1][(row % CHROMA_U_DIMS[1]) * CHROMA_U_DIMS[1]..].as_ptr();
            let rv0 = tiles.chroma_v[0][(row % CHROMA_V_DIMS[0]) * CHROMA_V_DIMS[0]..].as_ptr();
            let rv1 = tiles.chroma_v[1][(row % CHROMA_V_DIMS[1]) * CHROMA_V_DIMS[1]..].as_ptr();
            let mut yp_c = unsafe { y_base.add(row * y_stride) };
            let mut cp = unsafe { uv_base.add(row * uv_stride) };
            let mut txu0 = 0usize;
            let mut txu1 = 0usize;
            let mut txv0 = 0usize;
            let mut txv1 = 0usize;
            let mut rem_pairs = pairs;
            while rem_pairs > 0 {
                let chunk = rem_pairs
                    .min(CHROMA_U_DIMS[0] - txu0)
                    .min(CHROMA_U_DIMS[1] - txu1)
                    .min(CHROMA_V_DIMS[0] - txv0)
                    .min(CHROMA_V_DIMS[1] - txv1);
                unsafe {
                    let pu0 = ru0.add(txu0);
                    let pu1 = ru1.add(txu1);
                    let pv0 = rv0.add(txv0);
                    let pv1 = rv1.add(txv1);
                    let mut i = 0usize;
                    while i < chunk {
                        let u = (i32::from(*pu0.add(i)) + i32::from(*pu1.add(i)) + 1) >> 1;
                        let v = (i32::from(*pv0.add(i)) + i32::from(*pv1.add(i)) + 1) >> 1;
                        let x = i * 2;
                        let sc = i32::from(*scale_c_ptr.add(*yp_c.add(x) as usize));
                        *cp.add(x) = (i32::from(*cp.add(x)) + ((u * sc) >> 11)).clamp(0, 255) as u8;
                        *cp.add(x + 1) =
                            (i32::from(*cp.add(x + 1)) + ((v * sc) >> 11)).clamp(0, 255) as u8;
                        i += 1;
                    }
                    yp_c = yp_c.add(chunk * 2);
                    cp = cp.add(chunk * 2);
                }
                rem_pairs -= chunk;
                txu0 += chunk;
                if txu0 == CHROMA_U_DIMS[0] {
                    txu0 = 0;
                }
                txu1 += chunk;
                if txu1 == CHROMA_U_DIMS[1] {
                    txu1 = 0;
                }
                txv0 += chunk;
                if txv0 == CHROMA_V_DIMS[0] {
                    txv0 = 0;
                }
                txv1 += chunk;
                if txv1 == CHROMA_V_DIMS[1] {
                    txv1 = 0;
                }
            }
        }
    }
}

/// Applies film grain in-place to an interleaved RGB888 buffer.
pub fn apply_grain_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width == 0 || height == 0 {
        return;
    }
    let row_bytes = width * 3;
    let tiles = build_host_tiles(cfg.algo, cfg.size, cfg.seed);
    let asym = uses_asymmetric_curve(cfg.algo);
    let amp_luma = quad_amplitude(cfg.algo, amp);
    let scale_y = if cfg.algo == GrainAlgorithm::FujiXTrans {
        build_fuji_plateau_lut(amp_luma)
    } else if asym {
        build_asymmetric_film_lut(amp_luma)
    } else {
        build_luma_scale_lut(amp_luma)
    };
    let is_dye = uses_chroma_tiles(cfg.algo);
    let amp_chroma = (((amp >> 2).max(2)) * 11) >> 3;
    let scale_c = build_asymmetric_film_lut(amp_chroma);

    for (y, row) in rgb.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let r0 = &tiles.luma[0][(y % LUMA_DIMS[0]) * LUMA_DIMS[0]..][..LUMA_DIMS[0]];
        let r1 = &tiles.luma[1][(y % LUMA_DIMS[1]) * LUMA_DIMS[1]..][..LUMA_DIMS[1]];
        let r2 = &tiles.luma[2][(y % LUMA_DIMS[2]) * LUMA_DIMS[2]..][..LUMA_DIMS[2]];
        let r3 = &tiles.luma[3][(y % LUMA_DIMS[3]) * LUMA_DIMS[3]..][..LUMA_DIMS[3]];
        let ru0 =
            &tiles.chroma_u[0][(y % CHROMA_U_DIMS[0]) * CHROMA_U_DIMS[0]..][..CHROMA_U_DIMS[0]];
        let ru1 =
            &tiles.chroma_u[1][(y % CHROMA_U_DIMS[1]) * CHROMA_U_DIMS[1]..][..CHROMA_U_DIMS[1]];
        let rv0 =
            &tiles.chroma_v[0][(y % CHROMA_V_DIMS[0]) * CHROMA_V_DIMS[0]..][..CHROMA_V_DIMS[0]];
        let rv1 =
            &tiles.chroma_v[1][(y % CHROMA_V_DIMS[1]) * CHROMA_V_DIMS[1]..][..CHROMA_V_DIMS[1]];
        let mut tx0 = 0usize;
        let mut tx1 = 0usize;
        let mut tx2 = 0usize;
        let mut tx3 = 0usize;
        let mut txu0 = 0usize;
        let mut txu1 = 0usize;
        let mut txv0 = 0usize;
        let mut txv1 = 0usize;
        for px in row.as_chunks_mut::<3>().0 {
            let luma = ((px[0] as u16 * 54 + px[1] as u16 * 183 + px[2] as u16 * 19) >> 8) as u8;
            let g = quad_avg(
                r0[tx0] as i32,
                r1[tx1] as i32,
                r2[tx2] as i32,
                r3[tx3] as i32,
            );
            let dy = (g * scale_y[luma as usize] as i32) >> 11;
            if is_dye {
                let u = pair_avg(ru0[txu0] as i32, ru1[txu1] as i32);
                let v = pair_avg(rv0[txv0] as i32, rv1[txv1] as i32);
                let du = (u * scale_c[luma as usize] as i32) >> 11;
                let dv = (v * scale_c[luma as usize] as i32) >> 11;
                let dr = dy + dv;
                let dg = dy - ((du + dv) >> 2);
                let db = dy + ((du * 5) >> 2);
                px[0] = (px[0] as i32 + dr).clamp(0, 255) as u8;
                px[1] = (px[1] as i32 + dg).clamp(0, 255) as u8;
                px[2] = (px[2] as i32 + db).clamp(0, 255) as u8;
                step_tx(&mut txu0, 1, CHROMA_U_DIMS[0]);
                step_tx(&mut txu1, 1, CHROMA_U_DIMS[1]);
                step_tx(&mut txv0, 1, CHROMA_V_DIMS[0]);
                step_tx(&mut txv1, 1, CHROMA_V_DIMS[1]);
            } else {
                px[0] = (px[0] as i32 + dy).clamp(0, 255) as u8;
                px[1] = (px[1] as i32 + dy).clamp(0, 255) as u8;
                px[2] = (px[2] as i32 + dy).clamp(0, 255) as u8;
            }
            advance4(&mut tx0, &mut tx1, &mut tx2, &mut tx3, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    #[test]
    fn fuji_weights_match_verified_kernel() {
        for amp in [0, 1, 16, 127, 255, 65535] {
            for (y, scale) in build_fuji_plateau_lut(amp).into_iter().enumerate() {
                assert_eq!(
                    scale,
                    crate::verified_kernels::grain_fuji_plateau_scale(y as u8, amp as u16)
                );
            }
        }
    }

    use super::*;

    #[test]
    fn test_all_grain_algorithms_and_sizes_modify_midtones_and_preserve_off() {
        let base_yuyv = vec![128u8; 64 * 32 * 2];
        let mut off_buf = base_yuyv.clone();
        apply_grain_yuyv(&mut off_buf, 64, 32, GrainConfig::default());
        assert_eq!(off_buf, base_yuyv);

        // Specular highlights (Y = 255) stay completely clean across all algorithms (zero speckling)
        for algo in [
            GrainAlgorithm::OrganicHalide,
            GrainAlgorithm::HalideCoprime,
            GrainAlgorithm::ColorDyeCloud,
            GrainAlgorithm::TabularTGrain,
            GrainAlgorithm::PrintScanGrain,
        ] {
            let mut white_yuyv = vec![255u8; 64 * 16 * 2];
            apply_grain_yuyv(
                &mut white_yuyv,
                64,
                16,
                GrainConfig {
                    algo,
                    strength: GrainStrength::Strong,
                    size: GrainSize::Large,
                    seed: 7,
                },
            );
            assert!(
                white_yuyv.iter().all(|&b| b == 255),
                "Specular white Y=255 should remain clean for {algo:?}"
            );
        }

        for algo in [
            GrainAlgorithm::FastHashLuma,
            GrainAlgorithm::OrganicHalide,
            GrainAlgorithm::BlueNoiseDither,
            GrainAlgorithm::HalideCoprime,
            GrainAlgorithm::ColorDyeCloud,
            GrainAlgorithm::TabularTGrain,
            GrainAlgorithm::PrintScanGrain,
        ] {
            for size in GrainSize::ALL {
                let mut weak = base_yuyv.clone();
                let mut strong = base_yuyv.clone();
                apply_grain_yuyv(
                    &mut weak,
                    64,
                    32,
                    GrainConfig {
                        algo,
                        strength: GrainStrength::Weak,
                        size,
                        seed: 42,
                    },
                );
                apply_grain_yuyv(
                    &mut strong,
                    64,
                    32,
                    GrainConfig {
                        algo,
                        strength: GrainStrength::Strong,
                        size,
                        seed: 42,
                    },
                );
                let luma_energy = |b: &[u8]| -> i64 {
                    b.iter().step_by(2).map(|&y| (y as i64 - 128).abs()).sum()
                };
                let chroma_energy = |b: &[u8]| -> i64 {
                    b.iter()
                        .skip(1)
                        .step_by(2)
                        .map(|&c| (c as i64 - 128).abs())
                        .sum()
                };
                assert!(
                    luma_energy(&weak) > 0,
                    "Weak grain had zero effect for {algo:?}/{size:?}"
                );
                assert!(
                    luma_energy(&strong) > luma_energy(&weak),
                    "Strong grain should exceed Weak for {algo:?}/{size:?}"
                );
                if algo == GrainAlgorithm::ColorDyeCloud {
                    assert!(
                        chroma_energy(&strong) > 0,
                        "ColorDyeCloud should modulate chroma U/V dye clouds"
                    );
                } else {
                    assert_eq!(
                        chroma_energy(&strong),
                        0,
                        "{algo:?} must preserve chroma U/V untouched"
                    );
                }
            }
        }
    }

    #[test]
    fn four_coprime_tiles_suppress_periodic_aliasing_and_calibrate_sizes() {
        let width = 512usize;
        let height = 192usize;
        for algo in GrainAlgorithm::ALL.into_iter().skip(1) {
            let mut buf = vec![128u8; width * height * 2];
            apply_grain_yuyv(
                &mut buf,
                width,
                height,
                GrainConfig {
                    algo,
                    strength: GrainStrength::Extra,
                    size: GrainSize::Medium,
                    seed: 42,
                },
            );
            let y: std::vec::Vec<f64> = buf.iter().step_by(2).map(|&v| v as f64).collect();
            let mean = y.iter().sum::<f64>() / y.len() as f64;
            let y: std::vec::Vec<f64> = y.into_iter().map(|v| v - mean).collect();
            let variance = y.iter().map(|v| v * v).sum::<f64>() / y.len() as f64;
            assert!(variance > 4.0, "{algo:?} should produce visible grain");
            let mut max_lag_corr = 0.0f64;
            for lag in [37usize, 47, 53, 61, 64] {
                let mut sum = 0.0;
                let mut count = 0usize;
                for row in 0..height {
                    let base = row * width;
                    for x in 0..(width - lag) {
                        sum += y[base + x] * y[base + x + lag];
                        count += 1;
                    }
                }
                let corr = (sum / count as f64) / variance;
                if corr >= 0.36 {
                    std::println!(
                        "DEBUG {algo:?} lag{lag} corr {corr:.3} var {variance:.2} mean {mean:.2}"
                    );
                }
                assert!(
                    corr < 0.36,
                    "{algo:?} retained periodic aliasing at lag {lag}: corr={corr:.3}"
                );
                max_lag_corr = max_lag_corr.max(corr);
            }
            assert!(max_lag_corr < 0.36);

            let local_corr = |size: GrainSize| -> f64 {
                let mut b = vec![128u8; 256 * 96 * 2];
                apply_grain_yuyv(
                    &mut b,
                    256,
                    96,
                    GrainConfig {
                        algo,
                        strength: GrainStrength::Extra,
                        size,
                        seed: 42,
                    },
                );
                let pv: std::vec::Vec<f64> =
                    b.iter().step_by(2).map(|&v| v as f64 - 128.0).collect();
                let var = pv.iter().map(|v| v * v).sum::<f64>() / pv.len() as f64;
                let mut sum = 0.0;
                let mut n = 0usize;
                for row in 0..96 {
                    for x in 0..255 {
                        sum += pv[row * 256 + x] * pv[row * 256 + x + 1];
                        n += 1;
                    }
                }
                (sum / n as f64) / var
            };
            if matches!(
                algo,
                GrainAlgorithm::FastHashLuma
                    | GrainAlgorithm::OrganicHalide
                    | GrainAlgorithm::BlueNoiseDither
                    | GrainAlgorithm::TabularTGrain
            ) {
                let small = local_corr(GrainSize::Small);
                let medium = local_corr(GrainSize::Medium);
                let large = local_corr(GrainSize::Large);
                assert!(
                    small < medium && medium < large,
                    "{algo:?} local grain scale not ordered: {small:.3}, {medium:.3}, {large:.3}"
                );
            }
        }

        // ColorDyeCloud chroma dye layers use dual coprime tiles too: R-B color residual
        // must not lock onto the old single-tile 64 px / 53 px periods.
        let mut rgb = vec![128u8; 512 * 192 * 3];
        apply_grain_rgb8(
            &mut rgb,
            512,
            192,
            GrainConfig {
                algo: GrainAlgorithm::ColorDyeCloud,
                strength: GrainStrength::Extra,
                size: GrainSize::Medium,
                seed: 42,
            },
        );
        let rb: std::vec::Vec<f64> = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| p[0] as f64 - p[2] as f64)
            .collect();
        let mean = rb.iter().sum::<f64>() / rb.len() as f64;
        let rb: std::vec::Vec<f64> = rb.into_iter().map(|v| v - mean).collect();
        let var = rb.iter().map(|v| v * v).sum::<f64>() / rb.len() as f64;
        for lag in [53usize, 64] {
            let mut sum = 0.0;
            let mut n = 0usize;
            for row in 0..192 {
                for x in 0..(512 - lag) {
                    sum += rb[row * 512 + x] * rb[row * 512 + x + lag];
                    n += 1;
                }
            }
            let corr = (sum / n as f64) / var;
            assert!(
                corr < 0.3,
                "ColorDyeCloud chroma aliasing at lag {lag}: corr={corr:.3}"
            );
        }
    }

    #[test]
    fn tabular_and_print_grain_are_distinct_and_deterministic() {
        let mut hashes = vec![];
        for algo in [
            GrainAlgorithm::FastHashLuma,
            GrainAlgorithm::OrganicHalide,
            GrainAlgorithm::TabularTGrain,
            GrainAlgorithm::PrintScanGrain,
        ] {
            let mut a = vec![128u8; 64 * 32 * 2];
            let mut b = a.clone();
            let cfg = GrainConfig {
                algo,
                strength: GrainStrength::Strong,
                size: GrainSize::Large,
                seed: 42,
            };
            apply_grain_yuyv(&mut a, 64, 32, cfg);
            apply_grain_yuyv(&mut b, 64, 32, cfg);
            assert_eq!(a, b, "deterministic for {algo:?}");
            assert_ne!(a, vec![128u8; 64 * 32 * 2]);
            let mut rgb = vec![128u8; 64 * 32 * 3];
            apply_grain_rgb8(&mut rgb, 64, 32, cfg);
            assert!(rgb
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[0] == p[1] && p[1] == p[2]));
            let h = a
                .iter()
                .fold(0u64, |h, &v| h.wrapping_mul(131).wrapping_add(v as u64));
            hashes.push(h);
        }
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), 4, "new grain tiles must be visually distinct");

        let mut medium_hashes = vec![];
        for algo in GrainAlgorithm::ALL.into_iter().skip(1) {
            let mut size_hashes = vec![];
            for size in GrainSize::ALL {
                let mut buf = vec![128u8; 64 * 32 * 2];
                apply_grain_yuyv(
                    &mut buf,
                    64,
                    32,
                    GrainConfig {
                        algo,
                        strength: GrainStrength::Extra,
                        size,
                        seed: 42,
                    },
                );
                assert!(buf.iter().step_by(2).any(|&y| y != 128));
                if !uses_chroma_tiles(algo) {
                    assert!(buf.iter().skip(1).step_by(2).all(|&c| c == 128));
                }
                let h = buf
                    .iter()
                    .fold(0u64, |h, &v| h.wrapping_mul(131).wrapping_add(v as u64));
                size_hashes.push(h);
            }
            size_hashes.sort_unstable();
            size_hashes.dedup();
            assert_eq!(size_hashes.len(), 3, "{algo:?} sizes should differ");
            medium_hashes.push(size_hashes[1]);
        }
        medium_hashes.sort_unstable();
        medium_hashes.dedup();
        assert!(medium_hashes.len() > 1);
    }

    #[test]
    fn phase_transition_tables_match_modular_wrap_for_all_coordinates() {
        for (i, &v) in PHASE16_37.iter().enumerate() {
            assert_eq!(v as usize, (i + 16) % 37);
        }
        for (i, &v) in PHASE16_47.iter().enumerate() {
            assert_eq!(v as usize, (i + 16) % 47);
        }
        for (i, &v) in PHASE16_53.iter().enumerate() {
            assert_eq!(v as usize, (i + 16) % 53);
        }
        for (i, &v) in PHASE16_61.iter().enumerate() {
            assert_eq!(v as usize, (i + 16) % 61);
        }
        for (i, &v) in PHASE8_61.iter().enumerate() {
            assert_eq!(v as usize, (i + 8) % 61);
        }
        for (i, &v) in PHASE8_41.iter().enumerate() {
            assert_eq!(v as usize, (i + 8) % 41);
        }
        for (i, &v) in PHASE8_59.iter().enumerate() {
            assert_eq!(v as usize, (i + 8) % 59);
        }
        for (i, &v) in PHASE8_43.iter().enumerate() {
            assert_eq!(v as usize, (i + 8) % 43);
        }
    }
}
