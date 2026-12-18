//! Package 17: Geometric distortion family (`#![no_std]`, zero heap, zero static BSS).
//!
//! 8 bounded spatial warps exercising extreme coordinates and image boundaries:
//! Orbital Fold, Möbius, Droste, Hyperbolic, Voronoi Shatter, Tesseract,
//! Gravity Well, Infinite Tunnel.

use libm::{atan2f, cosf, fabsf, logf, sinf, sqrtf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GeometryMode {
    OrbitalFold = 0,
    Mobius = 1,
    Droste = 2,
    Hyperbolic = 3,
    VoronoiShatter = 4,
    Tesseract = 5,
    GravityWell = 6,
    InfiniteTunnel = 7,
}

impl GeometryMode {
    pub const ALL: [Self; 8] = [
        Self::OrbitalFold,
        Self::Mobius,
        Self::Droste,
        Self::Hyperbolic,
        Self::VoronoiShatter,
        Self::Tesseract,
        Self::GravityWell,
        Self::InfiniteTunnel,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::OrbitalFold => "ORBITAL FOLD",
            Self::Mobius => "MOBIUS",
            Self::Droste => "DROSTE",
            Self::Hyperbolic => "HYPERBOLIC",
            Self::VoronoiShatter => "VORONOI SHATTER",
            Self::Tesseract => "TESSERACT",
            Self::GravityWell => "GRAVITY WELL",
            Self::InfiniteTunnel => "INFINITE TUNNEL",
        }
    }
}

const GW: usize = 180;
const GH: usize = 120;
const GN: usize = GW * GH;

#[repr(C)]
struct GeoGrid {
    grid: [[u8; 3]; GN],
}
// 21,600 * 3 = 64,800 bytes <= 302,400 bytes scratch capacity.
const _: () = assert!(core::mem::size_of::<GeoGrid>() <= 90 * 60 * 14 * 4);

#[inline(always)]
fn wrap_unit(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.5;
    }
    let m = v - libm::floorf(v);
    m.clamp(0.0, 0.999_99)
}

#[inline(always)]
fn reflect_unit(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.5;
    }
    let t = wrap_unit(v * 0.5) * 2.0;
    if t <= 1.0 {
        t
    } else {
        (2.0 - t).clamp(0.0, 0.999_99)
    }
}

#[inline(always)]
fn h32(x: u32) -> u32 {
    let mut v = x.wrapping_mul(0x9E37_79B1);
    v ^= v >> 15;
    v = v.wrapping_mul(0x85EB_CA77);
    v ^ (v >> 13)
}

/// Applies a Package 17 geometric distortion mode in-place on RGB888 (`amount` in `0..=100`).
pub fn apply_geometry_rgb8(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    mode: GeometryMode,
    amount: u8,
    seed: u32,
) {
    let amt = amount.min(100);
    if amt == 0 || width == 0 || height == 0 || rgb.len() < width * height * 3 {
        return;
    }
    let Some(mut lease) = crate::scratch::Lease::acquire_lower() else {
        return;
    };
    // SAFETY: GeoGrid is padding-free byte array fitting inside scratch::HALF_BYTES.
    let sc = unsafe { lease.view_lower::<GeoGrid>() };

    // Capture a 180×120 reference grid + locate brightest attractor for GravityWell
    let mut hot_u = 0.5f32;
    let mut hot_v = 0.5f32;
    let mut max_l = -1i32;
    for gy in 0..GH {
        let sy = gy * height / GH;
        for gx in 0..GW {
            let sx = gx * width / GW;
            let si = (sy * width + sx) * 3;
            let p = [rgb[si], rgb[si + 1], rgb[si + 2]];
            sc.grid[gy * GW + gx] = p;
            let l = i32::from(p[0]) + i32::from(p[1]) + i32::from(p[2]);
            if l > max_l {
                max_l = l;
                hot_u = (gx as f32 + 0.5) / GW as f32;
                hot_v = (gy as f32 + 0.5) / GH as f32;
            }
        }
    }

    let k = amt as f32 / 100.0;
    let ax = 0.35 + ((h32(seed) & 255) as f32 / 255.0) * 0.30;
    let ay = 0.35 + (((h32(seed ^ 7) >> 8) & 255) as f32 / 255.0) * 0.30;
    let wm = (width.saturating_sub(1)).max(1) as f32;
    let hm = (height.saturating_sub(1)).max(1) as f32;

    for y in 0..height {
        let v = y as f32 / hm;
        for x in 0..width {
            let u = x as f32 / wm;
            let (mut su, mut sv) = match mode {
                GeometryMode::OrbitalFold => {
                    let mut px = u - ax;
                    let mut py = v - ay;
                    let folds = 1 + (amt / 30) as usize;
                    for _ in 0..folds {
                        let r = sqrtf(px * px + py * py).max(0.05);
                        let ang = atan2f(py, px) + k * 0.85;
                        px = fabsf(cosf(ang) * r) - 0.18 * k;
                        py = fabsf(sinf(ang) * r) - 0.18 * k;
                    }
                    (reflect_unit(px + ax), reflect_unit(py + ay))
                }
                GeometryMode::Mobius => {
                    // Complex Möbius transform (az + b)/(cz + d) on centered coords
                    let zx = (u - 0.5) * 2.0;
                    let zy = (v - 0.5) * 2.0;
                    let c = k * 0.75;
                    let dx = c * zx + 1.0;
                    let dy = c * zy;
                    let denom = (dx * dx + dy * dy).max(0.08);
                    let nx = zx + 0.35 * k;
                    let ny = zy - 0.25 * k;
                    let rx = (nx * dx + ny * dy) / denom;
                    let ry = (ny * dx - nx * dy) / denom;
                    (reflect_unit(rx * 0.5 + 0.5), reflect_unit(ry * 0.5 + 0.5))
                }
                GeometryMode::Droste => {
                    let dx = u - 0.5;
                    let dy = v - 0.5;
                    let r = sqrtf(dx * dx + dy * dy).max(1e-3);
                    let ang = atan2f(dy, dx);
                    let log_r = logf(r);
                    let scale = 1.0 + k * 2.2;
                    let rr = libm::expf(wrap_unit(log_r * scale) / scale - 0.35 * k);
                    (
                        reflect_unit(0.5 + cosf(ang + k * 0.5) * rr),
                        reflect_unit(0.5 + sinf(ang + k * 0.5) * rr),
                    )
                }
                GeometryMode::Hyperbolic => {
                    let dx = (u - 0.5) * 2.0;
                    let dy = (v - 0.5) * 2.0;
                    let r2 = (dx * dx + dy * dy).min(0.98);
                    let warp = 1.0 / (1.0 - r2 * (0.65 * k)).max(0.15);
                    (
                        reflect_unit(0.5 + dx * warp * 0.5),
                        reflect_unit(0.5 + dy * warp * 0.5),
                    )
                }
                GeometryMode::VoronoiShatter => {
                    let cells = 5.0 + k * 9.0;
                    let cx = libm::floorf(u * cells) as i32;
                    let cy = libm::floorf(v * cells) as i32;
                    let mut best_d = 1e9f32;
                    let mut best_id = 0u32;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let nx = cx + dx;
                            let ny = cy + dy;
                            let id = h32(seed
                                ^ (nx as u32).wrapping_mul(374_761_393)
                                ^ (ny as u32).wrapping_mul(668_265_263));
                            let px = (nx as f32 + ((id & 255) as f32 / 255.0)) / cells;
                            let py = (ny as f32 + (((id >> 8) & 255) as f32 / 255.0)) / cells;
                            let d = (u - px) * (u - px) + (v - py) * (v - py);
                            if d < best_d {
                                best_d = d;
                                best_id = id;
                            }
                        }
                    }
                    let ox = (((best_id >> 16) & 255) as f32 / 127.5 - 1.0) * 0.14 * k;
                    let oy = (((best_id >> 24) & 255) as f32 / 127.5 - 1.0) * 0.14 * k;
                    (reflect_unit(u + ox), reflect_unit(v + oy))
                }
                GeometryMode::Tesseract => {
                    let dx = u - 0.5;
                    let dy = v - 0.5;
                    let rot = k * 1.1;
                    let (s, c) = (sinf(rot), cosf(rot));
                    let rx = dx * c - dy * s;
                    let ry = dx * s + dy * c;
                    let z = 1.0 + 0.65 * k * (fabsf(rx) + fabsf(ry));
                    (
                        reflect_unit(rx / z * (1.0 + k) + 0.5),
                        reflect_unit(ry / z * (1.0 + k) + 0.5),
                    )
                }
                GeometryMode::GravityWell => {
                    let dx = u - hot_u;
                    let dy = v - hot_v;
                    let r = sqrtf(dx * dx + dy * dy).max(0.03);
                    let pull = (0.18 * k) / (r + 0.12);
                    (reflect_unit(u - dx * pull), reflect_unit(v - dy * pull))
                }
                GeometryMode::InfiniteTunnel => {
                    let dx = u - 0.5;
                    let dy = v - 0.5;
                    let r = sqrtf(dx * dx + dy * dy).max(0.02);
                    let ang = atan2f(dy, dx) / core::f32::consts::TAU + 0.5;
                    let depth = 0.25 / r + k * 0.8;
                    (wrap_unit(ang * (1.0 + k * 2.0)), wrap_unit(depth))
                }
            };
            // Blend original coordinate with warped coordinate by strength
            su = (u * (1.0 - k) + su * k).clamp(0.0, 0.999_99);
            sv = (v * (1.0 - k) + sv * k).clamp(0.0, 0.999_99);
            let gx = ((su * (GW - 1) as f32) as usize).min(GW - 1);
            let gy = ((sv * (GH - 1) as f32) as usize).min(GH - 1);
            let dst = (y * width + x) * 3;
            rgb[dst..dst + 3].copy_from_slice(&sc.grid[gy * GW + gx]);
        }
    }
}
