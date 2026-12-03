//! A small resolution-independent 2D painter for effects that draw shapes.
//!
//! Shapes are described in "world" units and filled by evaluating a signed
//! distance per pixel, so edges are antialiased and the same drawing code
//! works at any framebuffer size.

pub type Rgb = [f32; 3];
pub type V2 = [f32; 2];

pub struct Canvas<'a> {
    pub pixels: &'a mut [(u8, u8, u8)],
    pub width: usize,
    pub height: usize,
    /// Pixels per world unit.
    pub scale: f32,
}

impl Canvas<'_> {
    /// World-space size of one pixel: the antialiasing width.
    pub fn pixel(&self) -> f32 {
        1.0 / self.scale
    }

    /// Call `shade` for every pixel centre inside a world-space box and
    /// blend what it returns (colour 0..1, opacity 0..1) over the picture.
    pub fn paint(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        shade: impl Fn(f32, f32) -> Option<(Rgb, f32)>,
    ) {
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return;
        }
        let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
        let (px0, px1) = (clamp((x0 * self.scale).floor(), self.width), clamp((x1 * self.scale).ceil(), self.width));
        let (py0, py1) = (clamp((y0 * self.scale).floor(), self.height), clamp((y1 * self.scale).ceil(), self.height));
        for py in py0..py1 {
            let wy = (py as f32 + 0.5) / self.scale;
            let row = &mut self.pixels[py * self.width..(py + 1) * self.width];
            for (px, out) in row.iter_mut().enumerate().take(px1).skip(px0) {
                let wx = (px as f32 + 0.5) / self.scale;
                let Some((c, a)) = shade(wx, wy) else { continue };
                if a <= 0.004 {
                    continue;
                }
                let a = a.min(1.0);
                let mix = |old: u8, new: f32| {
                    (old as f32 + (new.clamp(0.0, 1.0) * 255.0 - old as f32) * a) as u8
                };
                *out = (mix(out.0, c[0]), mix(out.1, c[1]), mix(out.2, c[2]));
            }
        }
    }
}

/// Opacity of a shape at signed distance `sd` when a pixel is `px` wide.
pub fn cover(sd: f32, px: f32) -> f32 {
    (0.5 - sd / px).clamp(0.0, 1.0)
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

pub fn scale(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

pub fn hsv(h: f32, s: f32, v: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let f = |n: f32| {
        let k = (n + h).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Union of two distances with a rounded join of width `k`.
pub fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

pub fn sd_circle(p: V2, c: V2, r: f32) -> f32 {
    ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt() - r
}

/// Approximate distance to an axis-aligned ellipse; exact on the outline.
pub fn sd_ellipse(p: V2, c: V2, rx: f32, ry: f32) -> f32 {
    let (dx, dy) = ((p[0] - c[0]) / rx, (p[1] - c[1]) / ry);
    ((dx * dx + dy * dy).sqrt() - 1.0) * rx.min(ry)
}

pub fn sd_box(p: V2, c: V2, hx: f32, hy: f32) -> f32 {
    let (dx, dy) = ((p[0] - c[0]).abs() - hx, (p[1] - c[1]).abs() - hy);
    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0)
}

/// Distance to a capsule whose radius runs from `r0` at `a` to `r1` at `b`,
/// and how far along it (0..1) the nearest point lies.
pub fn sd_capsule(p: V2, a: V2, b: V2, r0: f32, r1: f32) -> (f32, f32) {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let h = ((apx * abx + apy * aby) / (abx * abx + aby * aby).max(1e-9)).clamp(0.0, 1.0);
    let (dx, dy) = (apx - abx * h, apy - aby * h);
    ((dx * dx + dy * dy).sqrt() - (r0 + (r1 - r0) * h), h)
}

/// Distance to a triangle (inside negative). Corners are not rounded
/// outside, which is fine at the sizes this is used for.
pub fn sd_triangle(p: V2, a: V2, b: V2, c: V2) -> f32 {
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let sign = if area < 0.0 { -1.0 } else { 1.0 };
    // Positive outside each edge, whichever way the corners wind.
    let edge = |u: V2, v: V2| {
        let (ex, ey) = (v[0] - u[0], v[1] - u[1]);
        let len = (ex * ex + ey * ey).sqrt().max(1e-9);
        sign * ((p[0] - u[0]) * ey - (p[1] - u[1]) * ex) / len
    };
    edge(a, b).max(edge(b, c)).max(edge(c, a))
}

/// Distance to a chain of points with a radius at each: a bendy tube.
/// Also returns how far along the chain (0..1) the nearest point lies.
pub fn sd_chain(p: V2, points: &[(V2, f32)]) -> (f32, f32) {
    let mut best = (f32::MAX, 0.0);
    let last = (points.len().max(2) - 1) as f32;
    for (i, pair) in points.windows(2).enumerate() {
        let (sd, h) = sd_capsule(p, pair[0].0, pair[1].0, pair[0].1, pair[1].1);
        if sd < best.0 {
            best = (sd, (i as f32 + h) / last);
        }
    }
    best
}

pub fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85eb_ca6b) ^ (y as u32).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    ((h ^ (h >> 15)) & 0xffff) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangle_distance_sign() {
        let (a, b, c) = ([0.0, 0.0], [4.0, 0.0], [0.0, 4.0]);
        for tri in [(a, b, c), (a, c, b)] {
            assert!(sd_triangle([1.0, 1.0], tri.0, tri.1, tri.2) < 0.0, "inside");
            assert!(sd_triangle([5.0, 5.0], tri.0, tri.1, tri.2) > 0.0, "outside");
            assert!(sd_triangle([-1.0, 1.0], tri.0, tri.1, tri.2) > 0.0, "outside");
        }
    }

    #[test]
    fn paint_clips_to_the_canvas() {
        let mut pixels = vec![(0u8, 0u8, 0u8); 12];
        let mut canvas = Canvas { pixels: &mut pixels, width: 4, height: 3, scale: 1.0 };
        canvas.paint(-50.0, -50.0, 50.0, 50.0, |_, _| Some(([1.0, 1.0, 1.0], 1.0)));
        canvas.paint(f32::NAN, 0.0, 1.0, 1.0, |_, _| Some(([0.0; 3], 1.0)));
        assert!(pixels.iter().all(|p| *p == (255, 255, 255)));
    }
}
