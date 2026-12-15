//! Camera-side transactions. Only the platform adapter can transfer DMA ownership.
use super::*;

const INVALID: u32 = u32::MAX;
pub const YUYV: u32 = u32::from_le_bytes(*b"YUYV");
pub const CPU_OWNED: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CameraFrame {
    pub data: *mut u8,
    pub bytes: usize,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub format: u32,
    pub owner: u32,
}

fn external(ptr: *const u8, bytes: usize) -> bool {
    let addr = ptr as usize;
    valid_span(ptr, bytes)
        && [0x1300_0000, 0x3300_0000]
            .iter()
            .all(|base| disjoint(addr, bytes, *base, 1 << 20))
        && disjoint(addr, bytes, 0x002d_2000, 440 * 1024)
        && (!cfg!(target_os = "none") || (addr >= 0x3000_0000 && addr + bytes <= 0x4000_0000))
}

impl CameraFrame {
    fn valid(self) -> bool {
        self.owner == CPU_OWNED
            && self.format == YUYV
            && self.width >= 4
            && self.height >= 4
            && valid_frame(self.data, self.width, self.height)
            && self.stride == self.width * 2
            && self.bytes == self.stride * self.height
            && external(self.data, self.bytes)
    }
}

/// Process a complete packed frame before releasing it to the encoder.
/// # Safety
/// The descriptor must be readable. The platform must have acquired the frame
/// exclusively, synchronized DMA caches, and stopped other users until return.
#[no_mangle]
pub unsafe extern "C" fn gm1_capture_frame(desc: *const CameraFrame) -> u32 {
    if desc.is_null() || !desc.is_aligned() {
        return INVALID;
    }
    let f = desc.read();
    if !f.valid()
        || !disjoint(
            desc as usize,
            size_of::<CameraFrame>(),
            f.data as usize,
            f.bytes,
        )
    {
        return INVALID;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    process_still_frame_yuyv(f.data, f.width, f.height)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LiveFrame {
    pub frame: CameraFrame,
    pub overlay: *mut u32,
    pub overlay_bytes: usize,
    pub exposure: u32,
    pub lens: u32,
    pub rtc: u32,
    pub battery: u32,
    pub shots: u32,
    pub roll: i32,
    /// Same encoding as gm1_on_input_event. Use u32::MAX for no event.
    pub event: u32,
    pub arg0: i32,
    pub arg1: i32,
}

/// Update a dedicated transparent ARGB8888 back buffer. Return input state and
/// side effects as in gm1_on_input_event. Bit zero requests the stock plane.
/// # Safety
/// The descriptor and frame must remain readable, with DMA synchronized.
/// The platform must own the entire 720x480 overlay until return. Never supply
/// the stock plane or a front buffer still being scanned out.
#[no_mangle]
pub unsafe extern "C" fn gm1_live_frame(desc: *const LiveFrame) -> u32 {
    if desc.is_null() || !desc.is_aligned() {
        return INVALID;
    }
    let d = desc.read();
    let f = d.frame;
    if !f.valid()
        || !valid_osd(d.overlay)
        || d.overlay_bytes != OSD_BYTES
        || !external(d.overlay.cast(), OSD_BYTES)
        || !disjoint(d.overlay as usize, OSD_BYTES, f.data as usize, f.bytes)
        || !disjoint(
            d.overlay as usize,
            OSD_BYTES,
            desc as usize,
            size_of::<LiveFrame>(),
        )
        || !matches!(d.event, 0..=3 | INVALID)
        || (d.event < 2 && decode_button(d.arg0).is_none())
    {
        return INVALID;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    sync_camera_telemetry(d.exposure, d.lens, d.rtc);
    sync_hud_sensors(d.battery, d.shots, d.roll);
    let state = if d.event == INVALID {
        u32::from(runtime_mut().ui.shell_mode == ShellMode::StockFallbackMode)
    } else {
        route_input(d.event, d.arg0, d.arg1)
    };
    if state & 1 != 0 {
        return state;
    }
    tick_live_view();
    update_histogram_yuyv(f.data, f.width, f.height);
    d.overlay.write_bytes(0, OSD_BYTES / 4);
    render_osd_frame(d.overlay);
    render_focus_peaking_osd(f.data, d.overlay, f.width, f.height);
    // Include rows erased since the previous frame.
    Armv7CacheControl.clean_dcache_range(d.overlay.cast(), OSD_BYTES);
    state
}

/// Synchronous file service. Return actual file length on read or committed
/// bytes on write. Path is NUL terminated. Never retain the stack buffer.
pub type ConfigIo = unsafe extern "C" fn(u32, *const u8, *mut u8, usize) -> usize;

/// Load (0) or save (1) the camera configuration through the platform SD driver.
/// # Safety
/// The service must honor ConfigIo, bound reads to capacity and commit writes
/// atomically. Run on a worker with a valid SD mount, outside interrupt context.
#[no_mangle]
pub unsafe extern "C" fn gm1_config_io(service: ConfigIo, write: u32) -> u32 {
    if write > 1 {
        return INVALID;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let mut bytes = [0u8; STORM_CFG_BYTES];
    if write == 1 {
        save_config_bytes(bytes.as_mut_ptr(), bytes.len());
    }
    let path = b"/PRIVATE/LUMIX/LUTS/STORM1_CFG.BIN\0";
    if service(write, path.as_ptr(), bytes.as_mut_ptr(), bytes.len()) != bytes.len() {
        return 1;
    }
    if write == 0 {
        return load_config_bytes(bytes.as_ptr(), bytes.len());
    }
    0
}
