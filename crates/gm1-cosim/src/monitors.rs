//! Hardware coherency & firewall monitors for Panasonic UniPhier Dual-CPU Co-Simulation:
//! 1. `CacheCoherencyMonitor`: 32 B Cortex-A9 L1 + 128 B UniPhier SSC L2 (`0x612c0000`) coherency,
//!    including sub-128 B L2 mask-to-zero no-op detection AND 128 B L2 writeback false-sharing!
//! 2. `UniPhierMemprotFirewall`: 1:1 model of `0x9C02_A000..0x9C02_A244` 2 MiB SDRAM page firewall.

use std::collections::{BTreeMap, BTreeSet};

use gm1_hal::ipc_layout::UNIPHIER_L2_LINE_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheViolation {
    /// ARM read a 32 B line written by MN103 without first invalidating L1 + 128 B L2.
    ArmReadStale { addr: u32, line: u32, pc: u32 },
    /// ARM cleaned a 128 B UniPhier L2 line containing a stale MN103-written 32 B sub-line that
    /// ARM never invalidated, silently overwriting MN103's uncached SDRAM write!
    ArmCleanClobbersMn103L2Subline {
        clean_addr: u32,
        clean_size: u32,
        clobbered_line: u32,
    },
    /// MN103 or display/JPEG DMA read SDRAM lines still dirty in ARM L1/L2 cache.
    DmaReadDirty {
        consumer: String,
        addr: u32,
        size: u32,
        dirty_lines: usize,
        first_dirty_line: u32,
    },
}

pub struct CacheCoherencyMonitor {
    pub stale_for_arm: BTreeSet<u32>,
    pub dirty_for_dma: BTreeSet<u32>,
    pub violations: Vec<CacheViolation>,
    pub inv_count: u64,
    pub cln_count: u64,
    tracked_ranges: Vec<(u32, u32)>,
}

impl Default for CacheCoherencyMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl CacheCoherencyMonitor {
    pub const L1_LINE: u32 = 32;
    pub const L2_LINE: u32 = UNIPHIER_L2_LINE_BYTES;

    pub const DEFAULT_TRACKED_RANGES: [(u32, u32); 2] = [
        (0x331F_B000, 0x3320_0000), // ISP LUT banks, STORM1.CFG, OSD1, YC51, Stage 6 mbox, IPC reply
        (0x3430_0000, 0x3470_0000), // Double-buffered 720x480 LCD OSD planes
    ];

    pub fn new() -> Self {
        Self {
            stale_for_arm: BTreeSet::new(),
            dirty_for_dma: BTreeSet::new(),
            violations: Vec::new(),
            inv_count: 0,
            cln_count: 0,
            tracked_ranges: Self::DEFAULT_TRACKED_RANGES.to_vec(),
        }
    }

    pub fn add_tracked_range(&mut self, lo: u32, hi: u32) {
        self.tracked_ranges.push((lo, hi));
    }

    #[inline]
    fn in_tracked(&self, addr: u32) -> bool {
        self.tracked_ranges
            .iter()
            .any(|&(lo, hi)| addr >= lo && addr < hi)
    }

    fn lines(addr: u32, size: u32) -> impl Iterator<Item = u32> {
        let (start, end) = if size == 0 {
            (0, 0)
        } else {
            let s = addr & !(Self::L1_LINE - 1);
            let e =
                addr.saturating_add(size).saturating_add(Self::L1_LINE - 1) & !(Self::L1_LINE - 1);
            (s, e)
        };
        (start..end).step_by(Self::L1_LINE as usize)
    }

    pub fn mark_mn103_write(&mut self, arm_addr: u32, size: u32) {
        for line in Self::lines(arm_addr, size) {
            if self.in_tracked(line) {
                self.stale_for_arm.insert(line);
            }
        }
    }

    pub fn on_arm_invalidate(&mut self, addr: u32, size: u32) {
        self.inv_count += 1;
        // Hardware UniPhier SSC L2 (`0x612c024c`/`0x612c0250`) masks bits [6:0] of both start & size!
        let l2_addr = addr & !(Self::L2_LINE - 1);
        let l2_size = size & !(Self::L2_LINE - 1);
        for line in Self::lines(l2_addr, l2_size) {
            self.stale_for_arm.remove(&line);
        }
    }

    pub fn on_arm_clean_invalidate(&mut self, addr: u32, size: u32) {
        self.cln_count += 1;
        let l2_addr = addr & !(Self::L2_LINE - 1);
        let l2_size = size & !(Self::L2_LINE - 1);
        for line in Self::lines(l2_addr, l2_size) {
            // If ARM never overwrote this 32 B sub-line (`!dirty_for_dma`) AND MN103 wrote fresh
            // uncached bytes into it (`stale_for_arm`) that ARM never invalidated, cleaning the
            // enclosing 128 B L2 line writes ARM's stale cache data back over MN103's SDRAM write!
            if self.stale_for_arm.contains(&line) && !self.dirty_for_dma.contains(&line) {
                self.violations
                    .push(CacheViolation::ArmCleanClobbersMn103L2Subline {
                        clean_addr: addr,
                        clean_size: size,
                        clobbered_line: line,
                    });
            }
            self.dirty_for_dma.remove(&line);
            self.stale_for_arm.remove(&line);
        }
    }

    pub fn on_arm_mem_access(&mut self, is_write: bool, addr: u32, size: u32, pc: u32) {
        if !self.in_tracked(addr) {
            return;
        }
        for line in Self::lines(addr, size) {
            if is_write {
                self.dirty_for_dma.insert(line);
                self.stale_for_arm.remove(&line);
            } else if self.stale_for_arm.remove(&line) {
                self.violations
                    .push(CacheViolation::ArmReadStale { addr, line, pc });
            }
        }
    }

    pub fn check_dma_read(&mut self, consumer: &str, arm_addr: u32, size: u32) {
        let dirty: Vec<u32> = Self::lines(arm_addr, size)
            .filter(|l| self.dirty_for_dma.contains(l))
            .collect();
        if let Some(&first) = dirty.first() {
            self.violations.push(CacheViolation::DmaReadDirty {
                consumer: consumer.to_string(),
                addr: arm_addr,
                size,
                dirty_lines: dirty.len(),
                first_dirty_line: first,
            });
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemprotViolation {
    pub addr: u32,
    pub bank: u8,
    pub page_2mb: u8,
    pub size: usize,
    pub pc: u32,
}

#[derive(Debug, Clone, Default)]
pub struct MemprotTransitionReport {
    pub bank: u16,
    pub unlock_key: u16,
    pub commit_key: u16,
    pub unlocked_pages: Vec<u8>,
    pub locked_pages: Vec<u8>,
}

/// 1:1 model of Panasonic UniPhier's 2 MiB SDRAM hardware firewall (`0x9C02_A000..0x9C02_A244`).
#[derive(Default)]
pub struct UniPhierMemprotFirewall {
    pub locked_pages: BTreeMap<(u8, u8), bool>,
    pub violations: Vec<MemprotViolation>,
}

impl UniPhierMemprotFirewall {
    pub const MMIO_BASE: u32 = 0x9C02_A000;
    pub const MMIO_SIZE: usize = 0x1000;
    pub const CMD_LOCK: u16 = 0x5489;
    pub const CMD_UNLOCK: u16 = 0x5963;
    pub const KEY_UNLOCK: u16 = 0x8114;
    pub const KEY_COMMIT: u16 = 0x1991;
    pub const PAGE_SHIFT: u32 = 21;

    pub fn addr_to_bank_page(addr: u32, default_bank: u8) -> (u8, u8) {
        let top = ((addr >> 28) & 0xF) as u8;
        let bank = if top == 3 { default_bank } else { top };
        let page = ((addr & 0x0FE0_0000) >> Self::PAGE_SHIFT) as u8;
        (bank, page)
    }

    pub fn set_range_locked(&mut self, addr: u32, size: u32, locked: bool) {
        if size == 0 {
            return;
        }
        let mut bank = ((addr >> 28) & 0xF) as u8;
        if bank == 3 {
            bank = 9;
        }
        let p_start = ((addr & 0x0FE0_0000) >> Self::PAGE_SHIFT) as u8;
        let p_end = ((addr.saturating_add(size - 1) & 0x0FE0_0000) >> Self::PAGE_SHIFT) as u8;
        for p in p_start..=p_end {
            self.locked_pages.insert((bank, p), locked);
        }
    }

    pub fn is_locked(&self, addr: u32) -> bool {
        self.locked_pages
            .get(&Self::addr_to_bank_page(addr, 9))
            .copied()
            .unwrap_or(false)
    }

    pub fn export_am33_mmio_page(&self, bank: u8) -> Vec<u8> {
        let mut buf = vec![0u8; Self::MMIO_SIZE];
        for p in 0u8..128 {
            let status: u16 = if self.locked_pages.get(&(bank, p)).copied().unwrap_or(false) {
                0x0100
            } else {
                0x0000
            };
            let off = (p as usize) * 2;
            buf[off..off + 2].copy_from_slice(&status.to_le_bytes());
        }
        buf
    }

    pub fn apply_am33_mmio_dump(
        &mut self,
        mmio: &[u8],
        expected_bank: u8,
    ) -> MemprotTransitionReport {
        if mmio.len() < 0x244 {
            return MemprotTransitionReport::default();
        }
        let unlock_key = u16::from_le_bytes([mmio[0x242], mmio[0x243]]);
        let commit_key = u16::from_le_bytes([mmio[0x240], mmio[0x241]]);
        let bank = u16::from_le_bytes([mmio[0x200], mmio[0x201]]);
        let mut unlocked_pages = Vec::new();
        let mut locked_pages = Vec::new();
        if unlock_key == Self::KEY_UNLOCK && commit_key == Self::KEY_COMMIT {
            let use_bank = if bank != 0 { bank as u8 } else { expected_bank };
            for p in 0u8..128 {
                let off = (p as usize) * 2;
                let val = u16::from_le_bytes([mmio[off], mmio[off + 1]]);
                if val == Self::CMD_UNLOCK {
                    self.locked_pages.insert((use_bank, p), false);
                    unlocked_pages.push(p);
                } else if val == Self::CMD_LOCK {
                    self.locked_pages.insert((use_bank, p), true);
                    locked_pages.push(p);
                }
            }
        }
        MemprotTransitionReport {
            bank,
            unlock_key,
            commit_key,
            unlocked_pages,
            locked_pages,
        }
    }

    /// Returns `true` if allowed, `false` if blocked by a locked 2 MiB SDRAM firewall page.
    pub fn check_arm_write(&mut self, addr: u32, size: usize, pc: u32) -> bool {
        if self.is_locked(addr) {
            let (bank, page_2mb) = Self::addr_to_bank_page(addr, 9);
            if self.violations.len() < 32 {
                self.violations.push(MemprotViolation {
                    addr,
                    bank,
                    page_2mb,
                    size,
                    pc,
                });
            }
            return false;
        }
        true
    }
}
