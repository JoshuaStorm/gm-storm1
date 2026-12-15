//! One workspace for sequential effects. Cached tiles and learned weights live separately.
use core::sync::atomic::{AtomicBool, Ordering};
const WORDS: usize = 90 * 60 * 14;
static mut STORAGE: [u32; WORDS] = [0; WORDS];
static HELD: AtomicBool = AtomicBool::new(false);

pub(crate) struct Lease(());

impl Lease {
    fn try_take() -> Option<Self> {
        HELD.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self(()))
    }

    pub(crate) fn acquire() -> Option<Self> {
        // A camera interrupt must never wait for the interrupted task.
        #[cfg(target_os = "none")]
        return Self::try_take();
        #[cfg(not(target_os = "none"))]
        loop {
            if let Some(lease) = Self::try_take() {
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
}
impl Drop for Lease {
    fn drop(&mut self) {
        HELD.store(false, Ordering::Release)
    }
}

#[test]
fn exclusive_and_reusable() {
    let mut lease = Lease::acquire().unwrap();
    assert!(Lease::try_take().is_none());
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
