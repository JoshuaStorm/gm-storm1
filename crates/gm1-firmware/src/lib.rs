#![cfg_attr(target_os = "none", no_std)]

//! `#![no_std]` ARMv7-A C-ABI entry points, cache flush, and RTOS hooks for DMC-GM1.

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Placeholder C-ABI entry hook invoked from firmware trampoline.
#[no_mangle]
pub extern "C" fn gm1_storm1_init() -> u32 {
    0
}
