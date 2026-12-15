//! Bounded history. Live and still streams each own a separate 180 × 120 store.
use super::{
    noise,
    optics::{overview, Grid},
    Lab,
};

#[derive(Clone)]
pub struct History {
    prev: Grid,
    key: (usize, usize, u8, u8),
    tick: u32,
}
impl Default for History {
    fn default() -> Self {
        Self {
            prev: [[0; 3]; 180 * 120],
            key: (0, 0, 0, 0),
            tick: 0,
        }
    }
}
#[derive(Clone, Copy)]
pub struct Frame {
    pub seed: u32,
    pub slot: u8,
    pub shot: u16,
}
impl History {
    pub fn reset(&mut self) {
        self.key = (0, 0, 0, 0);
        self.tick = 0;
    }
    pub(super) fn prepare(&mut self, w: usize, h: usize, mode: u8, slot: u8) -> bool {
        let key = (w, h, slot, mode);
        let ready = self.key == key;
        if !ready {
            self.tick = 0;
        }
        self.key = key;
        ready
    }
    pub(super) fn blend(&self, row: &mut [[u8; 3]], y: usize, h: usize, lab: Lab) {
        let w = row.len();
        let mode = lab.get(50);
        let alpha = if lab.get(51) == 0 {
            8
        } else {
            lab.get(51) as i32
        };
        let gy = y * 120 / h;
        for (x, p) in row.iter_mut().enumerate() {
            let gx = x * 180 / w;
            let dx = if mode == 7 {
                noise(gx / 12, gy / 8, self.tick) / 12
            } else {
                0
            };
            let old = self.prev[gy * 180 + (gx as i32 + dx).clamp(0, 179) as usize];
            let motion = old[1].abs_diff(p[1]) as i32;
            for (c, v) in p.iter_mut().enumerate() {
                let a = *v as i32;
                let b = old[c] as i32;
                let mix = |weight| (a * (16 - weight) + b * weight) / 16;
                *v = match mode {
                    1 => mix(alpha),
                    2 => mix((motion * alpha / 64).min(15)),
                    3 if (gx + self.tick as usize % 180) % 180 > alpha as usize => b,
                    4 => mix([alpha, 0, 16][c]),
                    5 => a.max(b * (16 + alpha) / 32),
                    6 => b,
                    7 if motion > 8 => mix(alpha),
                    8 => a + b * alpha / 16,
                    _ => a,
                }
                .min(255) as u8;
            }
        }
    }
    pub(super) fn store(
        &mut self,
        data: &[u8],
        w: usize,
        h: usize,
        packed: bool,
        lab: Lab,
        original: &Grid,
    ) {
        let mode = lab.get(50);
        if matches!(mode, 4 | 8) || (mode == 6 && self.tick == 0) {
            self.prev.copy_from_slice(original);
        } else if mode != 6 {
            overview(data, w, h, packed, &mut self.prev);
        }
        self.tick = self.tick.wrapping_add(1);
    }
}
impl Lab {
    pub fn roll_length(self) -> u16 {
        match self.get(52) {
            1 => 24,
            2 => 36,
            _ => 0,
        }
    }
    pub(super) fn transport(self, row: &mut [[u8; 3]], y: usize, h: usize, frame: Frame) {
        let v = |i| self.get(i) as i32;
        let w = row.len();
        let roll = self.roll_length();
        let serial = u32::from(frame.shot / roll.max(1)) + u32::from(frame.slot) * 8192;
        let seed = if roll == 0 {
            frame.seed
        } else {
            frame.shot as u32
        };
        let gy = (y * 480 / h) as i32;
        let hair = 174 + noise(2, 0, serial) + (gy - 200).pow(2) / 640;
        let leak = noise(1, 1, seed) / 4;
        let bias = if roll > 0 {
            noise(13, 0, serial) / 10
        } else {
            0
        };
        for (x, p) in row.iter_mut().enumerate() {
            let gx = (x * 720 / w) as i32;
            let edge = gx.min(719 - gx);
            let mut a = (22 - edge).max(0) * v(58) / 3;
            let dust = noise(x / 2, y / 2, serial) + 128;
            if dust < v(53) && noise(y / 2, x / 2, serial) < -110 {
                a -= 74;
            }
            if v(54) > 0 && (gx - hair).abs() <= v(54) / 6 && (gy - 200).abs() < v(54) * 9 {
                a -= 96;
            }
            if noise(x, 1, serial) + 128 < v(55) && noise(x, 2, serial) < -88 {
                a += 52;
            }
            if (gy + gx / 5) % 117 < 4 {
                a -= v(56) * 3;
            }
            a += (gy - 240) * v(57) / 80;
            let flare = (92 - gx + leak).max(0) * v(59) / 12;
            if roll > 0 {
                a += noise(x, y, seed) / 18;
                if dust == 0 {
                    a -= 18;
                }
            }
            for (c, val) in p.iter_mut().enumerate() {
                *val = (*val as i32 + a + bias * (1 - c as i32) + flare * [4, 2, 1][c] / 4)
                    .clamp(0, 255) as u8;
            }
        }
    }
}

#[test]
fn history_requires_previous_frame_and_resets_across_slots() {
    let mut prev = History::default();
    let mut lab = Lab::default();
    for mode in 1..=8 {
        lab.set(50, mode);
        let mut render = |slot, level| {
            let mut buf = [level; 32 * 12 * 3];
            lab.process(
                &mut buf,
                (32, 12),
                false,
                Frame {
                    seed: 0,
                    slot,
                    shot: 0,
                },
                Some(&mut prev),
            );
            buf
        };
        assert!(render(0, 200).iter().all(|&v| v == 200));
        let second = render(0, 30);
        assert!(second.iter().any(|&v| v != 30), "mode {mode}");
        if mode == 6 {
            assert!(second.iter().all(|&v| v == 200));
        }
        assert!(render(1, 50).iter().all(|&v| v == 50));
    }
}

#[test]
fn repeatable_roll_changes_at_boundary() {
    for (setting, len) in [(1, 24), (2, 36)] {
        let mut lab = Lab::default();
        lab.set(52, setting);
        assert_eq!(lab.roll_length(), len);
        let render = |shot, seed| {
            let mut data = [128; 64 * 32 * 3];
            lab.process(
                &mut data,
                (64, 32),
                false,
                Frame {
                    seed,
                    slot: 0,
                    shot,
                },
                None,
            );
            data
        };
        assert!(render(0, 0) == render(0, 99));
        assert!(render(0, 0) != render(1, 0));
        let cast = |shot| {
            let img = render(shot, 0);
            img[0] as i32 - img[2] as i32
        };
        assert_eq!(cast(0), cast(len - 1));
        assert_ne!(cast(0), cast(len));
    }
}
