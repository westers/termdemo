//! Leviathan: a humpback whale and her calf swim beneath a moonlit sea,
//! visible only through the bioluminescent plankton they disturb.
//!
//! The scene is three layers that meet at the water surface:
//!
//! * two world-space grids lying on the sea: `glow`, redrawn every frame
//!   from a signed distance field of the whales, and `wake`, which
//!   remembers where the water was stirred and slowly fades;
//! * a ray-traced ocean of travelling sine waves that reflects the sky and
//!   moon and refracts the two grids, so the light below shimmers;
//! * spout particles in 3D, thrown up when a whale surfaces, which light
//!   the wake again where they fall back.

use crate::effect::{Effect, ParamDesc};
use rand::rngs::StdRng;
use rand::Rng;
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

// --- Camera -------------------------------------------------------------
const CAM_HEIGHT: f32 = 15.0;
const CAM_PITCH: f32 = 0.44; // radians below the horizon
const FOCAL: f32 = 1.5;

// --- World grids ----------------------------------------------------------
const GRID_X0: f32 = -48.0;
const GRID_Z0: f32 = 2.0;
const CELLS_PER_UNIT: f32 = 4.0;
const GRID_W: usize = 384; // 96 world units
const GRID_H: usize = 272; // 68 world units

// --- Whales ---------------------------------------------------------------
const SPINE_SEGMENTS: usize = 12;
const PATH_RATE: f32 = 0.22; // radians of the figure-eight per second
const PATH_START: f32 = 0.48;
/// How far behind its mother the calf swims, in path radians.
const CALF_LAG: f32 = 0.2;

// --- Ocean ----------------------------------------------------------------
/// (wavelength, direction in radians off "towards the camera", phase)
const WAVES: [(f32, f32, f32); 7] = [
    (17.0, 0.10, 0.0),
    (11.0, -0.35, 1.7),
    (6.3, 0.50, 4.1),
    (3.7, -0.15, 2.6),
    (2.1, 0.80, 5.3),
    (1.2, -0.70, 0.9),
    (0.7, 0.30, 3.3),
];
const WAVE_STEEPNESS: f32 = 0.075;
/// Slowed gravity: the swell rolls a little dreamily.
const GRAVITY: f32 = 3.4;

const MAX_PARTICLES: usize = 900;

type V2 = [f32; 2];

#[derive(Clone, Copy)]
struct Wave {
    kx: f32,
    kz: f32,
    phase: f32,
    slope: f32,
    amp: f32,
    length: f32,
}

/// A tapered capsule: one bone of a fin or fluke.
#[derive(Clone, Copy, Default)]
struct Fin {
    a: V2,
    b: V2,
    r0: f32,
    r1: f32,
}

struct Pose {
    spine: [V2; SPINE_SEGMENTS + 1],
    fins: [Fin; 6],
    scale: f32,
    /// 0 = deep, 1 = back breaking the surface.
    surf: f32,
    bright: f32,
    sharp: f32,
    blowhole: V2,
    heading: V2,
    stir: f32,
}

struct Particle {
    pos: [f32; 3],
    vel: [f32; 3],
    life: f32,
}

#[derive(Clone, Copy)]
struct WhaleState {
    last_cycle: Option<i64>,
    spout: f32,
    emit_debt: f32,
}

pub struct Leviathan {
    width: u32,
    height: u32,
    speed: f64,
    glow_gain: f64,
    swell: f64,
    moon_azimuth: f32,
    wave_seed: f32,
    glow: Vec<f32>,
    wake: Vec<f32>,
    scratch: Vec<f32>,
    particles: Vec<Particle>,
    whales: [WhaleState; 2],
    last_t: f64,
    rng: u32,
}

fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn mul(a: V2, k: f32) -> V2 {
    [a[0] * k, a[1] * k]
}

fn norm(a: V2) -> V2 {
    let l = (a[0] * a[0] + a[1] * a[1]).sqrt().max(1e-6);
    [a[0] / l, a[1] / l]
}

fn perp(a: V2) -> V2 {
    [-a[1], a[0]]
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn hash2(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x85eb_ca6b) ^ (y as u32).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

fn unit(h: u32) -> f32 {
    (h & 0xffff) as f32 / 65535.0
}

/// The figure-eight both whales follow, and its derivative.
fn path(a: f32) -> V2 {
    [15.0 * a.sin(), 24.0 + 9.0 * (2.0 * a).sin()]
}

fn path_velocity(a: f32) -> V2 {
    [15.0 * a.cos(), 18.0 * (2.0 * a).cos()]
}

/// Half-width of the body along the spine, 0 = snout, 1 = tail stock.
fn body_profile(s: f32) -> f32 {
    if s < 0.3 {
        let u = 1.0 - s / 0.3;
        (1.0 - u * u).max(0.0).sqrt()
    } else {
        let u = ((s - 0.3) / 0.62).min(1.0);
        1.0 - 0.87 * u.powf(1.25)
    }
}

fn capsule_distance(q: V2, fin: &Fin) -> f32 {
    let ab = sub(fin.b, fin.a);
    let aq = sub(q, fin.a);
    let h = ((aq[0] * ab[0] + aq[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6))
        .clamp(0.0, 1.0);
    let d = sub(aq, mul(ab, h));
    (d[0] * d[0] + d[1] * d[1]).sqrt() - (fin.r0 + (fin.r1 - fin.r0) * h)
}

impl Pose {
    /// Build a whale for path position `a` at time `t`. `calf` selects the
    /// small one, which swims beside and slightly behind its mother.
    fn new(a: f32, t: f32, calf: bool) -> Self {
        let (scale, length) = if calf { (0.5, 8.5) } else { (1.0, 18.0) };
        let a = if calf { a - CALF_LAG } else { a };

        let position = |a: f32| -> V2 {
            if calf {
                let side = perp(norm(path_velocity(a)));
                add(path(a), mul(side, 7.2 + 0.9 * (3.0 * a).sin()))
            } else {
                path(a)
            }
        };

        // The body trails along the path like a train, so it bends
        // naturally into every turn.
        let mut spine = [[0.0; 2]; SPINE_SEGMENTS + 1];
        let step = length / SPINE_SEGMENTS as f32;
        let mut at = a;
        for point in spine.iter_mut() {
            *point = position(at);
            let v = path_velocity(at);
            at -= step / (v[0] * v[0] + v[1] * v[1]).sqrt().max(1.0);
        }

        // Each whale rises to breathe twice per lap.
        let breath = 2.0 * a - 0.9 - if calf { 0.45 } else { 0.0 };
        let depth = 0.25 + if calf { 1.9 } else { 3.2 } * (0.5 + 0.5 * breath.cos());
        let surf = smoothstep(1.1, 0.3, depth);

        let mut pose = Pose {
            spine,
            fins: [Fin::default(); 6],
            scale,
            surf,
            bright: 1.3 / (1.0 + 0.42 * depth),
            sharp: 2.3 / (0.6 + 0.33 * depth) / scale.sqrt(),
            blowhole: [0.0; 2],
            heading: [0.0; 2],
            stir: 0.0,
        };

        let (blow, back) = pose.spine_at(0.16);
        pose.blowhole = blow;
        pose.heading = mul(back, -1.0);

        // Pectoral fins: the long humpback "wings", two bones each, rowing
        // slowly and slightly out of step.
        let (shoulder, back) = pose.spine_at(0.3);
        let side = perp(back);
        for (i, sign) in [1.0_f32, -1.0].into_iter().enumerate() {
            let sweep = 0.78 + 0.42 * (t * 0.8 + sign * 0.5).sin();
            let root = add(shoulder, mul(side, sign * 1.5 * scale));
            let dir = add(mul(side, sign * sweep.cos()), mul(back, sweep.sin()));
            let bent = sweep + 0.4;
            let dir2 = add(mul(side, sign * bent.cos()), mul(back, bent.sin()));
            let elbow = add(root, mul(dir, 3.0 * scale));
            let tip = add(elbow, mul(dir2, 2.8 * scale));
            pose.fins[i * 2] = Fin { a: root, b: elbow, r0: 0.85 * scale, r1: 0.6 * scale };
            pose.fins[i * 2 + 1] = Fin { a: elbow, b: tip, r0: 0.6 * scale, r1: 0.16 * scale };
        }

        // Flukes beat up and down; from above that shows as the lobes
        // shortening and lengthening.
        let beat = t * 2.1 + if calf { 1.3 } else { 0.0 };
        let (tail, back) = pose.spine_at(1.0);
        let side = perp(back);
        for (i, sign) in [1.0_f32, -1.0].into_iter().enumerate() {
            let tip = add(
                add(tail, mul(back, (1.3 + 0.55 * beat.sin()) * scale)),
                mul(side, sign * 3.3 * scale),
            );
            pose.fins[4 + i] = Fin {
                a: tail,
                b: tip,
                r0: (0.72 + 0.2 * beat.cos()) * scale,
                r1: 0.13 * scale,
            };
        }
        pose.stir = 0.45 + 0.55 * beat.cos().abs();
        pose
    }

    /// Position on the spine and the unit vector pointing towards the tail.
    fn spine_at(&self, s: f32) -> (V2, V2) {
        let f = s.clamp(0.0, 1.0) * SPINE_SEGMENTS as f32;
        let i = (f as usize).min(SPINE_SEGMENTS - 1);
        let (p, q) = (self.spine[i], self.spine[i + 1]);
        (add(p, mul(sub(q, p), f - i as f32)), norm(sub(q, p)))
    }

    /// Signed distance from `q` to the whale's outline, negative inside.
    fn distance(&self, q: V2) -> f32 {
        let mut body = f32::MAX;
        for i in 0..SPINE_SEGMENTS {
            let (a, b) = (self.spine[i], self.spine[i + 1]);
            let ab = sub(b, a);
            let aq = sub(q, a);
            let h = ((aq[0] * ab[0] + aq[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6))
                .clamp(0.0, 1.0);
            let d = sub(aq, mul(ab, h));
            let s = (i as f32 + h) / SPINE_SEGMENTS as f32;
            let radius = body_profile(s) * 2.1 * self.scale;
            body = body.min((d[0] * d[0] + d[1] * d[1]).sqrt() - radius);
        }
        let mut sd = body;
        for fin in &self.fins {
            sd = smooth_min(sd, capsule_distance(q, fin), 0.5 * self.scale);
        }
        sd
    }

    fn bounds(&self) -> (f32, f32, f32, f32) {
        let pad = 7.3 * self.scale + 4.0;
        let mut b = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &self.spine {
            b = (b.0.min(p[0]), b.1.max(p[0]), b.2.min(p[1]), b.3.max(p[1]));
        }
        (b.0 - pad, b.1 + pad, b.2 - pad, b.3 + pad)
    }
}

fn grid_cell(x: f32, z: f32) -> (f32, f32) {
    (
        (x - GRID_X0) * CELLS_PER_UNIT - 0.5,
        (z - GRID_Z0) * CELLS_PER_UNIT - 0.5,
    )
}

fn sample(grid: &[f32], x: f32, z: f32) -> f32 {
    let (gx, gz) = grid_cell(x, z);
    if gx < 0.0 || gz < 0.0 || gx >= (GRID_W - 1) as f32 || gz >= (GRID_H - 1) as f32 {
        return 0.0;
    }
    let (ix, iz) = (gx as usize, gz as usize);
    let (fx, fz) = (gx - ix as f32, gz - iz as f32);
    let i = iz * GRID_W + ix;
    let top = grid[i] + (grid[i + 1] - grid[i]) * fx;
    let bottom = grid[i + GRID_W] + (grid[i + GRID_W + 1] - grid[i + GRID_W]) * fx;
    top + (bottom - top) * fz
}

/// Add a soft round blob of `amount` to a grid.
fn splat(grid: &mut [f32], x: f32, z: f32, radius: f32, amount: f32) {
    let (cx, cz) = grid_cell(x, z);
    let r = radius * CELLS_PER_UNIT;
    let x0 = (cx - r).floor().max(0.0) as usize;
    let z0 = (cz - r).floor().max(0.0) as usize;
    let x1 = ((cx + r).ceil().max(0.0) as usize).min(GRID_W - 1);
    let z1 = ((cz + r).ceil().max(0.0) as usize).min(GRID_H - 1);
    for gz in z0..=z1 {
        for gx in x0..=x1 {
            let (dx, dz) = (gx as f32 - cx, gz as f32 - cz);
            let k = 1.0 - (dx * dx + dz * dz) / (r * r);
            if k > 0.0 {
                grid[gz * GRID_W + gx] += amount * k * k;
            }
        }
    }
}

impl Leviathan {
    pub fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            speed: 1.0,
            glow_gain: 1.0,
            swell: 1.0,
            moon_azimuth: 0.26,
            wave_seed: 0.0,
            glow: Vec::new(),
            wake: Vec::new(),
            scratch: Vec::new(),
            particles: Vec::new(),
            whales: [WhaleState { last_cycle: None, spout: 0.0, emit_debt: 0.0 }; 2],
            last_t: -1.0,
            rng: 0x9e37_79b9,
        }
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / 16_777_216.0
    }

    fn reset(&mut self) {
        self.wake.fill(0.0);
        self.particles.clear();
        for whale in &mut self.whales {
            *whale = WhaleState { last_cycle: None, spout: 0.0, emit_debt: 0.0 };
        }
    }

    /// Draw one whale's light into the glow grid and stir the wake.
    fn stamp(&mut self, pose: &Pose, dt: f32) {
        let (x0, x1, z0, z1) = pose.bounds();
        let (gx0, gz0) = grid_cell(x0, z0);
        let (gx1, gz1) = grid_cell(x1, z1);
        let gx0 = gx0.max(0.0) as usize;
        let gz0 = gz0.max(0.0) as usize;
        let gx1 = (gx1.max(0.0) as usize).min(GRID_W - 1);
        let gz1 = (gz1.max(0.0) as usize).min(GRID_H - 1);

        // Distances first, on all cores, into the scratch grid.
        let rows = &mut self.scratch[gz0 * GRID_W..(gz1 + 1) * GRID_W];
        crate::parallel::par_rows(rows, GRID_W, |row_index, row| {
            let z = GRID_Z0 + ((gz0 + row_index) as f32 + 0.5) / CELLS_PER_UNIT;
            for (gx, cell) in row.iter_mut().enumerate().take(gx1 + 1).skip(gx0) {
                let x = GRID_X0 + (gx as f32 + 0.5) / CELLS_PER_UNIT;
                *cell = pose.distance([x, z]);
            }
        });

        for gz in gz0..=gz1 {
            for gx in gx0..=gx1 {
                let i = gz * GRID_W + gx;
                let sd = self.scratch[i];
                // The plankton fires where water slides over skin, so the
                // outline burns brightest; the body itself blocks the light
                // beneath it and reads as a dimmer mass with a halo.
                let light = if sd < 0.0 {
                    0.42 + 0.58 * (sd * pose.sharp * 1.3).exp()
                } else {
                    (-sd * pose.sharp * 0.55).exp()
                };
                self.glow[i] = self.glow[i].max(light * pose.bright);
                if pose.surf > 0.0 && sd.abs() < 0.7 {
                    self.wake[i] += pose.surf * dt * 2.6 * (1.0 - sd.abs() / 0.7);
                }
            }
        }

        // Flukeprints: every beat of the tail leaves a puff of light.
        let power = dt * pose.bright * pose.stir;
        for fin in &pose.fins[4..] {
            splat(&mut self.wake, fin.b[0], fin.b[1], 1.5 * pose.scale + 0.3, power * 1.5);
        }
        let tail = pose.spine[SPINE_SEGMENTS];
        splat(&mut self.wake, tail[0], tail[1], 1.3 * pose.scale + 0.3, power * 1.1);
        for i in [1, 3] {
            let tip = pose.fins[i].b;
            splat(&mut self.wake, tip[0], tip[1], 0.9 * pose.scale + 0.2, power * 0.55);
        }
    }

    /// Fade and spread the wake.
    fn settle_wake(&mut self, dt: f32) {
        let keep = (-dt / 2.4).exp();
        let spread = (dt * 1.3).min(0.2);
        self.scratch.copy_from_slice(&self.wake);
        let src = &self.scratch;
        crate::parallel::par_rows(&mut self.wake, GRID_W, |z, row| {
            if z == 0 || z == GRID_H - 1 {
                row.fill(0.0);
                return;
            }
            let i = z * GRID_W;
            row[0] = 0.0;
            row[GRID_W - 1] = 0.0;
            for x in 1..GRID_W - 1 {
                let c = src[i + x];
                let around = src[i + x - 1] + src[i + x + 1] + src[i + x - GRID_W] + src[i + x + GRID_W];
                let next = ((c + spread * (around - 4.0 * c)) * keep).min(3.0);
                // Snap to zero: denormals would make this loop crawl.
                row[x] = if next < 1e-4 { 0.0 } else { next };
            }
        });
    }

    fn breathe(&mut self, index: usize, pose: &Pose, cycle: i64, dt: f32) {
        let state = &mut self.whales[index];
        if let Some(previous) = state.last_cycle {
            if cycle > previous {
                state.spout = if index == 0 { 0.75 } else { 0.4 };
            }
        }
        state.last_cycle = Some(cycle);
        if state.spout <= 0.0 {
            return;
        }
        state.spout -= dt;
        state.emit_debt += dt * if index == 0 { 420.0 } else { 200.0 };
        let count = state.emit_debt as usize;
        state.emit_debt -= count as f32;

        let lift = pose.scale.sqrt();
        for _ in 0..count {
            if self.particles.len() >= MAX_PARTICLES {
                break;
            }
            let angle = self.random() * TAU;
            let spread = self.random().sqrt() * 1.7 * lift;
            let up = (8.0 + self.random() * 4.5) * lift;
            self.particles.push(Particle {
                pos: [pose.blowhole[0], 0.05, pose.blowhole[1]],
                vel: [
                    angle.cos() * spread + pose.heading[0] * 1.5,
                    up,
                    angle.sin() * spread + pose.heading[1] * 1.5,
                ],
                life: 1.0,
            });
        }
    }

    fn move_particles(&mut self, dt: f32) {
        let drag = (-dt * 0.7).exp();
        let wake = &mut self.wake;
        self.particles.retain_mut(|p| {
            p.vel[1] -= 9.8 * dt;
            for axis in 0..3 {
                p.vel[axis] *= drag;
                p.pos[axis] += p.vel[axis] * dt;
            }
            p.life -= dt * 0.38;
            if p.pos[1] <= 0.0 && p.vel[1] < 0.0 {
                // Each falling drop lights the sea where it lands.
                splat(wake, p.pos[0], p.pos[2], 0.8, 0.22);
                return false;
            }
            p.life > 0.0
        });
    }
}

impl Effect for Leviathan {
    fn name(&self) -> &str {
        "Leviathan"
    }

    fn init(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        if self.glow.is_empty() {
            self.glow = vec![0.0; GRID_W * GRID_H];
            self.wake = vec![0.0; GRID_W * GRID_H];
            self.scratch = vec![0.0; GRID_W * GRID_H];
        }
    }

    fn randomize_init(&mut self, rng: &mut StdRng) {
        self.moon_azimuth = rng.gen_range(-0.3..0.3);
        self.wave_seed = rng.gen_range(0.0..100.0);
        self.rng = rng.gen::<u32>() | 1;
    }

    fn update(&mut self, t: f64, dt: f64, pixels: &mut [(u8, u8, u8)]) {
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || h == 0 || self.glow.is_empty() || pixels.len() < w * h {
            return;
        }
        if t < self.last_t {
            self.reset();
        }
        self.last_t = t;

        let time = (t * self.speed) as f32;
        let dt = ((dt * self.speed) as f32).clamp(0.0, 0.1);

        // --- Simulate: whales, wake, spouts --------------------------------
        let a = PATH_START + time * PATH_RATE;
        self.settle_wake(dt);
        self.glow.fill(0.0);
        for index in 0..2 {
            let pose = Pose::new(a, time, index == 1);
            self.stamp(&pose, dt);
            let lag = if index == 1 { CALF_LAG * 2.0 + 0.45 } else { 0.0 };
            let cycle = ((2.0 * a - 0.9 - PI - lag) / TAU).floor() as i64;
            self.breathe(index, &pose, cycle, dt);
        }
        self.move_particles(dt);

        // --- Camera and light ------------------------------------------------
        let pitch = CAM_PITCH + 0.006 * (time * 0.45).sin();
        let (sp, cp) = pitch.sin_cos();
        let aspect = w as f32 / h as f32;
        let pixel_angle = 2.0 / (FOCAL * h as f32);

        let elevation = 0.085_f32;
        let moon = [
            self.moon_azimuth.sin() * elevation.cos(),
            elevation.sin(),
            self.moon_azimuth.cos() * elevation.cos(),
        ];

        let swell = self.swell as f32;
        let waves: Vec<Wave> = WAVES
            .iter()
            .map(|&(length, angle, phase)| {
                let k = TAU / length;
                let amp = length * WAVE_STEEPNESS / TAU * swell;
                Wave {
                    kx: k * angle.sin(),
                    kz: -k * angle.cos(),
                    phase: -(GRAVITY * k).sqrt() * time + phase + self.wave_seed * length,
                    slope: amp * k,
                    amp,
                    length,
                }
            })
            .collect();
        let amp_total: f32 = waves.iter().map(|wave| wave.amp).sum::<f32>().max(1e-4);

        let glow_gain = self.glow_gain as f32;
        let (glow, wake) = (&self.glow, &self.wake);

        crate::parallel::par_rows(&mut pixels[..w * h], w, |y, row| {
            let v = 1.0 - 2.0 * (y as f32 + 0.5) / h as f32;
            let dy = v * cp - FOCAL * sp;
            let dz = v * sp + FOCAL * cp;
            for (x, out) in row.iter_mut().enumerate() {
                let u = (2.0 * (x as f32 + 0.5) / w as f32 - 1.0) * aspect;
                let len = (u * u + dy * dy + dz * dz).sqrt();
                let view = [u / len, dy / len, dz / len];

                let color = if view[1] > -0.004 {
                    sky(view, moon, u, v, time, pixel_angle)
                } else {
                    let reach = CAM_HEIGHT / -dy;
                    let (px, pz) = (u * reach, dz * reach);
                    let dist = reach * len;
                    // How much sea one pixel covers along the line of sight.
                    let footprint = dist * pixel_angle / (-view[1]).max(0.05);

                    // Waves too small to resolve are not drawn; their
                    // slopes are kept as a variance that widens the moon's
                    // reflection instead, so the far glitter stays stable.
                    let (mut hx, mut hz, mut height, mut hidden) = (0.0, 0.0, 0.0, 0.0);
                    for wave in &waves {
                        let seen = smoothstep(1.5 * footprint, 4.0 * footprint, wave.length);
                        hidden += wave.slope * wave.slope * 0.5 * (1.0 - seen * seen);
                        if seen > 0.0 {
                            let (s, c) = (wave.kx * px + wave.kz * pz + wave.phase).sin_cos();
                            hx += wave.slope * wave.kx / (TAU / wave.length) * c * seen;
                            hz += wave.slope * wave.kz / (TAU / wave.length) * c * seen;
                            height += wave.amp * s * seen;
                        }
                    }
                    let crest = height / amp_total;
                    let nl = (hx * hx + hz * hz + 1.0).sqrt();
                    let n = [-hx / nl, 1.0 / nl, -hz / nl];

                    let vn = view[0] * n[0] + view[1] * n[1] + view[2] * n[2];
                    let mut refl = [
                        view[0] - 2.0 * vn * n[0],
                        view[1] - 2.0 * vn * n[1],
                        view[2] - 2.0 * vn * n[2],
                    ];
                    refl[1] = refl[1].abs();
                    let fresnel = 0.02 + 0.98 * (1.0 - (-vn).clamp(0.0, 1.0)).powi(5);

                    // Moon glitter.
                    let rm = (refl[0] * moon[0] + refl[1] * moon[1] + refl[2] * moon[2]).max(0.0);
                    let gloss = 1.0 / (1.0 / 700.0 + hidden * 0.7);
                    // Below 0.9 the sharp lobe is invisible at any gloss.
                    let sharp = if rm > 0.9 { rm.powf(gloss) * gloss * 0.03 } else { 0.0 };
                    let glitter = sharp + rm.powi(14) * 0.07;

                    // Light from below, bent by the surface.
                    let (ox, oz) = (px + n[0] * 3.5, pz + n[2] * 3.5);
                    let lit = sample(glow, ox, oz) * (1.0 + 0.35 * crest) * glow_gain;
                    let stirred = sample(wake, ox, oz) * glow_gain;

                    // Individual plankton: world-space cells that flash.
                    let cell = hash2((px * 3.0).floor() as i32, (pz * 3.0).floor() as i32);
                    let (r1, r2) = (unit(cell), unit(cell >> 16));
                    let flash = (time * (2.0 + 7.0 * r1) + TAU * r2).sin().max(0.0).powi(6);
                    let fine = if stirred > 0.002 || r2 > 0.86 {
                        let fx = (px * 3.0).rem_euclid(1.0) - 0.5;
                        let fz = (pz * 3.0).rem_euclid(1.0) - 0.5;
                        (0.5 / footprint).clamp(0.0, 1.0) * (-(fx * fx + fz * fz) * 9.0).exp() * 1.6
                    } else {
                        0.0
                    };
                    let sparks = if r1 > 0.5 { flash * fine } else { 0.0 };
                    let idle = if r2 > 0.86 { flash * fine * crest.max(0.0) * 0.1 } else { 0.0 };

                    let heat = (lit * lit).min(1.0);
                    let below = [
                        0.004 + 0.012 * crest.max(0.0)
                            + lit * (0.10 + 0.55 * heat) * 1.5
                            + stirred * 0.06
                            + (stirred * 1.6 * sparks + idle) * 0.75,
                        0.013 + 0.03 * crest.max(0.0)
                            + lit * (0.85 + 0.15 * heat) * 1.5
                            + stirred * 0.34
                            + (stirred * 1.6 * sparks + idle) * 1.0,
                        0.030 + 0.05 * crest.max(0.0)
                            + lit * (0.72 + 0.28 * heat) * 1.5
                            + stirred * 0.62
                            + (stirred * 1.6 * sparks + idle) * 1.0,
                    ];

                    let above = sky_glow(refl, moon);
                    let shine = glitter * (0.3 + 0.7 * fresnel);
                    let moonlight = [1.0, 0.93, 0.78];
                    let far = (dist / 80.0) * (dist / 80.0);
                    let haze = 1.0 - 1.0 / (1.0 + far + 0.5 * far * far);
                    let mut c = [0.0; 3];
                    for i in 0..3 {
                        let surface = fresnel * above[i] + shine * moonlight[i]
                            + (1.0 - fresnel) * below[i];
                        c[i] = surface + (HORIZON[i] - surface) * haze;
                    }
                    c
                };

                *out = (tone(color[0]), tone(color[1]), tone(color[2]));
            }
        });

        // --- Spouts ------------------------------------------------------------
        let size = h as f32 / 110.0;
        for p in &self.particles {
            let rel = [p.pos[0], p.pos[1] - CAM_HEIGHT, p.pos[2]];
            let depth = -rel[1] * sp + rel[2] * cp;
            if depth < 0.5 {
                continue;
            }
            let su = rel[0] / depth * FOCAL;
            let sv = (rel[1] * cp + rel[2] * sp) / depth * FOCAL;
            let cx = (su / aspect + 1.0) * 0.5 * w as f32;
            let cy = (1.0 - sv) * 0.5 * h as f32;
            let radius = (size * (0.55 + 11.0 / depth)).max(0.6);
            let reach = (radius * 2.0).ceil() as i32;
            let power = p.life.clamp(0.0, 1.0).sqrt() * 150.0;
            for oy in -reach..=reach {
                for ox in -reach..=reach {
                    let (sx, sy) = (cx as i32 + ox, cy as i32 + oy);
                    if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                        continue;
                    }
                    let (ddx, ddy) = (sx as f32 + 0.5 - cx, sy as f32 + 0.5 - cy);
                    let k = (-(ddx * ddx + ddy * ddy) / (radius * radius * 0.6)).exp() * power;
                    let px = &mut pixels[sy as usize * w + sx as usize];
                    px.0 = (px.0 as f32 + k * 0.62).min(255.0) as u8;
                    px.1 = (px.1 as f32 + k * 0.95).min(255.0) as u8;
                    px.2 = (px.2 as f32 + k).min(255.0) as u8;
                }
            }
        }
    }

    fn params(&self) -> Vec<ParamDesc> {
        vec![
            ParamDesc { name: "speed".to_string(), min: 0.3, max: 2.5, value: self.speed },
            ParamDesc { name: "glow".to_string(), min: 0.3, max: 2.5, value: self.glow_gain },
            ParamDesc { name: "swell".to_string(), min: 0.0, max: 2.5, value: self.swell },
        ]
    }

    fn set_param(&mut self, name: &str, value: f64) {
        match name {
            "speed" => self.speed = value,
            "glow" => self.glow_gain = value,
            "swell" => self.swell = value,
            _ => {}
        }
    }
}

const HORIZON: [f32; 3] = [0.030, 0.062, 0.115];
const ZENITH: [f32; 3] = [0.003, 0.007, 0.026];

/// Sky colour in a direction, without the moon's disc or stars: what the
/// sea reflects.
fn sky_glow(dir: [f32; 3], moon: [f32; 3]) -> [f32; 3] {
    let k = (1.0 - dir[1].clamp(0.0, 1.0)).powi(7);
    let near = (dir[0] * moon[0] + dir[1] * moon[1] + dir[2] * moon[2]).max(0.0);
    let halo = near.powi(24) * 0.10 + near.powi(160) * 0.25;
    [
        ZENITH[0] + (HORIZON[0] - ZENITH[0]) * k + halo,
        ZENITH[1] + (HORIZON[1] - ZENITH[1]) * k + halo * 0.93,
        ZENITH[2] + (HORIZON[2] - ZENITH[2]) * k + halo * 0.8,
    ]
}

fn sky(dir: [f32; 3], moon: [f32; 3], u: f32, v: f32, time: f32, pixel_angle: f32) -> [f32; 3] {
    let mut c = sky_glow(dir, moon);

    let near = dir[0] * moon[0] + dir[1] * moon[1] + dir[2] * moon[2];
    let angle = (2.0 * (1.0 - near)).max(0.0).sqrt();
    let disc = smoothstep(0.034 + pixel_angle, 0.034 - pixel_angle, angle);

    // Stars sit in a fixed lattice of screen cells, so their number does
    // not change with resolution; only their sharpness does.
    let (su, sv) = (u * 26.0, v * 26.0);
    let cell = hash2(su.floor() as i32, sv.floor() as i32 + 977);
    let (r1, r2) = (unit(cell), unit(cell >> 16));
    if r1 > 0.8 {
        let (fx, fy) = (su.fract().abs() - 0.2 - 0.6 * r2, sv.fract().abs() - 0.2 - 0.6 * unit(cell >> 8));
        let sigma = (pixel_angle * 26.0 * 0.9).max(0.07);
        let twinkle = 0.7 + 0.3 * (time * (1.0 + 3.0 * r2) + r1 * 40.0).sin();
        let star = (-(fx * fx + fy * fy) / (sigma * sigma)).exp() * (r1 - 0.8).powi(2) * 28.0 * twinkle;
        let star = star * (1.0 - disc) * smoothstep(0.0, 0.05, dir[1]);
        c[0] += star * 0.9;
        c[1] += star * 0.95;
        c[2] += star;
    }

    c[0] += disc * 1.6;
    c[1] += disc * 1.5;
    c[2] += disc * 1.25;
    c
}

/// Brightest linear value the tone curve distinguishes.
const TONE_RANGE: f32 = 4.0;
const TONE_STEPS: usize = 2048;

/// Filmic-ish curve from linear light to a display byte, tabulated: it
/// runs three times per pixel.
fn tone(c: f32) -> u8 {
    static TABLE: OnceLock<Vec<u8>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..=TONE_STEPS)
            .map(|i| {
                let c = i as f32 / TONE_STEPS as f32 * TONE_RANGE;
                ((1.0 - (-c * 1.7).exp()).powf(0.72) * 255.0) as u8
            })
            .collect()
    });
    let i = (c.clamp(0.0, TONE_RANGE) * (TONE_STEPS as f32 / TONE_RANGE)) as usize;
    table[i.min(TONE_STEPS)]
}
