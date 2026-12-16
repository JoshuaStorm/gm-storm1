use super::{noise, yuv_to_rgb_u8, Lab, Rows};

pub(super) type Grid = [[u8; 3]; 180 * 120];
pub(super) fn overview(data: &[u8], w: usize, h: usize, packed: bool, grid: &mut Grid) {
    for (i, p) in grid.iter_mut().enumerate() {
        let j = (i / 180 * h / 120) * w + i % 180 * w / 180;
        if packed {
            let pair = j / 2 * 4;
            *p = yuv_to_rgb_u8(data[j * 2], data[pair + 1], data[pair + 3]).into();
        } else {
            p.copy_from_slice(&data[j * 3..j * 3 + 3]);
        }
    }
}
fn light(p: [u8; 3]) -> i32 {
    p[0] as i32 + p[1] as i32 + p[2] as i32
}
impl Rows {
    // The full optics pass reduces to these two terms when all local
    // sampling and transport controls are zero. Reuse the idle smear row.
    pub(super) fn point(&mut self, lab: Lab, w: usize, h: usize, y: usize) {
        let dy = (y * 120 / h) as i32 - 60;
        let strength = i32::from(lab.get(43));
        let gain = i32::from(lab.get(34));
        for (x, p) in self.rgb[..w].iter_mut().enumerate() {
            let shade = if strength == 0 {
                0
            } else {
                let dx = i32::from(self.smear[x]) - 90;
                (dx * dx + dy * dy - 1800).max(0) * strength / 680
            };
            let fixed = noise(x, y, 13) * gain / 64;
            for c in p {
                *c = (i32::from(*c) * (256 - shade.min(255)) / 256 + fixed).clamp(0, 255) as u8;
            }
        }
    }

    pub(super) fn brightest(&self) -> (i32, i32, i32) {
        let (i, p) = self
            .grid
            .iter()
            .enumerate()
            .max_by_key(|(_, p)| light(**p))
            .unwrap();
        ((i % 180) as i32, (i / 180) as i32, (light(*p) - 570).max(0))
    }
    pub(super) fn optics(
        &mut self,
        lab: Lab,
        size: (usize, usize),
        y: usize,
        seed: u32,
        hot: (i32, i32, i32),
    ) {
        let (w, h) = size;
        let v = |i| lab.get(i) as i32;
        let gy = (y * 120 / h) as i32;
        let dy = gy - 60;
        let jitter =
            noise(5, y, seed) * v(32) / 128 + dy * v(38) / 60 + noise(9, 3, seed) * v(48) / 256;
        let drift = noise(1, 1, seed / 4) * v(35) / 64;
        let src = &self.rgb[..w];
        let at = |x: i32| src[x.clamp(0, w as i32 - 1) as usize];
        let grid = |x: i32, y: i32| self.grid[(y.clamp(0, 119) * 180 + x.clamp(0, 179)) as usize];
        for x in 0..w {
            let gx = (x * 180 / w) as i32;
            let dx = gx - 90;
            let r = dx * dx + dy * dy;
            let j = x as i32 + jitter;
            let ca = dx * v(40) / 120 + noise(0, 7, seed) * v(49) / 256;
            let swirl = grid(gx + dy * v(41) / 90, gy - dx * v(41) / 140);
            let ghost = grid(179 - gx, 119 - gy);
            let (ax, ay) = ((gx - hot.0).abs(), (gy - hot.1).abs());
            let star = if ax == 0 || ay == 0 || ax == ay {
                hot.2 * v(47) / (16 + ax + ay)
            } else {
                0
            };
            let radius = (dx - v(44) * 2).pow(2) + (dy + v(44)).pow(2);
            let shade = (radius - 1800).max(0) * v(43) / 680;
            let defect = noise(x, y, 213) + 128;
            let column = noise(x, 0, 719) + 128;
            let fixed = noise(x, y, 13) * v(34) / 64;
            let nearby = light(at(j - 2)).max(light(at(j + 2)));
            let excess = (nearby - 609).max(0);
            let trail = (self.smear[x] as i32 - 3).max((light(at(j)) - 570).max(0));
            self.smear[x] = trail as u8;
            let mut out = [0; 3];
            for c in 0..3 {
                let mut a = at(j + ca * (1 - c as i32))[c] as i32;
                let radial = grid(gx, gy + dy * v(40) * (1 - c as i32) / 120);
                a += (radial[c] as i32 - a) * dy.abs() * v(40) / 1800;
                let soft = (at(j - 2)[c] as i32 + at(j + 2)[c] as i32) / 2;
                a += (soft - a) * v(42) / 24;
                a += (swirl[c] as i32 - a) * r * v(41) / 190000;
                a = a * (256 - shade.min(255)) / 256 + (255 - a) * v(45) / 64;
                a += ghost[c] as i32 * v(46) / 64 + star + excess * v(36) / 48 + trail * v(37) / 40;
                a += fixed + drift;
                if column < v(31) / 2 + v(31) % 2 {
                    a /= 4;
                }
                if v(33) > 0 {
                    let step = v(33) + 1;
                    a = a / step * step;
                }
                a = a.min(255 - v(39) * [3, 5, 7][c]);
                if defect < v(30) && noise(y, x, 991) < -98 {
                    a = if defect % 2 == 0 { 255 } else { 0 };
                }
                out[c] = a.clamp(0, 255) as u8;
            }
            self.work[x] = out;
        }
        self.rgb[..w].copy_from_slice(&self.work[..w]);
    }
}
#[test]
fn fixed_defects_stay_put_and_drift_moves() {
    let mut lab = Lab::default();
    lab.set(30, 15);
    lab.set(31, 15);
    lab.set(34, 15);
    let render = |lab: Lab, frame| {
        let mut data = [128; 128 * 64 * 3];
        assert!(lab.spatial(&mut data, 128, 64, false, frame));
        data
    };
    let first = render(lab, 0);
    assert!(first.contains(&255) && first.contains(&0));
    assert!(first == render(lab, 99));
    lab.set(35, 15);
    assert!(render(lab, 0) != render(lab, 99));
    for i in 30..48 {
        lab.set(i, 15);
    }
    for w in [1, 2, 33, 8192] {
        let mut buf = [255; 8192 * 3];
        assert!(lab.spatial(&mut buf, w, 1, false, u32::MAX));
    }
}

#[test]
fn point_matches_full_optics() {
    let mut lease = crate::scratch::Lease::acquire().unwrap();
    // SAFETY: zero valid rows, all inputs initialized below.
    let rows = unsafe { lease.view::<Rows>() };
    rows.grid.fill([17, 201, 255]);
    for w in [1, 17, 180, 8192] {
        for (noise, shade) in [(15, 0), (0, 15), (9, 13)] {
            let mut lab = Lab::default();
            lab.set(34, noise);
            lab.set(43, shade);
            for y in [0, 30, 60] {
                for (x, pixel) in rows.rgb[..w].iter_mut().enumerate() {
                    *pixel = [x as u8, 0, 255];
                    rows.smear[x] = (x * 180 / w) as u8;
                }
                rows.point(lab, w, 61, y);
                let expected = rows.rgb[..w].to_vec();
                for (x, pixel) in rows.rgb[..w].iter_mut().enumerate() {
                    *pixel = [x as u8, 0, 255];
                }
                rows.smear[..w].fill(0);
                rows.optics(lab, (w, 61), y, 23, (1, 7, 40));
                assert_eq!(expected, rows.rgb[..w]);
            }
        }
    }
}
