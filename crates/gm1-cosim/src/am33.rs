//! Typed Rust protocol driver for GNU GDB 16.3's AM33-2 simulator (`gm5-mn103-sim-rtos_aliases`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use tempfile::TempDir;

pub const REG_D0: usize = 0;
pub const REG_D1: usize = 1;
pub const REG_D2: usize = 2;
pub const REG_D3: usize = 3;
pub const REG_A0: usize = 4;
pub const REG_A1: usize = 5;
pub const REG_A2: usize = 6;
pub const REG_A3: usize = 7;
pub const REG_SP: usize = 8;
pub const REG_PC: usize = 9;

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[derive(Debug, Clone, Deserialize)]
struct RawSimOutput {
    pub stop: String,
    #[serde(default)]
    pub steps: u64,
    #[serde(default)]
    pub pc: serde_json::Value,
    #[serde(default)]
    pub registers: Vec<serde_json::Value>,
}

#[derive(Debug, Clone)]
pub struct Am33StepResult {
    pub stop: String,
    pub steps: u64,
    pub pc: u32,
    pub registers: [u32; 10],
    pub dumps: BTreeMap<String, Vec<u8>>,
}

fn parse_json_u32(v: &serde_json::Value) -> u32 {
    if let Some(n) = v.as_u64() {
        return n as u32;
    }
    if let Some(s) = v.as_str() {
        let clean = s.trim().trim_start_matches("0x").trim_start_matches("0X");
        return u32::from_str_radix(clean, 16).unwrap_or(0);
    }
    0
}

#[derive(Debug, Clone)]
pub struct Am33StepSpec {
    pub extra_maps: Vec<(u32, u32)>,
    pub extra_loads: Vec<(u32, PathBuf)>,
    pub mem_writes: BTreeMap<u32, Vec<u8>>,
    pub regs: BTreeMap<usize, u32>,
    pub stops: BTreeMap<u32, String>,
    pub dumps: BTreeMap<String, (u32, usize)>,
    pub budget: u64,
}

impl Default for Am33StepSpec {
    fn default() -> Self {
        Self {
            extra_maps: Vec::new(),
            extra_loads: Vec::new(),
            mem_writes: BTreeMap::new(),
            regs: BTreeMap::new(),
            stops: BTreeMap::new(),
            dumps: BTreeMap::new(),
            budget: 40_000,
        }
    }
}

pub struct Am33Runner {
    sim_bin: PathBuf,
    _rom_dir: TempDir,
    pub prog_path: PathBuf,
    pub prog2_path: PathBuf,
}

impl Am33Runner {
    pub fn new(sim_bin: PathBuf, prog_bytes: &[u8], prog2_bytes: &[u8]) -> Result<Self, String> {
        let rom_dir = tempfile::Builder::new()
            .prefix("gm1-cosim-am33-roms-")
            .tempdir()
            .map_err(|e| format!("tempdir failed: {e}"))?;
        let prog_path = rom_dir.path().join("00_program_patched.bin");
        let prog2_path = rom_dir.path().join("02_program2_patched.bin");
        fs::write(&prog_path, prog_bytes).map_err(|e| format!("write prog: {e}"))?;
        fs::write(&prog2_path, prog2_bytes).map_err(|e| format!("write prog2: {e}"))?;
        Ok(Self {
            sim_bin,
            _rom_dir: rom_dir,
            prog_path,
            prog2_path,
        })
    }

    pub fn run(&self, spec: &Am33StepSpec) -> Result<Am33StepResult, String> {
        self.run_with_roms(&self.prog_path, &self.prog2_path, spec)
    }

    pub fn run_with_prog2(
        &self,
        prog2_override: &Path,
        spec: &Am33StepSpec,
    ) -> Result<Am33StepResult, String> {
        self.run_with_roms(&self.prog_path, prog2_override, spec)
    }

    pub fn run_with_roms(
        &self,
        prog_override: &Path,
        prog2_override: &Path,
        spec: &Am33StepSpec,
    ) -> Result<Am33StepResult, String> {
        let step_dir = tempfile::Builder::new()
            .prefix("gm1-am33-step-")
            .tempdir()
            .map_err(|e| format!("step tempdir: {e}"))?;
        let mut script = String::with_capacity(4096);
        let _ = writeln!(script, "MAP 0x40000000 0x00880000");
        let _ = writeln!(script, "LOAD 0x40000000 {}", prog_override.display());
        let _ = writeln!(script, "MAP 0x7BC00000 0x00360000");
        let _ = writeln!(script, "LOAD 0x7BC00000 {}", prog2_override.display());
        let _ = writeln!(script, "MAP 0x70000000 0x01000000");
        let _ = writeln!(script, "MAP 0x9C010000 0x00010000");
        let _ = writeln!(script, "MAP 0xB31F0000 0x00010000");
        for &(base, size) in &spec.extra_maps {
            let _ = writeln!(script, "MAP 0x{base:08x} 0x{size:08x}");
        }
        for (base, path) in &spec.extra_loads {
            let _ = writeln!(script, "LOAD 0x{base:08x} {}", path.display());
        }
        for (&addr, bytes) in &spec.mem_writes {
            if !bytes.is_empty() {
                let _ = writeln!(script, "BYTES 0x{addr:08x} {}", hex(bytes));
            }
        }
        for (&reg_idx, &val) in &spec.regs {
            let _ = writeln!(script, "REG {reg_idx} 0x{val:08x}");
        }
        for (&pc_addr, label) in &spec.stops {
            let _ = writeln!(script, "STOP 0x{pc_addr:08x} {label}");
        }
        let _ = writeln!(script, "MODE fast");
        let _ = writeln!(script, "BUDGET {}", spec.budget);
        let _ = writeln!(script, "RUN");

        let mut dump_files: BTreeMap<String, PathBuf> = BTreeMap::new();
        for (name, &(addr, size)) in &spec.dumps {
            let dp = step_dir.path().join(format!("{name}.bin"));
            let _ = writeln!(script, "DUMP 0x{addr:08x} 0x{size:x} {}", dp.display());
            dump_files.insert(name.clone(), dp);
        }

        let proto_path = step_dir.path().join("step.txt");
        fs::write(&proto_path, script).map_err(|e| format!("write step.txt: {e}"))?;
        let out = Command::new(&self.sim_bin)
            .arg(&proto_path)
            .output()
            .map_err(|e| format!("exec {}: {e}", self.sim_bin.display()))?;
        if !out.status.success() {
            return Err(format!(
                "AM33 simulator failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let last_line = stdout
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .ok_or_else(|| "AM33 simulator emitted empty stdout".to_string())?;
        let raw: RawSimOutput = serde_json::from_str(last_line)
            .map_err(|e| format!("invalid AM33 JSON {last_line:?}: {e}"))?;
        let mut registers = [0u32; 10];
        for (i, rv) in raw.registers.iter().take(10).enumerate() {
            registers[i] = parse_json_u32(rv);
        }
        let mut dumps = BTreeMap::new();
        for (name, path) in dump_files {
            let data = fs::read(&path).map_err(|e| format!("read dump {}: {e}", path.display()))?;
            dumps.insert(name, data);
        }
        Ok(Am33StepResult {
            stop: raw.stop,
            steps: raw.steps,
            pc: parse_json_u32(&raw.pc),
            registers,
            dumps,
        })
    }
}
