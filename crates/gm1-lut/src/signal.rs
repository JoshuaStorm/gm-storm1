//! Bounded four-frame video feedback. All delay taps read the previous state.
use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};
const W: usize = 40;
const H: usize = 24;
const N: usize = W * H;
#[derive(Clone)]
pub struct Feedback {
    taps: [[[u8; 3]; N]; 4],
    chemical: [[u8; 2]; N],
    count: u32,
    key: (usize, usize, u8),
}
impl Default for Feedback {
    fn default() -> Self {
        Self {
            taps: [[[0; 3]; N]; 4],
            chemical: [[0; 2]; N],
            count: 0,
            key: (0, 0, 0),
        }
    }
}
#[derive(Clone, Copy)]
pub struct Input {
    pub frame: crate::lab::Frame,
    pub audio: u8,
}
#[repr(C)]
struct Work {
    row: [[u8; 3]; 8192],
    current: [[u8; 3]; N],
    next: [[u8; 2]; N],
}
fn read(data: &[u8], i: usize, packed: bool) -> [u8; 3] {
    if !packed {
        return data[i * 3..i * 3 + 3].try_into().unwrap();
    }
    let j = i / 2 * 4;
    yuv_to_rgb_u8(data[i * 2], data[j + 1], data[j + 3]).into()
}
fn write(row: &[[u8; 3]], out: &mut [u8], packed: bool) {
    if packed {
        for (p, b) in row
            .as_chunks::<2>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<4>().0.iter_mut())
        {
            let [(a, u, v), (d, s, t)] = [p[0], p[1]].map(|[r, g, b]| rgb_to_yuv_u8(r, g, b));
            b.copy_from_slice(&[a, u.midpoint(s), d, v.midpoint(t)]);
        }
    } else {
        for (p, b) in row.iter().zip(out.as_chunks_mut::<3>().0.iter_mut()) {
            b.copy_from_slice(p)
        }
    }
}
fn y([r, g, b]: [u8; 3]) -> i32 {
    (i32::from(r) + 2 * i32::from(g) + i32::from(b)) / 4
}
fn step(field: &[[u8; 2]; N], next: &mut [[u8; 2]; N], feed: i32) {
    for (i, dst) in next.iter_mut().enumerate() {
        let [a, b] = field[i].map(i32::from);
        let left = if i % W == 0 { i } else { i - 1 };
        let right = if i % W == W - 1 { i } else { i + 1 };
        let lap = |c: usize| {
            [
                left,
                right,
                i.saturating_sub(W).max(i % W),
                (i + W).min((H - 1) * W + i % W),
            ]
            .iter()
            .map(|&j| i32::from(field[j][c]) - i32::from(field[i][c]))
            .sum::<i32>()
        };
        let reaction = a * b * b / 65536;
        dst[0] = (a + lap(0) / 6 - reaction + (255 - a) * (5 + feed) / 256).clamp(0, 255) as u8;
        dst[1] = (b + lap(1) / 12 + reaction - b * (21 + feed) / 256).clamp(0, 255) as u8;
    }
}
// One orthogonal component of an eight-sample DCT, scaled by 128.
const BASIS: [[i32; 8]; 4] = [
    [126, 106, 71, 25, -25, -71, -106, -126],
    [118, 49, -49, -118, -118, -49, 49, 118],
    [91, -91, -91, 91, 91, -91, -91, 91],
    [25, -71, 106, -126, 126, -106, 71, -25],
];
fn frequency(row: &mut [[u8; 3]], band: usize, amount: i32) {
    let basis = BASIS[band.min(3)];
    for block in row.as_chunks_mut::<8>().0 {
        let dot = block.iter().zip(basis).map(|(&p, k)| y(p) * k).sum::<i32>();
        for (p, k) in block.iter_mut().zip(basis) {
            let delta = dot * k / 65536 * amount / 8;
            *p = p.map(|v| (i32::from(v) - delta).clamp(0, 255) as u8);
        }
    }
}
fn osc(phase: i32, shape: u8) -> i32 {
    let t = phase.rem_euclid(256);
    match shape {
        1 => t - 128,
        2 => {
            if t < 128 {
                -127
            } else {
                127
            }
        }
        _ => 127 - 2 * (128 - t).abs(),
    }
}
const ACTIVE_SETTINGS: [usize; 19] = [
    110, 112, 114, 115, 116, 117, 118, 119, 120, 126, 127, 128, 132, 135, 136, 137, 138, 139, 142,
];

/// `true` when the bounded feedback/emulsion pass has any active control.
pub fn active(settings: &[u8; 180]) -> bool {
    ACTIVE_SETTINGS.iter().any(|&i| settings[i] != 0)
}

/// Estimated 16 MP latency from measured warm ARM slopes (instructions/pixel).
pub fn estimated_still_ms(settings: &[u8; 180]) -> u32 {
    if !active(settings) {
        return 0;
    }
    let chemistry = settings[110..120].iter().any(|&v| v != 0);
    let ipp = if chemistry {
        905 // grain-only emulsion, history update pruned
    } else if settings[142] != 0 {
        388 // reaction-diffusion
    } else if settings[136..=138].iter().any(|&v| v != 0) {
        423 // channel delay taps
    } else if settings[139] != 0 {
        409 // motion sort
    } else {
        423
    };
    crate::pipeline::measured_ipp_to_still_ms(ipp)
}

impl Feedback {
    pub fn reset(&mut self) {
        self.count = 0;
    }
    pub fn apply(
        &mut self,
        settings: &[u8; 180],
        data: &mut [u8],
        size: (usize, usize),
        packed: bool,
        input: Input,
    ) -> bool {
        let (w, h) = size;
        if !active(settings) {
            self.reset();
            return false;
        }
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || packed && !w.is_multiple_of(2) {
            return false;
        }
        let stride = w * if packed { 2 } else { 3 };
        if data.len() < stride * h {
            return false;
        }
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return false;
        };
        // SAFETY: all fields are byte arrays overwritten before reads.
        let tmp = unsafe { lease.view::<Work>() };
        let v = &settings.map(|x| x.min(15));
        let n = |i: usize| i32::from(v[i]);
        let history_consumer =
            v[136..=139].iter().any(|&x| x != 0) || n(120) > 0 || (v[145] != 0 && v[146] != 0);
        let key = (w, h, input.frame.slot);
        let same_key = self.key.0 == key.0 && self.key.1 == key.1 && (self.key.2 & 0x7f) == key.2;
        let stale = self.key.2 & 0x80 != 0;
        if !same_key {
            self.key = key;
            self.reset();
        } else if history_consumer && stale {
            self.reset();
        }
        let serial = if v[145] == 0 {
            input.frame.seed
        } else {
            u32::from(input.frame.shot)
        };
        let tick = (serial % 4096) as i32;
        let phase = tick * (1 + n(129)) + i32::from(input.audio) * n(144) / 8;
        let automate = if v[145] == 0 {
            0
        } else {
            osc(phase * n(145), 0) * n(146) / 128
        };
        let mix = (n(120) + automate).clamp(0, 15);
        for (i, p) in tmp.current.iter_mut().enumerate() {
            *p = read(data, (i / W * h / H) * w + i % W * w / W, packed);
            if self.count == 0 {
                self.chemical[i] = if y(*p) > 180 || i % 73 == 0 {
                    [96, 190]
                } else {
                    [255, 0]
                };
            }
        }
        if v[142] > 0 {
            step(&self.chemical, &mut tmp.next, n(143));
            self.chemical.copy_from_slice(&tmp.next);
        }
        let ready = self.count > 0;
        let tap = |delay: u8| {
            let age = u32::from(delay.clamp(1, 4)).min(self.count);
            &self.taps[((self.count - age) % 4) as usize]
        };
        let prev = tap(1);
        let delayed = [tap(v[136]), tap(v[137]), tap(v[138])];
        let history = tap(v[121]);
        let emulsion = v[110..120].iter().any(|&x| x != 0);
        for (row_index, bytes) in data[..stride * h].chunks_exact_mut(stride).enumerate() {
            let row = &mut tmp.row[..w];
            let gy = row_index * H / h;
            let stripe = crate::lab::noise(0, row_index / (1 + usize::from(v[133])), serial);
            let offset = stripe * n(132) / 16;
            for (x, out) in row.iter_mut().enumerate() {
                let j = (x as i32 + offset).rem_euclid(w as i32) as usize;
                let a = read(bytes, j, packed);
                let mut p = a.map(i32::from);
                if emulsion {
                    let neighbors = [j.saturating_sub(1), (j + 1).min(w - 1)]
                        .map(|k| read(bytes, k, packed).map(i32::from));
                    p = crate::chemistry::emulsion(
                        p,
                        neighbors,
                        (x, row_index),
                        input.frame.seed,
                        v,
                        self.count,
                    );
                }
                let gx = x * W / w;
                let i = gy * W + gx;
                let addr = (gy * W + (gx + usize::from(v[122])) % W + usize::from(v[123]) * W) % N;
                if ready && history_consumer {
                    for (c, q) in p.iter_mut().enumerate() {
                        if v[136 + c] > 0 {
                            *q = i32::from(delayed[c][i][c]);
                        }
                        let old = i32::from(history[addr][(c + usize::from(v[124])) % 3]);
                        let source = match v[125] {
                            1 => 255 - old,
                            2 => (*q - old).abs(),
                            3 => old.max(*q),
                            _ => old,
                        };
                        if y(a) >= n(130) * 16 && (v[131] == 0 || y(a) <= n(131) * 17) {
                            *q += (source - *q) * mix / 15;
                        }
                    }
                }
                if v[126..129].iter().any(|&c| c != 0) {
                    let yuv = v[147] == 1;
                    if yuv {
                        let (l, u, t) = rgb_to_yuv_u8(p[0] as u8, p[1] as u8, p[2] as u8);
                        p = [l, u, t].map(i32::from);
                    }
                    for (c, q) in p.iter_mut().enumerate() {
                        let freq = n(126 + c);
                        if freq > 0 {
                            let z = x as i32 * freq
                                + row_index as i32 * n(148)
                                + phase * (c as i32 + 1);
                            *q = (*q + osc(z, v[149]) * freq / 16).clamp(0, 255);
                        }
                    }
                    if yuv {
                        let (r, g, b) = yuv_to_rgb_u8(p[0] as u8, p[1] as u8, p[2] as u8);
                        p = [r, g, b].map(i32::from);
                    }
                }
                if v[142] > 0 {
                    let b = i32::from(self.chemical[i][1]);
                    for (q, t) in p.iter_mut().zip([b, 255 - b, b / 2]) {
                        *q += (t - *q) * n(142) / 15;
                    }
                }
                *out = p.map(|q| q.clamp(0, 255) as u8);
            }
            if v[135] > 0 {
                frequency(row, usize::from(v[134]), n(135));
            }
            if ready && v[139] > 0 {
                let span = 4 + usize::from(v[141]) * 2;
                for (j, block) in row.chunks_mut(span).enumerate() {
                    let i = gy * W + j * span * W / w;
                    if (y(tmp.current[i]) - y(prev[i])).abs() >= n(140) * 8 {
                        let len = block.len() * usize::from(v[139]) / 15;
                        // At most 34 pixels. Keep equal-luma order without recursion.
                        for k in 1..len {
                            let mut a = k;
                            while a > 0 && y(block[a - 1]) > y(block[a]) {
                                block.swap(a - 1, a);
                                a -= 1;
                            }
                        }
                    }
                }
            }
            write(row, bytes, packed);
        }
        if history_consumer {
            let dst = &mut self.taps[(self.count % 4) as usize];
            for (i, p) in dst.iter_mut().enumerate() {
                *p = read(data, (i / W * h / H) * w + i % W * w / W, packed);
            }
            self.key = key;
        } else {
            // No active consumer: skip the 40x24 tap copy and mark taps stale.
            // A later feedback/delay/sort frame resets and seeds history afresh.
            self.key = (key.0, key.1, key.2 | 0x80);
        }
        self.count = self.count.checked_add(1).unwrap_or(4);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(slot: u8) -> Input {
        Input {
            frame: crate::lab::Frame {
                slot,
                seed: 77,
                shot: 5,
            },
            audio: 22,
        }
    }
    fn frequency_reference(block: &mut [[u8; 3]], basis: &[i32; 8], amount: i32) {
        let dot: i64 = block
            .iter()
            .zip(basis)
            .map(|(&p, &k)| i64::from(y(p)) * i64::from(k))
            .sum();
        for (p, &k) in block.iter_mut().zip(basis) {
            let delta = dot * i64::from(k) / 65536 * i64::from(amount) / 8;
            *p = p.map(|v| (i64::from(v) - delta).clamp(0, 255) as u8);
        }
    }

    fn step_reference(field: &[[u8; 2]; N], next: &mut [[u8; 2]; N], feed: i32) {
        for (i, dst) in next.iter_mut().enumerate() {
            let [a, b] = field[i].map(i64::from);
            let left = if i % W == 0 { i } else { i - 1 };
            let right = if i % W == W - 1 { i } else { i + 1 };
            let lap = |c: usize| {
                [
                    left,
                    right,
                    i.saturating_sub(W).max(i % W),
                    (i + W).min((H - 1) * W + i % W),
                ]
                .iter()
                .map(|&j| i64::from(field[j][c]) - i64::from(field[i][c]))
                .sum::<i64>()
            };
            let reaction = a * b * b / 65536;
            dst[0] = (a + lap(0) / 6 - reaction + (255 - a) * i64::from(5 + feed) / 256)
                .clamp(0, 255) as u8;
            dst[1] =
                (b + lap(1) / 12 + reaction - b * i64::from(21 + feed) / 256).clamp(0, 255) as u8;
        }
    }

    #[test]
    fn fixed_point_reference_bounds_for_dct_and_reaction() {
        let mut seed = 0x9e37_79b9u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        };
        let extremes = [[0u8; 3], [255; 3], [0, 128, 255], [255, 0, 128]];
        for (band, basis) in BASIS.iter().enumerate() {
            for amount in [0, 1, 7, 15] {
                for case in 0..80 {
                    let mut row: [[u8; 3]; 8] = core::array::from_fn(|i| {
                        if case < extremes.len() {
                            extremes[(case + i) % extremes.len()]
                        } else {
                            [next(), next(), next()]
                        }
                    });
                    let original = row;
                    let mut reference = row;
                    frequency(&mut row, band, amount);
                    frequency_reference(&mut reference, basis, amount);
                    assert_eq!(row, reference, "band {band} amount {amount} case {case}");
                    if amount == 0 {
                        assert_eq!(row, original);
                    }
                }
            }
        }
        let mut field = [[0u8; 2]; N];
        for feed in 0..=15 {
            for case in 0..12 {
                for (i, p) in field.iter_mut().enumerate() {
                    *p = match case {
                        0 => [0, 0],
                        1 => [255, 255],
                        2 => [255, 0],
                        3 => [0, 255],
                        _ => [next(), next()],
                    };
                    if i % 17 == 0 && case > 3 {
                        *p = [255, 255];
                    }
                }
                let mut actual = [[0u8; 2]; N];
                let mut reference = [[0u8; 2]; N];
                step(&field, &mut actual, feed);
                step_reference(&field, &mut reference, feed);
                assert_eq!(actual, reference, "feed {feed} case {case}");
                field = actual;
            }
        }
    }

    #[test]
    fn delays_read_prior_frames_and_reset_on_slot_change() {
        let mut v = [0; 180];
        v[136] = 1;
        v[137] = 2;
        let mut state = Feedback::default();
        let mut run = |level, slot| {
            let mut p = [level; 6];
            assert!(state.apply(&v, &mut p, (2, 1), false, input(slot)));
            p
        };
        assert_eq!(run(10, 0), [10; 6]);
        assert_eq!(run(90, 0), [10, 10, 90, 10, 10, 90]);
        assert_eq!(run(200, 1), [200; 6]);
    }
    #[test]
    fn grain_only_skips_history_and_seeds_feedback_later() {
        let mut grain = [0u8; 180];
        grain[110] = 7;
        let mut state = Feedback::default();
        let mut frame = [128u8; 8 * 6 * 3];
        for _ in 0..3 {
            assert!(state.apply(&grain, &mut frame, (8, 6), false, input(0)));
        }
        assert!(state.taps.iter().flatten().all(|p| *p == [0; 3]));
        let mut taps = [0u8; 180];
        taps[136] = 1;
        let mut first = [10u8; 8 * 6 * 3];
        let mut second = [90u8; 8 * 6 * 3];
        assert!(state.apply(&taps, &mut first, (8, 6), false, input(0)));
        assert_eq!(
            first,
            [10u8; 8 * 6 * 3],
            "first consumer frame seeds history"
        );
        assert_ne!(state.taps[0][0], [0; 3]);
        assert!(state.apply(&taps, &mut second, (8, 6), false, input(0)));
        assert_eq!(&second[..3], &[10, 90, 90]);
        assert_ne!(
            second,
            [90u8; 8 * 6 * 3],
            "second consumer frame reads seeded tap"
        );
    }

    #[test]
    fn repeatable_feedback_and_packed_bounds() {
        let mut v = [0; 180];
        v[110..150].fill(11);
        v[147] = 1;
        let run = |level| {
            let mut state = Feedback::default();
            let mut frame = [0; 24 * 18 * 2 + 7];
            for i in 0..6 {
                frame.fill(i * 31);
                let mut args = input(3);
                args.audio = level;
                assert!(state.apply(&v, &mut frame, (24, 18), true, args));
                assert_eq!(frame[24 * 18 * 2..], [i * 31; 7]);
            }
            frame
        };
        assert_eq!(run(0), run(0));
        assert_ne!(run(0), run(172));
        let mut flat = [[137; 3]; 8];
        for i in 0..4 {
            frequency(&mut flat, i, 15);
            assert_eq!(flat, [[137; 3]; 8]);
        }
    }
}
