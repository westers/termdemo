use crate::effect::{Effect, ParamDesc};
use std::f64::consts::PI;

const MAP_SIZE: usize = 1024;
/// World-space height of the tallest possible peak.
const HEIGHT_SCALE: f64 = 120.0;
/// Normalised height below which the map is water.
const WATER_LEVEL: f64 = 0.3;
/// Fraction of the screen height at which the horizon sits.
const HORIZON: f64 = 0.36;
/// How far the camera can see, in map cells.
const VIEW_DIST: f64 = 520.0;

pub struct VoxelLandscape {
    width: u32,
    height: u32,
    speed: f64,
    cam_height: f64,
    /// Current camera altitude, eased toward the terrain-following target.
    cam_z: f64,
    heightmap: Vec<f64>,
    colormap: Vec<(u8, u8, u8)>,
}

impl VoxelLandscape {
    pub fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            speed: 1.0,
            cam_height: 1.5,
            cam_z: 0.0,
            heightmap: Vec::new(),
            colormap: Vec::new(),
        }
    }

    fn generate_terrain(&mut self) {
        let size = MAP_SIZE;
        self.heightmap = vec![0.0; size * size];
        self.colormap = vec![(0, 0, 0); size * size];

        // Multi-octave sine-based heightmap. Every octave is a product of a
        // function of x and a function of y, so the trig is tabulated once
        // per axis instead of being evaluated for all million cells.
        // (x frequency, x phase, y frequency, y phase, amplitude, swapped)
        const OCTAVES: [(f64, f64, f64, f64, f64, bool); 4] = [
            (3.0, 0.0, 2.0, 0.0, 0.4, false),
            (7.0, 1.0, 5.0, 2.0, 0.2, false),
            (13.0, 3.0, 11.0, 5.0, 0.1, false),
            (23.0, 0.0, 19.0, 0.0, 0.05, true),
        ];
        let mut x_table = vec![[0.0_f64; 4]; size];
        let mut y_table = vec![[0.0_f64; 4]; size];
        for i in 0..size {
            let f = i as f64 / size as f64;
            for (o, &(fx, px, fy, py, amp, swapped)) in OCTAVES.iter().enumerate() {
                let (ax, ay) = (f * fx * PI + px, f * fy * PI + py);
                // "swapped" octaves use cos(x) * sin(y) instead of sin(x) * cos(y)
                x_table[i][o] = if swapped { ax.cos() } else { ax.sin() } * amp;
                y_table[i][o] = if swapped { ay.sin() } else { ay.cos() };
            }
        }

        crate::parallel::par_rows(&mut self.heightmap, size, |y, row| {
            let y_row = &y_table[y];
            for (cell, x_row) in row.iter_mut().zip(&x_table) {
                let h: f64 = x_row.iter().zip(y_row).map(|(a, b)| a * b).sum();
                *cell = h * 0.5 + 0.5; // normalize to 0–1
            }
        });

        let heightmap = &self.heightmap;
        crate::parallel::par_rows(&mut self.colormap, size, |y, row| {
            for (x, out) in row.iter_mut().enumerate() {
                let h = heightmap[y * size + x];

                // Altitude coloring
                let (r, g, b) = if h < WATER_LEVEL {
                    // Water
                    let d = h / WATER_LEVEL;
                    (20.0 * d, 50.0 + 50.0 * d, 130.0 + 80.0 * d)
                } else if h < 0.5 {
                    // Grass
                    let d = (h - WATER_LEVEL) / (0.5 - WATER_LEVEL);
                    (50.0 + 40.0 * d, 135.0 + 30.0 * d, 40.0 + 20.0 * d)
                } else if h < 0.72 {
                    // Rock
                    let d = (h - 0.5) / 0.22;
                    let v = 110.0 + 50.0 * d;
                    (v, v * 0.88, v * 0.75)
                } else {
                    // Snow
                    let d = (h - 0.72) / 0.28;
                    let v = (215.0 + 40.0 * d).min(255.0);
                    (v, v, v)
                };

                // Bake in directional light from the slope so ridges and
                // valleys read as relief rather than flat colour bands.
                let shade = if h < WATER_LEVEL {
                    1.0
                } else {
                    let east = heightmap[y * size + (x + 2) % size];
                    let south = heightmap[((y + 2) % size) * size + x];
                    (1.0 + ((h - east) + (h - south)) * 28.0).clamp(0.45, 1.5)
                };

                *out = (
                    (r * shade).min(255.0) as u8,
                    (g * shade).min(255.0) as u8,
                    (b * shade).min(255.0) as u8,
                );
            }
        });
    }

    /// Terrain height in world units at a (wrapping) map position.
    fn height_at(&self, x: f64, y: f64) -> f64 {
        let mx = (x as isize).rem_euclid(MAP_SIZE as isize) as usize;
        let my = (y as isize).rem_euclid(MAP_SIZE as isize) as usize;
        self.heightmap[my * MAP_SIZE + mx] * HEIGHT_SCALE
    }
}

impl Effect for VoxelLandscape {
    fn name(&self) -> &str {
        "VoxelLandscape"
    }

    fn init(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        // The terrain does not depend on the screen size; build it once.
        if self.heightmap.is_empty() {
            self.generate_terrain();
        }
    }

    fn update(&mut self, t: f64, dt: f64, pixels: &mut [(u8, u8, u8)]) {
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || h == 0 || self.heightmap.is_empty() {
            return;
        }

        // Sky: deeper blue overhead, paling toward the horizon haze
        let haze: (u8, u8, u8) = (170, 200, 232);
        let horizon_px = (h as f64 * HORIZON).max(1.0);
        for (sy, row) in pixels.chunks_mut(w).enumerate() {
            let k = (sy as f64 / horizon_px).clamp(0.0, 1.0);
            let k = k * k;
            let sky = (
                (60.0 + (haze.0 as f64 - 60.0) * k) as u8,
                (110.0 + (haze.1 as f64 - 110.0) * k) as u8,
                (200.0 + (haze.2 as f64 - 200.0) * k) as u8,
            );
            row.fill(sky);
        }

        let t_scaled = t * self.speed;

        // Camera position: moves forward
        let cam_x = (t_scaled * 60.0) % (MAP_SIZE as f64);
        let cam_y = (t_scaled * 30.0 + MAP_SIZE as f64 * 0.3) % (MAP_SIZE as f64);
        let cam_angle = t_scaled * 0.1;

        let cos_a = cam_angle.cos();
        let sin_a = cam_angle.sin();

        // Fly at a set height above the highest ground just ahead, eased so
        // the camera skims the terrain instead of sitting far above it or
        // jumping when a ridge appears.
        let mut ground = self.height_at(cam_x, cam_y);
        for look in [15.0, 30.0, 50.0] {
            ground = ground.max(self.height_at(cam_x - sin_a * look, cam_y + cos_a * look));
        }
        let wanted_z = ground.max(HEIGHT_SCALE * WATER_LEVEL)
            + 12.0
            + self.cam_height * 22.0
            + (t_scaled * 0.5).sin() * 4.0;
        if t <= dt || self.cam_z == 0.0 {
            self.cam_z = wanted_z;
        } else {
            self.cam_z += (wanted_z - self.cam_z) * (dt * 2.5).min(1.0);
        }
        let cam_z = self.cam_z;

        let projection = h as f64 * 0.9;

        // Per screen column: Comanche-style raycasting
        for sx in 0..w {
            // Ray direction in screen space
            let rx = (sx as f64 / w as f64 - 0.5) * 2.0;
            // Rotate ray direction
            let dir_x = rx * cos_a - sin_a;
            let dir_y = rx * sin_a + cos_a;

            let mut max_screen_y = h; // front-to-back occlusion

            // March forward with increasing step size
            let mut dist = 1.0;
            let max_dist = VIEW_DIST;

            while dist < max_dist {
                let world_x = cam_x + dir_x * dist;
                let world_y = cam_y + dir_y * dist;

                // Sample heightmap with wrapping
                let mx = ((world_x as isize).rem_euclid(MAP_SIZE as isize)) as usize;
                let my = ((world_y as isize).rem_euclid(MAP_SIZE as isize)) as usize;
                let map_idx = my * MAP_SIZE + mx;

                // Water is drawn flat at sea level
                let terrain_h = self.heightmap[map_idx].max(WATER_LEVEL) * HEIGHT_SCALE;

                // Project to screen: higher terrain or closer = higher on screen
                let height_on_screen = (cam_z - terrain_h) / dist * projection;
                let screen_y = (horizon_px + height_on_screen).max(0.0) as usize;

                if screen_y < max_screen_y {
                    // Get terrain color
                    let base_color = self.colormap[map_idx];

                    // Distance fog, squared so the foreground stays crisp
                    let fog = (dist / max_dist).clamp(0.0, 1.0);
                    let fog = fog * fog;
                    let r = (base_color.0 as f64 * (1.0 - fog) + haze.0 as f64 * fog) as u8;
                    let g = (base_color.1 as f64 * (1.0 - fog) + haze.1 as f64 * fog) as u8;
                    let b = (base_color.2 as f64 * (1.0 - fog) + haze.2 as f64 * fog) as u8;

                    // Draw vertical column from screen_y to max_screen_y
                    for sy in screen_y..max_screen_y {
                        if sy < h {
                            let idx = sy * w + sx;
                            if idx < pixels.len() {
                                pixels[idx] = (r, g, b);
                            }
                        }
                    }

                    max_screen_y = screen_y;
                }

                // Increasing step size for performance
                dist += 0.5 + dist * 0.01;
            }
        }
    }

    fn params(&self) -> Vec<ParamDesc> {
        vec![
            ParamDesc {
                name: "speed".to_string(),
                min: 0.3,
                max: 3.0,
                value: self.speed,
            },
            ParamDesc {
                name: "cam_height".to_string(),
                min: 0.5,
                max: 3.0,
                value: self.cam_height,
            },
        ]
    }

    fn set_param(&mut self, name: &str, value: f64) {
        match name {
            "speed" => self.speed = value,
            "cam_height" => self.cam_height = value,
            _ => {}
        }
    }
}
