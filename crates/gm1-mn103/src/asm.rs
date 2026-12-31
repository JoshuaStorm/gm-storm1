//! Minimal, checked AM33-2 (Panasonic MN103) machine-code emitter for DMC-GM1 firmware hooks.

use std::collections::HashMap;

/// Encode a 5-byte AM33 `jmp rel32` (`0xDC <i32 rel>`).
pub fn encode_jmp5(site_addr: u32, target_addr: u32) -> [u8; 5] {
    let rel = target_addr.wrapping_sub(site_addr);
    let mut out = [0u8; 5];
    out[0] = 0xDC;
    out[1..5].copy_from_slice(&rel.to_le_bytes());
    out
}

/// Encode a 7-byte AM33 `jmp rel32; nop; nop` replacing a 7-byte `call rel32`.
pub fn encode_jmp7_nop2(site_addr: u32, target_addr: u32) -> [u8; 7] {
    let j = encode_jmp5(site_addr, target_addr);
    [j[0], j[1], j[2], j[3], j[4], 0xCB, 0xCB]
}

/// Encode a 7-byte AM33 `call rel32, [regs], frame_sz` (`0xDD <i32 rel> <regs> <frame>`).
pub fn encode_call_rel32(site_addr: u32, target_addr: u32, regs_mask: u8, frame_sz: u8) -> [u8; 7] {
    let rel = target_addr.wrapping_sub(site_addr);
    let mut out = [0u8; 7];
    out[0] = 0xDD;
    out[1..5].copy_from_slice(&rel.to_le_bytes());
    out[5] = regs_mask;
    out[6] = frame_sz;
    out
}

/// Single-pass AM33-2 byte emitter with label resolution and bounds checking.
pub struct Am33Emitter {
    base_addr: u32,
    max_bytes: usize,
    buf: Vec<u8>,
    labels: HashMap<&'static str, usize>,
    fixups_bra16: Vec<(usize, &'static str)>,
    fixups_br8: Vec<(usize, &'static str)>,
    fixups_call: Vec<(usize, &'static str)>,
    fixups_abs32: Vec<(usize, &'static str)>,
}

impl Am33Emitter {
    pub fn new(base_addr: u32, max_bytes: usize) -> Self {
        Self {
            base_addr,
            max_bytes,
            buf: Vec::with_capacity(max_bytes),
            labels: HashMap::new(),
            fixups_bra16: Vec::new(),
            fixups_br8: Vec::new(),
            fixups_call: Vec::new(),
            fixups_abs32: Vec::new(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    #[inline]
    pub fn pc(&self) -> u32 {
        self.base_addr.wrapping_add(self.buf.len() as u32)
    }

    #[inline]
    pub fn emit(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    #[inline]
    pub fn emit_u8(&mut self, b: u8) {
        self.buf.push(b);
    }

    #[inline]
    pub fn emit_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn emit_i16(&mut self, v: i16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn emit_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn emit_with_u32(&mut self, prefix: &[u8], val: u32) {
        self.emit(prefix);
        self.emit_u32(val);
    }

    #[inline]
    pub fn label(&mut self, name: &'static str) {
        let prev = self.labels.insert(name, self.buf.len());
        assert!(prev.is_none(), "duplicate AM33 label: {name}");
    }

    #[inline]
    pub fn bra16(&mut self, target: &'static str) {
        self.fixups_bra16.push((self.buf.len(), target));
        self.emit(&[0xCC, 0x00, 0x00]);
    }

    #[inline]
    pub fn skip_bra16(&mut self, skip_cond_op: u8, target: &'static str) {
        self.emit(&[skip_cond_op, 5]);
        self.bra16(target);
    }

    #[inline]
    pub fn br8(&mut self, cond_op: u8, target: &'static str) {
        self.fixups_br8.push((self.buf.len(), target));
        self.emit(&[cond_op, 0x00]);
    }

    #[inline]
    pub fn call_local(&mut self, target: &'static str, regs_mask: u8, frame_sz: u8) {
        self.fixups_call.push((self.buf.len(), target));
        self.emit(&[0xDD, 0, 0, 0, 0, regs_mask, frame_sz]);
    }

    #[inline]
    pub fn call_rel32(&mut self, target_addr: u32, regs_mask: u8, frame_sz: u8) {
        let insn = encode_call_rel32(self.pc(), target_addr, regs_mask, frame_sz);
        self.emit(&insn);
    }

    #[inline]
    pub fn jmp_rel32(&mut self, target_addr: u32) {
        let insn = encode_jmp5(self.pc(), target_addr);
        self.emit(&insn);
    }

    #[inline]
    pub fn mov_abs32(&mut self, prefix: &[u8], target: &'static str) {
        self.emit(prefix);
        self.fixups_abs32.push((self.buf.len(), target));
        self.emit_u32(0);
    }

    pub fn pad_nop_to(&mut self, target_offset: usize, context: &str) {
        assert!(
            self.buf.len() <= target_offset,
            "{context} overflowed 0x{target_offset:x} bytes: {} bytes",
            self.buf.len()
        );
        while self.buf.len() < target_offset {
            self.buf.push(0xCB);
        }
    }

    pub fn align4_zero(&mut self) {
        while (self.buf.len() & 3) != 0 {
            self.buf.push(0x00);
        }
    }

    pub fn finish(mut self, name: &str) -> Vec<u8> {
        for (off, target) in self.fixups_bra16 {
            let dst = *self
                .labels
                .get(target)
                .unwrap_or_else(|| panic!("{name}: unknown bra16 label {target}"));
            let disp = dst as isize - off as isize;
            let disp16 = i16::try_from(disp)
                .unwrap_or_else(|_| panic!("{name}: bra16 out of range for {target}: {disp}"));
            self.buf[off + 1..off + 3].copy_from_slice(&disp16.to_le_bytes());
        }
        for (off, target) in self.fixups_br8 {
            let dst = *self
                .labels
                .get(target)
                .unwrap_or_else(|| panic!("{name}: unknown br8 label {target}"));
            let disp = dst as isize - off as isize;
            let disp8 = i8::try_from(disp)
                .unwrap_or_else(|_| panic!("{name}: br8 out of range for {target}: {disp}"));
            self.buf[off + 1] = disp8 as u8;
        }
        for (off, target) in self.fixups_call {
            let dst = *self
                .labels
                .get(target)
                .unwrap_or_else(|| panic!("{name}: unknown call label {target}"));
            let disp = (dst as isize - off as isize) as i32;
            self.buf[off + 1..off + 5].copy_from_slice(&disp.to_le_bytes());
        }
        for (off, target) in self.fixups_abs32 {
            let dst = *self
                .labels
                .get(target)
                .unwrap_or_else(|| panic!("{name}: unknown abs32 label {target}"));
            let abs = self.base_addr.wrapping_add(dst as u32);
            self.buf[off..off + 4].copy_from_slice(&abs.to_le_bytes());
        }
        assert!(
            self.buf.len() <= self.max_bytes,
            "{name} exceeds envelope ({} > {} bytes)",
            self.buf.len(),
            self.max_bytes
        );
        self.buf
    }
}
