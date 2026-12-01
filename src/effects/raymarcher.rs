use crate::effect::{Effect, ParamDesc};

pub struct Raymarcher {
    width: u32,
    height: u32,
    speed: f64,
    complexity: f64,
}

impl Raymarcher {
    pub fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            speed: 1.0,
            complexity: 1.0,
        }
    }
}

const FLOOR_Y: f64 = -1.0;
/// Nothing in the scene reaches above this height (pillars top out at 1.5).
const SCENE_TOP_Y: f64 = 1.6;
/// Radius around the origin containing every sphere (orbit 2.0 + radius 0.4
/// + bob 0.2), before the smooth-union blend margin is added.
const SPHERES_BOUND_R: f64 = 2.6;

// SDF primitives
fn sd_sphere(p: [f64; 3], r: f64) -> f64 {
    length(p) - r
}

fn sd_box(p: [f64; 3], b: [f64; 3]) -> f64 {
    let q = [p[0].abs() - b[0], p[1].abs() - b[1], p[2].abs() - b[2]];
    length([q[0].max(0.0), q[1].max(0.0), q[2].max(0.0)])
        + q[0].max(q[1].max(q[2])).min(0.0)
}

fn sd_plane(p: [f64; 3], h: f64) -> f64 {
    p[1] - h
}

fn op_smooth_union(d1: f64, d2: f64, k: f64) -> f64 {
    let h = (0.5 + 0.5 * (d2 - d1) / k).clamp(0.0, 1.0);
    d2 * (1.0 - h) + d1 * h - k * h * (1.0 - h)
}

fn op_rep(p: f64, s: f64) -> f64 {
    p - s * (p / s + 0.5).floor()
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = length(v).max(1e-10);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Raymarcher {
    /// Sphere centres for time `t`: the bobbing central sphere, then the
    /// three orbiters. Computed once per frame; evaluating this trig inside
    /// the SDF (called up to 64 times per pixel) dominated the frame time.
    fn sphere_centers(t: f64) -> [[f64; 3]; 4] {
        let orbit_r = 2.0;
        let orbiter = |phase: f64, bob: f64| {
            [
                orbit_r * (t * 0.7 + phase).cos(),
                0.2 * (t * 2.0 + bob).sin(),
                orbit_r * (t * 0.7 + phase).sin(),
            ]
        };
        [
            [0.0, 0.3 * (t * 1.5).sin(), 0.0],
            orbiter(0.0, 0.0),
            orbiter(2.094, 1.0),
            orbiter(4.189, 2.0),
        ]
    }

    /// Distance to the spheres and pillars only (no floor), with material ID
    /// (1=spheres, 2=boxes).
    fn objects_sdf(&self, p: [f64; 3], c: &[[f64; 3]; 4]) -> (f64, u8) {
        // Smooth union of all spheres. Far from the cluster a bounding
        // sphere gives a safe lower bound and skips the four exact SDFs.
        let k = 0.5 * self.complexity;
        let d_bound = length(p) - (SPHERES_BOUND_R + k);
        let d_spheres = if d_bound > 1.0 {
            d_bound
        } else {
            let rel = |c: &[f64; 3]| [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
            let d_sphere = sd_sphere(rel(&c[0]), 0.8);
            let d_s1 = sd_sphere(rel(&c[1]), 0.4);
            let d_s2 = sd_sphere(rel(&c[2]), 0.4);
            let d_s3 = sd_sphere(rel(&c[3]), 0.4);
            op_smooth_union(
                d_sphere,
                op_smooth_union(d_s1, op_smooth_union(d_s2, d_s3, k), k),
                k,
            )
        };

        // Repeated box pillars (if complexity is high enough)
        let d_boxes = if self.complexity > 0.5 {
            let bp = [op_rep(p[0], 4.0), p[1], op_rep(p[2], 4.0)];
            sd_box(bp, [0.3, 1.5, 0.3])
        } else {
            f64::MAX
        };

        if d_boxes < d_spheres {
            (d_boxes, 2)
        } else {
            (d_spheres, 1)
        }
    }

    /// Full scene including the floor (material 0).
    fn scene_sdf(&self, p: [f64; 3], c: &[[f64; 3]; 4]) -> (f64, u8) {
        let d_plane = sd_plane(p, FLOOR_Y);
        let (d, mat) = self.objects_sdf(p, c);
        if d_plane < d {
            (d_plane, 0)
        } else {
            (d, mat)
        }
    }

    fn calc_normal(&self, p: [f64; 3], c: &[[f64; 3]; 4]) -> [f64; 3] {
        let e = 0.001;
        let (dx, _) = self.scene_sdf([p[0] + e, p[1], p[2]], c);
        let (dxn, _) = self.scene_sdf([p[0] - e, p[1], p[2]], c);
        let (dy, _) = self.scene_sdf([p[0], p[1] + e, p[2]], c);
        let (dyn_, _) = self.scene_sdf([p[0], p[1] - e, p[2]], c);
        let (dz, _) = self.scene_sdf([p[0], p[1], p[2] + e], c);
        let (dzn, _) = self.scene_sdf([p[0], p[1], p[2] - e], c);
        normalize([dx - dxn, dy - dyn_, dz - dzn])
    }
}

impl Effect for Raymarcher {
    fn name(&self) -> &str {
        "Raymarcher"
    }

    fn init(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    fn update(&mut self, t: f64, _dt: f64, pixels: &mut [(u8, u8, u8)]) {
        let w = self.width;
        let h = self.height;
        if w == 0 || h == 0 {
            return;
        }

        let wf = w as f64;
        let hf = h as f64;
        let aspect = wf / hf;
        let t = t * self.speed;

        // Camera orbits the scene
        let cam_angle = t * 0.3;
        let cam_dist = 5.0;
        let cam_pos = [
            cam_angle.cos() * cam_dist,
            1.5 + 0.5 * (t * 0.4).sin(),
            cam_angle.sin() * cam_dist,
        ];

        // Look at origin
        let target = [0.0, 0.0, 0.0];
        let forward = normalize([
            target[0] - cam_pos[0],
            target[1] - cam_pos[1],
            target[2] - cam_pos[2],
        ]);
        let up = [0.0, 1.0, 0.0];
        let right = normalize([
            forward[1] * up[2] - forward[2] * up[1],
            forward[2] * up[0] - forward[0] * up[2],
            forward[0] * up[1] - forward[1] * up[0],
        ]);
        let cam_up = [
            right[1] * forward[2] - right[2] * forward[1],
            right[2] * forward[0] - right[0] * forward[2],
            right[0] * forward[1] - right[1] * forward[0],
        ];

        let centers = Self::sphere_centers(t);

        // Light position
        let light_pos = [
            3.0 * (t * 0.5).sin(),
            4.0,
            3.0 * (t * 0.5).cos(),
        ];

        crate::parallel::par_rows(pixels, w as usize, |y, row| {
            let ny = -(y as f64 / hf * 2.0 - 1.0);
            for x in 0..w {
                let nx = (x as f64 / wf * 2.0 - 1.0) * aspect;

                // Ray direction
                let rd = normalize([
                    forward[0] + nx * right[0] + ny * cam_up[0],
                    forward[1] + nx * right[1] + ny * cam_up[1],
                    forward[2] + nx * right[2] + ny * cam_up[2],
                ]);

                // Raymarch
                let mut total_dist = 0.0;
                let max_dist: f64 = 30.0;
                let max_steps = 64;
                let mut hit_mat = 255u8;
                let mut hit_pos = cam_pos;

                // The floor is intersected analytically: sphere-tracing
                // toward a plane at a grazing angle converges very slowly
                // and used to burn all 64 steps on most floor pixels.
                let t_floor = if rd[1] < -1e-6 {
                    (FLOOR_Y - cam_pos[1]) / rd[1]
                } else {
                    f64::INFINITY
                };
                let t_end = max_dist.min(t_floor);

                for _ in 0..max_steps {
                    if total_dist >= t_end {
                        break;
                    }
                    let p = [
                        cam_pos[0] + rd[0] * total_dist,
                        cam_pos[1] + rd[1] * total_dist,
                        cam_pos[2] + rd[2] * total_dist,
                    ];

                    // Heading upward above everything: only sky remains.
                    if rd[1] >= 0.0 && p[1] > SCENE_TOP_Y {
                        total_dist = f64::INFINITY;
                        break;
                    }

                    let (d, mat) = self.objects_sdf(p, &centers);

                    // Hit threshold grows with distance: a far surface
                    // covers less than a pixel per 0.001 units anyway.
                    if d < 0.001 * (1.0 + total_dist) {
                        hit_mat = mat;
                        hit_pos = p;
                        break;
                    }

                    total_dist += d;
                }

                if hit_mat == 255 && total_dist.is_finite() && t_floor <= max_dist {
                    hit_mat = 0;
                    total_dist = t_floor;
                    hit_pos = [
                        cam_pos[0] + rd[0] * t_floor,
                        FLOOR_Y,
                        cam_pos[2] + rd[2] * t_floor,
                    ];
                }

                if hit_mat == 255 {
                    // Sky gradient
                    let sky_t = (ny * 0.5 + 0.5).clamp(0.0, 1.0);
                    let r = (30.0 + sky_t * 50.0) as u8;
                    let g = (20.0 + sky_t * 40.0) as u8;
                    let b = (50.0 + sky_t * 100.0) as u8;
                    row[x as usize] = (r, g, b);
                    continue;
                }

                // Compute normal and lighting
                let normal = self.calc_normal(hit_pos, &centers);
                let light_dir = normalize([
                    light_pos[0] - hit_pos[0],
                    light_pos[1] - hit_pos[1],
                    light_pos[2] - hit_pos[2],
                ]);

                let diffuse = dot(normal, light_dir).max(0.0);
                let ambient = 0.15;

                // Specular (Blinn-Phong)
                let half_dir = normalize([
                    light_dir[0] - rd[0],
                    light_dir[1] - rd[1],
                    light_dir[2] - rd[2],
                ]);
                let spec = dot(normal, half_dir).max(0.0).powf(32.0) * 0.5;

                // Distance fog
                let fog = (total_dist / max_dist).clamp(0.0, 1.0);
                let fog = fog * fog;

                // Material colors
                let (mr, mg, mb) = match hit_mat {
                    0 => {
                        // Floor: checkerboard
                        let check = ((hit_pos[0].floor() + hit_pos[2].floor()) as i32 & 1) as f64;
                        let v = 0.3 + check * 0.3;
                        (v * 0.9, v * 0.9, v)
                    }
                    1 => {
                        // Spheres: colorful
                        let hue = (t * 0.1 + hit_pos[1] * 0.2) % 1.0;
                        let (r, g, b) = hsv_to_rgb_f(hue, 0.6, 0.9);
                        (r, g, b)
                    }
                    _ => {
                        // Boxes: metallic gray
                        (0.6, 0.55, 0.5)
                    }
                };

                let light = ambient + diffuse * 0.8;
                let r = ((mr * light + spec) * (1.0 - fog) + 0.12 * fog).clamp(0.0, 1.0);
                let g = ((mg * light + spec) * (1.0 - fog) + 0.08 * fog).clamp(0.0, 1.0);
                let b = ((mb * light + spec * 0.5) * (1.0 - fog) + 0.2 * fog).clamp(0.0, 1.0);

                row[x as usize] = (
                    (r * 255.0) as u8,
                    (g * 255.0) as u8,
                    (b * 255.0) as u8,
                );
            }
        });
    }

    fn params(&self) -> Vec<ParamDesc> {
        vec![
            ParamDesc {
                name: "speed".to_string(),
                min: 0.2,
                max: 3.0,
                value: self.speed,
            },
            ParamDesc {
                name: "complexity".to_string(),
                min: 0.1,
                max: 2.0,
                value: self.complexity,
            },
        ]
    }

    fn set_param(&mut self, name: &str, value: f64) {
        match name {
            "speed" => self.speed = value,
            "complexity" => self.complexity = value,
            _ => {}
        }
    }
}

fn hsv_to_rgb_f(h: f64, s: f64, v: f64) -> (f64, f64, f64) {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f64;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    match i % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}
