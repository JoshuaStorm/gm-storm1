//! Contact sheets share one read-only scene or the session thumbnail store.
use embedded_graphics::{
    mono_font::{ascii::FONT_6X10, MonoTextStyle},
    pixelcolor::Rgb888,
    prelude::*,
    primitives::Rectangle,
    text::Text,
};
use gm1_lut::shooting::{render, Sheet, PROFILES};
use gm1_ui_core::studio::Studio;

pub fn draw<D: DrawTarget<Color = Rgb888>>(
    target: &mut D,
    studio: &Studio,
    slot: u8,
    sheet: &Sheet,
    sample: impl Fn(usize, usize) -> [u8; 3],
) -> Result<(), D::Error> {
    let style = MonoTextStyle::new(&FONT_6X10, Rgb888::WHITE);
    if studio.0[165] != 0 {
        target.fill_solid(
            &Rectangle::new(Point::new(0, 60), Size::new(360, 360)),
            Rgb888::new(18, 16, 24),
        )?;
        if !studio.review_allowed() {
            Text::new("REVIEW AFTER LAST EXPOSURE", Point::new(30, 230), style).draw(target)?;
        } else if !sheet.matches(slot, studio.generation()) || sheet.count == 0 {
            Text::new("NO SESSION FRAMES", Point::new(30, 230), style).draw(target)?;
        } else {
            for (i, frame) in sheet.frames[..sheet.count].iter().enumerate() {
                for (j, &[r, g, b]) in frame.iter().enumerate() {
                    let x = 6 + i % 6 * 59 + j % 16 * 3;
                    let y = 70 + i / 6 * 56 + j / 16 * 4;
                    target.fill_solid(
                        &Rectangle::new(Point::new(x as i32, y as i32), Size::new(3, 4)),
                        Rgb888::new(r, g, b),
                    )?;
                }
            }
        }
    } else if studio.browser() {
        target.fill_solid(
            &Rectangle::new(Point::new(0, 42), Size::new(360, 18)),
            Rgb888::new(18, 16, 24),
        )?;
        let banner = if gm1_lut::local::active(&studio.0) {
            "ISOLATED LOOKS (PRIMARY ALSO HAS LOCAL)"
        } else {
            "ISOLATED LOOKS (INPUT PREVIEW ONLY)"
        };
        Text::new(banner, Point::new(8, 54), style).draw(target)?;
        for (i, &name) in PROFILES[1..].iter().enumerate() {
            let x0 = i % 2 * 180;
            let y0 = 60 + i / 2 * 120;
            for y in 0..34 {
                for x in 0..59 {
                    let [r, g, b] = render(sample(x * 720 / 59, y * 480 / 34), i as u8 + 1);
                    target.fill_solid(
                        &Rectangle::new(
                            Point::new((x0 + 3 * x) as i32, (y0 + 3 * y) as i32),
                            Size::new(3, 3),
                        ),
                        Rgb888::new(r, g, b),
                    )?;
                }
            }
            target.fill_solid(
                &Rectangle::new(Point::new(x0 as i32, y0 as i32 + 102), Size::new(177, 18)),
                Rgb888::new(18, 16, 24),
            )?;
            Text::new(name, Point::new(x0 as i32 + 6, y0 as i32 + 115), style).draw(target)?;
        }
    }
    Ok(())
}
