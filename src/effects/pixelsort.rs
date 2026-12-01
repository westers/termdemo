use crate::effect::{Effect, ParamDesc};
use std::f64::consts::PI;

/// Rows per band that sorts in the same direction.
const SORT_BAND: usize = 12;

pub struct PixelSort {
    width: u32,
    height: u32,
    threshold: f64,
    chaos: f64,
}

impl PixelSort {
    pub fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            threshold: 0.5,
            chaos: 1.0,
        }
    }

    /// Smooth plasma field, roughly -1..1.
    fn plasma_value(x: f64, y: f64, tc: f64) -> f64 {
        let v1 = (x * 0.08 + tc * 0.7).sin();
        let v2 = (y * 0.06 - tc * 0.5).sin();
        let v3 = ((x * 0.04 + y * 0.04 + tc * 0.3).sin()) * 0.8;
        let v4 = ((x * x * 0.0001 + y * y * 0.0001).sqrt() * 3.0 - tc * 0.6).sin();
        (v1 + v2 + v3 + v4) * 0.25
    }

    /// Whether this pixel lies in a region that gets sorted. The regions
    /// follow the smooth plasma, so they are large, coherent and drifting.
    fn in_sorted_region(x: usize, y: usize, t: f64, chaos: f64, thresh: f64) -> bool {
        Self::plasma_value(x as f64 * 0.6, y as f64 * 0.6, t * chaos * 0.6 + 40.0) * 0.5 + 0.5
            >= thresh
    }

    fn plasma_color(x: f64, y: f64, t: f64, chaos: f64) -> (u8, u8, u8) {
        let tc = t * chaos;
        let v = Self::plasma_value(x, y, tc);

        let r = ((v * PI).cos() * 0.5 + 0.5) * 255.0;
        let g = ((v * PI + 2.094).cos() * 0.5 + 0.5) * 255.0;
        let b = ((v * PI + 4.189).cos() * 0.5 + 0.5) * 255.0;
        // Smooth plasma alone hides the effect: a sorted gradient is still a
        // gradient. Blocky brightness noise, drifting downward, gives the
        // sort something to rearrange, and makes the unsorted regions look
        // visibly different from the sorted streaks.
        let bx = (x / 3.0).floor() as i64;
        let by = ((y + tc * 5.0) / 2.0).floor() as i64;
        let hash = (bx.wrapping_mul(73856093) ^ by.wrapping_mul(19349663)) as u64;
        let noise = (hash.wrapping_mul(0x9E3779B97F4A7C15) >> 40) as f64 / (1u64 << 24) as f64;
        let gain = 0.25 + 0.75 * noise * noise;
        ((r * gain) as u8, (g * gain) as u8, (b * gain) as u8)
    }

    fn brightness(c: &(u8, u8, u8)) -> f64 {
        (c.0 as f64 * 0.299 + c.1 as f64 * 0.587 + c.2 as f64 * 0.114) / 255.0
    }
}

impl Effect for PixelSort {
    fn name(&self) -> &str {
        "Pixel Sort"
    }

    fn init(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    fn update(&mut self, t: f64, _dt: f64, pixels: &mut [(u8, u8, u8)]) {
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || h == 0 {
            return;
        }

        // Oscillating threshold
        let thresh = self.threshold + (t * 0.8).sin() * 0.1;

        // Generate base plasma image directly into pixels
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                pixels[idx] = Self::plasma_color(x as f64, y as f64, t, self.chaos);
            }
        }

        // Pixel sort each row
        for y in 0..h {
            let row_start = y * w;
            // Direction flips in broad bands; flipping every row, as
            // before, only produced a scanline pattern.
            let reverse = (y / SORT_BAND) % 2 == 1;

            // Find runs of pixels inside a sorted region, then sort them
            let mut x = 0;
            while x < w {
                if !Self::in_sorted_region(x, y, t, self.chaos, thresh) {
                    x += 1;
                    continue;
                }

                // Found start of a run
                let run_start = x;
                while x < w && Self::in_sorted_region(x, y, t, self.chaos, thresh) {
                    x += 1;
                }
                let run_end = x;

                // Sort the run by brightness
                let slice = &mut pixels[row_start + run_start..row_start + run_end];
                if reverse {
                    slice.sort_by(|a, b| {
                        Self::brightness(b)
                            .partial_cmp(&Self::brightness(a))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                } else {
                    slice.sort_by(|a, b| {
                        Self::brightness(a)
                            .partial_cmp(&Self::brightness(b))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                }
            }
        }
    }

    fn params(&self) -> Vec<ParamDesc> {
        vec![
            ParamDesc {
                name: "threshold".to_string(),
                min: 0.2,
                max: 0.8,
                value: self.threshold,
            },
            ParamDesc {
                name: "chaos".to_string(),
                min: 0.3,
                max: 2.0,
                value: self.chaos,
            },
        ]
    }

    fn set_param(&mut self, name: &str, value: f64) {
        match name {
            "threshold" => self.threshold = value,
            "chaos" => self.chaos = value,
            _ => {}
        }
    }
}
