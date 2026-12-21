//! Read-only exposure aids. Coordinates are normalized to the 720×480 OSD.
use super::StackStr;
use core::fmt::Write;
use embedded_graphics::{pixelcolor::Rgb888, prelude::*};

const ZONES: [[u8; 3]; 11] = [
    [29, 8, 63],
    [59, 39, 152],
    [40, 85, 220],
    [24, 182, 217],
    [39, 172, 92],
    [131, 131, 131],
    [185, 198, 86],
    [255, 213, 57],
    [248, 139, 38],
    [247, 37, 60],
    [255, 248, 255],
];
#[inline(always)]
fn luma([r, g, b]: [u8; 3]) -> usize {
    (54 * r as usize + 183 * g as usize + 19 * b as usize) >> 8
}
/// Approximate one-stop zones on a display-referred signal, with zone V at 118.
/// A single 8-bit display channel cannot resolve the last three highlight zones.
#[inline(always)]
fn zone(y: usize) -> usize {
    const TABLE: [u8; 256] = {
        let thresholds = [5, 13, 28, 53, 87, 140, 193, 226, 245, 253];
        let mut table = [0; 256];
        let mut value = 0;
        let mut level = 0;
        while value < 256 {
            if level < thresholds.len() && value == thresholds[level] {
                level += 1;
            }
            table[value] = level as u8;
            value += 1;
        }
        table
    };
    TABLE[y.min(255)] as usize
}

#[inline(always)]
fn pixel<D: DrawTarget<Color = Rgb888>>(
    target: &mut D,
    x: i32,
    y: i32,
    rgb: [u8; 3],
) -> Result<(), D::Error> {
    target.draw_iter(core::iter::once(Pixel(
        Point::new(x, y),
        Rgb888::new(rgb[0], rgb[1], rgb[2]),
    )))
}
pub fn active(s: [u8; 10]) -> bool {
    [0, 1, 2, 3, 6, 7, 9].iter().any(|&i| s[i] != 0)
}
pub fn draw<D: DrawTarget<Color = Rgb888>>(
    target: &mut D,
    settings: [u8; 10],
    sample: impl Fn(usize, usize) -> [u8; 3],
) -> Result<(), D::Error> {
    let [mode, skin, high, spot, _, _, shadow, clip, _, guide] = settings;
    if mode != 0 || skin != 0 || high != 0 || spot != 0 || shadow != 0 || clip != 0 {
        draw_signal(target, settings, sample)?;
    }
    if let Some(&(a, b)) =
        [(65, 24), (1, 1), (6, 7), (4, 5), (16, 9), (239, 100)].get(guide.wrapping_sub(1) as usize)
    {
        let w = (480 * a / b).min(719);
        let h = (720 * b / a).min(479);
        let (x, y) = ((719 - w) / 2, (479 - h) / 2);
        let white = Rgb888::new(255, 255, 255);
        target.fill_solid(
            &embedded_graphics::primitives::Rectangle::new(
                Point::new(x, y),
                Size::new((w + 1) as u32, 1),
            ),
            white,
        )?;
        target.fill_solid(
            &embedded_graphics::primitives::Rectangle::new(
                Point::new(x, y + h),
                Size::new((w + 1) as u32, 1),
            ),
            white,
        )?;
        target.fill_solid(
            &embedded_graphics::primitives::Rectangle::new(
                Point::new(x, y),
                Size::new(1, (h + 1) as u32),
            ),
            white,
        )?;
        target.fill_solid(
            &embedded_graphics::primitives::Rectangle::new(
                Point::new(x + w, y),
                Size::new(1, (h + 1) as u32),
            ),
            white,
        )?;
    }
    Ok(())
}

/// Iterator over set bits in a 128-row scope column mask (`[u32; 4]` = native 32-bit ARM ops).
struct ScopeColIter {
    words: [u32; 4],
    word_idx: usize,
    x: i32,
    color: Rgb888,
}

impl Iterator for ScopeColIter {
    type Item = Pixel<Rgb888>;
    #[inline(always)]
    fn next(&mut self) -> Option<Pixel<Rgb888>> {
        while self.word_idx < 4 {
            let bits = self.words[self.word_idx];
            if bits != 0 {
                let tz = bits.trailing_zeros();
                self.words[self.word_idx] = bits & (bits - 1);
                let bit = ((self.word_idx as u32) << 5) + tz;
                return Some(Pixel(Point::new(self.x, 380 - bit as i32), self.color));
            }
            self.word_idx += 1;
        }
        None
    }
}

#[inline(always)]
fn set_scope_bit(words: &mut [u32; 4], level: u8) {
    let bit = (level >> 1) as usize;
    words[bit >> 5] |= 1u32 << (bit & 31);
}

fn draw_signal<D: DrawTarget<Color = Rgb888>>(
    target: &mut D,
    settings: [u8; 10],
    sample: impl Fn(usize, usize) -> [u8; 3],
) -> Result<(), D::Error> {
    let [mode, skin, high, spot, sx, sy, shadow, clip, post, _] = settings;
    let (mut low, mut peak) = (255, 0);

    if high == 0 && skin == 0 && mode == 3 {
        // Pure Waveform: column-major scan with a native 16-byte [u32; 4] bitmask.
        let color = Rgb888::new(72, 255, 180);
        for x in 0..180 {
            let mut col_mask = [0u32; 4];
            let px = x * 4;
            for y in 0..120 {
                let rgb = sample(px, y * 4);
                let lum = luma(rgb);
                let brightest = rgb[0].max(rgb[1]).max(rgb[2]) as i32;
                low = low.min(lum);
                peak = peak.max(brightest);
                set_scope_bit(&mut col_mask, lum as u8);
            }
            target.draw_iter(ScopeColIter {
                words: col_mask,
                word_idx: 0,
                x: 20 + x as i32,
                color,
            })?;
        }
    } else if high == 0 && skin == 0 && mode == 4 {
        // Pure RGB Parade: pair-of-columns outer loop with native 48-byte [[u32; 4]; 3] bitmasks.
        let tints = [
            Rgb888::new(255, 48, 48),
            Rgb888::new(48, 255, 48),
            Rgb888::new(48, 48, 255),
        ];
        for col in 0..90 {
            let mut masks = [[0u32; 4]; 3];
            let x0 = col * 8;
            let x1 = x0 + 4;
            for y in 0..120 {
                let py = y * 4;
                for px in [x0, x1] {
                    let rgb = sample(px, py);
                    let lum = luma(rgb);
                    let brightest = rgb[0].max(rgb[1]).max(rgb[2]) as i32;
                    low = low.min(lum);
                    peak = peak.max(brightest);
                    set_scope_bit(&mut masks[0], rgb[0]);
                    set_scope_bit(&mut masks[1], rgb[1]);
                    set_scope_bit(&mut masks[2], rgb[2]);
                }
            }
            for (channel, &words) in masks.iter().enumerate() {
                target.draw_iter(ScopeColIter {
                    words,
                    word_idx: 0,
                    x: 15 + (col + channel * 100) as i32,
                    color: tints[channel],
                })?;
            }
        }
    } else {
        let high_thresh = 256 - 4 * high as i32;
        let skin_target = 100 + 8 * skin as i32;
        for y in 0..120 {
            let py = y * 4;
            let mut run_color: Option<[u8; 3]> = None;
            let mut run_start = 0usize;
            for x in 0..180 {
                let rgb = sample(x * 4, py);
                let lum = luma(rgb);
                let [r, g, b] = rgb.map(i32::from);
                let brightest = r.max(g).max(b);
                low = low.min(lum);
                peak = peak.max(brightest);
                let color = if high > 0 && brightest >= high_thresh && (x + y) & 3 < 2 {
                    Some([255, 38, 35])
                } else if skin > 0
                    && r > g
                    && g > b
                    && r - b > 16
                    && (lum as i32 - skin_target).abs() <= 12
                    && (x + 3 * y) & 3 < 2
                {
                    Some([49, 255, 160])
                } else if mode == 1 {
                    Some(ZONES[zone(lum)])
                } else if mode == 2 {
                    Some([zone(lum) as u8 * 25; 3])
                } else {
                    None
                };
                if mode == 3 || mode == 4 {
                    // Preserve exact draw order when combined with zebra/skin 4x4 overlays.
                    if let Some(c) = color {
                        target.fill_solid(
                            &embedded_graphics::primitives::Rectangle::new(
                                Point::new((4 * x) as i32, py as i32),
                                Size::new(4, 4),
                            ),
                            Rgb888::new(c[0], c[1], c[2]),
                        )?;
                    }
                    if mode == 3 {
                        pixel(
                            target,
                            20 + x as i32,
                            380 - (lum >> 1) as i32,
                            [72, 255, 180],
                        )?;
                    } else {
                        for (channel, value) in rgb.into_iter().enumerate() {
                            let mut tint = [48; 3];
                            tint[channel] = 255;
                            pixel(
                                target,
                                15 + (x / 2 + channel * 100) as i32,
                                380 - i32::from(value >> 1),
                                tint,
                            )?;
                        }
                    }
                } else if color != run_color {
                    if let Some(c) = run_color {
                        target.fill_solid(
                            &embedded_graphics::primitives::Rectangle::new(
                                Point::new((4 * run_start) as i32, py as i32),
                                Size::new((4 * (x - run_start)) as u32, 4),
                            ),
                            Rgb888::new(c[0], c[1], c[2]),
                        )?;
                    }
                    run_color = color;
                    run_start = x;
                }
            }
            if let Some(c) = run_color {
                target.fill_solid(
                    &embedded_graphics::primitives::Rectangle::new(
                        Point::new((4 * run_start) as i32, py as i32),
                        Size::new((4 * (180 - run_start)) as u32, 4),
                    ),
                    Rgb888::new(c[0], c[1], c[2]),
                )?;
            }
        }
    }
    let mut text = StackStr::<64>::new();
    let _ = write!(
        text,
        "{} +{} MIN {}",
        if post == 0 { "SCOPE:IN" } else { "SCOPE:GRADE" },
        255 - peak,
        low
    );
    if shadow > 0 && low <= shadow as usize * 3 {
        let _ = write!(text, " LOW");
    }
    if clip > 0 && peak >= 256 - clip as i32 * 3 {
        let _ = write!(text, " CLIP");
    }
    target.fill_solid(
        &embedded_graphics::primitives::Rectangle::new(
            Point::new(12, 52),
            Size::new(226, if spot > 0 { 34 } else { 18 }),
        ),
        Rgb888::new(17, 15, 29),
    )?;
    let style = embedded_graphics::mono_font::MonoTextStyle::new(
        &embedded_graphics::mono_font::ascii::FONT_6X10,
        Rgb888::WHITE,
    );
    embedded_graphics::text::Text::new(text.as_str(), Point::new(18, 65), style).draw(target)?;
    if spot > 0 {
        let x = 24 + sx.min(15) as usize * 44;
        let y = 96 + sy.min(15) as usize * 19;
        let rgb = sample(x, y);
        let mut value = StackStr::<48>::new();
        let _ = write!(
            value,
            "R{} G{} B{} Z{}",
            rgb[0],
            rgb[1],
            rgb[2],
            zone(luma(rgb))
        );
        embedded_graphics::text::Text::new(value.as_str(), Point::new(18, 80), style)
            .draw(target)?;
        for d in -7..=7 {
            pixel(target, x as i32 + d, y as i32, [255; 3])?;
            pixel(target, x as i32, y as i32 + d, [255; 3])?;
        }
    }
    Ok(())
}

#[test]
fn zone_table_matches_thresholds() {
    let thresholds = [5, 13, 28, 53, 87, 140, 193, 226, 245, 253];
    for y in (0..=256).chain([usize::MAX]) {
        assert_eq!(zone(y), thresholds.partition_point(|&t| y >= t));
    }
}
