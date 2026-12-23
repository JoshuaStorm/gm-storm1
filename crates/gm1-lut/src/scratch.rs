//! One workspace for sequential effects. Cached tiles and learned weights live separately.
use core::sync::atomic::{AtomicBool, Ordering};
pub(crate) const WORDS: usize = 90 * 60 * 14;
pub(crate) const BYTES: usize = WORDS * 4;
pub(crate) const HALF_WORDS: usize = WORDS / 2;
pub(crate) const HALF_BYTES: usize = HALF_WORDS * 4;
static mut STORAGE: [u32; WORDS] = [0; WORDS];
static HELD: AtomicBool = AtomicBool::new(false);
static UPPER_HELD: AtomicBool = AtomicBool::new(false);

/// Acquires the upper half (`151,200` bytes) of the shared scratch workspace while allowing
/// nested sub-effects (each verified `<= 151,200` bytes via `acquire_lower` / `view_lower`)
/// to lease the disjoint lower half. Mutually exclusive with full-workspace `Lease::acquire()`.
pub(crate) fn with_upper_half<R>(f: impl FnOnce(&mut [u8; HALF_BYTES]) -> R) -> Option<R> {
    let try_lock = || -> bool {
        if HELD.load(Ordering::Acquire) {
            return false;
        }
        if UPPER_HELD
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return false;
        }
        if HELD.load(Ordering::Acquire) {
            UPPER_HELD.store(false, Ordering::Release);
            return false;
        }
        true
    };
    #[cfg(target_os = "none")]
    if !try_lock() {
        return None;
    }
    #[cfg(not(target_os = "none"))]
    while !try_lock() {
        core::hint::spin_loop();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            UPPER_HELD.store(false, Ordering::Release);
        }
    }
    let _guard = Guard;
    // SAFETY: UPPER_HELD grants exclusive access to STORAGE[HALF_WORDS..WORDS], disjoint from
    // lower-half views used by nested sub-effects (`<= HALF_BYTES`).
    let upper = unsafe {
        &mut *core::ptr::addr_of_mut!(STORAGE)
            .cast::<u32>()
            .add(HALF_WORDS)
            .cast::<[u8; HALF_BYTES]>()
    };
    Some(f(upper))
}

pub(crate) struct Lease(());

impl Lease {
    fn try_take_lower() -> Option<Self> {
        HELD.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self(()))
    }

    fn try_take_full() -> Option<Self> {
        if UPPER_HELD.load(Ordering::Acquire) {
            return None;
        }
        let lease = Self::try_take_lower()?;
        if UPPER_HELD.load(Ordering::Acquire) {
            drop(lease);
            return None;
        }
        Some(lease)
    }

    /// Acquires the full `302,400`-byte workspace (mutually exclusive with `with_upper_half`).
    pub(crate) fn acquire() -> Option<Self> {
        #[cfg(target_os = "none")]
        return Self::try_take_full();
        #[cfg(not(target_os = "none"))]
        loop {
            if let Some(lease) = Self::try_take_full() {
                return Some(lease);
            }
            core::hint::spin_loop();
        }
    }

    /// Acquires the lower `151,200`-byte half of the workspace, safe to nest inside `with_upper_half`.
    pub(crate) fn acquire_lower() -> Option<Self> {
        #[cfg(target_os = "none")]
        return Self::try_take_lower();
        #[cfg(not(target_os = "none"))]
        loop {
            if let Some(lease) = Self::try_take_lower() {
                return Some(lease);
            }
            core::hint::spin_loop();
        }
    }

    /// # Safety
    /// T must be padding-free integer storage accepting every bit pattern.
    /// Initialize each input before reading it. Prior stages leave arbitrary bytes.
    pub(crate) unsafe fn view<T>(&mut self) -> &mut T {
        const {
            assert!(core::mem::size_of::<T>() <= WORDS * 4);
            assert!(core::mem::align_of::<T>() <= 4);
        }
        &mut *core::ptr::addr_of_mut!(STORAGE).cast::<T>()
    }

    /// Compile-time-checked lower-half view (`<= 151,200` bytes), disjoint from `with_upper_half`.
    /// # Safety
    /// T must be padding-free integer storage accepting every bit pattern.
    pub(crate) unsafe fn view_lower<T>(&mut self) -> &mut T {
        const {
            assert!(core::mem::size_of::<T>() <= HALF_BYTES);
            assert!(core::mem::align_of::<T>() <= 4);
        }
        &mut *core::ptr::addr_of_mut!(STORAGE).cast::<T>()
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        HELD.store(false, Ordering::Release)
    }
}

#[test]
fn exclusive_and_reusable() {
    let mut lease = Lease::acquire().unwrap();
    assert!(Lease::try_take_full().is_none());
    unsafe { lease.view::<[u32; WORDS]>() }.fill(0xdeadbeef);
    drop(lease);
    assert!(Lease::acquire().is_some());
}

#[cfg(all(test, feature = "neural-look"))]
#[test]
fn neural_grid_overwrites_prior_workspace() {
    let mut source = [0u8; 32 * 24 * 3];
    for (i, v) in source.iter_mut().enumerate() {
        *v = i.wrapping_mul(73) as u8;
    }
    let render = |pattern| {
        let mut lease = Lease::acquire().unwrap();
        unsafe { lease.view::<[u32; WORDS]>() }.fill(pattern);
        drop(lease);
        let mut rgb = source;
        crate::apply_neural_look_rgb8(&mut rgb, 32, 24, crate::NeuralLookMode::GoldenHour);
        rgb
    };
    assert_eq!(render(0), render(u32::MAX));
}
