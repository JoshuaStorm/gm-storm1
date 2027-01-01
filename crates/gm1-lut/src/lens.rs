//! `#![no_std]` zero-allocation still aspect-ratio framing (`4:3`, `3:2`, `1:1`).

/// Still & live-finder aspect-ratio framing modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum AspectRatio {
    #[default]
    Ratio4x3 = 0,
    Ratio3x2 = 1,
    Ratio1x1 = 2,
}

impl AspectRatio {
    pub const ALL: [Self; 3] = [Self::Ratio4x3, Self::Ratio3x2, Self::Ratio1x1];

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Ratio3x2,
            2 => Self::Ratio1x1,
            _ => Self::Ratio4x3,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ratio4x3 => "4:3",
            Self::Ratio3x2 => "3:2",
            Self::Ratio1x1 => "1:1",
        }
    }

    /// Computes a centered, even-aligned crop rectangle preserving both landscape and
    /// portrait orientations of `(width, height)`.
    pub const fn crop_rect(self, width: usize, height: usize) -> CropRect {
        if width == 0 || height == 0 {
            return CropRect {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            };
        }
        let landscape = width >= height;
        let (num, den) = match self {
            Self::Ratio4x3 => {
                if landscape {
                    (4, 3)
                } else {
                    (3, 4)
                }
            }
            Self::Ratio3x2 => {
                if landscape {
                    (3, 2)
                } else {
                    (2, 3)
                }
            }
            Self::Ratio1x1 => (1, 1),
        };
        let (mut cw, mut ch) = if width * den > height * num {
            // Width is wider than target ratio -> crop left/right
            (height * num / den, height)
        } else {
            // Height is taller than target ratio -> crop top/bottom
            (width, width * den / num)
        };
        // Keep width even for YUYV 4:2:2 compatibility when source width >= 2
        if width >= 2 {
            cw &= !1;
        }
        if cw == 0 {
            cw = width;
        }
        if ch == 0 {
            ch = height;
        }
        let x = ((width - cw) / 2) & !1;
        let y = (height - ch) / 2;
        CropRect {
            x,
            y,
            width: cw,
            height: ch,
        }
    }
}

/// Centered crop rectangle in source pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropRect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl CropRect {
    /// Returns `true` if `(px, py)` lies inside the crop bounds.
    pub const fn contains(self, px: usize, py: usize) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }

    /// Maps a full-frame coordinate `(px, py)` into crop-local coordinates, or `None` if outside.
    pub const fn map_point(self, px: usize, py: usize) -> Option<(usize, usize)> {
        if self.contains(px, py) {
            Some((px - self.x, py - self.y))
        } else {
            None
        }
    }
}

/// Copies the cropped region of an RGB888 image into `out` (`rect.width * rect.height * 3` bytes).
pub fn crop_rgb8_into(src: &[u8], src_w: usize, rect: CropRect, out: &mut [u8]) -> bool {
    let row_bytes = rect.width * 3;
    if out.len() < row_bytes * rect.height {
        return false;
    }
    for row in 0..rect.height {
        let sy = rect.y + row;
        let s_off = (sy * src_w + rect.x) * 3;
        let d_off = row * row_bytes;
        if s_off + row_bytes > src.len() {
            return false;
        }
        out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
    }
    true
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;

    #[test]
    fn aspect_ratios_handle_landscape_portrait_even_alignment_and_touch() {
        // 4:3 sensor (4592×3448)
        let r43 = AspectRatio::Ratio4x3.crop_rect(4592, 3448);
        assert_eq!(r43.width, 4592);
        assert_eq!(r43.height, 3444);
        assert!(r43.x.is_multiple_of(2) && r43.width.is_multiple_of(2));

        let r32 = AspectRatio::Ratio3x2.crop_rect(4592, 3448);
        assert_eq!(r32.width, 4592);
        assert_eq!(r32.height, 3061);
        assert_eq!(r32.y, (3448 - 3061) / 2);

        let r11 = AspectRatio::Ratio1x1.crop_rect(4592, 3448);
        assert_eq!(r11.width, 3448);
        assert_eq!(r11.height, 3448);
        assert!(r11.x.is_multiple_of(2));

        // Portrait orientation (480×720)
        let p32 = AspectRatio::Ratio3x2.crop_rect(480, 720);
        assert_eq!((p32.width, p32.height), (480, 720));
        let p11 = AspectRatio::Ratio1x1.crop_rect(480, 720);
        assert_eq!((p11.width, p11.height), (480, 480));
        assert_eq!(p11.map_point(10, 10), None);
        assert_eq!(p11.map_point(240, 360), Some((240, 240)));

        // RGB8 crop preserves exact pixels
        let src = vec![42u8; 64 * 48 * 3];
        let sq = AspectRatio::Ratio1x1.crop_rect(64, 48);
        let mut out = vec![0u8; sq.width * sq.height * 3];
        assert!(crop_rgb8_into(&src, 64, sq, &mut out));
        assert!(out.iter().all(|&b| b == 42));
    }
}
