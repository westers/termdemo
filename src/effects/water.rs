use crate::effect::{Effect, ParamDesc};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

/// Radius of a raindrop's impact disc, in pixels.
const DROP_RADIUS: i32 = 2;
/// How strongly surface slope maps to brightness.
const SLOPE_GAIN: f64 = 0.05;

pub struct Water {
    width: u32,
    height: u32,
    damping: f64,
    drop_freq: f64,
    buf_current: Vec<f64>,
    buf_previous: Vec<f64>,
    drop_accum: f64,
    rng: StdRng,
}

impl Water {
    pub fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            damping: 0.985,
            drop_freq: 3.0,
            buf_current: Vec::new(),
            buf_previous: Vec::new(),
            drop_accum: 0.0,
            rng: StdRng::seed_from_u64(0),
        }
    }
}

impl Effect for Water {
    fn name(&self) -> &str {
        "Water"
    }

    fn init(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        let size = (width * height) as usize;
        self.buf_current = vec![0.0; size];
        self.buf_previous = vec![0.0; size];
        self.drop_accum = 0.0;
    }

    fn randomize_init(&mut self, rng: &mut StdRng) {
        self.rng = StdRng::seed_from_u64(rng.gen());
    }

    fn update(&mut self, _t: f64, dt: f64, pixels: &mut [(u8, u8, u8)]) {
        let w = self.width as usize;
        let h = self.height as usize;
        if w < 3 || h < 3 {
            return;
        }

        // Random raindrops
        self.drop_accum += dt * self.drop_freq;
        while self.drop_accum >= 1.0 {
            self.drop_accum -= 1.0;
            // A drop is a small disc, kept clear of the edges; skip if there
            // is no room. (A single-pixel impulse spreads too thin to see.)
            let margin = DROP_RADIUS as usize + 2;
            if w <= margin * 2 || h <= margin * 2 {
                continue;
            }
            let cx = self.rng.gen_range(margin..w - margin) as i32;
            let cy = self.rng.gen_range(margin..h - margin) as i32;
            let strength = self.rng.gen_range(150.0..320.0);
            for oy in -DROP_RADIUS..=DROP_RADIUS {
                for ox in -DROP_RADIUS..=DROP_RADIUS {
                    let dist = ((ox * ox + oy * oy) as f64).sqrt();
                    let falloff = 1.0 - dist / (DROP_RADIUS as f64 + 1.0);
                    if falloff > 0.0 {
                        let idx = (cy + oy) as usize * w + (cx + ox) as usize;
                        self.buf_current[idx] -= strength * falloff;
                    }
                }
            }
        }

        // Wave equation: new = avg_4_neighbors(current)*2 - previous, then * damping.
        // The new value only needs the previous buffer's value at the same
        // cell, so it is written over it in place; edge cells stay at zero.
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let idx = y * w + x;
                let avg = (self.buf_current[idx - 1]
                    + self.buf_current[idx + 1]
                    + self.buf_current[idx - w]
                    + self.buf_current[idx + w])
                    / 2.0
                    - self.buf_previous[idx];
                self.buf_previous[idx] = avg * self.damping;
            }
        }
        std::mem::swap(&mut self.buf_previous, &mut self.buf_current);

        // Render: shade by surface slope, as if lit from the upper left.
        // The eye reads slope far more readily than raw height.
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                let light = if x > 0 && x < w - 1 && y > 0 && y < h - 1 {
                    let slope_x = self.buf_current[idx + 1] - self.buf_current[idx - 1];
                    let slope_y = self.buf_current[idx + w] - self.buf_current[idx - w];
                    ((slope_x + slope_y) * SLOPE_GAIN).clamp(-1.0, 1.0)
                } else {
                    0.0
                };

                let tone = 1.0 + light * 0.75;
                // Specular glint on the steepest lit faces
                let glint = light.max(0.0).powi(3) * 170.0;

                pixels[idx] = (
                    (12.0 * tone + glint).clamp(0.0, 255.0) as u8,
                    (70.0 * tone + glint).clamp(0.0, 255.0) as u8,
                    (150.0 * tone + glint * 0.6).clamp(0.0, 255.0) as u8,
                );
            }
        }
    }

    fn params(&self) -> Vec<ParamDesc> {
        vec![
            ParamDesc {
                name: "damping".to_string(),
                min: 0.9,
                max: 0.999,
                value: self.damping,
            },
            ParamDesc {
                name: "drop_freq".to_string(),
                min: 0.5,
                max: 10.0,
                value: self.drop_freq,
            },
        ]
    }

    fn set_param(&mut self, name: &str, value: f64) {
        match name {
            "damping" => self.damping = value,
            "drop_freq" => self.drop_freq = value,
            _ => {}
        }
    }
}
