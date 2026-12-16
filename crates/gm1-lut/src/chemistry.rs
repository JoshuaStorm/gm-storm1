//! Stylized negative stock, enlarger and paper responses. These are creative
//! controls, not sensitometric calibrations of specific commercial materials.
pub fn print(v: &[u8; 180], lut: &mut [[u16; 3]]) {
    if v[100..110].iter().all(|&x| x == 0) {
        return;
    }
    let n = |i: usize| i32::from(v[i].min(15));
    let (slope, speed) = match n(100) {
        1 => (222, [90, 0, -110]),
        2 => (310, [-40, 12, 96]),
        3 => (266, [0; 3]),
        _ => (256, [0; 3]),
    };
    let (contrast, paper) = match n(101) {
        1 => (286, [80, 12, -92]),
        2 => (226, [0, 8, 68]),
        3 => (326, [12; 3]),
        _ => (256, [0; 3]),
    };
    let filter = [n(103), n(104), n(105)];
    for pixel in lut {
        let input = pixel.map(|c| i32::from(c.min(4096)));
        let mean = (input[0] + 2 * input[1] + input[2]) / 4;
        for (c, out) in pixel.iter_mut().enumerate() {
            let x = if n(100) == 3 { mean } else { input[c] };
            let mut layer = (x - 2048) * slope / 256 + 2048 + speed[c];
            layer += (input[c] - mean) * n(106) / 32;
            layer -= (4096 - x) * n(107) * [2, 3, 5][c] / 512;
            let density = (4096 - layer).clamp(0, 4096);
            let transmitted = 4096 - density - filter[c] * 48 + n(108) * 32;
            let mut paper_value =
                (transmitted - 2048) * (contrast + n(102) * 6) / 256 + 2048 + paper[c];
            let density_curve = paper_value.clamp(0, 4096);
            paper_value += density_curve * (4096 - density_curve) / 4096 * n(109) / 24;
            *out = paper_value.clamp(0, 4096) as u16;
        }
    }
}

pub(super) fn emulsion(
    p: [i32; 3],
    neighbors: [[i32; 3]; 2],
    xy: (usize, usize),
    seed: u32,
    v: &[u8; 180],
    age: u32,
) -> [i32; 3] {
    let (x, y) = xy;
    let n = |i: usize| i32::from(v[i].min(15));
    let noise = crate::lab::noise;
    let size = 1 + n(111) as usize / 3;
    let clustered = (noise(x / size, y / size, seed) * 3 + noise(x, y, seed)) / 4;
    let lum = (p[0] + 2 * p[1] + p[2]) / 4;
    let response = 32 + lum * (255 - lum) / 128;
    let adjacent = neighbors.map(|a| (a[0] + 2 * a[1] + a[2]) / 4);
    let edge = lum - (adjacent[0] + adjacent[1]) / 2;
    let back = (adjacent[0].max(adjacent[1]) - 185).max(0);
    let stain = noise(x / 24, y / 16, seed / 32);
    let progress = if n(116) > 0 {
        (age.min(255) as i32 * 16 / n(116)).min(255)
    } else {
        255
    };
    core::array::from_fn(|c| {
        let individual = noise(x / size, y / size, seed.wrapping_add(c as u32 + 3));
        let dye = (individual * (15 - n(113)) + clustered * n(113)) / 15;
        let mut a = p[c] + (clustered * n(110) + dye * n(112)) * response / 8192;
        a += edge * n(114) / 24;
        a += back * n(115) * [6, 2, 1][c] / 128;
        let development = (progress + stain * n(117) / 16).clamp(0, 255);
        a = 219 + (a - 219) * development / 255;
        a += (stain + [10, -15, 32][c]) * n(118) / 64;
        a += (255 - a) * n(119) / 64;
        a.clamp(0, 255)
    })
}

#[test]
fn independent_print_and_negative() {
    let source = [[128, 512, 920], [1024, 2048, 3072], [4096; 3]];
    let mut s = [0; 180];
    let mut p = source;
    print(&s, &mut p);
    assert_eq!(p, source);
    s[100] = 3;
    print(&s, &mut p);
    assert!(p.iter().all(|v| v[0] == v[1] && v[1] == v[2]));
    let negative = p;
    s[101] = 1;
    p = source;
    print(&s, &mut p);
    assert_ne!(p, negative);
    s[100..110].fill(15);
    print(&s, &mut p);
    assert!(p.iter().flatten().all(|&v| v <= 4096));
}
