use crate::effect::{Effect, ParamDesc};
use rand::rngs::StdRng;
use rand::Rng;

pub struct Lightning {
    width: u32,
    height: u32,
    frequency: f64,
    branch_count: f64,
    seed_offset: u32,
    /// Per-pixel strength of the bolt's thin white core, 0..1.
    core: Vec<f32>,
    /// Per-pixel strength of the coloured halo around it, 0..1.
    glow: Vec<f32>,
}

/// One straight piece of a bolt, in pixel coordinates.
struct Segment {
    a: (f64, f64),
    b: (f64, f64),
    /// 1.0 for the main channel, less for branches.
    brightness: f64,
    /// Half-width of the white core, in pixels.
    core_width: f64,
}

/// Sideways displacement of a midpoint, as a fraction of the length of the
/// piece being split.
const ROUGHNESS: f64 = 0.2;
/// Times (seconds after the strike) and strengths of the return strokes that
/// make a bolt flicker rather than simply fade.
const STROKES: [(f64, f64); 3] = [(0.0, 1.0), (0.11, 0.75), (0.24, 0.5)];
/// How quickly each stroke dies away, in seconds.
const STROKE_DECAY: f64 = 0.05;
/// How long the ionised channel keeps glowing, in seconds.
const AFTERGLOW: f64 = 0.3;

impl Lightning {
    pub fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            frequency: 1.0,
            branch_count: 3.0,
            seed_offset: 0,
            core: Vec::new(),
            glow: Vec::new(),
        }
    }

    /// Deterministic hash function.
    fn hash(mut seed: u32) -> u32 {
        seed = seed.wrapping_mul(747796405).wrapping_add(2891336453);
        seed = ((seed >> ((seed >> 28).wrapping_add(4))) ^ seed).wrapping_mul(277803737);
        seed ^ (seed >> 22)
    }

    /// Deterministic float from seed in -1.0..1.0.
    fn hash_f(seed: u32) -> f64 {
        let h = Self::hash(seed);
        (h & 0x00FFFFFF) as f64 / 0x00800000 as f64 - 1.0
    }

    /// Deterministic float from seed in 0.0..1.0.
    fn hash_u(seed: u32) -> f64 {
        let h = Self::hash(seed);
        (h & 0x00FFFFFF) as f64 / 0x01000000 as f64
    }

    /// Recursive midpoint displacement: split `a`-`b` at its midpoint, push
    /// the midpoint sideways by a random fraction of the length, and repeat
    /// on both halves. Appends every point after `a`, ending with `b`.
    fn displace(points: &mut Vec<(f64, f64)>, a: (f64, f64), b: (f64, f64), depth: u32, seed: u32) {
        if depth == 0 {
            points.push(b);
            return;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let offset = Self::hash_f(seed) * ROUGHNESS;
        // (-dy, dx) is perpendicular to the piece and as long as it
        let mid = (
            (a.0 + b.0) / 2.0 - dy * offset,
            (a.1 + b.1) / 2.0 + dx * offset,
        );
        Self::displace(points, a, mid, depth - 1, Self::hash(seed.wrapping_add(1)));
        Self::displace(points, mid, b, depth - 1, Self::hash(seed.wrapping_add(2)));
    }

    /// A jagged path from `a` to `b` made of 2^depth pieces.
    fn bolt_path(a: (f64, f64), b: (f64, f64), depth: u32, seed: u32) -> Vec<(f64, f64)> {
        let mut points = Vec::with_capacity((1 << depth) + 1);
        points.push(a);
        Self::displace(&mut points, a, b, depth, seed);
        points
    }

    fn push_path(segments: &mut Vec<Segment>, path: &[(f64, f64)], brightness: f64, core_width: f64) {
        for pair in path.windows(2) {
            segments.push(Segment {
                a: pair[0],
                b: pair[1],
                brightness,
                core_width,
            });
        }
    }

    /// Where a strike leaves the clouds, as a fraction of the width.
    fn origin_x(strike_seed: u32) -> f64 {
        0.5 + Self::hash_f(strike_seed) * 0.28
    }

    /// The main channel from cloud to ground plus its forks.
    fn build_strike(&self, strike_seed: u32) -> Vec<Segment> {
        let wf = self.width as f64;
        let hf = self.height as f64;
        let mut segments = Vec::new();

        let start_x = wf * Self::origin_x(strike_seed);
        let end_x = (start_x + Self::hash_f(strike_seed.wrapping_add(1)) * wf * 0.16)
            .clamp(wf * 0.05, wf * 0.95);
        let main = Self::bolt_path((start_x, 0.0), (end_x, hf), 6, Self::hash(strike_seed.wrapping_add(7)));
        Self::push_path(&mut segments, &main, 1.0, 0.6);

        // Forks leave the main channel downward and outward, and get
        // shorter the lower they start. Some fork once more.
        let forks = self.branch_count.round() as u32;
        for f in 0..forks {
            let seed = Self::hash(strike_seed.wrapping_add(100 + f));
            let along = 0.12 + 0.6 * Self::hash_u(seed);
            let from = main[((main.len() - 1) as f64 * along) as usize];
            let side = if Self::hash(seed.wrapping_add(1)) & 1 == 0 { 1.0 } else { -1.0 };
            let angle = 0.4 + 0.65 * Self::hash_u(seed.wrapping_add(2));
            let length = hf * (0.2 + 0.25 * Self::hash_u(seed.wrapping_add(3))) * (1.0 - along * 0.5);
            let to = (from.0 + side * angle.sin() * length, from.1 + angle.cos() * length);
            let fork = Self::bolt_path(from, to, 4, seed.wrapping_add(4));
            Self::push_path(&mut segments, &fork, 0.55, 0.3);

            if Self::hash_u(seed.wrapping_add(5)) < 0.6 {
                let from = fork[fork.len() / 2];
                let angle = angle + 0.5;
                let length = length * 0.45;
                let to = (from.0 + side * angle.sin() * length, from.1 + angle.cos() * length);
                let twig = Self::bolt_path(from, to, 3, seed.wrapping_add(6));
                Self::push_path(&mut segments, &twig, 0.3, 0.2);
            }
        }
        segments
    }

    /// Record, for every pixel near a segment, how strongly the core and
    /// the halo cover it. Strengths combine by maximum, not by addition, so
    /// overlapping pieces do not pile up into a thick white band.
    fn rasterize(&mut self, segments: &[Segment], glow_radius: f64) {
        let w = self.width as i64;
        let h = self.height as i64;
        self.core.fill(0.0);
        self.glow.fill(0.0);

        for seg in segments {
            let (ax, ay) = seg.a;
            let (bx, by) = seg.b;
            let x0 = ((ax.min(bx) - glow_radius).floor() as i64).max(0);
            let x1 = ((ax.max(bx) + glow_radius).ceil() as i64).min(w - 1);
            let y0 = ((ay.min(by) - glow_radius).floor() as i64).max(0);
            let y1 = ((ay.max(by) + glow_radius).ceil() as i64).min(h - 1);
            let (dx, dy) = (bx - ax, by - ay);
            let len_sq = (dx * dx + dy * dy).max(1e-9);

            for y in y0..=y1 {
                for x in x0..=x1 {
                    // Distance from the pixel centre to the segment
                    let (px, py) = (x as f64 + 0.5 - ax, y as f64 + 0.5 - ay);
                    let along = ((px * dx + py * dy) / len_sq).clamp(0.0, 1.0);
                    let (ex, ey) = (px - dx * along, py - dy * along);
                    let dist = (ex * ex + ey * ey).sqrt();
                    if dist >= glow_radius {
                        continue;
                    }

                    let idx = (y * w + x) as usize;
                    let core = seg.brightness * (seg.core_width + 0.5 - dist).clamp(0.0, 1.0);
                    let glow = seg.brightness * (1.0 - dist / glow_radius).powi(3);
                    self.core[idx] = self.core[idx].max(core as f32);
                    self.glow[idx] = self.glow[idx].max(glow as f32);
                }
            }
        }
    }

    /// Layered sine noise for cloud texture.
    fn cloud_noise(x: f64, y: f64, t: f64) -> f64 {
        let v1 = (x * 3.0 + t * 0.2).sin() * (y * 2.0 + t * 0.15).cos();
        let v2 = (x * 5.0 - t * 0.3).cos() * (y * 4.0 + t * 0.1).sin();
        let v3 = (x * 8.0 + y * 6.0 + t * 0.25).sin() * 0.5;
        (v1 + v2 + v3) / 3.0 * 0.5 + 0.5
    }
}

impl Effect for Lightning {
    fn name(&self) -> &str {
        "Lightning"
    }

    fn init(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        let size = (width * height) as usize;
        self.core = vec![0.0; size];
        self.glow = vec![0.0; size];
    }

    fn randomize_init(&mut self, rng: &mut StdRng) {
        self.seed_offset = rng.gen();
    }

    fn update(&mut self, t: f64, _dt: f64, pixels: &mut [(u8, u8, u8)]) {
        let w = self.width;
        let h = self.height;
        if w == 0 || h == 0 {
            return;
        }
        let wf = w as f64;
        let hf = h as f64;

        // Determine lightning strike timing
        let strike_interval = 1.6 / self.frequency;
        let strike_index = (t / strike_interval).floor() as u32;
        let since_strike = (t / strike_interval).fract() * strike_interval;
        let strike_seed = Self::hash(strike_index.wrapping_mul(7919).wrapping_add(self.seed_offset));

        // The white core flickers with each return stroke; the halo follows
        // it and then lingers as the channel cools.
        let core_alpha = STROKES
            .iter()
            .filter(|&&(at, _)| since_strike >= at)
            .map(|&(at, strength)| strength * (-(since_strike - at) / STROKE_DECAY).exp())
            .fold(0.0_f64, f64::max);
        let glow_alpha = core_alpha.max(0.55 * (-since_strike / AFTERGLOW).exp());

        let bolt_visible = glow_alpha > 0.02;
        if bolt_visible {
            let segments = self.build_strike(strike_seed);
            self.rasterize(&segments, (hf * 0.06).max(3.0));
        }
        // Where the bolt leaves the cloud, as a fraction of the width
        let strike_x = Self::origin_x(strike_seed);

        // Sheet lightning: between strikes, patches of cloud light up from
        // within, so the sky is never simply dark and still.
        let sheet_period = 0.45;
        let sheet_seed = Self::hash(
            ((t / sheet_period).floor() as u32)
                .wrapping_mul(31337)
                .wrapping_add(self.seed_offset),
        );
        let sheet_strength = if Self::hash_u(sheet_seed) < 0.5 {
            let fade = 1.0 - (t / sheet_period).fract();
            fade * fade * (0.5 + 0.5 * Self::hash_u(sheet_seed.wrapping_add(3)))
        } else {
            0.0
        };
        let sheet_x = Self::hash_u(sheet_seed.wrapping_add(1));
        let sheet_y = Self::hash_u(sheet_seed.wrapping_add(2)) * 0.35;

        let (core, glow) = (&self.core, &self.glow);
        crate::parallel::par_rows(pixels, w as usize, |y, row| {
            let yf = y as f64 / hf;
            for (x, out) in row.iter_mut().enumerate() {
                let xf = x as f64 / wf;

                // Base dark sky
                let base_r = 10.0 + yf * 5.0;
                let base_g = 10.0 + yf * 5.0;
                let base_b = 18.0 + yf * 8.0;

                // Cloud texture (more prominent in upper half)
                let cloud = Self::cloud_noise(xf * 6.0, yf * 4.0, t);
                let cloud_factor = (1.0 - yf * 1.2).clamp(0.0, 1.0);
                let cloud_brightness = cloud * cloud_factor * 45.0;

                let sheet = if sheet_strength > 0.0 {
                    let dx = (xf - sheet_x) * 2.2;
                    let dy = (yf - sheet_y) * 3.0;
                    let falloff = (-(dx * dx + dy * dy) * 5.0).exp();
                    sheet_strength * falloff * (0.35 + 0.65 * cloud) * cloud_factor * 150.0
                } else {
                    0.0
                };

                // A strike lights the whole sky a little and the clouds
                // around its origin a lot.
                let flash = if core_alpha > 0.0 {
                    let dx = (xf - strike_x) * 2.0;
                    let near = (-(dx * dx)).exp();
                    core_alpha * (22.0 + (40.0 + 150.0 * cloud) * cloud_factor * (0.35 + 0.65 * near))
                } else {
                    0.0
                };

                let mut r = base_r + cloud_brightness + sheet * 0.75 + flash * 0.85;
                let mut g = base_g + cloud_brightness + sheet * 0.75 + flash * 0.85;
                let mut b = base_b + cloud_brightness * 1.2 + sheet + flash;

                if bolt_visible {
                    let idx = y * w as usize + x;
                    let halo = glow[idx] as f64 * glow_alpha;
                    let white = core[idx] as f64 * core_alpha * 255.0;
                    // Violet halo, white-hot centre
                    r += halo * 120.0 + white;
                    g += halo * 100.0 + white;
                    b += halo * 235.0 + white;
                }

                *out = (
                    r.clamp(0.0, 255.0) as u8,
                    g.clamp(0.0, 255.0) as u8,
                    b.clamp(0.0, 255.0) as u8,
                );
            }
        });
    }

    fn params(&self) -> Vec<ParamDesc> {
        vec![
            ParamDesc {
                name: "frequency".to_string(),
                min: 0.5,
                max: 3.0,
                value: self.frequency,
            },
            ParamDesc {
                name: "branch_count".to_string(),
                min: 1.0,
                max: 5.0,
                value: self.branch_count,
            },
        ]
    }

    fn set_param(&mut self, name: &str, value: f64) {
        match name {
            "frequency" => self.frequency = value,
            "branch_count" => self.branch_count = value,
            _ => {}
        }
    }
}
