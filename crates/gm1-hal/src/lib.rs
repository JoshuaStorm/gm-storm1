#![no_std]

//! Hardware Abstraction Layer traits for Panasonic Lumix DMC-GM1 (OSD, ISP, Input, Storage, Cache).

/// Cache maintenance operations required before/after ISP DMA transfers.
pub trait CacheControl {
    /// Clean data cache lines covering `[addr, addr + len)` (ARMv7 `DCCMVAC` + `DSB` + `ISB`).
    ///
    /// # Safety
    /// `addr` must point to valid mapped memory of at least `len` bytes.
    unsafe fn clean_dcache_range(&self, addr: *const u8, len: usize);
}
