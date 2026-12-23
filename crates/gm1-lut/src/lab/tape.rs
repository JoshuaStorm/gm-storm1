//! Four samples per color subcarrier period. Separate luma and demodulate the
//! two quadratures from the same composite waveform, including adjacent leakage.
use super::{noise, rgb_to_yuv_u8, yuv_to_rgb_u8, Lab};
use crate::verified_kernels::lab_tape_byte as byte;

impl Lab {
    pub(super) fn tape(
        self,
        row: &mut [[u8; 3]],
        signal: &mut [i16],
        y: usize,
        h: usize,
        frame: u32,
    ) {
        let v = |i| self.get(i) as i32;
        let (blur, jitter, head, hiss, lag) = match v(10) {
            3 => (9, 5, 7, 5, 3),
            4 => (4, 2, 3, 2, 1),
            5 => (6, 3, 4, 3, 2),
            _ => (1, 0, 0, 0, 0),
        };
        let pal = if v(10) == 2 && y % 2 == 1 { -1 } else { 1 };
        let phase = (y + frame as usize % 4) * 2;
        let mut chroma = [0; 2];
        let bw = blur + v(11);
        for (x, &[r, g, b]) in row.iter().enumerate() {
            let (l, u, t) = rgb_to_yuv_u8(r, g, b);
            for (c, sample) in chroma.iter_mut().zip([u, t]) {
                *c += ((sample as i32 - 128) - *c) * 8 / (8 + bw);
            }
            let carrier = [chroma[0], chroma[1] * pal, -chroma[0], -chroma[1] * pal];
            signal[x] = (l as i32 + carrier[(x + phase) % 4]) as i16;
        }
        let switch = (y * 100 / h) as i32 - 100 + (head + v(17)) / 2;
        let dx = noise(0, y, frame) * (jitter + v(14)) / 128 + switch.max(0) * 3;
        let last = row.len() as i32 - 1;
        let sample = |x: i32| signal[x.clamp(0, last) as usize] as i32;
        for (x, p) in row.iter_mut().enumerate() {
            let j = x as i32 + dx;
            let k = j - lag - v(12);
            let l = (sample(j - 1) + sample(j) + sample(j + 1) + sample(j + 2)) / 4;
            let a = (sample(k) - sample(k + 2)) / 2;
            let b = (sample(k + 1) - sample(k + 3)) / 2;
            let (u, t) = match (k + phase as i32).rem_euclid(4) {
                0 => (a, b),
                1 => (-b, a),
                2 => (-a, -b),
                _ => (b, -a),
            };
            let t = t * pal;
            let angle = v(13) * 4;
            let edge = (sample(j + 1) - sample(j - 1)) * v(15) / 40;
            let u2 = u - t * angle / 64 + edge;
            let t2 = t + u * angle / 64 - edge;
            let rf = noise(x, y, frame) * (hiss + v(18)) / 48;
            let l = l + rf + (sample(j) - l) * v(16) / 20;
            *p = if noise(x / 24, y, !frame) + 128 < v(19) {
                [byte(210 + rf); 3]
            } else {
                yuv_to_rgb_u8(byte(l), byte(128 + u2), byte(128 + t2)).into()
            };
        }
    }
}
#[test]
fn formats_are_distinct_repeatable_and_bounded() {
    let mut lab = Lab::default();
    let mut src = [0u8; 64 * 16 * 3 + 2];
    for (i, c) in src.iter_mut().enumerate() {
        *c = (i * 43) as u8;
    }
    for packed in [false, true] {
        let len = 64 * 16 * if packed { 2 } else { 3 };
        let mut last = src;
        for mode in 1..=5 {
            lab.set(10, mode);
            let mut dst = src;
            assert!(lab.spatial(&mut dst, 64, 16, packed, 9));
            assert!(dst != last);
            assert_eq!(&dst[len..], &src[len..]);
            let mut repeat = src;
            lab.spatial(&mut repeat, 64, 16, packed, 9);
            assert!(repeat == dst);
            last = dst;
        }
        assert!(!lab.spatial(&mut src[..len - 1], 64, 16, packed, 0));
    }
}
