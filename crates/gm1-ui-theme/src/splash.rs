//! 16-bit multi-color pixel-art startup splash animation (`180×120` native pixel art scaled `4×`
//! onto the `720×480` DMC-GM1 OSD framebuffer).
//!
//! Palette centers on the user's twilight/sage/amber 5-color core:
//! - Sage green `#739670` (115, 150, 112)
//! - Deep forest `#295a25` (41, 90, 37)
//! - Warm burnt amber `#c96600` (201, 102, 0)
//! - Dusty plum `#764874` (118, 72, 116)
//! - Deep twilight violet `#5b1e85` (91, 30, 133)
//!
//! Complemented with storm-indigo sky tones and electric cyan/white lightning highlights.
//!
//! Renders scanline-by-scanline with a 180-byte indexed row buffer and run-length `fill_solid`
//! spans so ARMv7-A stack usage stays < 512 B and hits the NEON row-fill fast path.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*, primitives::Rectangle};
use gm1_ui_core::{UiPalette, SPLASH_TOTAL_FRAMES};

const GRID_W: usize = 180;
const GRID_H: usize = 120;
const SCALE: i32 = 4;

// 16-color indexed 16-bit pixel-art palette
const PAL_DEEP_NIGHT: u8 = 0; // #120e1e
const PAL_TWILIGHT: u8 = 1; // #1e1836
const PAL_VIOLET: u8 = 2; // #5b1e85 (user core)
const PAL_PLUM: u8 = 3; // #764874 (user core)
const PAL_FOREST: u8 = 4; // #295a25 (user core)
const PAL_SAGE: u8 = 5; // #739670 (user core)
const PAL_AMBER: u8 = 6; // #c96600 (user core)
const PAL_AMBER_HI: u8 = 7; // #ff9e2c (amber bevel highlight)
const PAL_STORM_BLUE: u8 = 8; // #2678b8 (storm complement)
const PAL_BOLT_CYAN: u8 = 9; // #6be5ff (electric lightning)
const PAL_BOLT_WHITE: u8 = 10; // #f4fbff (lightning core / specular)
const PAL_SILVER_HI: u8 = 11; // #d8e0e8 (GM1 brushed aluminum top)
const PAL_SILVER_MID: u8 = 12; // #8e98a6 (GM1 aluminum mid-shadow)
const PAL_BODY_DARK: u8 = 13; // #1a1e26 (GM1 charcoal leatherette)
const PAL_BODY_MID: u8 = 14; // #343c4c (GM1 grip / lens barrel)
const PAL_GLASS_DEEP: u8 = 15; // #13283d (MFT coated lens glass)

/// Default `StormTwilight` 16-color palette (user's 5-color twilight/sage/amber core + storm cyan).
const PALETTE_TWILIGHT: [Rgb888; 16] = [
    Rgb888::new(18, 14, 30),    // 0: #120e1e deep night
    Rgb888::new(30, 24, 54),    // 1: #1e1836 twilight
    Rgb888::new(91, 30, 133),   // 2: #5b1e85 user deep violet
    Rgb888::new(118, 72, 116),  // 3: #764874 user dusty plum
    Rgb888::new(41, 90, 37),    // 4: #295a25 user deep forest
    Rgb888::new(115, 150, 112), // 5: #739670 user sage green
    Rgb888::new(201, 102, 0),   // 6: #c96600 user burnt amber
    Rgb888::new(255, 158, 44),  // 7: #ff9e2c amber highlight
    Rgb888::new(38, 120, 184),  // 8: #2678b8 storm blue complement
    Rgb888::new(107, 229, 255), // 9: #6be5ff electric cyan lightning
    Rgb888::new(244, 251, 255), // 10: #f4fbff lightning core white
    Rgb888::new(216, 224, 232), // 11: #d8e0e8 GM1 silver highlight
    Rgb888::new(142, 152, 166), // 12: #8e98a6 GM1 silver shadow
    Rgb888::new(26, 30, 38),    // 13: #1a1e26 GM1 body leatherette
    Rgb888::new(52, 60, 76),    // 14: #343c4c GM1 grip / knurling
    Rgb888::new(19, 40, 61),    // 15: #13283d coated MFT glass
];

/// Alternate `ClassicHighContrast` 16-color palette matching the original studio charcoal/gold/cyan HUD.
const PALETTE_CLASSIC: [Rgb888; 16] = [
    Rgb888::new(14, 16, 20),    // 0: #0e1014 studio charcoal
    Rgb888::new(20, 24, 30),    // 1: #14181e dark slate
    Rgb888::new(42, 50, 64),    // 2: #2a3240 storm slate
    Rgb888::new(72, 80, 96),    // 3: #485060 border steel
    Rgb888::new(28, 96, 56),    // 4: #1c6038 deep studio green
    Rgb888::new(64, 232, 120),  // 5: #40e878 AF-lock emerald
    Rgb888::new(224, 156, 16),  // 6: #e09c10 classic amber
    Rgb888::new(255, 196, 36),  // 7: #ffc424 classic gold highlight
    Rgb888::new(40, 128, 196),  // 8: #2880c4 storm blue
    Rgb888::new(64, 224, 240),  // 9: #40e0f0 classic HUD cyan
    Rgb888::new(245, 248, 252), // 10: #f5f8fc crisp white
    Rgb888::new(216, 224, 232), // 11: #d8e0e8 GM1 silver highlight
    Rgb888::new(150, 162, 180), // 12: #96a2b4 GM1 silver shadow
    Rgb888::new(20, 24, 30),    // 13: #14181e GM1 body leatherette
    Rgb888::new(56, 64, 78),    // 14: #38404e GM1 grip / knurling
    Rgb888::new(18, 36, 54),    // 15: #122436 coated MFT glass
];

#[inline(always)]
const fn palette_for(palette: UiPalette) -> &'static [Rgb888; 16] {
    match palette {
        UiPalette::StormTwilight => &PALETTE_TWILIGHT,
        UiPalette::ClassicHighContrast => &PALETTE_CLASSIC,
    }
}

/// Classic 2×2 ordered Bayer matrix thresholds (0..4) for 16-bit gradient dithering.
#[inline(always)]
const fn bayer2(x: usize, y: usize) -> usize {
    match ((y & 1) << 1) | (x & 1) {
        0 => 0,
        1 => 2,
        2 => 3,
        _ => 1,
    }
}

/// 5×7 bold 16-bit pixel glyphs for `"GM-STORM1"` and `"DMC-GM1"`.
const fn glyph_5x7(ch: u8) -> [u8; 7] {
    match ch {
        b'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        b'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        b'-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        b'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        b'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        b'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        b'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        b'1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        b'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        b'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        b' ' => [0; 7],
        _ => [0; 7],
    }
}

/// Evaluates whether pixel `(x, y)` lies on a jagged lightning segment `(x0, y0) -> (x1, y1)`
/// and returns distance² proxy (`0` = core, `1` = cyan edge, `2` = blue halo, `>=3` = miss).
#[inline(always)]
fn bolt_dist(x: i32, y: i32, x0: i32, y0: i32, x1: i32, y1: i32) -> i32 {
    if y < y0.min(y1) || y > y0.max(y1) {
        return 99;
    }
    let dy = y1 - y0;
    let bx = if dy == 0 {
        (x0 + x1) / 2
    } else {
        x0 + ((x1 - x0) * (y - y0)) / dy
    };
    (x - bx).abs()
}

/// Main + forked lightning bolt geometry striking from storm clouds `(102, 0)` to the GM1 top/lens `(90, 46)`.
/// Paced for 45 frames (`1.50 s` @ 30 fps): lead-in (12..=13), primary strike (14..=19),
/// brief dark flicker (20), secondary after-flash (21..=25).
fn lightning_intensity(x: i32, y: i32, frame: u8) -> u8 {
    if !(12..=25).contains(&frame) || frame == 20 {
        return 0;
    }
    // Progressive downward strike on frames 12..=13, full bolt on frames 14..=25
    let max_y = match frame {
        12 => 18,
        13 => 34,
        _ => 46,
    };
    if y > max_y {
        return 0;
    }
    // Slight horizontal jitter between frames for electric energy
    let jx: i32 = match frame % 4 {
        1 => -1,
        3 => 1,
        _ => 0,
    };

    // Main jagged bolt: 5 segments from cloud deck to GM1 lens crown
    let d_main = bolt_dist(x, y, 102 + jx, 0, 93 + jx, 12)
        .min(bolt_dist(x, y, 93 + jx, 12, 101 + jx, 22))
        .min(bolt_dist(x, y, 101 + jx, 22, 87 + jx, 33))
        .min(bolt_dist(x, y, 87 + jx, 33, 94 + jx, 40))
        .min(bolt_dist(x, y, 94 + jx, 40, 90, 46));

    // Secondary forks on peak frames (14..=19 and 21..=23)
    let d_fork = if (14..=19).contains(&frame) || (21..=23).contains(&frame) {
        let f1 = bolt_dist(x, y, 93 + jx, 12, 76 + jx, 23).min(bolt_dist(
            x,
            y,
            76 + jx,
            23,
            68 + jx,
            31,
        ));
        let f2 = bolt_dist(x, y, 101 + jx, 22, 116 + jx, 30).min(bolt_dist(
            x,
            y,
            116 + jx,
            30,
            123 + jx,
            38,
        ));
        f1.min(f2)
    } else {
        99
    };

    let fading = frame >= 23;
    if d_main == 0 {
        if fading {
            2
        } else {
            3
        }
    } else if d_main == 1 || d_fork == 0 {
        if fading {
            1
        } else {
            2
        }
    } else if d_main == 2 || d_fork == 1 {
        if fading {
            0
        } else {
            1
        }
    } else {
        0
    }
}

/// Returns `true` if `(x, y)` is inside the billowing union of storm cloud puffs.
#[inline(always)]
fn in_cloud_union(x: i32, y: i32, drift: i32) -> bool {
    if y < 0 {
        return true;
    }
    if y > 31 {
        return false;
    }
    const PUFFS: [(i32, i32, i32); 10] = [
        (4, 10, 19),
        (26, 12, 17),
        (48, 8, 21),
        (72, 13, 16),
        (94, 7, 22),
        (118, 12, 18),
        (142, 8, 20),
        (164, 12, 17),
        (182, 9, 19),
        (84, 16, 12),
    ];
    for &(cx, cy, r) in &PUFFS {
        let dx = x - (cx + drift - 3);
        let dy = y - cy;
        if dx * dx + dy * dy <= r * r {
            return true;
        }
    }
    false
}

/// Evaluates storm cloud silhouette along the top sky (`y = 0..32`), returning cloud layer:
/// `0` = clear sky, `1` = deep cloud top, `2` = mid violet cloud body, `3` = crisp billowing under-rim.
fn cloud_layer(x: i32, y: i32, frame: u8) -> u8 {
    if y > 31 {
        return 0;
    }
    let drift = (frame as i32) / 5;
    if !in_cloud_union(x, y, drift) {
        return 0;
    }
    // Only highlight the true outer bottom silhouette (zero overlapping circle seams!)
    if !in_cloud_union(x, y + 2, drift) {
        3
    } else if !in_cloud_union(x, y + 6, drift) {
        2
    } else {
        1
    }
}

/// Evaluates the centered 16-bit Panasonic Lumix DMC-GM1 front silhouette at native `(x, y)`.
/// Returns `Some(palette_idx)` if `(x, y)` belongs to the camera body or pancake lens.
fn gm1_camera_pixel(x: i32, y: i32, frame: u8) -> Option<u8> {
    // Camera silhouette bounds: x in 56..=124 (69 px wide), y in 36..=76 (41 px tall)
    // Smooth 1-px-per-frame slide-up during frames 0..=6
    let y_off: i32 = 6i32.saturating_sub(frame as i32).max(0);
    let cy = y - y_off;
    let strike_peak = (14..=19).contains(&frame) || (21..=23).contains(&frame);
    let post_strike = frame >= 24;

    // 1. Top-plate controls protruding above y=39:
    // Left pop-up flash bump (x=66..=80, y=37..=38)
    if (66..=80).contains(&x) && (37..=38).contains(&cy) {
        return Some(if cy == 37 {
            if strike_peak {
                PAL_BOLT_CYAN
            } else {
                PAL_SILVER_HI
            }
        } else {
            PAL_SILVER_MID
        });
    }
    // Right mode dial (x=103..=111, y=35..=38) with knurling
    if (103..=111).contains(&x) && (35..=38).contains(&cy) {
        if cy == 35 {
            return Some(if strike_peak {
                PAL_AMBER_HI
            } else {
                PAL_SILVER_HI
            });
        }
        return Some(if (x & 1) == 0 {
            PAL_SILVER_MID
        } else {
            PAL_BODY_MID
        });
    }
    // Right shutter button with warm burnt-amber collar (x=114..=120, y=36..=38)
    if (114..=120).contains(&x) && (36..=38).contains(&cy) {
        if cy == 36 && (115..=119).contains(&x) {
            return Some(PAL_SILVER_HI);
        }
        if cy == 37 {
            return Some(if strike_peak { PAL_AMBER_HI } else { PAL_AMBER });
        }
        return Some(PAL_SILVER_MID);
    }

    // 2. Centered Micro Four Thirds 12-32mm pancake lens (center = (90, 58), outer radius = 17)
    let lx = x - 90;
    let ly = cy - 58;
    let r2 = lx * lx + ly * ly;
    if r2 <= 17 * 17 {
        // Outer silver metallic bezel (r in 15.5..17)
        if r2 >= 238 {
            // Top rim catches electric cyan / amber rim light during strike
            if ly < -6 {
                return Some(if strike_peak {
                    PAL_BOLT_WHITE
                } else if post_strike {
                    PAL_AMBER_HI
                } else {
                    PAL_SILVER_HI
                });
            }
            return Some(if lx + ly < 0 {
                PAL_SILVER_HI
            } else {
                PAL_SILVER_MID
            });
        }
        // Dark knurled zoom/focus ring (r in 12..15.5)
        if r2 >= 144 {
            let knurl = ((lx + ly) & 1) == 0;
            return Some(if knurl { PAL_BODY_DARK } else { PAL_BODY_MID });
        }
        // Inner chamfer ring (r in 10.5..12) — sage/amber accent ring!
        if r2 >= 110 {
            return Some(if strike_peak {
                PAL_BOLT_CYAN
            } else if ly < 0 {
                PAL_SAGE
            } else {
                PAL_FOREST
            });
        }
        // Coated MFT glass element (r < 10.5)
        // Diagonal specular highlight in upper-left glass
        if (-6..=-2).contains(&lx) && (-6..=-2).contains(&ly) && (lx - ly).abs() <= 2 {
            return Some(if strike_peak {
                PAL_BOLT_WHITE
            } else {
                PAL_BOLT_CYAN
            });
        }
        // Secondary multi-coat plum/sage glint in lower-right glass
        if (3..=6).contains(&lx) && (3..=6).contains(&ly) && (lx - ly).abs() <= 1 {
            return Some(if post_strike { PAL_AMBER } else { PAL_PLUM });
        }
        // Center aperture core: ignites during lightning strike, then settles into amber/sage eye
        if r2 <= 25 {
            if strike_peak {
                return Some(if r2 <= 9 {
                    PAL_BOLT_WHITE
                } else {
                    PAL_BOLT_CYAN
                });
            }
            if (24..=29).contains(&frame) {
                return Some(if r2 <= 9 {
                    PAL_AMBER_HI
                } else {
                    PAL_STORM_BLUE
                });
            }
            if r2 <= 9 {
                return Some(PAL_DEEP_NIGHT);
            }
            return Some(if (lx + ly) & 1 == 0 {
                PAL_STORM_BLUE
            } else {
                PAL_GLASS_DEEP
            });
        }
        // Outer glass tint
        return Some(if strike_peak {
            PAL_STORM_BLUE
        } else if ly < -3 {
            PAL_VIOLET
        } else {
            PAL_GLASS_DEEP
        });
    }

    // 3. Main rectangular compact GM1 body (x in 56..=124, y in 39..=75) with rounded corners
    if !(56..=124).contains(&x) || !(39..=75).contains(&cy) {
        return None;
    }
    // 2-pixel chamfered corners
    let in_tl = x < 58 && cy < 41 && (58 - x) + (41 - cy) > 2;
    let in_tr = x > 122 && cy < 41 && (x - 122) + (41 - cy) > 2;
    let in_bl = x < 58 && cy > 73 && (58 - x) + (cy - 73) > 2;
    let in_br = x > 122 && cy > 73 && (x - 122) + (cy - 73) > 2;
    if in_tl || in_tr || in_bl || in_br {
        return None;
    }

    // Outer 1-pixel crisp border
    if x == 56 || x == 124 || cy == 39 || cy == 75 {
        if cy == 39 {
            return Some(if strike_peak {
                PAL_BOLT_CYAN
            } else if post_strike {
                PAL_AMBER_HI
            } else {
                PAL_SILVER_HI
            });
        }
        return Some(PAL_DEEP_NIGHT);
    }

    // Iconic brushed-silver top deck (y in 40..=48)
    if cy <= 48 {
        // AF assist / amber power LED at (115..=117, 43..=45)
        if (115..=117).contains(&x) && (43..=45).contains(&cy) {
            return Some(if frame >= 14 { PAL_AMBER_HI } else { PAL_AMBER });
        }
        // Subtle Lumix "L" badge glint on top-left (62..=67, 43..=45)
        if (62..=67).contains(&x) && cy == 44 {
            return Some(if strike_peak {
                PAL_BOLT_WHITE
            } else {
                PAL_BODY_MID
            });
        }
        if cy == 40 {
            return Some(PAL_SILVER_HI);
        }
        if cy == 48 {
            return Some(PAL_BODY_DARK); // crisp seam between silver deck and leatherette
        }
        // Sleek horizontal brushed-aluminum top deck
        return Some(if cy <= 43 || (cy == 44 && (x & 1) == 0) {
            PAL_SILVER_HI
        } else {
            PAL_SILVER_MID
        });
    }

    // Retro sage-forest accent stripe along lower body trim (y = 72..=73)
    if cy == 72 {
        return Some(PAL_SAGE);
    }
    if cy == 73 {
        return Some(PAL_FOREST);
    }

    // Subtle right-hand thumb/finger grip edge (x = 114..=123)
    if x >= 114 {
        let grip = ((x + cy) & 1) == 0;
        return Some(if x == 114 {
            PAL_BODY_MID
        } else if grip {
            PAL_BODY_DARK
        } else {
            PAL_DEEP_NIGHT
        });
    }

    // Textured charcoal leatherette body
    let dither = bayer2(x as usize, cy as usize);
    Some(if dither == 0 && (x < 64 || cy == 49) {
        PAL_BODY_MID
    } else {
        PAL_BODY_DARK
    })
}

/// Evaluates the pixel-art `"GM-STORM1"` title (`y = 84..=97`) and `"DMC-GM1"` subtitle (`y = 104..=110`).
fn title_pixel(x: usize, y: usize, frame: u8) -> Option<u8> {
    // Title wipes in smoothly starting at frame 15 (syncs with primary lightning strike!)
    if frame < 15 {
        return None;
    }

    // 1. Main title "GM-STORM1" rendered at 2× pixel-art scale (each glyph 10×14, stride 12, total 106 px)
    // Centered at x = 37..143, y = 83..97
    const TITLE: &[u8] = b"GM-STORM1";
    let tx0: usize = 37;
    let ty0: usize = 83;
    if y >= ty0 && y < ty0 + 15 && x >= tx0 && x < tx0 + TITLE.len() * 12 + 1 {
        // Smooth left-to-right wipe across frames 15..=24, fully locked from frame 25 onward
        let reveal_x = if frame <= 24 {
            tx0 + ((frame as usize - 14) * 12)
        } else {
            GRID_W
        };
        if x < reveal_x {
            let check_glyph = |px: usize, py: usize| -> bool {
                if px < tx0 || py < ty0 || py >= ty0 + 14 {
                    return false;
                }
                let rx = px - tx0;
                let char_idx = rx / 12;
                let local_x = rx % 12;
                if char_idx >= TITLE.len() || local_x >= 10 {
                    return false;
                }
                let gx = local_x / 2;
                let gy = (py - ty0) / 2;
                let bits = glyph_5x7(TITLE[char_idx]);
                ((bits[gy] >> (4 - gx)) & 1) != 0
            };

            if check_glyph(x, y) {
                let gy = (y - ty0) / 2;
                // Electric cyan shimmer sweeping smoothly across the amber letters on frames 25..=35
                let sweep = tx0 + ((frame as usize).saturating_sub(25)) * 11;
                if (25..=35).contains(&frame) && x >= sweep && x < sweep + 8 {
                    return Some(PAL_BOLT_WHITE);
                }
                if (25..=35).contains(&frame) && x + 4 >= sweep && x < sweep + 12 {
                    return Some(PAL_BOLT_CYAN);
                }
                // Classic 16-bit bevel: bright amber top highlight over burnt amber body
                return Some(if gy <= 1 { PAL_AMBER_HI } else { PAL_AMBER });
            }
            // 1-pixel dark drop shadow for crisp readability over twilight sky
            if x > 0 && y > 0 && check_glyph(x - 1, y - 1) {
                return Some(PAL_DEEP_NIGHT);
            }
        }
    }

    // 2. Sage-green retro accent rule at y = 100 (expands smoothly from center on frames 18..=29)
    if y == 100 && frame >= 18 {
        let half = ((frame as usize - 17) * 5).min(56);
        let cx = GRID_W / 2;
        if x >= cx - half && x <= cx + half {
            return Some(if x == cx - half || x == cx + half {
                PAL_AMBER_HI
            } else if ((x + y) & 3) == 0 {
                PAL_FOREST
            } else {
                PAL_SAGE
            });
        }
    }

    // 3. Clean 1× pixel subtitle "DMC-GM1" at y = 104..=110 (centered at x = 69..110)
    if frame >= 27 && (104..=110).contains(&y) {
        const SUB: &[u8] = b"DMC-GM1";
        let sx0: usize = 69;
        if x >= sx0 && x < sx0 + SUB.len() * 6 {
            let rx = x - sx0;
            let char_idx = rx / 6;
            let local_x = rx % 6;
            if char_idx < SUB.len() && local_x < 5 {
                let bits = glyph_5x7(SUB[char_idx]);
                if ((bits[y - 104] >> (4 - local_x)) & 1) != 0 {
                    return Some(PAL_SAGE);
                }
            }
        }
    }

    None
}

/// Evaluates background twilight sky, storm clouds, rain streaks, and horizon glow.
fn sky_pixel(x: usize, y: usize, frame: u8) -> u8 {
    let xi = x as i32;
    let yi = y as i32;
    let strike_peak = (14..=19).contains(&frame) || (21..=23).contains(&frame);

    // 1. Storm clouds along top edge
    let cloud = cloud_layer(xi, yi, frame);
    if cloud > 0 {
        return match cloud {
            3 => {
                if strike_peak {
                    PAL_BOLT_CYAN
                } else {
                    PAL_PLUM
                }
            }
            2 => {
                if strike_peak {
                    PAL_PLUM
                } else {
                    PAL_VIOLET
                }
            }
            _ => {
                if strike_peak && bayer2(x, y) == 0 {
                    PAL_VIOLET
                } else {
                    PAL_TWILIGHT
                }
            }
        };
    }

    // 2. Crisp slanted 3-pixel storm rain streaks in the sky above the horizon
    if y < 74 {
        let phase = (frame as i32) * 3;
        let lane = (xi + yi / 2 + phase).rem_euclid(26);
        let seg = (yi + (xi / 26) * 11 - phase * 2).rem_euclid(18);
        if lane == 0 && seg < 3 {
            return if strike_peak {
                PAL_BOLT_CYAN
            } else {
                PAL_STORM_BLUE
            };
        }
    }

    // 3. Radial twilight-violet + storm glow behind the GM1 silhouette (strictly above horizon!)
    let dx = xi - 90;
    let dy = yi - 56;
    let d2 = dx * dx + dy * dy;
    let b = bayer2(x, y);

    if y < 76 && strike_peak && d2 < 46 * 46 {
        return if d2 < 28 * 28 {
            PAL_STORM_BLUE
        } else if b < 2 {
            PAL_PLUM
        } else {
            PAL_VIOLET
        };
    }

    // Vertical 16-bit dithered twilight gradient: deep night -> twilight -> violet -> plum -> forest floor
    if y < 26 {
        if y + b * 2 < 22 {
            PAL_DEEP_NIGHT
        } else {
            PAL_TWILIGHT
        }
    } else if y < 52 {
        if y + b * 3 < 42 {
            PAL_TWILIGHT
        } else {
            PAL_VIOLET
        }
    } else if y < 74 {
        if d2 < 42 * 42 && (y + b * 2 >= 58) {
            PAL_PLUM
        } else if y + b * 2 < 68 {
            PAL_VIOLET
        } else {
            PAL_PLUM
        }
    } else if y < 80 {
        // Subtle forest/sage twilight horizon band beneath the camera
        if y == 76 {
            if b < 2 {
                PAL_SAGE
            } else {
                PAL_FOREST
            }
        } else if y <= 78 {
            PAL_FOREST
        } else {
            PAL_TWILIGHT
        }
    } else if y + b * 2 < 96 {
        PAL_TWILIGHT
    } else {
        PAL_DEEP_NIGHT
    }
}

/// Renders one frame (`0..SPLASH_TOTAL_FRAMES`) of the 16-bit pixel-art startup splash
/// using the active `UiPalette` directly into a `720×480` `DrawTarget<Color = Rgb888>`.
pub fn render_startup_splash<D: DrawTarget<Color = Rgb888>>(
    frame: u8,
    palette: UiPalette,
    target: &mut D,
) -> Result<(), D::Error> {
    let pal = palette_for(palette);
    let f = frame.min(SPLASH_TOTAL_FRAMES.saturating_sub(1));
    let mut row = [0u8; GRID_W];

    for y in 0..GRID_H {
        let yi = y as i32;
        for (x, slot) in row.iter_mut().enumerate() {
            let xi = x as i32;
            // Layer order: Sky/Clouds -> GM1 Silhouette -> Lightning Strike -> Pixel Title
            let mut idx = sky_pixel(x, y, f);

            if let Some(cam) = gm1_camera_pixel(xi, yi, f) {
                idx = cam;
            }

            let bolt = lightning_intensity(xi, yi, f);
            if bolt == 3 {
                idx = PAL_BOLT_WHITE;
            } else if bolt == 2 {
                idx = PAL_BOLT_CYAN;
            } else if bolt == 1 && idx != PAL_BOLT_WHITE && idx != PAL_BOLT_CYAN {
                idx = PAL_STORM_BLUE;
            }

            // Electric ember sparks scattering off lens rim on frames 15..=24
            if (15..=24).contains(&f) {
                let s = ((f as i32) - 15) / 2;
                let sparks = [
                    (74 - s * 3, 44 - s * 2),
                    (106 + s * 3, 45 - s * 2),
                    (70 - s * 2, 54 + s),
                    (110 + s * 2, 52 + s),
                ];
                for &(sx, sy) in &sparks {
                    if xi == sx && yi == sy {
                        idx = if (f & 1) == 0 {
                            PAL_BOLT_WHITE
                        } else {
                            PAL_AMBER_HI
                        };
                    }
                }
            }

            if let Some(txt) = title_pixel(x, y, f) {
                idx = txt;
            }

            *slot = idx;
        }

        // Emit run-length encoded horizontal spans (4×4 screen pixels each)
        let mut x = 0usize;
        while x < GRID_W {
            let color_idx = row[x];
            let mut end = x + 1;
            while end < GRID_W && row[end] == color_idx {
                end += 1;
            }
            let rect = Rectangle::new(
                Point::new((x as i32) * SCALE, (y as i32) * SCALE),
                Size::new(((end - x) as u32) * (SCALE as u32), SCALE as u32),
            );
            target.fill_solid(&rect, pal[color_idx as usize])?;
            x = end;
        }
    }

    Ok(())
}
