#![cfg_attr(target_os = "none", no_std)]

//! `#![no_std]` ARMv7-A C-ABI entry points, cache flush, and RTOS hooks for DMC-GM1.

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

use gm1_hal::CacheControl;

/// ARMv7-A cache line size (32 bytes on Cortex-A9 / ARMv7-A).
pub const DCACHE_LINE_BYTES: usize = 32;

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

/// C-ABI entry hook invoked from firmware trampoline.
#[no_mangle]
#[cfg_attr(target_os = "none", link_section = ".text.gm1_storm1_entry")]
pub extern "C" fn gm1_storm1_entry() -> u32 {
    0x5354_5231 // "STR1"
}
