use super::{noise, Lab};
use crate::{GlitchLayer, GlitchRack};

#[derive(Clone, Copy, Default)]
pub struct Inputs {
    pub frame: u32,
    pub roll_tenths: i16,
    pub focus_dm: u16,
    pub ev_thirds: i8,
    pub shutter: bool,
}
impl Inputs {
    fn source(self, id: u8, rate: u8, stats: [i32; 3]) -> i32 {
        let t = self.frame.wrapping_mul(1 + rate as u32);
        let phase = (t % 256) as i32;
        match id {
            1 => (libm::sinf(phase as f32 * core::f32::consts::TAU / 256.) * 127.) as i32,
            2 => 127 - (phase - 128).abs() * 2,
            3 => noise(0, 0, t / 32),
            4 => noise(0, 0, t),
            5..=7 => stats[id as usize - 5],
            8 => self.roll_tenths as i32 * 127 / 450,
            9 => {
                if self.focus_dm == 0 {
                    127
                } else {
                    self.focus_dm as i32 * 4 - 128
                }
            }
            10 => self.ev_thirds as i32 * 14,
            11 => phase - 128,
            12 if self.shutter => 127,
            _ => 0,
        }
        .clamp(-128, 127)
    }
}
fn analyze(data: &[u8], packed: bool) -> [i32; 3] {
    let size = if packed { 2 } else { 3 };
    let mut totals = [0; 3];
    let mut count = 0;
    for pair in data
        .chunks_exact(size * 2)
        .step_by((data.len() / (size * 2 * 512)).max(1))
    {
        let luma = |p: &[u8]| {
            if packed {
                p[0] as i32
            } else {
                (77 * p[0] as i32 + 150 * p[1] as i32 + 29 * p[2] as i32) / 256
            }
        };
        let l = luma(pair);
        totals[0] += l;
        totals[1] += if l > 212 { 255 } else { 0 };
        totals[2] += (l - luma(&pair[size..])).abs().min(64) * 4;
        count += 1;
    }
    totals.map(|v| v / count.max(1) - 128)
}
impl Lab {
    /// Evaluate once per frame into an ephemeral copy of the slot.
    pub fn modulate(&mut self, rack: &mut GlitchRack, data: &[u8], packed: bool, inputs: Inputs) {
        let routes = [20, 23, 26];
        if routes.iter().all(|&i| self.get(i) == 0) {
            return;
        }
        let stats = analyze(data, packed);
        for i in routes {
            let source = self.get(i);
            let depth = match self.get(i + 2) as i32 {
                d @ 9.. => 8 - d,
                d => d,
            };
            if source == 0 || depth == 0 {
                continue;
            }
            let delta = inputs.source(source, self.get(29), stats) * depth;
            let layer = match self.get(i + 1) {
                1 => {
                    if self.get(10) == 0 {
                        self.set(10, 1);
                    }
                    self.set(13, (self.get(13) as i32 + delta / 68).clamp(0, 15) as u8);
                    continue;
                }
                2 => GlitchLayer::WaveFold,
                3 => GlitchLayer::SyncTear,
                4 => GlitchLayer::RgbSplit,
                5 => GlitchLayer::Feedback,
                _ => continue,
            };
            let base = if rack.is_layer_on(layer) {
                rack.amounts[layer as usize] as i32
            } else {
                0
            };
            let value = (base + delta / 10).clamp(0, 100) as u8;
            rack.set_layer(layer, value > 0, value);
        }
    }
}
#[test]
fn signed_routes_and_shutter() {
    let mut l = Lab::default();
    let mut rack = GlitchRack::default();
    l.set(20, 12);
    l.set(21, 4);
    l.set(22, 5);
    l.modulate(&mut rack, &[], true, Inputs::default());
    assert!(!rack.is_layer_on(GlitchLayer::RgbSplit));
    let shot = Inputs {
        shutter: true,
        ..Default::default()
    };
    l.modulate(&mut rack, &[], true, shot);
    assert_eq!(rack.amounts[7], 63);
    l.set(22, 13);
    l.modulate(&mut rack, &[], true, shot);
    assert!(!rack.is_layer_on(GlitchLayer::RgbSplit));
    for s in 1..=12 {
        for f in [0, 1, 32, 255, u32::MAX] {
            let val = Inputs { frame: f, ..shot }.source(s, 15, [127, -128, 0]);
            assert!((-128..=127).contains(&val));
        }
    }
}
