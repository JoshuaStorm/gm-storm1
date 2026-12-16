use super::{noise, Lab};

impl Lab {
    /// Bake the three characteristic curves once per edit, before the hybrid ISP fit.
    pub fn develop(self, lut: &mut [[u16; 3]]) {
        let process = self.get(0);
        if process == 0 {
            return;
        }
        let v = |i| i32::from(self.get(i));
        let speed = [v(5), v(6), v(7)];
        let contrast = match process {
            2 => 324,
            4 => 352,
            5 => 202,
            6 => 210,
            _ => 274,
        } - v(1) * 6;
        let saturation = match process {
            2 => 60,
            3 => 320,
            6 => 164,
            _ => 256,
        } + v(9) * 7;
        let fog = v(4) * 28 + if process == 6 { 340 } else { 0 };
        for pixel in lut {
            let mut dye = [0; 3];
            for c in 0..3 {
                let mut x = (pixel[c] as i32 - 2048) * contrast / 256 + 2048 + speed[c] * 48;
                x += match process {
                    3 => [135, -100, 240][c],
                    4 => 270,
                    5 => -160,
                    6 => [224, 0, -165][c],
                    _ => 0,
                };
                x = x.clamp(0, 4096);
                let toe = 8 + v(2) * 5 + c as i32 * 2;
                let shoulder = 12 + v(3) * 5 + (2 - c as i32) * 2;
                x = characteristic(x, toe, shoulder);
                if process == 8 && x > 2770 {
                    x = 5540 - x;
                }
                if process == 9 {
                    x += (x - 2048) * [38, 4, -44][c] / 256;
                }
                dye[c] = fog + x * (4096 - fog) / 4096;
            }
            let gray = (77 * dye[0] + 150 * dye[1] + 29 * dye[2]) / 256;
            for c in 0..3 {
                let cross = v(8) + if process == 3 { 8 } else { 0 };
                let x = dye[c] + (dye[(c + 1) % 3] - dye[c]) * cross / 64;
                pixel[c] = (gray + (x - gray) * saturation / 256 - v(9) * 19).clamp(0, 4096) as u16;
            }
        }
    }
}

/// Jittered Voronoi cells. The gap to the next nucleus defines the cracked boundary.
pub(super) fn reticulate(row: &mut [[u8; 3]], y: usize, seed: u32) {
    for (x, p) in row.iter_mut().enumerate() {
        let (mut first, mut second) = (i32::MAX, i32::MAX);
        for j in y / 9..=y / 9 + 2 {
            for i in x / 9..=x / 9 + 2 {
                let dx = (x + 9) as i32 - i as i32 * 9 - 4 - noise(i, j, seed) / 32;
                let dy = (y + 9) as i32 - j as i32 * 9 - 4 - noise(j, i, !seed) / 32;
                let d = dx * dx + dy * dy;
                if d < first {
                    second = first;
                    first = d;
                } else {
                    second = second.min(d);
                }
            }
        }
        let delta = if second - first < 6 { -36 } else { first / 3 };
        for c in p {
            *c = (*c as i32 + delta).clamp(0, 255) as u8;
        }
    }
}

#[test]
fn processes_bounded_and_normal_curve_monotone() {
    for process in 0..=9 {
        let mut lab = Lab([255; 30]);
        lab.set(0, process);
        lab.set(9, 0);
        let mut prev = [0; 3];
        for x in 0..=4096 {
            let mut p = [[x; 3]];
            lab.develop(&mut p);
            assert!(p[0].iter().all(|&v| v <= 4096));
            if process == 0 {
                assert_eq!(p[0], [x; 3]);
            }
            if process == 1 {
                assert!(p[0].iter().zip(prev).all(|(&a, b)| a >= b));
            }
            prev = p[0];
        }
    }
}

/// Toe and shoulder occupy disjoint domains, so their settings can be checked independently.
fn characteristic(x: i32, toe: i32, shoulder: i32) -> i32 {
    if x < 1024 {
        x - x * (1024 - x) * toe / 131072
    } else if x > 3072 {
        x + (x - 3072) * (4096 - x) * shoulder / 131072
    } else {
        x
    }
}

#[test]
fn exhaustive_characteristic_curve() {
    for k in 0..=91 {
        let mut previous = 0;
        for x in 0..=4096 {
            let y = characteristic(x, k, k);
            assert!((previous..=4096).contains(&y));
            previous = y;
        }
        assert_eq!(previous, 4096);
    }
}
