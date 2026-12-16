//! `#![no_std]` Fuji-style & analog film grain simulation (`FastHashLuma`, `OrganicHalide`,
//! `BlueNoiseDither`, `HalideCoprime`, `ColorDyeCloud`).
//!
//! Uses true Central-Limit-Theorem Gaussian noise + isotropic separable `[1, 2, 1]` band-pass
//! filtering over seamless `64×64` (and coprime `53×53`, effective period `3,392×3,392` px)
//! periodic tiles with authentic film-density response curves that peak in midtones / Zone III–V
//! and taper cleanly to zero in specular highlights. Accelerated by 8-pixel ARMv7-A NEON
//! YUYV kernels.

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
}

impl GrainAlgorithm {
    pub const ALL: [Self; 8] = [
        Self::Off,
        Self::FastHashLuma,
        Self::OrganicHalide,
        Self::BlueNoiseDither,
        Self::HalideCoprime,
        Self::ColorDyeCloud,
        Self::TabularTGrain,
        Self::PrintScanGrain,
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
        }
    }
}

/// Fuji-style grain strength (`Off`, `Weak`, `Strong`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrainStrength {
    #[default]
    Off = 0,
    Weak = 1,
    Strong = 2,
    Extra = 3,
}

impl GrainStrength {
    pub const ALL: [Self; 4] = [Self::Off, Self::Weak, Self::Strong, Self::Extra];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Weak,
            2 => Self::Strong,
            3 => Self::Extra,
            _ => Self::Off,
        }
    }

    pub fn amplitude(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Weak => 11,
            Self::Strong => 22,
            Self::Extra => 32,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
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

/// Fast 2D integer hash returning a uniform signed value in `-128..=+127`.
#[inline(always)]
fn hash_2d_i8(x: u32, y_seed: u32) -> i32 {
    let mut h = x.wrapping_mul(0x9E37_79B1).wrapping_add(y_seed);
    h ^= h >> 15;
    h = h.wrapping_mul(0x27D4_EB2D);
    ((h >> 24) as i32) - 128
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

/// Single separable periodic `[1, 2, 1] / 4` isotropic 3×3 Gaussian blur pass over a `64×64` tile.
fn blur_64x64_pass(src: &[i16; 4096], tmp: &mut [i16; 4096], dst: &mut [i16; 4096]) {
    // Horizontal pass
    for y in 0..64 {
        let r = y * 64;
        for x in 0..64 {
            let l = src[r + ((x + 63) & 63)] as i32;
            let c = src[r + x] as i32;
            let ri = src[r + ((x + 1) & 63)] as i32;
            tmp[r + x] = ((l + (c << 1) + ri + 2) >> 2) as i16;
        }
    }
    // Vertical pass
    for y in 0..64 {
        let ru = ((y + 63) & 63) * 64;
        let rc = y * 64;
        let rd = ((y + 1) & 63) * 64;
        for x in 0..64 {
            let u = tmp[ru + x] as i32;
            let c = tmp[rc + x] as i32;
            let d = tmp[rd + x] as i32;
            dst[rc + x] = ((u + (c << 1) + d + 2) >> 2) as i16;
        }
    }
}

/// Builds a seamless `64×64` Fuji-grade periodic `i8` grain tile into `sc.out`.
/// All 3 algorithms use true Gaussian noise and isotropic `[1, 2, 1]` spatial filtering
/// (never `>> 1` pixel doubling and never repeating `8×8` checkerboards).
fn build_grain_tile_64x64_into(
    algo: GrainAlgorithm,
    size: GrainSize,
    seed: u32,
    sc: &mut GrainTileScratch,
) {
    let s = seed.wrapping_mul(0xC2B2_AE3D);
    for y in 0..64u32 {
        let r = (y as usize) * 64;
        for x in 0..64u32 {
            sc.g0[r + x as usize] = gauss_2d_i16(x, y, s);
        }
    }

    match (algo, size) {
        (GrainAlgorithm::Off, _) => {
            sc.out.fill(0);
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Small) => {
            // Crisp pure Gaussian micro-grain (Fuji Acros 100 style)
            for i in 0..4096 {
                sc.out[i] = ((sc.g0[i] as i32 * 3) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Large) => {
            // 1-pass isotropic Gaussian blur (variance-compensated) -> round ~1.5 px grain
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..4096 {
                sc.out[i] = ((sc.b1[i] as i32 * 3) >> 1).clamp(-127, 127) as i8;
            }
        }
        (
            GrainAlgorithm::OrganicHalide
            | GrainAlgorithm::HalideCoprime
            | GrainAlgorithm::ColorDyeCloud,
            GrainSize::Small,
        ) => {
            // 1-pass isotropic halide clumps blended with Gaussian micro-bite
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..4096 {
                let v = (sc.b1[i] as i32 * 5 + sc.g0[i] as i32) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (
            GrainAlgorithm::OrganicHalide
            | GrainAlgorithm::HalideCoprime
            | GrainAlgorithm::ColorDyeCloud,
            GrainSize::Large,
        ) => {
            // 2-pass isotropic silver-halide clumps + 1-pass structure (round ~2.4 px clumps, zero blocks)
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                let v = (sc.b2[i] as i32 * 7 + sc.b1[i] as i32 * 2) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Small) => {
            // True 64×64 high-pass blue noise: `gauss - blur1(gauss)` (silky, zero checkerboard!)
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..4096 {
                let hp = (sc.g0[i] as i32 - sc.b1[i] as i32) * 5;
                sc.out[i] = (hp >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Large) => {
            // Band-pass Difference-of-Gaussians (`blur1 - blur2`) -> smooth organic mid-freq blue noise
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                let dog = (sc.b1[i] as i32 - sc.b2[i] as i32) * 7;
                sc.out[i] = (dog >> 1).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TabularTGrain, GrainSize::Small) => {
            // Crisp T-grain: Gaussian core plus edge-sharpened high-pass bite.
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..4096 {
                let g = sc.g0[i] as i32;
                let hp = g - sc.b1[i] as i32;
                sc.out[i] = ((g * 2 + hp * 3) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TabularTGrain, GrainSize::Large) => {
            // Fine tabular clusters: keep crisp edges while softening the clump core.
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                let band = sc.b1[i] as i32 - sc.b2[i] as i32;
                sc.out[i] = ((sc.b1[i] as i32 + band * 3) >> 1).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::PrintScanGrain, GrainSize::Small) => {
            // Darkroom print/scan grain: clumped mid-frequency texture with density bite.
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                let clump = sc.b2[i] as i32;
                let edge = clump - sc.b1[i] as i32;
                let bite = if clump > 10 {
                    10
                } else if clump < -10 {
                    -10
                } else {
                    0
                };
                sc.out[i] = ((clump * 2 + edge * 2 + bite) >> 1).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::PrintScanGrain, GrainSize::Large) => {
            // Coarse scanner/print grain: 3-pass diffuse clump with compressed extremes.
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            blur_64x64_pass(&sc.b2, &mut sc.tmp, &mut sc.g0);
            for i in 0..4096 {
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
                sc.out[i] = ((v + s) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::FastHashLuma, GrainSize::Medium) => {
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..4096 {
                sc.out[i] =
                    ((((sc.g0[i] as i32) * 3 + sc.b1[i] as i32) * 2) >> 2).clamp(-127, 127) as i8;
            }
        }
        (
            GrainAlgorithm::OrganicHalide
            | GrainAlgorithm::HalideCoprime
            | GrainAlgorithm::ColorDyeCloud,
            GrainSize::Medium,
        ) => {
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                sc.out[i] =
                    ((sc.b1[i] as i32 * 5 + sc.b2[i] as i32 * 3) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::BlueNoiseDither, GrainSize::Medium) => {
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                let hp = sc.g0[i] as i32 - sc.b1[i] as i32;
                let dog = sc.b1[i] as i32 - sc.b2[i] as i32;
                sc.out[i] = ((hp * 3 + dog * 3) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::TabularTGrain, GrainSize::Medium) => {
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                let hp = sc.g0[i] as i32 - sc.b1[i] as i32;
                sc.out[i] = ((sc.b1[i] as i32 * 3 + hp * 2) >> 2).clamp(-127, 127) as i8;
            }
        }
        (GrainAlgorithm::PrintScanGrain, GrainSize::Medium) => {
            blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..4096 {
                let v = sc.b2[i] as i32 * 2 + sc.b1[i] as i32;
                sc.out[i] = (v >> 1).clamp(-127, 127) as i8;
            }
        }
    }
}

fn build_grain_tile_64x64(algo: GrainAlgorithm, size: GrainSize, seed: u32) -> [i8; 4096] {
    let mut sc = GrainTileScratch::zeroed();
    build_grain_tile_64x64_into(algo, size, seed, &mut sc);
    sc.out
}

/// Coprime secondary tile dimension (`gcd(64, 53) == 1` -> `3,392 × 3,392` px non-repeating period).
const COPRIME_N: usize = 53;
const COPRIME_LEN: usize = COPRIME_N * COPRIME_N;

/// Single separable periodic `[1, 2, 1] / 4` isotropic 3×3 Gaussian blur pass over a `53×53` tile.
fn blur_53x53_pass(src: &[i16], tmp: &mut [i16], dst: &mut [i16]) {
    for y in 0..COPRIME_N {
        let r = y * COPRIME_N;
        for x in 0..COPRIME_N {
            let xl = if x == 0 { COPRIME_N - 1 } else { x - 1 };
            let xr = if x + 1 == COPRIME_N { 0 } else { x + 1 };
            let l = src[r + xl] as i32;
            let c = src[r + x] as i32;
            let ri = src[r + xr] as i32;
            tmp[r + x] = ((l + (c << 1) + ri + 2) >> 2) as i16;
        }
    }
    for y in 0..COPRIME_N {
        let ru = (if y == 0 { COPRIME_N - 1 } else { y - 1 }) * COPRIME_N;
        let rc = y * COPRIME_N;
        let rd = (if y + 1 == COPRIME_N { 0 } else { y + 1 }) * COPRIME_N;
        for x in 0..COPRIME_N {
            let u = tmp[ru + x] as i32;
            let c = tmp[rc + x] as i32;
            let d = tmp[rd + x] as i32;
            dst[rc + x] = ((u + (c << 1) + d + 2) >> 2) as i16;
        }
    }
}

/// Builds a seamless `53×53` coprime silver-halide tile (decorrelated seed) into `sc.out[..COPRIME_LEN]`.
fn build_coprime_tile_53x53_into(size: GrainSize, seed: u32, sc: &mut GrainTileScratch) {
    let s = seed.wrapping_mul(0x9E37_79B1) ^ 0x5A5A_A5A5;
    for y in 0..COPRIME_N as u32 {
        let r = (y as usize) * COPRIME_N;
        for x in 0..COPRIME_N as u32 {
            sc.g0[r + x as usize] = gauss_2d_i16(x, y, s);
        }
    }
    match size {
        GrainSize::Small => {
            blur_53x53_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            for i in 0..COPRIME_LEN {
                let v = (sc.b1[i] as i32 * 5 + sc.g0[i] as i32) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        GrainSize::Medium => {
            blur_53x53_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_53x53_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..COPRIME_LEN {
                let v = (sc.b1[i] as i32 * 5 + sc.b2[i] as i32 * 3) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
        GrainSize::Large => {
            blur_53x53_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
            blur_53x53_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
            for i in 0..COPRIME_LEN {
                let v = (sc.b2[i] as i32 * 7 + sc.b1[i] as i32 * 2) >> 2;
                sc.out[i] = v.clamp(-127, 127) as i8;
            }
        }
    }
}

fn build_coprime_tile_53x53(size: GrainSize, seed: u32) -> [i8; COPRIME_LEN] {
    let mut sc = GrainTileScratch::zeroed();
    build_coprime_tile_53x53_into(size, seed, &mut sc);
    let mut tile = [0i8; COPRIME_LEN];
    tile.copy_from_slice(&sc.out[..COPRIME_LEN]);
    tile
}

/// Builds a softer (`2`-pass isotropic blurred) `64×64` chroma dye-cloud tile (`U` layer) into `sc.out`.
fn build_dye_chroma_64x64_into(size: GrainSize, seed: u32, sc: &mut GrainTileScratch) {
    let s = seed.wrapping_mul(0x27D4_EB2D) ^ 0x3C6E_F372;
    for y in 0..64u32 {
        let r = (y as usize) * 64;
        for x in 0..64u32 {
            sc.g0[r + x as usize] = gauss_2d_i16(x, y, s);
        }
    }
    blur_64x64_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
    blur_64x64_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
    for i in 0..4096 {
        let v = match size {
            GrainSize::Large => (sc.b2[i] as i32 * 5) >> 1,
            GrainSize::Medium => (sc.b2[i] as i32 * 9) >> 2,
            GrainSize::Small => sc.b2[i] as i32 * 2,
        };
        sc.out[i] = v.clamp(-127, 127) as i8;
    }
}

fn build_dye_chroma_64x64(size: GrainSize, seed: u32) -> [i8; 4096] {
    let mut sc = GrainTileScratch::zeroed();
    build_dye_chroma_64x64_into(size, seed, &mut sc);
    sc.out
}

/// Builds a softer (`2`-pass isotropic blurred) `53×53` chroma dye-cloud tile (`V` layer) into `sc.out[..COPRIME_LEN]`.
fn build_dye_chroma_53x53_into(size: GrainSize, seed: u32, sc: &mut GrainTileScratch) {
    let s = seed.wrapping_mul(0x1656_67B1) ^ 0xA5A5_5A5A;
    for y in 0..COPRIME_N as u32 {
        let r = (y as usize) * COPRIME_N;
        for x in 0..COPRIME_N as u32 {
            sc.g0[r + x as usize] = gauss_2d_i16(x, y, s);
        }
    }
    blur_53x53_pass(&sc.g0, &mut sc.tmp, &mut sc.b1);
    blur_53x53_pass(&sc.b1, &mut sc.tmp, &mut sc.b2);
    for i in 0..COPRIME_LEN {
        let v = match size {
            GrainSize::Large => (sc.b2[i] as i32 * 5) >> 1,
            GrainSize::Medium => (sc.b2[i] as i32 * 9) >> 2,
            GrainSize::Small => sc.b2[i] as i32 * 2,
        };
        sc.out[i] = v.clamp(-127, 127) as i8;
    }
}

fn build_dye_chroma_53x53(size: GrainSize, seed: u32) -> [i8; COPRIME_LEN] {
    let mut sc = GrainTileScratch::zeroed();
    build_dye_chroma_53x53_into(size, seed, &mut sc);
    let mut tile = [0i8; COPRIME_LEN];
    tile.copy_from_slice(&sc.out[..COPRIME_LEN]);
    tile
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

#[inline(always)]
fn add_delta_u8(val: u8, g: i32, scale_lut: &[u16; 256]) -> u8 {
    // SAFETY: `val` is `u8` (0..=255), always in bounds of `scale_lut: [u16; 256]`.
    let scale = unsafe { *scale_lut.get_unchecked(val as usize) } as i32;
    (val as i32 + ((g * scale) >> 11)).clamp(0, 255) as u8
}

/// ARMv7-A NEON 8-pixel (16-byte YUYV) luminance-weighted film grain kernel.
///
/// Computes exact highlight-clean parabolic film density `bell(Y) = (Y * (255 - Y)) >> 6`,
/// scales 8 signed `i8` grain samples by `amp`, saturates `Y + delta` to `[0, 255]`, and
/// preserves chroma `UV` untouched. Uses only caller-saved `d0..d7` (soft-float C-ABI safe).
///
/// # Safety
/// - `yuyv_ptr` must point to at least 16 writable bytes.
/// - `noise_ptr` must point to at least 8 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_8px_neon(yuyv_ptr: *mut u8, noise_ptr: *const i8, amp: i32) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1}}, [{yuyv}]",
        "vld1.8 {{d2}}, [{noise}]",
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
        noise = in(reg) noise_ptr,
        amp = in(reg) amp,
        options(nostack),
    );
}

/// ARMv7-A NEON 16-pixel (32-byte YUYV) unrolled highlight-clean parabolic film grain kernel
/// (`FastHashLuma`, `OrganicHalide`, `BlueNoiseDither`). Uses only caller-saved `q0..q3`, `q8..q12`.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 32 writable bytes.
/// - `noise_ptr` must point to at least 16 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_16px_neon(yuyv_ptr: *mut u8, noise_ptr: *const i8, amp: i32) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1, d2, d3}}, [{yuyv}]", // q0 = 16 Y, q1 = 16 UV
        "vld1.8 {{q8}}, [{noise}]",            // q8 = 16 signed i8 grain
        "vdup.8 d24, {amp}",
        "vmvn q9, q0",                         // q9 = 16 (255 - Y)
        // --- Lower 8 pixels (d0) ---
        "vmull.u8 q2, d0, d18",
        "vshr.u16 q2, q2, #6",
        "vshl.i16 q2, q2, #7",
        "vmull.s8 q3, d16, d24",
        "vqdmulh.s16 q3, q3, q2",
        "vshr.s16 q3, q3, #7",
        "vmovl.u8 q2, d0",
        "vadd.i16 q2, q2, q3",
        "vqmovun.s16 d0, q2",
        // --- Upper 8 pixels (d1) ---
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
        noise = in(reg) noise_ptr,
        amp = in(reg) amp,
        options(nostack),
    );
}

/// Applies a pre-doubled 128-byte periodic signed `i8` noise row across a YUYV scanline using
/// 16-pixel ARMv7-A NEON (zero per-row stack copies).
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline]
fn apply_periodic_64_row_yuyv_neon(row: &mut [u8], doubled: &[i8; 128], x_phase: usize, amp: i32) {
    let mut off = 0usize;
    let mut tx = x_phase & 63;
    let n32 = row.len() & !31;
    while off < n32 {
        // SAFETY: `off + 32 <= row.len()` and `tx + 16 <= 79 < 128`.
        unsafe {
            apply_grain_yuyv_16px_neon(row.as_mut_ptr().add(off), doubled.as_ptr().add(tx), amp);
        }
        off += 32;
        tx = (tx + 16) & 63;
    }
    let n16 = row.len() & !15;
    if off < n16 {
        // SAFETY: `off + 16 <= row.len()` and `tx + 8 <= 71 < 128`.
        unsafe {
            apply_grain_yuyv_8px_neon(row.as_mut_ptr().add(off), doubled.as_ptr().add(tx), amp);
        }
        off += 16;
        tx = (tx + 8) & 63;
    }
    if off < row.len() {
        let scale_lut = build_luma_scale_lut(amp);
        for (p, pair) in row[off..].chunks_exact_mut(4).enumerate() {
            let i0 = (tx + p * 2) & 63;
            pair[0] = add_delta_u8(pair[0], doubled[i0] as i32, &scale_lut);
            pair[2] = add_delta_u8(pair[2], doubled[(i0 + 1) & 63] as i32, &scale_lut);
        }
    }
}

/// ARMv7-A NEON 16-pixel (32-byte YUYV) unrolled dual-coprime (`64×64` + `53×53`) silver-halide
/// kernel with asymmetric Zone III–V negative-film density curve.
///
/// Uses `vld2.8 {d0, d1, d2, d3}` (32-byte deinterleaving load) and 128-bit Q-register ops
/// across caller-saved `q0..q3`, `q8..q15` (zero callee-saved `q4..q7` touched). Lane math is
/// formally verified overflow-free and highlight/shadow-clean in `formal/Gm1Formal/GrainNeon.lean`.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 32 writable bytes.
/// - `n64_ptr` and `n53_ptr` must each point to at least 16 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_16px_coprime_neon(
    yuyv_ptr: *mut u8,
    n64_ptr: *const i8,
    n53_ptr: *const i8,
    amp_coprime: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1, d2, d3}}, [{yuyv}]", // q0 = 16 Y, q1 = 16 UV
        "vld1.8 {{q8}}, [{n64}]",              // q8 = 16 n64
        "vld1.8 {{q9}}, [{n53}]",              // q9 = 16 n53
        "vhadd.s8 q8, q8, q9",                 // q8 = 16 averaged grain bytes
        "vdup.8 d24, {amp}",
        "vmvn q9, q0",                         // q9 = 16 inv = 255 - Y
        "vshr.u8 q10, q9, #1",
        "vmov.u8 q11, #64",
        "vadd.u8 q10, q10, q11",               // q10 = 16 factor = (inv>>1) + 64
        // --- Lower 8 pixels (d0) ---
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
        // --- Upper 8 pixels (d1) ---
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
        n64 = in(reg) n64_ptr,
        n53 = in(reg) n53_ptr,
        amp = in(reg) amp_coprime,
        options(nostack),
    );
}

/// ARMv7-A NEON 8-pixel (16-byte YUYV) dual-coprime (`64×64` + `53×53`) silver-halide kernel
/// (used for the final 8-pixel remainder when scanline width is not a multiple of 16).
///
/// # Safety
/// - `yuyv_ptr` must point to at least 16 writable bytes.
/// - `n64_ptr` and `n53_ptr` must each point to at least 8 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_8px_coprime_neon(
    yuyv_ptr: *mut u8,
    n64_ptr: *const i8,
    n53_ptr: *const i8,
    amp_coprime: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1}}, [{yuyv}]",
        "vld1.8 {{d2}}, [{n64}]",
        "vld1.8 {{d3}}, [{n53}]",
        "vhadd.s8 d2, d2, d3",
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
        n64 = in(reg) n64_ptr,
        n53 = in(reg) n53_ptr,
        amp = in(reg) amp_coprime,
        options(nostack),
    );
}

/// ARMv7-A NEON 16-pixel (32-byte YUYV) unrolled true 3-layer color negative emulsion kernel:
/// coprime silver-halide luma + softer, weakly correlated chroma (`U`/`V`) dye-cloud offsets
/// interleaved in-register via `vzip.8` and weighted by the asymmetric Zone III–V density curve.
///
/// Uses only caller-saved `q0..q3`, `q8..q15` (zero `q4..q7` touched). Lane math is formally
/// verified in `formal/Gm1Formal/GrainNeon.lean`.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 32 writable bytes.
/// - `n64_ptr` and `n53_ptr` must each point to at least 16 readable `i8` bytes.
/// - `u_ptr` and `v_ptr` must each point to at least 8 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_16px_dye_neon(
    yuyv_ptr: *mut u8,
    n64_ptr: *const i8,
    n53_ptr: *const i8,
    u_ptr: *const i8,
    v_ptr: *const i8,
    amp_luma: i32,
    amp_chroma: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1, d2, d3}}, [{yuyv}]", // q0 = 16 Y, q1 = 16 UV
        "vld1.8 {{q8}}, [{n64}]",              // q8 = 16 n64
        "vld1.8 {{q9}}, [{n53}]",              // q9 = 16 n53
        "vhadd.s8 q8, q8, q9",                 // q8 = 16 averaged luma grain
        "vld1.8 {{d26}}, [{u_p}]",             // d26 = 8 U grain bytes
        "vld1.8 {{d27}}, [{v_p}]",             // d27 = 8 V grain bytes
        "vzip.8 d26, d27",                     // q13 = 16 interleaved UV grain bytes
        "vdup.8 d24, {amp_l}",
        "vdup.8 d25, {amp_c}",
        "vmvn q9, q0",                         // q9 = 16 inv = 255 - Y
        "vshr.u8 q10, q9, #1",
        "vmov.u8 q11, #64",
        "vadd.u8 q10, q10, q11",               // q10 = 16 factor = (inv>>1) + 64
        // --- Lower 8 pixels: luma (d0) + chroma (d2) ---
        "vmull.s8 q2, d16, d24",
        "vmull.u8 q3, d0, d18",
        "vshr.u16 q3, q3, #6",
        "vmovl.u8 q11, d20",
        "vmul.u16 q3, q3, q11",
        "vshr.u16 q3, q3, #7",
        "vshl.i16 q3, q3, #6",                 // q3 = asym << 6 (reused for chroma)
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
        // --- Upper 8 pixels: luma (d1) + chroma (d3) ---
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
        n64 = in(reg) n64_ptr,
        n53 = in(reg) n53_ptr,
        u_p = in(reg) u_ptr,
        v_p = in(reg) v_ptr,
        amp_l = in(reg) amp_luma,
        amp_c = in(reg) amp_chroma,
        options(nostack),
    );
}

/// ARMv7-A NEON 8-pixel (16-byte YUYV) true 3-layer color negative emulsion kernel:
/// coprime silver-halide luma + softer, weakly correlated chroma (`U`/`V`) dye-cloud offsets
/// interleaved in-register via `vzip.8` and weighted by the asymmetric Zone III–V density curve.
///
/// # Safety
/// - `yuyv_ptr` must point to at least 16 writable bytes.
/// - `n64_ptr` and `n53_ptr` must each point to at least 8 readable `i8` bytes.
/// - `u_ptr` and `v_ptr` must each point to at least 4 readable `i8` bytes.
#[cfg(all(target_arch = "arm", target_os = "none"))]
#[inline(always)]
unsafe fn apply_grain_yuyv_8px_dye_neon(
    yuyv_ptr: *mut u8,
    n64_ptr: *const i8,
    n53_ptr: *const i8,
    u_ptr: *const i8,
    v_ptr: *const i8,
    amp_luma: i32,
    amp_chroma: i32,
) {
    core::arch::asm!(
        ".fpu neon",
        "vld2.8 {{d0, d1}}, [{yuyv}]",
        "vld1.8 {{d2}}, [{n64}]",
        "vld1.8 {{d3}}, [{n53}]",
        "vhadd.s8 d2, d2, d3",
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
        "vld1.32 {{d2[0]}}, [{u_p}]",
        "vld1.32 {{d3[0]}}, [{v_p}]",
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
        n64 = in(reg) n64_ptr,
        n53 = in(reg) n53_ptr,
        u_p = in(reg) u_ptr,
        v_p = in(reg) v_ptr,
        amp_l = in(reg) amp_luma,
        amp_c = in(reg) amp_chroma,
        options(nostack),
    );
}

/// Static `#![no_std]` pre-doubled grain tile cache in `.bss` (`LUT_ARENA`, `27 KiB`) so
/// consecutive live-view frames and every scanline pay **zero** per-row stack `memcpy` overhead.
#[cfg(all(target_arch = "arm", target_os = "none"))]
struct GrainTileCache {
    valid: bool,
    algo: u8,
    size: u8,
    seed: u32,
    tile64_x2: [[i8; 128]; 64],
    tile53_x2: [[i8; COPRIME_N * 2]; COPRIME_N],
    chroma_u64_x2: [[i8; 128]; 64],
    chroma_v53_x2: [[i8; COPRIME_N * 2]; COPRIME_N],
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
static mut GRAIN_CACHE: GrainTileCache = GrainTileCache {
    valid: false,
    algo: 0,
    size: 0,
    seed: 0,
    tile64_x2: [[0; 128]; 64],
    tile53_x2: [[0; COPRIME_N * 2]; COPRIME_N],
    chroma_u64_x2: [[0; 128]; 64],
    chroma_v53_x2: [[0; COPRIME_N * 2]; COPRIME_N],
};

#[cfg(all(target_arch = "arm", target_os = "none"))]
fn fill_doubled_64(src: &[i8], dst: &mut [[i8; 128]; 64]) {
    for y in 0..64 {
        let row = &src[y * 64..y * 64 + 64];
        dst[y][..64].copy_from_slice(row);
        dst[y][64..].copy_from_slice(row);
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
fn fill_doubled_53(src: &[i8], dst: &mut [[i8; COPRIME_N * 2]; COPRIME_N]) {
    for y in 0..COPRIME_N {
        let row = &src[y * COPRIME_N..y * COPRIME_N + COPRIME_N];
        dst[y][..COPRIME_N].copy_from_slice(row);
        dst[y][COPRIME_N..].copy_from_slice(row);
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
        build_grain_tile_64x64_into(cfg.algo, cfg.size, cfg.seed, sc);
        fill_doubled_64(&sc.out, &mut cache.tile64_x2);
        if matches!(
            cfg.algo,
            GrainAlgorithm::HalideCoprime | GrainAlgorithm::ColorDyeCloud
        ) {
            build_coprime_tile_53x53_into(cfg.size, cfg.seed, sc);
            fill_doubled_53(&sc.out[..COPRIME_LEN], &mut cache.tile53_x2);
        }
        if cfg.algo == GrainAlgorithm::ColorDyeCloud {
            build_dye_chroma_64x64_into(cfg.size, cfg.seed, sc);
            fill_doubled_64(&sc.out, &mut cache.chroma_u64_x2);
            build_dye_chroma_53x53_into(cfg.size, cfg.seed, sc);
            fill_doubled_53(&sc.out[..COPRIME_LEN], &mut cache.chroma_v53_x2);
        }
        cache.algo = a;
        cache.size = s;
        cache.seed = cfg.seed;
        cache.valid = true;
    }
    &*core::ptr::addr_of!(GRAIN_CACHE)
}

/// Applies dual-coprime (`64×64` + `53×53`) luma grain (and optional chroma dye clouds) to a YUYV
/// buffer using 16-pixel ARMv7-A NEON (or scalar host path).
fn apply_coprime_or_dye_yuyv(
    yuyv: &mut [u8],
    width: usize,
    height: usize,
    cfg: GrainConfig,
    amp: i32,
) {
    let row_bytes = width * 2;
    let is_dye = cfg.algo == GrainAlgorithm::ColorDyeCloud;
    let amp_coprime = (amp * 11) >> 3;
    let amp_chroma = (amp >> 2).max(2);

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    let Some(mut lease) = crate::scratch::Lease::acquire() else {
        return;
    };
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    let (tile64_x2, tile53_x2, chroma_u64_x2, chroma_v53_x2) = {
        let c = unsafe { cached_grain_tiles(cfg, &mut lease) };
        (
            &c.tile64_x2,
            &c.tile53_x2,
            &c.chroma_u64_x2,
            &c.chroma_v53_x2,
        )
    };

    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    let tile64_owned = build_grain_tile_64x64(cfg.algo, cfg.size, cfg.seed);
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    let tile53_owned = build_coprime_tile_53x53(cfg.size, cfg.seed);
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    let (tile64, tile53) = (&tile64_owned, &tile53_owned);

    if is_dye {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        apply_dye_yuyv_inner_neon(
            yuyv,
            row_bytes,
            height,
            tile64_x2,
            tile53_x2,
            chroma_u64_x2,
            chroma_v53_x2,
            amp_coprime,
            amp_chroma,
        );
        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        {
            let chroma_u64 = build_dye_chroma_64x64(cfg.size, cfg.seed);
            let chroma_v53 = build_dye_chroma_53x53(cfg.size, cfg.seed);
            apply_dye_yuyv_inner(
                yuyv,
                row_bytes,
                height,
                tile64,
                tile53,
                &chroma_u64,
                &chroma_v53,
                amp_coprime,
                amp_chroma,
            );
        }
        return;
    }

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        let mut y53 = 0usize;
        for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
            let d64 = &tile64_x2[y & 63];
            let d53 = &tile53_x2[y53];
            y53 += 1;
            if y53 == COPRIME_N {
                y53 = 0;
            }

            let mut off = 0usize;
            let mut tx64 = 0usize;
            let mut tx53 = 0usize;
            let n32 = row.len() & !31;
            while off < n32 {
                // SAFETY: `off + 32 <= row.len()`, `tx64 + 16 <= 79 < 128`, `tx53 + 16 <= 68 < 106`.
                unsafe {
                    apply_grain_yuyv_16px_coprime_neon(
                        row.as_mut_ptr().add(off),
                        d64.as_ptr().add(tx64),
                        d53.as_ptr().add(tx53),
                        amp_coprime,
                    );
                }
                off += 32;
                tx64 = (tx64 + 16) & 63;
                tx53 += 16;
                if tx53 >= COPRIME_N {
                    tx53 -= COPRIME_N;
                }
            }
            let n16 = row.len() & !15;
            if off < n16 {
                // SAFETY: `off + 16 <= row.len()`, `tx64 + 8 <= 71 < 128`, `tx53 + 8 <= 60 < 106`.
                unsafe {
                    apply_grain_yuyv_8px_coprime_neon(
                        row.as_mut_ptr().add(off),
                        d64.as_ptr().add(tx64),
                        d53.as_ptr().add(tx53),
                        amp_coprime,
                    );
                }
                off += 16;
                tx64 = (tx64 + 8) & 63;
                tx53 += 8;
                if tx53 >= COPRIME_N {
                    tx53 -= COPRIME_N;
                }
            }
            if off < row.len() {
                let scale_lut = build_asymmetric_film_lut(amp_coprime);
                for pair in row[off..].chunks_exact_mut(4) {
                    let g0 = (d64[tx64] as i32 + d53[tx53] as i32) >> 1;
                    let g1 = (d64[tx64 + 1] as i32 + d53[tx53 + 1] as i32) >> 1;
                    pair[0] = add_delta_u8(pair[0], g0, &scale_lut);
                    pair[2] = add_delta_u8(pair[2], g1, &scale_lut);
                    tx64 = (tx64 + 2) & 63;
                    tx53 += 2;
                    if tx53 >= COPRIME_N {
                        tx53 -= COPRIME_N;
                    }
                }
            }
        }
    }

    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let scale_lut = build_asymmetric_film_lut(amp_coprime);
        let mut y53 = 0usize;
        for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
            let r64 = &tile64[(y & 63) * 64..(y & 63) * 64 + 64];
            let r53 = &tile53[y53 * COPRIME_N..y53 * COPRIME_N + COPRIME_N];
            y53 += 1;
            if y53 == COPRIME_N {
                y53 = 0;
            }
            let mut tx64 = 0usize;
            let mut tx53 = 0usize;
            for pair in row.chunks_exact_mut(4) {
                let tx64_1 = (tx64 + 1) & 63;
                let tx53_1 = if tx53 + 1 == COPRIME_N { 0 } else { tx53 + 1 };
                let g0 = (r64[tx64] as i32 + r53[tx53] as i32) >> 1;
                let g1 = (r64[tx64_1] as i32 + r53[tx53_1] as i32) >> 1;
                pair[0] = add_delta_u8(pair[0], g0, &scale_lut);
                pair[2] = add_delta_u8(pair[2], g1, &scale_lut);
                tx64 = (tx64 + 2) & 63;
                tx53 += 2;
                if tx53 >= COPRIME_N {
                    tx53 -= COPRIME_N;
                }
            }
        }
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
#[allow(clippy::too_many_arguments)]
fn apply_dye_yuyv_inner_neon(
    yuyv: &mut [u8],
    row_bytes: usize,
    height: usize,
    tile64_x2: &[[i8; 128]; 64],
    tile53_x2: &[[i8; COPRIME_N * 2]; COPRIME_N],
    chroma_u64_x2: &[[i8; 128]; 64],
    chroma_v53_x2: &[[i8; COPRIME_N * 2]; COPRIME_N],
    amp_coprime: i32,
    amp_chroma: i32,
) {
    let mut y53 = 0usize;
    for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let d64 = &tile64_x2[y & 63];
        let du64 = &chroma_u64_x2[y & 63];
        let d53 = &tile53_x2[y53];
        let dv53 = &chroma_v53_x2[y53];
        y53 += 1;
        if y53 == COPRIME_N {
            y53 = 0;
        }

        let mut off = 0usize;
        let mut tx64 = 0usize;
        let mut tx53 = 0usize;
        let n32 = row.len() & !31;
        while off < n32 {
            // SAFETY: `off + 32 <= row.len()`, `tx64 + 16 <= 79 < 128`, `tx53 + 16 <= 68 < 106`.
            unsafe {
                apply_grain_yuyv_16px_dye_neon(
                    row.as_mut_ptr().add(off),
                    d64.as_ptr().add(tx64),
                    d53.as_ptr().add(tx53),
                    du64.as_ptr().add(tx64),
                    dv53.as_ptr().add(tx53),
                    amp_coprime,
                    amp_chroma,
                );
            }
            off += 32;
            tx64 = (tx64 + 16) & 63;
            tx53 += 16;
            if tx53 >= COPRIME_N {
                tx53 -= COPRIME_N;
            }
        }
        let n16 = row.len() & !15;
        if off < n16 {
            // SAFETY: `off + 16 <= row.len()`, `tx64 + 8 < 128`, `tx53 + 8 < 106`.
            unsafe {
                apply_grain_yuyv_8px_dye_neon(
                    row.as_mut_ptr().add(off),
                    d64.as_ptr().add(tx64),
                    d53.as_ptr().add(tx53),
                    du64.as_ptr().add(tx64),
                    dv53.as_ptr().add(tx53),
                    amp_coprime,
                    amp_chroma,
                );
            }
            off += 16;
            tx64 = (tx64 + 8) & 63;
            tx53 += 8;
            if tx53 >= COPRIME_N {
                tx53 -= COPRIME_N;
            }
        }
        if off < row.len() {
            let scale_y = build_asymmetric_film_lut(amp_coprime);
            let scale_c = build_asymmetric_film_lut(amp_chroma);
            for pair in row[off..].chunks_exact_mut(4) {
                let y0 = pair[0];
                let y1 = pair[2];
                let g0 = (d64[tx64] as i32 + d53[tx53] as i32) >> 1;
                let g1 = (d64[tx64 + 1] as i32 + d53[tx53 + 1] as i32) >> 1;
                pair[0] = add_delta_u8(y0, g0, &scale_y);
                pair[2] = add_delta_u8(y1, g1, &scale_y);
                let cu = ((du64[tx64] as i32) * (scale_c[y0 as usize] as i32)) >> 11;
                let cv = ((dv53[tx53] as i32) * (scale_c[y1 as usize] as i32)) >> 11;
                pair[1] = (pair[1] as i32 + cu).clamp(0, 255) as u8;
                pair[3] = (pair[3] as i32 + cv).clamp(0, 255) as u8;
                tx64 = (tx64 + 2) & 63;
                tx53 += 2;
                if tx53 >= COPRIME_N {
                    tx53 -= COPRIME_N;
                }
            }
        }
    }
}

#[cfg(not(all(target_arch = "arm", target_os = "none")))]
#[allow(clippy::too_many_arguments)]
fn apply_dye_yuyv_inner(
    yuyv: &mut [u8],
    row_bytes: usize,
    height: usize,
    tile64: &[i8; 4096],
    tile53: &[i8; COPRIME_LEN],
    chroma_u64: &[i8; 4096],
    chroma_v53: &[i8; COPRIME_LEN],
    amp_coprime: i32,
    amp_chroma: i32,
) {
    {
        let scale_y = build_asymmetric_film_lut(amp_coprime);
        let scale_c = build_asymmetric_film_lut(amp_chroma);
        let mut y53 = 0usize;
        for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
            let b64 = (y & 63) * 64;
            let r64 = &tile64[b64..b64 + 64];
            let ru64 = &chroma_u64[b64..b64 + 64];
            let b53 = y53 * COPRIME_N;
            let r53 = &tile53[b53..b53 + COPRIME_N];
            let rv53 = &chroma_v53[b53..b53 + COPRIME_N];
            y53 += 1;
            if y53 == COPRIME_N {
                y53 = 0;
            }
            let mut tx64 = 0usize;
            let mut tx53 = 0usize;
            for pair in row.chunks_exact_mut(4) {
                let tx64_1 = (tx64 + 1) & 63;
                let tx53_1 = if tx53 + 1 == COPRIME_N { 0 } else { tx53 + 1 };
                let y0 = pair[0];
                let y1 = pair[2];
                let g0 = (r64[tx64] as i32 + r53[tx53] as i32) >> 1;
                let g1 = (r64[tx64_1] as i32 + r53[tx53_1] as i32) >> 1;
                pair[0] = add_delta_u8(y0, g0, &scale_y);
                pair[2] = add_delta_u8(y1, g1, &scale_y);
                let cu = ((ru64[tx64] as i32) * (scale_c[y0 as usize] as i32)) >> 11;
                let cv = ((rv53[tx53] as i32) * (scale_c[y1 as usize] as i32)) >> 11;
                pair[1] = (pair[1] as i32 + cu).clamp(0, 255) as u8;
                pair[3] = (pair[3] as i32 + cv).clamp(0, 255) as u8;
                tx64 = (tx64 + 2) & 63;
                tx53 += 2;
                if tx53 >= COPRIME_N {
                    tx53 -= COPRIME_N;
                }
            }
        }
    }
}

/// Applies Fuji-style luminance-weighted film grain in-place to a packed YUYV (`YUV422`) buffer.
/// Operates directly on the Y (and for `ColorDyeCloud`, UV) channel, accelerated by 8-pixel ARMv7-A NEON.
pub fn apply_grain_yuyv(yuyv: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width < 2 || height == 0 {
        return;
    }
    if matches!(
        cfg.algo,
        GrainAlgorithm::HalideCoprime | GrainAlgorithm::ColorDyeCloud
    ) {
        apply_coprime_or_dye_yuyv(yuyv, width, height, cfg, amp);
        return;
    }
    let row_bytes = width * 2;

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return;
        };
        let tile_x2 = &unsafe { cached_grain_tiles(cfg, &mut lease) }.tile64_x2;
        for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
            let x_phase = ((y >> 6) * 23) & 63;
            apply_periodic_64_row_yuyv_neon(row, &tile_x2[y & 63], x_phase, amp);
        }
        return;
    }

    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let tile = build_grain_tile_64x64(cfg.algo, cfg.size, cfg.seed);
        let scale_lut = build_luma_scale_lut(amp);
        for (y, row) in yuyv.chunks_exact_mut(row_bytes).take(height).enumerate() {
            let tile_row = &tile[(y & 63) * 64..(y & 63) * 64 + 64];
            let x_phase = ((y >> 6) * 23) & 63;
            for (p, pair) in row.chunks_exact_mut(4).enumerate() {
                let tx0 = (p * 2 + x_phase) & 63;
                let tx1 = (tx0 + 1) & 63;
                // SAFETY: `tx0, tx1` masked to `0..64`, `tile_row.len() == 64`.
                let (g0, g1) = unsafe {
                    (
                        *tile_row.get_unchecked(tx0) as i32,
                        *tile_row.get_unchecked(tx1) as i32,
                    )
                };
                pair[0] = add_delta_u8(pair[0], g0, &scale_lut);
                pair[2] = add_delta_u8(pair[2], g1, &scale_lut);
            }
        }
    }
}

/// Applies Fuji-style / analog film grain in-place to an interleaved RGB888 buffer.
pub fn apply_grain_rgb8(rgb: &mut [u8], width: usize, height: usize, cfg: GrainConfig) {
    let amp = cfg.strength.amplitude();
    if cfg.algo == GrainAlgorithm::Off || amp == 0 || width == 0 || height == 0 {
        return;
    }
    let row_bytes = width * 3;
    let tile64 = build_grain_tile_64x64(cfg.algo, cfg.size, cfg.seed);

    if matches!(
        cfg.algo,
        GrainAlgorithm::HalideCoprime | GrainAlgorithm::ColorDyeCloud
    ) {
        let amp_coprime = (amp * 11) >> 3;
        let scale_y = build_asymmetric_film_lut(amp_coprime);
        let tile53 = build_coprime_tile_53x53(cfg.size, cfg.seed);
        if cfg.algo == GrainAlgorithm::ColorDyeCloud {
            let amp_chroma = (amp >> 2).max(2);
            let scale_c = build_asymmetric_film_lut(amp_chroma);
            let chroma_u64 = build_dye_chroma_64x64(cfg.size, cfg.seed);
            let chroma_v53 = build_dye_chroma_53x53(cfg.size, cfg.seed);
            let mut y53 = 0usize;
            for (y, row) in rgb.chunks_exact_mut(row_bytes).take(height).enumerate() {
                let b64 = (y & 63) * 64;
                let r64 = &tile64[b64..b64 + 64];
                let ru64 = &chroma_u64[b64..b64 + 64];
                let b53 = y53 * COPRIME_N;
                let r53 = &tile53[b53..b53 + COPRIME_N];
                let rv53 = &chroma_v53[b53..b53 + COPRIME_N];
                y53 += 1;
                if y53 == COPRIME_N {
                    y53 = 0;
                }
                let mut tx53 = 0usize;
                for (x, px) in row.chunks_exact_mut(3).enumerate() {
                    let tx64 = x & 63;
                    let luma =
                        ((px[0] as u16 * 54 + px[1] as u16 * 183 + px[2] as u16 * 19) >> 8) as u8;
                    let g = (r64[tx64] as i32 + r53[tx53] as i32) >> 1;
                    let dy = (g * scale_y[luma as usize] as i32) >> 11;
                    let du = (ru64[tx64] as i32 * scale_c[luma as usize] as i32) >> 11;
                    let dv = (rv53[tx53] as i32 * scale_c[luma as usize] as i32) >> 11;
                    let dr = dy + dv;
                    let dg = dy - ((du + dv) >> 2);
                    let db = dy + ((du * 5) >> 2);
                    px[0] = (px[0] as i32 + dr).clamp(0, 255) as u8;
                    px[1] = (px[1] as i32 + dg).clamp(0, 255) as u8;
                    px[2] = (px[2] as i32 + db).clamp(0, 255) as u8;
                    tx53 += 1;
                    if tx53 == COPRIME_N {
                        tx53 = 0;
                    }
                }
            }
        } else {
            let mut y53 = 0usize;
            for (y, row) in rgb.chunks_exact_mut(row_bytes).take(height).enumerate() {
                let r64 = &tile64[(y & 63) * 64..(y & 63) * 64 + 64];
                let r53 = &tile53[y53 * COPRIME_N..y53 * COPRIME_N + COPRIME_N];
                y53 += 1;
                if y53 == COPRIME_N {
                    y53 = 0;
                }
                let mut tx53 = 0usize;
                for (x, px) in row.chunks_exact_mut(3).enumerate() {
                    let luma =
                        ((px[0] as u16 * 54 + px[1] as u16 * 183 + px[2] as u16 * 19) >> 8) as u8;
                    let g = (r64[x & 63] as i32 + r53[tx53] as i32) >> 1;
                    let delta = (g * scale_y[luma as usize] as i32) >> 11;
                    px[0] = (px[0] as i32 + delta).clamp(0, 255) as u8;
                    px[1] = (px[1] as i32 + delta).clamp(0, 255) as u8;
                    px[2] = (px[2] as i32 + delta).clamp(0, 255) as u8;
                    tx53 += 1;
                    if tx53 == COPRIME_N {
                        tx53 = 0;
                    }
                }
            }
        }
        return;
    }

    let scale_lut = build_luma_scale_lut(amp);
    for (y, row) in rgb.chunks_exact_mut(row_bytes).take(height).enumerate() {
        let tile_row = &tile64[(y & 63) * 64..(y & 63) * 64 + 64];
        let x_phase = ((y >> 6) * 23) & 63;
        for (x, px) in row.chunks_exact_mut(3).enumerate() {
            let luma = ((px[0] as u16 * 54 + px[1] as u16 * 183 + px[2] as u16 * 19) >> 8) as u8;
            // SAFETY: `(x + x_phase) & 63 < 64` and `luma <= 255`.
            let (g, scale) = unsafe {
                (
                    *tile_row.get_unchecked((x + x_phase) & 63) as i32,
                    *scale_lut.get_unchecked(luma as usize) as i32,
                )
            };
            let delta = (g * scale) >> 11;
            px[0] = (px[0] as i32 + delta).clamp(0, 255) as u8;
            px[1] = (px[1] as i32 + delta).clamp(0, 255) as u8;
            px[2] = (px[2] as i32 + delta).clamp(0, 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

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
            assert!(rgb.chunks_exact(3).all(|p| p[0] == p[1] && p[1] == p[2]));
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
                if algo != GrainAlgorithm::ColorDyeCloud {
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
}
