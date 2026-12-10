#![no_std]

//! `#![no_std]` 3D `.cube` parser, 1D + hardware residual solver, and NEON Q12 tetrahedral interpolator.

/// Default static LUT arena budget (1 MiB), zero dynamic heap allocation.
pub const MAX_LUT_ARENA_BYTES: usize = 1_048_576;

/// Selectable LUT processing mode.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LutEngineMode {
    ModeA_HybridIsp,
    ModeB_SoftwareNeon,
    #[default]
    ModeC_DualPipeline,
}
