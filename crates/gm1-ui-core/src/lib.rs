#![no_std]

//! `#![no_std]` headless UI state machine, input remapper, and Lumix L10-inspired LUT editor model.

/// Top-level UI shell mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShellMode {
    #[default]
    CustomShellActive,
    StockFallbackMode,
}
