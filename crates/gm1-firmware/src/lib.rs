#![cfg_attr(target_os = "none", no_std)]

//! `#![no_std]` ARMv7-A C-ABI entry points, cache flush, and ISP LUT upload hooks for DMC-GM1.

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

use gm1_hal::CacheControl;
use gm1_lut::pipeline::{HybridIspLut, RESIDUAL_SIZE, SHAPER_LEN};

/// ARMv7-A cache line size (32 bytes on Cortex-A9 / ARMv7-A).
pub const DCACHE_LINE_BYTES: usize = 32;

/// Magic signature `"STR1"` at the start of the GM-STORM1 dispatch table.
pub const DISPATCH_MAGIC: u32 = 0x5354_5231;

/// Fixed C-ABI dispatch header placed at the start of `CODE_CAVE` (`0x002d2000`).
#[repr(C)]
pub struct DispatchTable {
    pub magic: u32,
    pub entry: extern "C" fn() -> u32,
    pub clean_dcache: unsafe extern "C" fn(*const u8, usize),
    pub upload_identity_isp_lut: unsafe extern "C" fn(*mut u16, *mut u16) -> u32,
}

#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".rodata.gm1_dispatch")]
pub static GM1_DISPATCH: DispatchTable = DispatchTable {
    magic: DISPATCH_MAGIC,
    entry: gm1_storm1_entry,
    clean_dcache: gm1_clean_dcache_range,
    upload_identity_isp_lut: gm1_upload_identity_isp_lut,
};

/// ARMv7-A hardware cache controller using `DCCMVAC` + `DSB` + `ISB`.
pub struct Armv7CacheControl;

impl CacheControl for Armv7CacheControl {
    #[inline(never)]
    unsafe fn clean_dcache_range(&self, addr: *const u8, len: usize) {
        if len == 0 {
            return;
        }
        #[cfg(target_arch = "arm")]
        {
            let mut cur = (addr as usize) & !(DCACHE_LINE_BYTES - 1);
            let end = (addr as usize).saturating_add(len);
            while cur < end {
                // DCCMVAC: Clean data cache line by MVA to Point of Coherency
                core::arch::asm!(
                    "mcr p15, 0, {0}, c7, c10, 1",
                    in(reg) cur,
                    options(nostack, preserves_flags)
                );
                cur = cur.saturating_add(DCACHE_LINE_BYTES);
            }
            core::arch::asm!("dsb", "isb", options(nostack, preserves_flags));
        }
        #[cfg(not(target_arch = "arm"))]
        {
            let _ = (addr, len);
        }
    }
}

/// C-ABI cache clean wrapper for firmware trampoline callers.
///
/// # Safety
/// `addr` must point to valid mapped memory of at least `len` bytes.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_clean_dcache_range")]
pub unsafe extern "C" fn gm1_clean_dcache_range(addr: *const u8, len: usize) {
    Armv7CacheControl.clean_dcache_range(addr, len);
}

/// Populates the 3 × 256 1D shaper registers and 10×10×10 residual ISP LUT buffer in RAM,
/// then issues `DCCMVAC` + `DSB` + `ISB` over both regions.
///
/// # Safety
/// - `dst_shaper` must point to `3 * 256` writable `u16`s (`1,536` bytes).
/// - `dst_residual` must point to `10 * 10 * 10 * 3` writable `u16`s (`6,000` bytes).
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_upload_identity_isp_lut")]
pub unsafe extern "C" fn gm1_upload_identity_isp_lut(
    dst_shaper: *mut u16,
    dst_residual: *mut u16,
) -> u32 {
    if dst_shaper.is_null() || dst_residual.is_null() {
        return 1;
    }
    let shaper_ref = &mut *(dst_shaper as *mut [[u16; SHAPER_LEN]; 3]);
    let residual_ref =
        &mut *(dst_residual as *mut [[[[u16; 3]; RESIDUAL_SIZE]; RESIDUAL_SIZE]; RESIDUAL_SIZE]);
    let hybrid = HybridIspLut::identity();
    hybrid.upload_to_isp(&Armv7CacheControl, shaper_ref, residual_ref);
    0
}

/// C-ABI entry hook invoked from firmware trampoline.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_storm1_entry")]
pub extern "C" fn gm1_storm1_entry() -> u32 {
    DISPATCH_MAGIC
}
