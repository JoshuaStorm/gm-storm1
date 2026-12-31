#![no_std]

//! Hardware Abstraction Layer traits for Panasonic Lumix DMC-GM1 (OSD, ISP, Input, Storage, Cache).

pub mod ipc_layout;

/// Cache maintenance operations required before/after ISP DMA transfers.
pub trait CacheControl {
    /// Clean data cache lines covering `[addr, addr + len)` (ARMv7 `DCCMVAC` + `DSB` + `ISB`).
    ///
    /// # Safety
    /// `addr` must point to valid mapped memory of at least `len` bytes.
    unsafe fn clean_dcache_range(&self, addr: *const u8, len: usize);
}

/// Controls suppression of Panasonic's native OSD layer when `CustomShellActive` is engaged.
pub trait OsdSuppression {
    fn set_stock_osd_suppressed(&mut self, suppressed: bool);
    fn is_stock_osd_suppressed(&self) -> bool;
}

/// Exposure triangle state mirrored from/to the GM1 AE/AF RTOS tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraExposureState {
    /// Shutter speed denominator for `1/N` sec (e.g. `125` = `1/125s`).
    pub shutter_denom: u16,
    /// Aperture in tenths of an f-stop (e.g. `17` = `f/1.7`, `28` = `f/2.8`).
    pub aperture_tenths: u16,
    /// ISO sensitivity (e.g. `200`, `400`, `800`, `1600`, `3200`).
    pub iso: u16,
    /// Exposure compensation in 1/3 EV steps (`-9..=+9` = `-3.0..=+3.0 EV`).
    pub ev_thirds: i8,
}

impl Default for CameraExposureState {
    fn default() -> Self {
        Self {
            shutter_denom: 125,
            aperture_tenths: 28,
            iso: 200,
            ev_thirds: 0,
        }
    }
}

/// Storage abstraction for SD card LUT files and `STORM1_CFG.BIN`.
pub trait StorageDriver {
    type Error;

    fn read_file(&self, path: &str, out: &mut [u8]) -> Result<usize, Self::Error>;
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), Self::Error>;
}
