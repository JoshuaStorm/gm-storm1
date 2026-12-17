//! Six virtual camera recipes shared by the browser, brackets and active grade.
use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};
pub const PROFILES: &[&str] = &["Off", "Sun", "Chrome", "Silver", "Tungsten", "Soft", "Ink"];
pub fn grade(p: [u16; 3], profile: u8) -> [u16; 3] {
    let [r, g, b] = p.map(i32::from);
    let l = (54 * r + 183 * g + 19 * b) / 256;
    let values = match profile {
        1 => [r + 160, g + 48, b - 96],
        2 => [r + (r - l) / 4, g + (g - l) / 4, b + (b - l) / 4],
        3 => [l; 3],
        4 => [r - 124, g + 28, b + 184],
        5 => [r, g, b].map(|c| 320 + c * 13 / 16),
        6 => [(l - 2048) * 3 / 2 + 2048; 3],
        _ => return p,
    };
    values.map(|x| x.clamp(0, 4096) as u16)
}
pub fn render(p: [u8; 3], profile: u8) -> [u8; 3] {
    grade(p.map(|v| (u32::from(v) * 4096 / 255) as u16), profile)
        .map(|q| ((u32::from(q) * 255 + 2048) / 4096) as u8)
}
pub fn packed(data: &mut [u8], profile: u8) {
    for pair in data.as_chunks_mut::<4>().0 {
        let [(l, u, v), (r, s, t)] = [pair[0], pair[2]].map(|y| {
            let rgb = yuv_to_rgb_u8(y, pair[1], pair[3]).into();
            let [r, g, b] = render(rgb, profile);
            rgb_to_yuv_u8(r, g, b)
        });
        pair.copy_from_slice(&[l, u.midpoint(s), r, v.midpoint(t)]);
    }
}
/// A session contact sheet of the last 36 images, kept outside the settings.
pub struct Sheet {
    pub frames: [[[u8; 3]; 128]; 36],
    pub count: usize,
    key: (u8, u8),
}
impl Default for Sheet {
    fn default() -> Self {
        Self {
            frames: [[[0; 3]; 128]; 36],
            count: 0,
            key: (0, 0),
        }
    }
}
impl Sheet {
    pub fn matches(&self, slot: u8, roll: u8) -> bool {
        self.key == (slot, roll)
    }
    pub fn record(
        &mut self,
        slot: u8,
        roll: u8,
        w: usize,
        h: usize,
        sample: impl Fn(usize) -> [u8; 3],
    ) {
        if self.key != (slot, roll) {
            self.count = 0;
            self.key = (slot, roll);
        }
        if self.count == 36 {
            self.frames.copy_within(1.., 0);
            self.count -= 1;
        }
        for (i, p) in self.frames[self.count].iter_mut().enumerate() {
            *p = sample((i / 16 * h / 8) * w + i % 16 * w / 16);
        }
        self.count += 1;
    }
}
