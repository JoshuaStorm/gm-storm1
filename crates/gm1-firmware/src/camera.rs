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

#[cfg(target_pointer_width = "32")]
const _: () = assert!(core::mem::size_of::<CameraFrame>() == 28);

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
    grade_frame(desc, true, None)
}
/// Grade a disposable CPU-owned preview copy. Does not consume a shot.
/// # Safety
/// Same ownership and cache contract as gm1_capture_frame. Never pass the stock live plane.
#[no_mangle]
pub unsafe extern "C" fn gm1_preview_frame(desc: *const CameraFrame) -> u32 {
    grade_frame(desc, false, None)
}

/// Write the primary from the clean, graded frame. The last argument points
/// to a META_BYTES snapshot, or null if the sidecar is disabled.
pub type CaptureSink = unsafe extern "C" fn(u32, *const u8, usize, *const u8) -> u32;
pub const PRIMARY_FAILED: u32 = 0xffff_fffd;
pub const PRIMARY_SAVED: u32 = 1 << 14;
pub const OPTIONAL_FAILED: u32 = 1 << 15;

/// Synchronous alternative to word 33. IDs must strictly increase per boot.
/// Return 1 from the sink on durable primary success, 2 if optional writes
/// failed after primary success, and 0 on definite primary failure.
/// # Safety
/// Same input ownership as gm1_capture_frame. The sink must only read the
/// borrowed buffers during this call, finish all DMA before returning and
/// never reenter the payload. Restore ungraded pixels before retrying.
#[no_mangle]
pub unsafe extern "C" fn gm1_capture_to_sink(
    desc: *const CameraFrame,
    id: u32,
    sink: Option<CaptureSink>,
) -> u32 {
    let Some(write) = sink else { return INVALID };
    grade_frame(desc, true, Some((id, write)))
}

unsafe fn grade_frame(
    desc: *const CameraFrame,
    shutter: bool,
    sink: Option<(u32, CaptureSink)>,
) -> u32 {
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
    process_frame(f.data, f.width, f.height, shutter, sink)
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

#[cfg(target_pointer_width = "32")]
const _: () = assert!(core::mem::size_of::<LiveFrame>() == 72);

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
    if (state >> 8) & 255 == 5 {
        clone_look(core::slice::from_raw_parts(f.data, f.bytes));
    }
    tick_live_view();
    update_histogram_yuyv(f.data, f.width, f.height);
    // The CPU owns the whole back buffer through all three drawing passes.
    // Publish once at the end, including pixels cleared from the prior frame.
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    OsdArgb8888Target::fill_u32_neon(d.overlay, OSD_BYTES / 4, 0);
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    d.overlay.write_bytes(0, OSD_BYTES / 4);
    draw_exposure(f, d.overlay);
    render_osd_frame(d.overlay, false);
    render_focus_peaking_osd(f.data, d.overlay, f.width, f.height, false);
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
pub unsafe extern "C" fn gm1_config_io(service: Option<ConfigIo>, write: u32) -> u32 {
    let Some(service) = service else {
        return INVALID;
    };
    if write > 1 {
        return INVALID;
    }
    let Some(_sd) = RuntimeLease::try_lock(&SD_IN_USE) else {
        return BUSY;
    };
    let mut bytes = [0u8; STORM_CFG_BYTES];
    if write == 1 {
        let Some(_lease) = RuntimeLease::acquire() else {
            return BUSY;
        };
        save_config_bytes(bytes.as_mut_ptr(), bytes.len());
    }
    if service(write, CONFIG_PATH.as_ptr(), bytes.as_mut_ptr(), bytes.len()) != bytes.len() {
        return 1;
    }
    if write == 0 {
        let Some(_lease) = RuntimeLease::acquire() else {
            return BUSY;
        };
        return load_config_bytes(bytes.as_ptr(), bytes.len());
    }
    0
}

static SD_IN_USE: AtomicBool = AtomicBool::new(false);
const CONFIG_PATH: &[u8] = b"/PRIVATE/LUMIX/LUTS/STORM1_CFG.BIN\0";
const TOOLS_PATH: &[u8] = b"/PRIVATE/LUMIX/LUTS/STORM1_TOOLS.BIN\0";
const LUT_BYTES: usize = WORKING_LUT_ENTRIES * size_of::<[u16; 3]>();
// Editable source and baked export must come from the same instant.
// The sidecar stores a versioned look digest, little-endian Q12 triples and CRC.
pub const BASE_BYTES: usize = LUT_BYTES + 12;
pub const SLOT_SNAPSHOT_BYTES: usize = LUT_BYTES + BASE_BYTES;
fn base_path(slot: u8) -> [u8; 41] {
    let mut path = *b"/PRIVATE/LUMIX/LUTS/CUSTOM/CUSTOM_C1.q12\0";
    let digit = path.len() - 6;
    path[digit] = b'1' + slot;
    path
}

/// Synchronous transactional SD driver. Begin, commit and abort return zero on
/// success. Append and stage operations return the number of bytes accepted.
pub type SlotIo = unsafe extern "C" fn(u32, *const u8, *const u8, usize) -> usize;
const BEGIN: u32 = 0;
const APPEND: u32 = 1;
const STAGE_CONFIG: u32 = 2;
const COMMIT: u32 = 3;
const ABORT: u32 = 4;
const STAGE_BASE: u32 = 5;
const STAGE_TOOLS: u32 = 6;

struct CubeStream {
    io: SlotIo,
    path: *const u8,
    block: [u8; 512],
    used: usize,
}

impl CubeStream {
    fn flush(&mut self) -> core::fmt::Result {
        if self.used != 0
            && unsafe { (self.io)(APPEND, self.path, self.block.as_ptr(), self.used) } != self.used
        {
            return Err(core::fmt::Error);
        }
        self.used = 0;
        Ok(())
    }
}

impl core::fmt::Write for CubeStream {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let mut rest = s.as_bytes();
        while !rest.is_empty() {
            let n = rest.len().min(self.block.len() - self.used);
            self.block[self.used..self.used + n].copy_from_slice(&rest[..n]);
            rest = &rest[n..];
            self.used += n;
            if self.used == self.block.len() {
                self.flush()?;
            }
        }
        Ok(())
    }
}

// Roll counters are mutable independently of the editable grade.
fn update_config_grade_crc(config: &[u8; STORM_CFG_BYTES], crc: &mut gm1_ui_core::Crc32) {
    crc.update(&config[..8]);
    for _ in 0..8 {
        crc.update_byte(0);
    }
    crc.update(&config[16..506]);
    for _ in 0..2 {
        crc.update_byte(0);
    }
}

/// Version 1 legacy digest: configuration grade bytes only.
fn config_grade_crc(config: &[u8; STORM_CFG_BYTES]) -> [u8; 4] {
    let mut crc = gm1_ui_core::Crc32::new();
    update_config_grade_crc(config, &mut crc);
    crc.finish().to_le_bytes()
}

/// Version 2 digest: configuration grade bytes plus all five Studio banks,
/// masking mutable roll state (settings 170..174) in place.
fn look_digest(config: &[u8; STORM_CFG_BYTES], tools: &[u8; 512]) -> [u8; 4] {
    let mut crc = gm1_ui_core::Crc32::new();
    update_config_grade_crc(config, &mut crc);
    gm1_ui_core::studio::Toolkit::update_encoded_grade_crc(tools, &mut crc);
    crc.finish().to_le_bytes()
}

/// Save a consistent snapshot of the active grade and config from an SD worker.
/// # Safety
/// Supply an exclusively owned aligned scratch area and a synchronous service
/// that stages all four files privately until COMMIT. No pointers may be retained.
/// Call before applying further edits to the requested slot.
#[no_mangle]
pub unsafe extern "C" fn gm1_save_slot(
    service: Option<SlotIo>,
    slot: u32,
    scratch: *mut u8,
    capacity: usize,
) -> u32 {
    let Some(io) = service else { return INVALID };
    if slot >= gm1_ui_core::CUSTOM_SLOT_COUNT as u32
        || capacity < SLOT_SNAPSHOT_BYTES
        || !scratch.cast::<u16>().is_aligned()
        || !external(scratch, SLOT_SNAPSHOT_BYTES)
    {
        return INVALID;
    }
    let Some(_sd) = RuntimeLease::try_lock(&SD_IN_USE) else {
        return BUSY;
    };
    let pixels = scratch.cast::<[u16; 3]>();
    let base = scratch.add(LUT_BYTES);
    let (config, tools, digest) = {
        let Some(_lease) = RuntimeLease::acquire() else {
            return BUSY;
        };
        let rt = runtime_mut();
        if u32::from(rt.ui.config.active_slot) != slot {
            return INVALID;
        }
        core::ptr::copy_nonoverlapping(rt.working_lut_33.as_ptr(), pixels, WORKING_LUT_ENTRIES);
        core::ptr::copy_nonoverlapping(
            rt.base_lut_33.as_ptr().cast::<u8>(),
            base.add(8),
            LUT_BYTES,
        );
        let config = rt.ui.config.encode();
        let tools = rt.ui.tools.encode();
        let digest = look_digest(&config, &tools);
        (config, tools, digest)
    };
    let base_path = base_path(slot as u8);
    base.copy_from_nonoverlapping(b"Q33\x02".as_ptr(), 4);
    base.add(4).copy_from_nonoverlapping(digest.as_ptr(), 4);
    let crc = gm1_ui_core::crc32_ieee(core::slice::from_raw_parts(base, BASE_BYTES - 4));
    base.add(BASE_BYTES - 4)
        .copy_from_nonoverlapping(crc.to_le_bytes().as_ptr(), 4);
    let mut path = *b"/PRIVATE/LUMIX/LUTS/CUSTOM/CUSTOM_C1.cube\0";
    let digit = path.len() - 7;
    path[digit] = b'1' + slot as u8;
    let title = core::str::from_utf8(&path[digit - 8..=digit]).unwrap_or("CUSTOM");
    let lut = Lut3DQ12 {
        size: WORKING_LUT_SIZE,
        domain_min: [0.; 3],
        domain_max: [1.; 3],
        data: core::slice::from_raw_parts_mut(pixels, WORKING_LUT_ENTRIES),
    };
    let mut stream = CubeStream {
        io,
        path: path.as_ptr(),
        block: [0; 512],
        used: 0,
    };
    let control = |op| io(op, path.as_ptr(), core::ptr::null(), 0);
    if control(BEGIN) != 0 {
        return 1;
    }
    if gm1_lut::serialize_cube_33(&lut, title, &mut stream).is_err()
        || stream.flush().is_err()
        || io(STAGE_BASE, base_path.as_ptr(), base, BASE_BYTES) != BASE_BYTES
        || io(
            STAGE_CONFIG,
            CONFIG_PATH.as_ptr(),
            config.as_ptr(),
            config.len(),
        ) != config.len()
        || io(
            STAGE_TOOLS,
            TOOLS_PATH.as_ptr(),
            tools.as_ptr(),
            tools.len(),
        ) != tools.len()
        || control(COMMIT) != 0
    {
        control(ABORT);
        return 1;
    }
    0
}

/// Restore an editable grade at mount, before the first UI edit. A stale,
/// truncated, corrupted or mismatched bound set leaves the previous runtime untouched.
/// Version 1 sidecars remain readable with the legacy configuration-only digest.
/// # Safety
/// The synchronous read service must respect capacity and initialize every
/// returned byte. Provide an exclusive caller-owned buffer of BASE_BYTES.
#[no_mangle]
pub unsafe extern "C" fn gm1_restore_slot(
    service: Option<ConfigIo>,
    scratch: *mut u8,
    capacity: usize,
) -> u32 {
    let Some(io) = service else { return INVALID };
    if capacity < BASE_BYTES || !external(scratch, BASE_BYTES) {
        return INVALID;
    }
    let Some(_sd) = RuntimeLease::try_lock(&SD_IN_USE) else {
        return BUSY;
    };
    let mut config = [0u8; STORM_CFG_BYTES];
    if io(0, CONFIG_PATH.as_ptr(), config.as_mut_ptr(), config.len()) != config.len() {
        return 1;
    }
    let Some(cfg) = StormConfig::decode(&config) else {
        return 1;
    };
    let path = base_path(cfg.active_slot);
    if io(0, path.as_ptr(), scratch, BASE_BYTES) != BASE_BYTES {
        return 1;
    }
    let raw = core::slice::from_raw_parts(scratch, BASE_BYTES);
    let (body, crc) = raw.split_at(BASE_BYTES - 4);
    let legacy = &body[..4] == b"Q33\x01";
    let bound = &body[..4] == b"Q33\x02";
    if (!legacy && !bound)
        || gm1_ui_core::crc32_ieee(body).to_le_bytes() != crc
        || body[8..]
            .as_chunks::<2>()
            .0
            .iter()
            .any(|v| u16::from_le_bytes([v[0], v[1]]) > gm1_lut::Q12_ONE)
    {
        return 1;
    }
    let mut tools = [0u8; 512];
    if bound {
        if io(0, TOOLS_PATH.as_ptr(), tools.as_mut_ptr(), tools.len()) != tools.len()
            || !gm1_ui_core::studio::Toolkit::valid_bytes(&tools)
            || body[4..8] != look_digest(&config, &tools)
        {
            return 1;
        }
    } else if body[4..8] != config_grade_crc(&config) {
        return 1;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let rt = runtime_mut();
    if bound && !rt.ui.tools.decode_into(&tools) {
        return 1;
    }
    rt.ui.load_config(cfg);
    if bound {
        rt.ui.sync_shooting();
    }
    core::ptr::copy_nonoverlapping(
        body[8..].as_ptr(),
        rt.base_lut_33.as_mut_ptr().cast::<u8>(),
        LUT_BYTES,
    );
    rebake_active_slot(rt, false);
    0
}

#[cfg(test)]
pub(super) unsafe fn check_slot_worker() {
    extern crate std;
    use std::{sync::Mutex, vec, vec::Vec};

    #[derive(Default)]
    struct Log {
        operations: Vec<u32>,
        cube: Vec<u8>,
        base: Vec<u8>,
        config: Vec<u8>,
        tools: Vec<u8>,
        path: Vec<u8>,
        fail: Option<u32>,
        capture: u32,
        nested: u32,
    }
    static LOG: Mutex<Option<Log>> = Mutex::new(None);
    unsafe extern "C" fn service(op: u32, path: *const u8, ptr: *const u8, n: usize) -> usize {
        let mut guard = LOG.lock().unwrap();
        let log = guard.as_mut().unwrap();
        log.operations.push(op);
        if log.fail == Some(op) {
            return if n == 0 { 1 } else { n - 1 };
        }
        match op {
            BEGIN => {
                log.path = core::ffi::CStr::from_ptr(path.cast()).to_bytes().to_vec();
                let mut data = vec![128; 64 * 48 * 2];
                let frame = CameraFrame {
                    data: data.as_mut_ptr(),
                    bytes: data.len(),
                    width: 64,
                    height: 48,
                    stride: 128,
                    format: YUYV,
                    owner: CPU_OWNED,
                };
                log.capture = gm1_capture_frame(&frame);
                let mut nested = vec![0u16; SLOT_SNAPSHOT_BYTES / 2];
                log.nested = gm1_save_slot(
                    Some(service),
                    0,
                    nested.as_mut_ptr().cast(),
                    SLOT_SNAPSHOT_BYTES,
                );
            }
            APPEND => log
                .cube
                .extend_from_slice(core::slice::from_raw_parts(ptr, n)),
            STAGE_BASE => log
                .base
                .extend_from_slice(core::slice::from_raw_parts(ptr, n)),
            STAGE_CONFIG => log
                .config
                .extend_from_slice(core::slice::from_raw_parts(ptr, n)),
            STAGE_TOOLS => log
                .tools
                .extend_from_slice(core::slice::from_raw_parts(ptr, n)),
            _ => {}
        }
        n
    }
    unsafe extern "C" fn read(_: u32, path: *const u8, ptr: *mut u8, n: usize) -> usize {
        let guard = LOG.lock().unwrap();
        let log = guard.as_ref().unwrap();
        let name = core::ffi::CStr::from_ptr(path.cast()).to_bytes_with_nul();
        let bytes = if name == CONFIG_PATH {
            &log.config
        } else if name == base_path(log.config[5]) {
            &log.base
        } else if name == TOOLS_PATH {
            &log.tools
        } else {
            return 0;
        };
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, n.min(bytes.len()));
        bytes.len()
    }
    let mut memory = vec![0u16; SLOT_SNAPSHOT_BYTES / 2];
    let scratch = memory.as_mut_ptr().cast();
    let slot = u32::from(runtime_mut().ui.config.active_slot);
    let expected = runtime_mut().working_lut_33[..WORKING_LUT_ENTRIES].to_vec();
    assert_eq!(
        gm1_save_slot(Some(service), slot, scratch, SLOT_SNAPSHOT_BYTES - 1),
        INVALID
    );
    assert_eq!(
        gm1_save_slot(Some(service), (slot + 1) % 5, scratch, SLOT_SNAPSHOT_BYTES),
        INVALID
    );
    for fail in [
        Some(APPEND),
        Some(STAGE_BASE),
        Some(STAGE_CONFIG),
        Some(STAGE_TOOLS),
        Some(COMMIT),
        None,
    ] {
        *LOG.lock().unwrap() = Some(Log {
            fail,
            ..Log::default()
        });
        let result = gm1_save_slot(Some(service), slot, scratch, SLOT_SNAPSHOT_BYTES);
        let log = LOG.lock().unwrap().take().unwrap();
        assert_eq!(log.capture & (1 << 1), 1 << 1);
        assert!(log.capture < 512);
        assert_eq!(log.nested, BUSY);
        if fail.is_some() {
            assert_eq!(result, 1);
            assert_eq!(log.operations.last(), Some(&ABORT));
        } else {
            assert_eq!(result, 0);
            assert_eq!(log.operations.last(), Some(&COMMIT));
            assert_eq!(
                log.path,
                std::format!("/PRIVATE/LUMIX/LUTS/CUSTOM/CUSTOM_C{}.cube", slot + 1).as_bytes()
            );
            assert_eq!(log.config, runtime_mut().ui.config.encode());
            assert_eq!(log.tools, runtime_mut().ui.tools.encode());
            let mut decoded = vec![[0; 3]; WORKING_LUT_ENTRIES];
            gm1_lut::parse_cube_into_33(core::str::from_utf8(&log.cube).unwrap(), &mut decoded)
                .unwrap();
            assert_eq!(decoded, expected);
            *LOG.lock().unwrap() = Some(log);
            runtime_mut().working_lut_33.fill([0; 3]);
            runtime_mut().base_lut_33.fill([0; 3]);
            LOG.lock().unwrap().as_mut().unwrap().base[9] ^= 1;
            assert_eq!(gm1_restore_slot(Some(read), scratch, BASE_BYTES), 1);
            assert!(runtime_mut().working_lut_33.iter().all(|v| *v == [0; 3]));
            LOG.lock().unwrap().as_mut().unwrap().base[9] ^= 1;
            {
                let mut guard = LOG.lock().unwrap();
                let config = &mut guard.as_mut().unwrap().config;
                let mut cfg = StormConfig::decode(config).unwrap();
                cfg.slots[0].roll_shot = 35;
                config.copy_from_slice(&cfg.encode());
            }
            assert_eq!(gm1_restore_slot(Some(read), scratch, BASE_BYTES), 0);
            assert_eq!(runtime_mut().ui.config.slots[0].roll_shot, 35);
            assert_eq!(
                &runtime_mut().working_lut_33[..WORKING_LUT_ENTRIES],
                expected.as_slice()
            );
        }
    }
}

#[cfg(test)]
pub(super) unsafe fn check_look_persistence() {
    extern crate std;
    use gm1_ui_core::studio::{Studio, Toolkit};
    use std::{sync::Mutex, vec, vec::Vec};

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    struct Disk {
        cube: Vec<u8>,
        base: Vec<u8>,
        config: Vec<u8>,
        tools: Vec<u8>,
    }

    #[derive(Default)]
    struct Store {
        disk: Disk,
        staged_cube: Vec<u8>,
        staged_base: Vec<u8>,
        staged_config: Vec<u8>,
        staged_tools: Vec<u8>,
        ops: Vec<u32>,
        fail: Option<u32>,
    }

    static STORE: Mutex<Option<Store>> = Mutex::new(None);

    unsafe extern "C" fn slot_service(op: u32, _: *const u8, ptr: *const u8, n: usize) -> usize {
        let mut guard = STORE.lock().unwrap();
        let store = guard.as_mut().unwrap();
        store.ops.push(op);
        if store.fail == Some(op) {
            return match op {
                BEGIN | COMMIT | ABORT => 1,
                _ => n.saturating_sub(1),
            };
        }
        match op {
            BEGIN => {
                store.staged_cube.clear();
                store.staged_base.clear();
                store.staged_config.clear();
                store.staged_tools.clear();
            }
            APPEND => store
                .staged_cube
                .extend_from_slice(core::slice::from_raw_parts(ptr, n)),
            STAGE_BASE => store.staged_base = core::slice::from_raw_parts(ptr, n).to_vec(),
            STAGE_CONFIG => store.staged_config = core::slice::from_raw_parts(ptr, n).to_vec(),
            STAGE_TOOLS => store.staged_tools = core::slice::from_raw_parts(ptr, n).to_vec(),
            COMMIT => {
                assert!(!store.staged_cube.is_empty());
                assert_eq!(store.staged_base.len(), BASE_BYTES);
                assert_eq!(store.staged_config.len(), STORM_CFG_BYTES);
                assert_eq!(store.staged_tools.len(), 512);
                store.disk = Disk {
                    cube: core::mem::take(&mut store.staged_cube),
                    base: core::mem::take(&mut store.staged_base),
                    config: core::mem::take(&mut store.staged_config),
                    tools: core::mem::take(&mut store.staged_tools),
                };
            }
            ABORT => {
                store.staged_cube.clear();
                store.staged_base.clear();
                store.staged_config.clear();
                store.staged_tools.clear();
            }
            _ => {}
        }
        n
    }

    unsafe extern "C" fn config_io(write: u32, path: *const u8, ptr: *mut u8, n: usize) -> usize {
        let mut guard = STORE.lock().unwrap();
        let store = guard.as_mut().unwrap();
        let name = core::ffi::CStr::from_ptr(path.cast()).to_bytes_with_nul();
        if write == 1 {
            if name != TOOLS_PATH || n != 512 {
                return 0;
            }
            store
                .disk
                .tools
                .copy_from_slice(core::slice::from_raw_parts(ptr, 512));
            return 512;
        }
        let config = &store.disk.config;
        let bytes = if name == CONFIG_PATH {
            &store.disk.config
        } else if name == TOOLS_PATH {
            &store.disk.tools
        } else if config.len() == STORM_CFG_BYTES && name == base_path(config[5]) {
            &store.disk.base
        } else {
            return 0;
        };
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, n.min(bytes.len()));
        bytes.len()
    }

    let mut base = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    generate_recipe_lut_33(FilmRecipe::Portra400, &mut base);
    let mut look_a = Studio::default();
    look_a.0[Studio::TONE_CONTRAST] = 13;
    look_a.0[Studio::TONE_WARMTH] = 11;
    look_a.set_roll_used(7);
    look_a.set_generation(2);
    let mut look_b = Studio::default();
    look_b.0[Studio::TONE_CONTRAST] = 3;
    look_b.0[Studio::TONE_WARMTH] = 5;
    look_b.set_roll_used(19);
    look_b.set_generation(9);

    let mut source = vec![0u8; 64 * 48 * 2];
    for y in 0..48usize {
        for x in (0..64usize).step_by(2) {
            let i = (y * 64 + x) * 2;
            let shade = ((x * 7 + y * 5) % 200 + 20) as u8;
            source[i] = shade;
            source[i + 1] = 96 + (x as u8);
            source[i + 2] = shade.saturating_sub(20);
            source[i + 3] = 160 - (y as u8);
        }
    }
    let preview = |src: &[u8]| -> Vec<u8> {
        let mut data = src.to_vec();
        let frame = CameraFrame {
            data: data.as_mut_ptr(),
            bytes: data.len(),
            width: 64,
            height: 48,
            stride: 128,
            format: YUYV,
            owner: CPU_OWNED,
        };
        let result = gm1_preview_frame(&frame);
        assert_ne!(result, INVALID);
        assert_ne!(result, BUSY);
        data
    };
    let install = |studio: Studio| {
        let rt = runtime_mut();
        rt.ui = UiController::default();
        rt.ui.config.active_slot = 0;
        rt.ui.active_slot_mut().engine_mode = LutEngineMode::ModeB_SoftwareNeon;
        rt.ui.tools.0[0] = studio;
        rt.cached_17 = false;
        rt.base_lut_33.copy_from_slice(&base);
        rebake_active_slot(rt, false);
    };
    type RuntimeSnapshot = (StormConfig, Toolkit, Vec<[u16; 3]>, Vec<[u16; 3]>);
    let snapshot = || -> RuntimeSnapshot {
        let rt = runtime_mut();
        (
            rt.ui.config,
            rt.ui.tools,
            rt.base_lut_33.to_vec(),
            rt.working_lut_33[..WORKING_LUT_ENTRIES].to_vec(),
        )
    };
    let mut memory = vec![0u16; SLOT_SNAPSHOT_BYTES / 2];
    let scratch = memory.as_mut_ptr().cast();
    let cube_lut = |cube: &[u8]| -> Vec<[u16; 3]> {
        let mut decoded = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        gm1_lut::parse_cube_into_33(core::str::from_utf8(cube).unwrap(), &mut decoded).unwrap();
        decoded
    };
    let save = |studio: Studio| -> (Disk, Vec<[u16; 3]>, Vec<u8>) {
        install(studio);
        let working = runtime_mut().working_lut_33[..WORKING_LUT_ENTRIES].to_vec();
        let frame = preview(&source);
        *STORE.lock().unwrap() = Some(Store::default());
        assert_eq!(
            gm1_save_slot(Some(slot_service), 0, scratch, SLOT_SNAPSHOT_BYTES),
            0
        );
        let store = STORE.lock().unwrap().take().unwrap();
        assert_eq!(store.ops.last(), Some(&COMMIT));
        assert!(store.ops.contains(&STAGE_TOOLS));
        assert_eq!(&store.disk.base[..4], b"Q33\x02");
        assert_eq!(store.disk.config, runtime_mut().ui.config.encode());
        assert_eq!(store.disk.tools, runtime_mut().ui.tools.encode());
        assert_eq!(cube_lut(&store.disk.cube), working);
        (store.disk, working, frame)
    };

    let (disk_a, working_a, frame_a) = save(look_a);
    let (disk_b, working_b, frame_b) = save(look_b);
    assert_ne!(disk_a.cube, disk_b.cube);
    assert_ne!(disk_a.tools, disk_b.tools);
    assert_eq!(
        disk_a.base[8..BASE_BYTES - 4],
        disk_b.base[8..BASE_BYTES - 4]
    );
    assert_ne!(working_a, working_b);
    assert_ne!(frame_a, frame_b);

    // Every interrupted stage leaves the previous complete save and its look intact.
    for fail in [APPEND, STAGE_BASE, STAGE_CONFIG, STAGE_TOOLS, COMMIT] {
        install(look_a);
        *STORE.lock().unwrap() = Some(Store {
            disk: disk_a.clone(),
            ..Store::default()
        });
        STORE.lock().unwrap().as_mut().unwrap().fail = Some(fail);
        install(look_b);
        assert_eq!(
            gm1_save_slot(Some(slot_service), 0, scratch, SLOT_SNAPSHOT_BYTES),
            1
        );
        {
            let guard = STORE.lock().unwrap();
            let store = guard.as_ref().unwrap();
            assert_eq!(store.disk, disk_a);
            assert_eq!(store.ops.last(), Some(&ABORT));
        }
        *STORE.lock().unwrap() = Some(Store {
            disk: disk_a.clone(),
            ..Store::default()
        });
        assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 0);
        assert_eq!(
            &runtime_mut().working_lut_33[..WORKING_LUT_ENTRIES],
            working_a.as_slice()
        );
        assert_eq!(preview(&source), frame_a);
    }

    // Both mount orders finish with the exact complete save.
    for (disk, working, frame) in [
        (disk_a.clone(), &working_a, &frame_a),
        (disk_b.clone(), &working_b, &frame_b),
    ] {
        for tools_first in [false, true] {
            install(if tools_first { look_a } else { look_b });
            *STORE.lock().unwrap() = Some(Store {
                disk: disk.clone(),
                ..Store::default()
            });
            if tools_first {
                assert_eq!(gm1_tools_io(Some(config_io), 0), 0);
                assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 0);
            } else {
                assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 0);
                assert_eq!(gm1_tools_io(Some(config_io), 0), 0);
            }
            assert_eq!(
                &runtime_mut().working_lut_33[..WORKING_LUT_ENTRIES],
                working.as_slice()
            );
            assert_eq!(preview(&source), *frame);
        }
    }

    // A valid CRC on a swapped Studio sector is still rejected by the bound digest.
    install(look_b);
    let before = snapshot();
    *STORE.lock().unwrap() = Some(Store {
        disk: Disk {
            tools: disk_b.tools.clone(),
            ..disk_a.clone()
        },
        ..Store::default()
    });
    assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 1);
    assert_eq!(snapshot(), before);

    // Flipping a grade nibble with a valid CRC must also be rejected.
    let mut bad_grade = disk_a.clone();
    let byte = 8 + Studio::TONE_CONTRAST / 2;
    bad_grade.tools[byte] ^= 0x10;
    let crc = gm1_ui_core::crc32_ieee(&bad_grade.tools[..508]);
    bad_grade.tools[508..].copy_from_slice(&crc.to_le_bytes());
    *STORE.lock().unwrap() = Some(Store {
        disk: bad_grade,
        ..Store::default()
    });
    assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 1);
    assert_eq!(snapshot(), before);

    // Roll counters and generation are excluded from the digest and survive restore.
    let mut roll_only = disk_a.clone();
    let set_nibble = |buf: &mut [u8], setting: usize, value: u8| {
        let byte = 8 + setting / 2;
        let shift = 4 * (setting % 2);
        buf[byte] = (buf[byte] & !(0x0f << shift)) | ((value & 0x0f) << shift);
    };
    for (offset, value) in [(0, 13u8), (1, 2), (2, 1), (3, 9)] {
        set_nibble(&mut roll_only.tools, Studio::ROLL_USED_LO + offset, value);
    }
    let tools_crc = gm1_ui_core::crc32_ieee(&roll_only.tools[..508]);
    roll_only.tools[508..].copy_from_slice(&tools_crc.to_le_bytes());
    let mut cfg = StormConfig::decode(&roll_only.config).unwrap();
    cfg.slots[0].roll_shot = 123;
    roll_only.config.copy_from_slice(&cfg.encode());
    *STORE.lock().unwrap() = Some(Store {
        disk: roll_only,
        ..Store::default()
    });
    assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 0);
    assert_eq!(runtime_mut().ui.config.slots[0].roll_shot, 123);
    assert_eq!(runtime_mut().ui.tools.0[0].roll_used(), 13 + 32);
    assert!(runtime_mut().ui.tools.0[0].advance_lock());
    assert_eq!(runtime_mut().ui.tools.0[0].generation(), 9);
    assert_eq!(
        &runtime_mut().working_lut_33[..WORKING_LUT_ENTRIES],
        working_a.as_slice()
    );
    assert_eq!(preview(&source), frame_a);

    // Legacy version 1 sidecars still restore with the separately loaded Studio sectors.
    let mut legacy = disk_a.clone();
    legacy.base[..4].copy_from_slice(b"Q33\x01");
    let legacy_config: [u8; STORM_CFG_BYTES] = legacy.config.clone().try_into().unwrap();
    legacy.base[4..8].copy_from_slice(&config_grade_crc(&legacy_config));
    let old_crc = gm1_ui_core::crc32_ieee(&legacy.base[..BASE_BYTES - 4]);
    legacy.base[BASE_BYTES - 4..].copy_from_slice(&old_crc.to_le_bytes());
    for tools_first in [false, true] {
        install(look_b);
        *STORE.lock().unwrap() = Some(Store {
            disk: legacy.clone(),
            ..Store::default()
        });
        if tools_first {
            assert_eq!(gm1_tools_io(Some(config_io), 0), 0);
            assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 0);
        } else {
            assert_eq!(gm1_restore_slot(Some(config_io), scratch, BASE_BYTES), 0);
            assert_eq!(gm1_tools_io(Some(config_io), 0), 0);
        }
        assert_eq!(
            &runtime_mut().working_lut_33[..WORKING_LUT_ENTRIES],
            working_a.as_slice()
        );
        assert_eq!(preview(&source), frame_a);
    }
}

#[cfg(test)]
pub(super) unsafe fn check_shared_grade_parity() {
    extern crate std;
    use gm1_ui_core::studio::{Studio, Toolkit};
    use std::vec;

    let mut base = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    generate_recipe_lut_33(FilmRecipe::Portra400, &mut base);
    let rt = runtime_mut();
    rt.ui = UiController::default();
    rt.ui.config.active_slot = 0;
    rt.ui.active_slot_mut().engine_mode = LutEngineMode::ModeB_SoftwareNeon;
    rt.ui.active_slot_mut().params.opacity_pct = 85;
    rt.ui.active_slot_mut().params.contrast = 12;
    rt.ui.active_slot_mut().lab.set(0, 1);
    rt.ui.tools.0[0] = Studio::default();
    rt.ui.tools.0[0].0[Studio::TONE_CONTRAST] = 12;
    rt.ui.tools.0[0].0[Studio::TONE_WARMTH] = 10;
    rt.ui.tools.0[0].0[Studio::NEGATIVE] = 1;
    rt.ui.tools.0[0].0[Studio::CAMERA_PROFILE] = 2;
    rt.base_lut_33.copy_from_slice(&base);
    rebake_active_slot(rt, false);
    let expected = {
        let slot = *rt.ui.active_slot();
        let studio = *rt.ui.studio();
        let mut out = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
        gm1_lut::bake_grade_33(&base, None, &slot.params, &slot.lab, &studio.0, &mut out);
        out
    };
    assert_eq!(
        &rt.working_lut_33[..WORKING_LUT_ENTRIES],
        expected.as_slice()
    );
    // The config/toolkit inputs must also reproduce the same look after encode/decode.
    let decoded_cfg = StormConfig::decode(&rt.ui.config.encode()).unwrap();
    let decoded_tools = Toolkit::decode(&rt.ui.tools.encode()).unwrap();
    let mut decoded_out = vec![[0u16; 3]; WORKING_LUT_ENTRIES];
    gm1_lut::bake_grade_33(
        &base,
        None,
        &decoded_cfg.slots[0].params,
        &decoded_cfg.slots[0].lab,
        &decoded_tools.0[0].0,
        &mut decoded_out,
    );
    assert_eq!(expected, decoded_out);
    let mut hybrid = HybridIspLut::identity();
    let fit = fit_hybrid_isp_into(&expected, &mut hybrid);
    assert_eq!(rt.base_hybrid.shaper, hybrid.shaper);
    assert_eq!(rt.base_hybrid.residual_10, hybrid.residual_10);
    assert_eq!(rt.ui.auto_recommend_l1_17, fit.recommend_l1_17);
}

unsafe fn draw_exposure(f: CameraFrame, plane: *mut u32) {
    const U8_TO_Q12_FLOOR: [u16; 256] = {
        let mut table = [0u16; 256];
        let mut i = 0usize;
        while i < 256 {
            table[i] = ((i as u32 * 4096) / 255) as u16;
            i += 1;
        }
        table
    };
    let rt = runtime_mut();
    let settings = rt.ui.studio().exposure();
    let frame = core::slice::from_raw_parts(f.data, f.bytes);
    let mut target = OsdArgb8888Target {
        fb: core::slice::from_raw_parts_mut(plane, OSD_BYTES / 4),
        drawn_pixels: 0,
        dirty_rows: [0; 15],
    };
    let is_osd_size = f.width == 720 && f.height == 480;
    let post = settings[8] != 0;
    let lut = &rt.working_lut_33;
    let sample = |x: usize, y: usize| -> [u8; 3] {
        let i = if is_osd_size {
            y * 720 + x
        } else {
            (y * f.height / 480) * f.width + x * f.width / 720
        };
        let j = (i & !1) * 2;
        let pair = &frame[j..j + 4];
        let yv = if (i & 1) == 0 { pair[0] } else { pair[2] };
        gm1_lut::glitch::yuv_to_rgb_u8(yv, pair[1], pair[3]).into()
    };
    if gm1_ui_theme::scopes::active(settings) {
        let _ = gm1_ui_theme::scopes::draw(&mut target, settings, |x, y| {
            let rgb = sample(x, y);
            if post {
                gm1_lut::pipeline::tetrahedral_sample_q12_33(
                    lut,
                    [
                        U8_TO_Q12_FLOOR[rgb[0] as usize],
                        U8_TO_Q12_FLOOR[rgb[1] as usize],
                        U8_TO_Q12_FLOOR[rgb[2] as usize],
                    ],
                )
                .map(|c| ((u32::from(c) * 255 + 2048) >> 12) as u8)
            } else {
                rgb
            }
        });
    }
    let _ = gm1_ui_theme::sheets::draw(
        &mut target,
        rt.ui.studio(),
        rt.ui.config.active_slot,
        &rt.sheet,
        sample,
    );
}

/// Read (0) or commit (1) a Studio sector, or read (2) / commit (3) the extended `STORM1_EXT.BIN`
/// sector outside interrupt context.
/// # Safety
/// The platform must honor the synchronous ConfigIo contract.
#[no_mangle]
pub unsafe extern "C" fn gm1_tools_io(service: Option<ConfigIo>, write: u32) -> u32 {
    const EXT_PATH_C: &[u8] = b"/PRIVATE/LUMIX/LUTS/STORM1_EXT.BIN\0";
    let Some(service) = service else {
        return INVALID;
    };
    if write > 3 {
        return INVALID;
    }
    let Some(_sd) = RuntimeLease::try_lock(&SD_IN_USE) else {
        return BUSY;
    };
    let is_ext = write >= 2;
    let io_write = write & 1;
    let path = if is_ext { EXT_PATH_C } else { TOOLS_PATH };
    let mut bytes = if io_write == 1 {
        let Some(_lease) = RuntimeLease::acquire() else {
            return BUSY;
        };
        if is_ext {
            runtime_mut().ui.ext.encode()
        } else {
            runtime_mut().ui.tools.encode()
        }
    } else {
        [0; 512]
    };
    if service(io_write, path.as_ptr(), bytes.as_mut_ptr(), 512) != 512 {
        return 1;
    }
    if io_write == 0 {
        if is_ext {
            let Some(ext) = gm1_ui_core::ext::ExtToolkit::decode(&bytes) else {
                return 1;
            };
            let Some(_lease) = RuntimeLease::acquire() else {
                return BUSY;
            };
            runtime_mut().ui.ext = ext;
        } else {
            let Some(settings) = gm1_ui_core::studio::Toolkit::decode(&bytes) else {
                return 1;
            };
            let Some(_lease) = RuntimeLease::acquire() else {
                return BUSY;
            };
            let rt = runtime_mut();
            rt.ui.tools = settings;
            rt.ui.sync_shooting();
            rebake_active_slot(rt, false);
        }
    }
    0
}

/// Render one configured bracket image from the same unmodified exposure.
/// # Safety
/// Both descriptors must be readable. Hold synchronized, exclusive ownership
/// of their separate planes until return. The source must be ungraded.
#[no_mangle]
pub unsafe extern "C" fn gm1_bracket(
    src: *const CameraFrame,
    dst: *const CameraFrame,
    index: u32,
) -> u32 {
    if src.is_null() || dst.is_null() || !src.is_aligned() || !dst.is_aligned() {
        return INVALID;
    }
    let a = src.read();
    let b = dst.read();
    if !a.valid()
        || !b.valid()
        || (a.width, a.height) != (b.width, b.height)
        || !disjoint(a.data as usize, a.bytes, b.data as usize, b.bytes)
        || [src, dst].iter().any(|d| {
            !disjoint(
                *d as usize,
                size_of::<CameraFrame>(),
                b.data as usize,
                b.bytes,
            )
        })
    {
        return INVALID;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let ui = &runtime_mut().ui;
    if ui.shell_mode == ShellMode::StockFallbackMode {
        return 0;
    }
    let s = ui.studio();
    if s.bracket_count() == 0 || index > u32::from(s.bracket_count()) {
        return INVALID;
    }
    core::ptr::copy_nonoverlapping(a.data, b.data, b.bytes);
    let profile = s.0[153 + index as usize];
    if profile != 0 {
        gm1_lut::shooting::packed(core::slice::from_raw_parts_mut(b.data, b.bytes), profile);
    }
    Armv7CacheControl.clean_dcache_range(b.data, b.bytes);
    b.bytes as u32
}

/// Copy the last enabled shutter snapshot, including both settings sectors.
/// # Safety
/// Supply exclusive writable external memory of at least the stated capacity.
#[no_mangle]
pub unsafe extern "C" fn gm1_shot_metadata(out: *mut u8, cap: usize) -> u32 {
    const LEN: usize = gm1_ui_core::shooting::META_BYTES;
    if cap < LEN || !external(out, LEN) {
        return INVALID;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let rt = runtime_mut();
    if !rt.has_metadata || rt.ui.shell_mode == ShellMode::StockFallbackMode {
        return 0;
    }
    core::ptr::copy_nonoverlapping(rt.metadata.as_ptr(), out, LEN);
    Armv7CacheControl.clean_dcache_range(out, LEN);
    LEN as u32
}

/// Resolve a requested focus distance against a platform-calibrated lens table.
/// # Safety
/// Supply six readable aligned positions at 1, 1.5, 2, 3, 5 metres and infinity.
/// The adapter alone owns the motor. No physical move occurs here.
#[no_mangle]
pub unsafe extern "C" fn gm1_snap_position(table: *const u16, len: usize) -> u32 {
    if len != 6 || !table.is_aligned() || !external(table.cast(), 12) {
        return INVALID;
    }
    let Some(_lease) = RuntimeLease::acquire() else {
        return BUSY;
    };
    let ui = &runtime_mut().ui;
    if ui.shell_mode == ShellMode::StockFallbackMode {
        return INVALID;
    }
    let index = ui.studio().0[gm1_ui_core::studio::Studio::SNAP_FOCUS];
    if !(1..=6).contains(&index) {
        return INVALID;
    }
    let position = table.add(index as usize - 1).read();
    if position == u16::MAX {
        return INVALID;
    }
    u32::from(position)
}

/// Bounded passive video observer statistics (`36` bytes, C-ABI safe).
/// Stock firmware retains full ownership of recording, encoding, audio, and file I/O.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoStats {
    /// `0` = Idle, `1` = Recording.
    pub state: u32,
    /// `0` = Disabled (direct passthrough), `1` = Enabled observer.
    pub enabled: u32,
    pub clip_count: u32,
    pub abort_count: u32,
    pub clip_frames: u32,
    pub total_frames: u32,
    pub rejected_frames: u32,
    pub last_width: u32,
    pub last_height: u32,
}

/// Stock encoder handoff callback receiving the unmodified borrowed `CameraFrame` descriptor.
pub type VideoFrameSink = unsafe extern "C" fn(*const CameraFrame) -> u32;

pub const VIDEO_EVENT_QUERY: u32 = 0;
pub const VIDEO_EVENT_START: u32 = 1;
pub const VIDEO_EVENT_FRAME: u32 = 2;
pub const VIDEO_EVENT_STOP: u32 = 3;
pub const VIDEO_EVENT_ABORT: u32 = 4;
pub const VIDEO_EVENT_DISABLE: u32 = 5;
pub const VIDEO_EVENT_ENABLE: u32 = 6;

const VIDEO_FOURCC_NV12: u32 = u32::from_le_bytes(*b"NV12");
static VIDEO_IN_USE: AtomicBool = AtomicBool::new(false);
static mut VIDEO_STATE: VideoStats = VideoStats {
    state: 0,
    enabled: 0,
    clip_count: 0,
    abort_count: 0,
    clip_frames: 0,
    total_frames: 0,
    rejected_frames: 0,
    last_width: 0,
    last_height: 0,
};

fn valid_video_frame(f: &CameraFrame) -> bool {
    if f.owner != 1 || f.width < 2 || f.height < 2 || !f.width.is_multiple_of(2) {
        return false;
    }
    let min_bytes = match f.format {
        YUYV => {
            let Some(min_stride) = f.width.checked_mul(2) else {
                return false;
            };
            if f.stride < min_stride {
                return false;
            }
            f.stride.checked_mul(f.height)
        }
        VIDEO_FOURCC_NV12 => {
            if !f.height.is_multiple_of(2) || f.stride < f.width {
                return false;
            }
            f.stride
                .checked_mul(f.height)
                .and_then(|y| y.checked_add(y / 2))
        }
        _ => return false,
    };
    let Some(min_bytes) = min_bytes else {
        return false;
    };
    f.bytes >= min_bytes && external(f.data, f.bytes)
}

/// Opt-in passive video recording observer (dispatch word 43).
///
/// Observes recording lifecycle (`START`, `FRAME`, `STOP`, `ABORT`) with bounded counters and
/// hands every valid frame through unchanged to `sink` exactly once without retaining the
/// borrowed pointer or touching still-shot seeds, roll counters, or settings.
///
/// # Safety
/// `frame` (when non-null) must point to a valid aligned `CameraFrame` descriptor.
/// `out_stats` (when non-null) must point to writable external memory for `VideoStats`.
#[no_mangle]
pub unsafe extern "C" fn gm1_video_hook(
    event: u32,
    frame: *const CameraFrame,
    sink: Option<VideoFrameSink>,
    out_stats: *mut VideoStats,
) -> u32 {
    if !out_stats.is_null()
        && (!out_stats.is_aligned()
            || !external(out_stats.cast(), core::mem::size_of::<VideoStats>()))
    {
        return INVALID;
    }
    let Some(_lease) = RuntimeLease::try_lock(&VIDEO_IN_USE) else {
        return BUSY;
    };
    let st = &mut *core::ptr::addr_of_mut!(VIDEO_STATE);
    let rc = match event {
        VIDEO_EVENT_QUERY => 0,
        VIDEO_EVENT_DISABLE => {
            st.enabled = 0;
            0
        }
        VIDEO_EVENT_ENABLE => {
            st.enabled = 1;
            0
        }
        VIDEO_EVENT_START => {
            if st.state != 0 {
                1
            } else {
                st.state = 1;
                st.clip_frames = 0;
                st.clip_count = st.clip_count.saturating_add(1);
                0
            }
        }
        VIDEO_EVENT_STOP => {
            if st.state == 0 {
                1
            } else {
                st.state = 0;
                0
            }
        }
        VIDEO_EVENT_ABORT => {
            st.state = 0;
            st.clip_frames = 0;
            st.abort_count = st.abort_count.saturating_add(1);
            0
        }
        VIDEO_EVENT_FRAME => {
            if frame.is_null()
                || !frame.is_aligned()
                || !external(frame.cast(), core::mem::size_of::<CameraFrame>())
            {
                st.rejected_frames = st.rejected_frames.saturating_add(1);
                INVALID
            } else {
                let desc = frame.read();
                if !valid_video_frame(&desc) {
                    st.rejected_frames = st.rejected_frames.saturating_add(1);
                    INVALID
                } else if st.enabled == 0 {
                    // Disabled observer: hand through unchanged immediately without gating stock encoder.
                    if let Some(cb) = sink {
                        cb(frame)
                    } else {
                        0
                    }
                } else if st.state != 1 {
                    st.rejected_frames = st.rejected_frames.saturating_add(1);
                    1
                } else {
                    st.clip_frames = st.clip_frames.saturating_add(1);
                    st.total_frames = st.total_frames.saturating_add(1);
                    st.last_width = desc.width as u32;
                    st.last_height = desc.height as u32;
                    if let Some(cb) = sink {
                        cb(frame)
                    } else {
                        0
                    }
                }
            }
        }
        _ => INVALID,
    };
    if !out_stats.is_null() {
        out_stats.write(*st);
        Armv7CacheControl.clean_dcache_range(out_stats.cast(), core::mem::size_of::<VideoStats>());
    }
    rc
}

#[cfg(test)]
mod video_tests {
    use super::*;
    use core::sync::atomic::AtomicU32;

    static SINK_CALLS: AtomicU32 = AtomicU32::new(0);
    static LAST_PTR: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn mock_sink(frame: *const CameraFrame) -> u32 {
        SINK_CALLS.fetch_add(1, Ordering::Relaxed);
        LAST_PTR.store((*frame).data as usize as u32, Ordering::Relaxed);
        0
    }

    #[test]
    fn video_hook_lifecycle_contention_passthrough_and_still_isolation() {
        unsafe {
            SINK_CALLS.store(0, Ordering::Relaxed);
            // Reset static observer state for isolated host test.
            *core::ptr::addr_of_mut!(VIDEO_STATE) = VideoStats::default();

            let mut stats = VideoStats::default();
            let mut raw = [0x5Au8; 64 * 48 * 2 + 64];
            let orig = raw;
            let frame = CameraFrame {
                data: raw.as_mut_ptr().add(32),
                bytes: 64 * 48 * 2,
                width: 64,
                height: 48,
                stride: 64 * 2,
                format: YUYV,
                owner: 1,
            };

            // 1. Disabled observer hands valid frame straight through unchanged.
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_FRAME, &frame, Some(mock_sink), &mut stats),
                0
            );
            assert_eq!(SINK_CALLS.load(Ordering::Relaxed), 1);
            assert_eq!(raw, orig);

            // 2. Enable observer -> frame before START is rejected without invoking sink.
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_ENABLE, core::ptr::null(), None, &mut stats),
                0
            );
            assert_eq!(stats.enabled, 1);
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_FRAME, &frame, Some(mock_sink), &mut stats),
                1
            );
            assert_eq!(SINK_CALLS.load(Ordering::Relaxed), 1);

            // 3. START -> repeated START rejected -> 2 valid frames -> STOP -> repeated STOP rejected.
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_START, core::ptr::null(), None, &mut stats),
                0
            );
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_START, core::ptr::null(), None, &mut stats),
                1
            );
            for _ in 0..2 {
                assert_eq!(
                    gm1_video_hook(VIDEO_EVENT_FRAME, &frame, Some(mock_sink), &mut stats),
                    0
                );
            }
            assert_eq!(stats.clip_frames, 2);
            assert_eq!(stats.total_frames, 2);
            assert_eq!(SINK_CALLS.load(Ordering::Relaxed), 3);
            assert_eq!(raw, orig);

            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_STOP, core::ptr::null(), None, &mut stats),
                0
            );
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_STOP, core::ptr::null(), None, &mut stats),
                1
            );

            // 4. Restart -> ABORT resets active clip cleanly; invalid format rejected cleanly.
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_START, core::ptr::null(), None, &mut stats),
                0
            );
            let mut bad = frame;
            bad.format = u32::from_le_bytes(*b"RGBA");
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_FRAME, &bad, Some(mock_sink), &mut stats),
                INVALID
            );
            assert_eq!(SINK_CALLS.load(Ordering::Relaxed), 3);
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_ABORT, core::ptr::null(), None, &mut stats),
                0
            );
            assert_eq!(stats.state, 0);
            assert_eq!(stats.abort_count, 1);

            // 5. Contention returns BUSY without blocking.
            VIDEO_IN_USE.store(true, Ordering::Release);
            assert_eq!(
                gm1_video_hook(VIDEO_EVENT_FRAME, &frame, Some(mock_sink), &mut stats),
                BUSY
            );
            VIDEO_IN_USE.store(false, Ordering::Release);
        }
    }
}
