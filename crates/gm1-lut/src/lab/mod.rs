//! Analog Lab. A slot stores ten controls per page as pairs of four-bit values.
use crate::glitch::{rgb_to_yuv_u8, yuv_to_rgb_u8};
mod film;
mod modulation;
pub use modulation::Inputs;
mod optics;
mod preview;
pub use preview::Quality;
mod tape;
mod temporal;
pub use temporal::{Frame, History};
#[repr(C)]
struct Rows {
    work: [[u8; 3]; 8192],
    smear: [u8; 8192],
    grid: optics::Grid,
    rgb: [[u8; 3]; 8192],
    signal: [i16; 8192],
}
pub const PAGES: &[&str] = &[
    "EMULSION",
    "TAPE",
    "MOD MATRIX",
    "SENSOR",
    "OPTICS",
    "TIME + FILM",
];
pub const LABELS: &[[&str; 10]] = &[
    [
        "Process",
        "Latitude",
        "Toe",
        "Shoulder",
        "Base fog",
        "Red speed",
        "Green speed",
        "Blue speed",
        "Crossover",
        "Density",
    ],
    [
        "Format",
        "Bandwidth",
        "Delay",
        "Phase",
        "Timebase",
        "Cross color",
        "Dot crawl",
        "Head switch",
        "RF noise",
        "Dropout",
    ],
    [
        "A source", "A target", "A depth", "B source", "B target", "B depth", "C source",
        "C target", "C depth", "Rate",
    ],
    [
        "Hot / dead",
        "Columns",
        "Line jitter",
        "ADC gaps",
        "Fixed noise",
        "Black drift",
        "Bloom",
        "CCD smear",
        "Rolling",
        "Clip RGB",
    ],
    [
        "Radial CA",
        "Swirl",
        "Softness",
        "Vignette",
        "Decenter",
        "Veil",
        "Ghost",
        "Stars",
        "Gate weave",
        "Register",
    ],
    [
        "History",
        "Blend",
        "Roll",
        "Dust",
        "Hair",
        "Scratches",
        "Plate",
        "Uneven dev",
        "Film edge",
        "Leak",
    ],
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lab(pub [u8; 30]);

impl Lab {
    pub fn get(self, i: usize) -> u8 {
        (self.0[i / 2] >> (4 * (i % 2))) & 15
    }
    pub fn choices(i: usize) -> &'static [&'static str] {
        match i {
            0 => &[
                "OFF",
                "NEGATIVE",
                "BLEACH",
                "CROSS",
                "PUSH",
                "PULL",
                "EXPIRED",
                "RETICULATE",
                "SOLARIZE",
                "SPLIT TONE",
            ],
            10 => &["OFF", "NTSC", "PAL", "VHS", "U-MATIC", "VIDEO8"],
            20 | 23 | 26 => &[
                "OFF",
                "SINE",
                "TRIANGLE",
                "HOLD",
                "NOISE",
                "LUMA",
                "HIGHLIGHTS",
                "EDGES",
                "ROLL",
                "FOCUS",
                "EV",
                "FRAME",
                "SHUTTER",
            ],
            21 | 24 | 27 => &[
                "OFF",
                "PHASE",
                "WAVEFOLD",
                "SYNC TEAR",
                "RGB SPLIT",
                "FEEDBACK",
            ],
            22 | 25 | 28 => &[
                "0", "+1", "+2", "+3", "+4", "+5", "+6", "+7", "+8", "-1", "-2", "-3", "-4", "-5",
                "-6", "-7",
            ],

            50 => &[
                "OFF",
                "ECHO",
                "TRAILS",
                "SLIT SCAN",
                "TIME RGB",
                "PHOSPHOR",
                "FREEZE",
                "MOSH",
                "DOUBLE",
            ],
            52 => &["OFF", "24 SHOTS", "36 SHOTS"],
            _ => &[],
        }
    }
    pub fn set(&mut self, i: usize, v: u8) {
        let shift = 4 * (i % 2);
        let max = Self::choices(i).len().checked_sub(1).unwrap_or(15);
        self.0[i / 2] = (self.0[i / 2] & !(15 << shift)) | (v.min(max as u8) << shift);
    }
    pub fn normalize(&mut self) {
        for i in 0..60 {
            self.set(i, self.get(i));
        }
    }

    fn point_optics(self) -> bool {
        (30..50).all(|i| matches!(i, 34 | 43) || self.get(i) == 0)
    }

    /// Rough 16 MP estimate from the warm ARM matrix at 220 MIPS.
    /// One shared packed conversion, plus representative costs per stage.
    pub fn projected_still_ms(self) -> u32 {
        let optics = self.0[15..25].iter().any(|&v| v != 0);
        let tape = self.get(10) != 0;
        let history = self.get(50) != 0;
        let film = self.get(0) == 7 || self.0[26..].iter().any(|&v| v != 0);
        if !optics && !tape && !history && !film {
            return 0;
        }
        let optical_cost = if !optics {
            0
        } else if !self.point_optics() {
            780
        } else if self.get(43) > 0 {
            77
        } else {
            19
        };
        let ipp = 70
            + optical_cost
            + 465 * u32::from(tape)
            + 140 * u32::from(history)
            + 140 * u32::from(film);
        ipp * 72
    }

    /// Effects that continue evolving without a UI event.
    pub fn animated(self) -> bool {
        self.get(0) == 7
            || [10, 20, 23, 26, 32, 35, 48, 49, 50, 59]
                .iter()
                .any(|&i| self.get(i) != 0)
    }
    pub fn spatial(self, data: &mut [u8], w: usize, h: usize, yuyv: bool, seed: u32) -> bool {
        self.process(
            data,
            (w, h),
            yuyv,
            Frame {
                seed,
                shot: 0,
                slot: 0,
            },
            None,
        )
    }
    pub fn process(
        self,
        data: &mut [u8],
        size: (usize, usize),
        yuyv: bool,
        frame: Frame,
        history: Option<&mut History>,
    ) -> bool {
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return false;
        };
        // SAFETY: padding-free integer rows. Inputs are initialized before use.
        let line = unsafe { lease.view::<Rows>() };
        self.render(data, size, yuyv, frame, history, line)
    }

    fn render(
        self,
        data: &mut [u8],
        size: (usize, usize),
        yuyv: bool,
        frame: Frame,
        mut history: Option<&mut History>,
        line: &mut Rows,
    ) -> bool {
        let (w, h) = size;
        let seed = frame.seed;
        let temporal = self.get(50) != 0 && history.is_some();
        let transport = self.0[26..].iter().any(|&v| v != 0);
        if !temporal {
            if let Some(prev) = history.as_mut() {
                prev.reset();
            }
        }
        let optics = self.0[15..25].iter().any(|&b| b != 0);
        if (!temporal && !transport && !optics && self.get(0) != 7 && self.get(10) == 0)
            || w == 0
            || w > 8192
            || h == 0
            || h > 8192
            || (yuyv && !w.is_multiple_of(2))
        {
            return false;
        }
        let stride = w * if yuyv { 2 } else { 3 };
        if data.len() < stride * h {
            return false;
        }
        let ready = temporal
            && history
                .as_mut()
                .is_some_and(|prev| prev.prepare(w, h, self.get(50), frame.slot));
        let point = optics && self.point_optics();
        if point && self.get(43) != 0 {
            for (x, dx) in line.smear[..w].iter_mut().enumerate() {
                *dx = (x * 180 / w) as u8;
            }
        }
        if temporal && (!optics || point) && matches!(self.get(50), 4 | 6 | 8) {
            optics::overview(data, w, h, yuyv, &mut line.grid);
        }
        let hot = if optics && !point {
            let shift = noise(3, 9, seed) * self.get(48) as i32 / 256;
            let offset = (shift.unsigned_abs() as usize).min(h - 1) * stride;
            if shift > 0 {
                data.copy_within(0..stride * h - offset, offset);
            }
            if shift < 0 {
                data.copy_within(offset..stride * h, 0);
            }
            line.smear[..w].fill(0);
            optics::overview(data, w, h, yuyv, &mut line.grid);
            line.brightest()
        } else {
            (0, 0, 0)
        };
        for (y, bytes) in data.chunks_exact_mut(stride).take(h).enumerate() {
            let row = &mut line.rgb[..w];
            if yuyv {
                for (pair, p) in bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(row.as_chunks_mut::<2>().0.iter_mut())
                {
                    for k in 0..2 {
                        p[k] = yuv_to_rgb_u8(pair[k * 2], pair[1], pair[3]).into();
                    }
                }
            } else {
                for (p, b) in row.iter_mut().zip(bytes.as_chunks::<3>().0.iter()) {
                    p.copy_from_slice(b);
                }
            }
            if point {
                line.point(self, w, h, y);
            } else if optics {
                line.optics(self, (w, h), y, seed, hot);
            }
            let row = &mut line.rgb[..w];
            if self.get(0) == 7 {
                film::reticulate(row, y, seed);
            }
            if transport {
                self.transport(row, y, h, frame);
            }
            if ready {
                if let Some(prev) = history.as_ref() {
                    prev.blend(row, y, h, self);
                }
            }
            if self.get(10) != 0 {
                self.tape(row, &mut line.signal[..w], y, h, seed);
            }
            if yuyv {
                for (pair, p) in bytes
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(row.as_chunks::<2>().0.iter())
                {
                    let [(a, u, v), (b, s, t)] =
                        [p[0], p[1]].map(|[r, g, b]| rgb_to_yuv_u8(r, g, b));
                    pair.copy_from_slice(&[a, u.midpoint(s), b, v.midpoint(t)]);
                }
            } else {
                for (p, b) in row.iter().zip(bytes.as_chunks_mut::<3>().0.iter_mut()) {
                    b.copy_from_slice(p);
                }
            }
        }
        if temporal {
            if let Some(prev) = history {
                prev.store(data, w, h, yuyv, self, &line.grid);
            }
        }
        true
    }
}

pub(crate) fn noise(x: usize, y: usize, seed: u32) -> i32 {
    let n = seed
        .wrapping_add((x as u32).wrapping_mul(374761393))
        .wrapping_add((y as u32).wrapping_mul(668265263));
    (((n ^ (n >> 13)).wrapping_mul(1274126177)) >> 24) as i32 - 128
}
