//! Dynamic `libloading` FFI wrapper over Unicorn Engine 2 (`libunicorn.2.dylib` / `libunicorn.so.2`)
//! for in-process bare-metal ARMv7-A Cortex-A9 + VFPv3/NEON hardware co-simulation.

use std::env;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use libloading::Library;

pub const UC_ARCH_ARM: u32 = 1;
pub const UC_MODE_ARM: u32 = 0;
pub const UC_MODE_THUMB: u32 = 16;
pub const UC_PROT_ALL: u32 = 7;

pub const UC_HOOK_CODE: c_int = 4;
pub const UC_HOOK_BLOCK: c_int = 8;
pub const UC_HOOK_MEM_READ: c_int = 1024;
pub const UC_HOOK_MEM_WRITE: c_int = 2048;

pub const UC_MEM_READ: c_int = 16;
pub const UC_MEM_WRITE: c_int = 17;

pub const UC_ARM_REG_CPSR: c_int = 3;
pub const UC_ARM_REG_FPEXC: c_int = 4;
pub const UC_ARM_REG_FPSCR: c_int = 6;
pub const UC_ARM_REG_LR: c_int = 10;
pub const UC_ARM_REG_PC: c_int = 11;
pub const UC_ARM_REG_SP: c_int = 12;
pub const UC_ARM_REG_D0: c_int = 14;
pub const UC_ARM_REG_D31: c_int = 45;
pub const UC_ARM_REG_R0: c_int = 66;
pub const UC_ARM_REG_R1: c_int = 67;
pub const UC_ARM_REG_R2: c_int = 68;
pub const UC_ARM_REG_R3: c_int = 69;
pub const UC_ARM_REG_R4: c_int = 70;
pub const UC_ARM_REG_R5: c_int = 71;
pub const UC_ARM_REG_R6: c_int = 72;
pub const UC_ARM_REG_R7: c_int = 73;
pub const UC_ARM_REG_R8: c_int = 74;
pub const UC_ARM_REG_R9: c_int = 75;
pub const UC_ARM_REG_R10: c_int = 76;
pub const UC_ARM_REG_R11: c_int = 77;
pub const UC_ARM_REG_R12: c_int = 78;
pub const UC_ARM_REG_C1_C0_2: c_int = 111;

const UC_CTL_TB_REMOVE_CACHE_WRITE: c_int = 0x4800_0009;

type UcEnginePtr = *mut c_void;
pub type UcHookHandle = usize;

type UcOpenFn = unsafe extern "C" fn(u32, u32, *mut UcEnginePtr) -> c_int;
type UcCloseFn = unsafe extern "C" fn(UcEnginePtr) -> c_int;
type UcStrerrorFn = unsafe extern "C" fn(c_int) -> *const c_char;
type UcMemMapFn = unsafe extern "C" fn(UcEnginePtr, u64, usize, u32) -> c_int;
type UcMemReadFn = unsafe extern "C" fn(UcEnginePtr, u64, *mut u8, usize) -> c_int;
type UcMemWriteFn = unsafe extern "C" fn(UcEnginePtr, u64, *const u8, usize) -> c_int;
type UcRegReadFn = unsafe extern "C" fn(UcEnginePtr, c_int, *mut c_void) -> c_int;
type UcRegWriteFn = unsafe extern "C" fn(UcEnginePtr, c_int, *const c_void) -> c_int;
type UcEmuStartFn = unsafe extern "C" fn(UcEnginePtr, u64, u64, u64, usize) -> c_int;
type UcEmuStopFn = unsafe extern "C" fn(UcEnginePtr) -> c_int;
type UcHookAddFn = unsafe extern "C" fn(
    UcEnginePtr,
    *mut UcHookHandle,
    c_int,
    *const c_void,
    *mut c_void,
    u64,
    u64,
    ...
) -> c_int;
type UcHookDelFn = unsafe extern "C" fn(UcEnginePtr, UcHookHandle) -> c_int;
type UcCtlFn = unsafe extern "C" fn(UcEnginePtr, c_int, ...) -> c_int;

struct UnicornApi {
    _lib: Library,
    uc_open: UcOpenFn,
    uc_close: UcCloseFn,
    uc_strerror: UcStrerrorFn,
    uc_mem_map: UcMemMapFn,
    uc_mem_read: UcMemReadFn,
    uc_mem_write: UcMemWriteFn,
    uc_reg_read: UcRegReadFn,
    uc_reg_write: UcRegWriteFn,
    uc_emu_start: UcEmuStartFn,
    uc_emu_stop: UcEmuStopFn,
    uc_hook_add: UcHookAddFn,
    uc_hook_del: UcHookDelFn,
    uc_ctl: UcCtlFn,
}

unsafe impl Send for UnicornApi {}
unsafe impl Sync for UnicornApi {}

static UNICORN_API: OnceLock<Result<UnicornApi, String>> = OnceLock::new();

/// Locate `libunicorn.2.dylib` / `libunicorn.so.2` across `UNICORN_LIB_PATH`, `.venv/`, or system paths.
pub fn discover_unicorn_candidates(repo_root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(p) = env::var("UNICORN_LIB_PATH") {
        if !p.is_empty() {
            out.push(PathBuf::from(p));
        }
    }
    let venv_lib = repo_root.join(".venv").join("lib");
    if let Ok(entries) = fs::read_dir(&venv_lib) {
        for entry in entries.flatten() {
            let ul = entry
                .path()
                .join("site-packages")
                .join("unicorn")
                .join("lib");
            for name in ["libunicorn.2.dylib", "libunicorn.so.2", "libunicorn.dylib"] {
                let cand = ul.join(name);
                if cand.is_file() {
                    out.push(cand);
                }
            }
        }
    }
    for sys in [
        "/opt/homebrew/lib/libunicorn.2.dylib",
        "/usr/local/lib/libunicorn.2.dylib",
        "libunicorn.2.dylib",
        "libunicorn.so.2",
    ] {
        out.push(PathBuf::from(sys));
    }
    out
}

fn load_api(repo_root: &Path) -> &'static Result<UnicornApi, String> {
    UNICORN_API.get_or_init(|| {
        let mut errs = Vec::new();
        for cand in discover_unicorn_candidates(repo_root) {
            unsafe {
                match Library::new(&cand) {
                    Ok(lib) => {
                        macro_rules! sym {
                            ($name:literal, $ty:ty) => {
                                *lib.get::<$ty>($name).map_err(|e| {
                                    format!("missing symbol {:?} in {}: {e}", $name, cand.display())
                                })?
                            };
                        }
                        let uc_open = sym!(b"uc_open\0", UcOpenFn);
                        let uc_close = sym!(b"uc_close\0", UcCloseFn);
                        let uc_strerror = sym!(b"uc_strerror\0", UcStrerrorFn);
                        let uc_mem_map = sym!(b"uc_mem_map\0", UcMemMapFn);
                        let uc_mem_read = sym!(b"uc_mem_read\0", UcMemReadFn);
                        let uc_mem_write = sym!(b"uc_mem_write\0", UcMemWriteFn);
                        let uc_reg_read = sym!(b"uc_reg_read\0", UcRegReadFn);
                        let uc_reg_write = sym!(b"uc_reg_write\0", UcRegWriteFn);
                        let uc_emu_start = sym!(b"uc_emu_start\0", UcEmuStartFn);
                        let uc_emu_stop = sym!(b"uc_emu_stop\0", UcEmuStopFn);
                        let uc_hook_add = sym!(b"uc_hook_add\0", UcHookAddFn);
                        let uc_hook_del = sym!(b"uc_hook_del\0", UcHookDelFn);
                        let uc_ctl = sym!(b"uc_ctl\0", UcCtlFn);
                        return Ok(UnicornApi {
                            _lib: lib,
                            uc_open,
                            uc_close,
                            uc_strerror,
                            uc_mem_map,
                            uc_mem_read,
                            uc_mem_write,
                            uc_reg_read,
                            uc_reg_write,
                            uc_emu_start,
                            uc_emu_stop,
                            uc_hook_add,
                            uc_hook_del,
                            uc_ctl,
                        });
                    }
                    Err(e) => errs.push(format!("{}: {e}", cand.display())),
                }
            }
        }
        Err(format!(
            "Unable to load libunicorn.2 ({{dylib,so}}): {}",
            errs.join("; ")
        ))
    })
}

pub fn unicorn_available(repo_root: &Path) -> bool {
    load_api(repo_root).is_ok()
}

#[derive(Debug, Clone)]
pub struct UcError {
    pub code: c_int,
    pub message: String,
}

impl std::fmt::Display for UcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Unicorn error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for UcError {}

/// Raw engine handle passed into synchronous Unicorn callbacks during `emu_start`.
#[derive(Clone, Copy)]
pub struct UcCallbackCtx {
    api: &'static UnicornApi,
    uc: UcEnginePtr,
}

impl UcCallbackCtx {
    pub fn reg_read_u32(self, reg: c_int) -> u32 {
        let mut val = 0u32;
        let rc = unsafe { (self.api.uc_reg_read)(self.uc, reg, (&mut val as *mut u32).cast()) };
        assert_eq!(rc, 0, "uc_reg_read({reg}) failed in callback");
        val
    }

    pub fn reg_write_u32(self, reg: c_int, val: u32) {
        let rc = unsafe { (self.api.uc_reg_write)(self.uc, reg, (&val as *const u32).cast()) };
        assert_eq!(rc, 0, "uc_reg_write({reg}) failed in callback");
    }

    pub fn mem_read(self, addr: u64, len: usize) -> Vec<u8> {
        let mut buf = vec![0u8; len];
        let rc = unsafe { (self.api.uc_mem_read)(self.uc, addr, buf.as_mut_ptr(), len) };
        assert_eq!(rc, 0, "uc_mem_read(0x{addr:x}, {len}) failed in callback");
        buf
    }

    pub fn mem_write(self, addr: u64, data: &[u8]) {
        let rc = unsafe { (self.api.uc_mem_write)(self.uc, addr, data.as_ptr(), data.len()) };
        assert_eq!(
            rc,
            0,
            "uc_mem_write(0x{addr:x}, {}) failed in callback",
            data.len()
        );
    }

    pub fn emu_stop(self) {
        let _ = unsafe { (self.api.uc_emu_stop)(self.uc) };
    }
}

struct CodeHookBox {
    api: &'static UnicornApi,
    cb: Box<dyn FnMut(UcCallbackCtx, u64, u32)>,
}

struct MemHookBox {
    api: &'static UnicornApi,
    cb: Box<dyn FnMut(UcCallbackCtx, c_int, u64, usize, i64)>,
}

unsafe extern "C" fn code_hook_trampoline(
    uc: UcEnginePtr,
    address: u64,
    size: u32,
    user_data: *mut c_void,
) {
    let b = &mut *user_data.cast::<CodeHookBox>();
    let ctx = UcCallbackCtx { api: b.api, uc };
    (b.cb)(ctx, address, size);
}

unsafe extern "C" fn mem_hook_trampoline(
    uc: UcEnginePtr,
    access: c_int,
    address: u64,
    size: c_int,
    value: i64,
    user_data: *mut c_void,
) {
    let b = &mut *user_data.cast::<MemHookBox>();
    let ctx = UcCallbackCtx { api: b.api, uc };
    (b.cb)(ctx, access, address, size.max(0) as usize, value);
}

enum HookAllocation {
    Code(UcHookHandle, *mut CodeHookBox),
    Mem(UcHookHandle, *mut MemHookBox),
}

pub struct ArmUnicorn {
    api: &'static UnicornApi,
    uc: UcEnginePtr,
    hooks: Vec<HookAllocation>,
}

impl ArmUnicorn {
    pub fn new(repo_root: &Path) -> Result<Self, String> {
        let api = match load_api(repo_root) {
            Ok(a) => a,
            Err(e) => return Err(e.clone()),
        };
        let mut uc: UcEnginePtr = std::ptr::null_mut();
        let rc = unsafe { (api.uc_open)(UC_ARCH_ARM, UC_MODE_ARM, &mut uc) };
        if rc != 0 {
            return Err(format!("uc_open(ARM) failed with code {rc}"));
        }
        Ok(Self {
            api,
            uc,
            hooks: Vec::new(),
        })
    }

    fn check(&self, rc: c_int) -> Result<(), UcError> {
        if rc == 0 {
            return Ok(());
        }
        let msg = unsafe {
            let p = (self.api.uc_strerror)(rc);
            if p.is_null() {
                "unknown error".to_string()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        Err(UcError {
            code: rc,
            message: msg,
        })
    }

    pub fn enable_vfp(&mut self) -> Result<(), UcError> {
        let cpacr = self.reg_read_u32(UC_ARM_REG_C1_C0_2)?;
        self.reg_write_u32(UC_ARM_REG_C1_C0_2, cpacr | (0xF << 20))?;
        self.reg_write_u32(UC_ARM_REG_FPEXC, 0x4000_0000)
    }

    pub fn mem_map(&mut self, addr: u64, size: usize) -> Result<(), UcError> {
        let rc = unsafe { (self.api.uc_mem_map)(self.uc, addr, size, UC_PROT_ALL) };
        self.check(rc)
    }

    pub fn mem_write(&mut self, addr: u64, data: &[u8]) -> Result<(), UcError> {
        let rc = unsafe { (self.api.uc_mem_write)(self.uc, addr, data.as_ptr(), data.len()) };
        self.check(rc)
    }

    pub fn mem_read(&self, addr: u64, size: usize) -> Result<Vec<u8>, UcError> {
        let mut out = vec![0u8; size];
        let rc = unsafe { (self.api.uc_mem_read)(self.uc, addr, out.as_mut_ptr(), size) };
        self.check(rc)?;
        Ok(out)
    }

    pub fn write_u32(&mut self, addr: u64, val: u32) -> Result<(), UcError> {
        self.mem_write(addr, &val.to_le_bytes())
    }

    pub fn write_u16(&mut self, addr: u64, val: u16) -> Result<(), UcError> {
        self.mem_write(addr, &val.to_le_bytes())
    }

    pub fn read_u32(&self, addr: u64) -> Result<u32, UcError> {
        let b = self.mem_read(addr, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn reg_read_u32(&self, reg: c_int) -> Result<u32, UcError> {
        let mut val = 0u32;
        let rc = unsafe { (self.api.uc_reg_read)(self.uc, reg, (&mut val as *mut u32).cast()) };
        self.check(rc)?;
        Ok(val)
    }

    pub fn reg_write_u32(&mut self, reg: c_int, val: u32) -> Result<(), UcError> {
        let rc = unsafe { (self.api.uc_reg_write)(self.uc, reg, (&val as *const u32).cast()) };
        self.check(rc)
    }

    pub fn reg_read_u64(&self, reg: c_int) -> Result<u64, UcError> {
        let mut val = 0u64;
        let rc = unsafe { (self.api.uc_reg_read)(self.uc, reg, (&mut val as *mut u64).cast()) };
        self.check(rc)?;
        Ok(val)
    }

    pub fn reg_write_u64(&mut self, reg: c_int, val: u64) -> Result<(), UcError> {
        let rc = unsafe { (self.api.uc_reg_write)(self.uc, reg, (&val as *const u64).cast()) };
        self.check(rc)
    }

    pub fn emu_start(&mut self, begin: u64, until: u64, max_insns: usize) -> Result<(), UcError> {
        let rc = unsafe { (self.api.uc_emu_start)(self.uc, begin, until, 0, max_insns) };
        self.check(rc)
    }

    pub fn ctl_remove_cache(&mut self, begin: u64, end: u64) -> Result<(), UcError> {
        let rc = unsafe { (self.api.uc_ctl)(self.uc, UC_CTL_TB_REMOVE_CACHE_WRITE, begin, end) };
        self.check(rc)
    }

    pub fn hook_del(&mut self, handle: UcHookHandle) -> Result<(), UcError> {
        let rc = unsafe { (self.api.uc_hook_del)(self.uc, handle) };
        self.check(rc)?;
        if let Some(pos) = self.hooks.iter().position(|h| match h {
            HookAllocation::Code(hh, _) | HookAllocation::Mem(hh, _) => *hh == handle,
        }) {
            let removed = self.hooks.swap_remove(pos);
            unsafe {
                match removed {
                    HookAllocation::Code(_, ptr) => drop(Box::from_raw(ptr)),
                    HookAllocation::Mem(_, ptr) => drop(Box::from_raw(ptr)),
                }
            }
        }
        Ok(())
    }

    pub fn add_code_or_block_hook<F>(
        &mut self,
        hook_type: c_int,
        begin: u64,
        end: u64,
        cb: F,
    ) -> Result<UcHookHandle, UcError>
    where
        F: FnMut(UcCallbackCtx, u64, u32) + 'static,
    {
        debug_assert!(hook_type == UC_HOOK_CODE || hook_type == UC_HOOK_BLOCK);
        let raw = Box::into_raw(Box::new(CodeHookBox {
            api: self.api,
            cb: Box::new(cb),
        }));
        let mut hh: UcHookHandle = 0;
        let rc = unsafe {
            (self.api.uc_hook_add)(
                self.uc,
                &mut hh,
                hook_type,
                code_hook_trampoline as *const c_void,
                raw.cast(),
                begin,
                end,
            )
        };
        if let Err(e) = self.check(rc) {
            unsafe {
                drop(Box::from_raw(raw));
            }
            return Err(e);
        }
        self.hooks.push(HookAllocation::Code(hh, raw));
        Ok(hh)
    }

    pub fn add_mem_hook<F>(
        &mut self,
        hook_type: c_int,
        begin: u64,
        end: u64,
        cb: F,
    ) -> Result<UcHookHandle, UcError>
    where
        F: FnMut(UcCallbackCtx, c_int, u64, usize, i64) + 'static,
    {
        let raw = Box::into_raw(Box::new(MemHookBox {
            api: self.api,
            cb: Box::new(cb),
        }));
        let mut hh: UcHookHandle = 0;
        let rc = unsafe {
            (self.api.uc_hook_add)(
                self.uc,
                &mut hh,
                hook_type,
                mem_hook_trampoline as *const c_void,
                raw.cast(),
                begin,
                end,
            )
        };
        if let Err(e) = self.check(rc) {
            unsafe {
                drop(Box::from_raw(raw));
            }
            return Err(e);
        }
        self.hooks.push(HookAllocation::Mem(hh, raw));
        Ok(hh)
    }
}

impl Drop for ArmUnicorn {
    fn drop(&mut self) {
        for h in self.hooks.drain(..) {
            unsafe {
                match h {
                    HookAllocation::Code(hh, ptr) => {
                        let _ = (self.api.uc_hook_del)(self.uc, hh);
                        drop(Box::from_raw(ptr));
                    }
                    HookAllocation::Mem(hh, ptr) => {
                        let _ = (self.api.uc_hook_del)(self.uc, hh);
                        drop(Box::from_raw(ptr));
                    }
                }
            }
        }
        if !self.uc.is_null() {
            unsafe {
                let _ = (self.api.uc_close)(self.uc);
            }
        }
    }
}
