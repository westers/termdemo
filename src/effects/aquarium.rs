//! Aquarium: a living fish tank.
//!
//! Ten species share the tank. Every individual gets its own size, speed,
//! boldness, curiosity, appetite and colouring from the show's random seed,
//! and they react to each other, to food, to the toys and to the time of
//! day:
//!
//! * neon tetras school, scatter from the shark and sleep by the castle;
//! * angelfish drift as a pair and inspect the treasure chest when it opens;
//! * clownfish orbit their anemone and dive into it when threatened;
//! * the pufferfish chases and pops bubbles, and inflates near the shark;
//! * the shark patrols, lunges at the school, and avoids spines and ink;
//! * jellyfish pulse upward and sink, and sting fish that come too close;
//! * the seahorse holds on to kelp and slips behind it when the shark nears;
//! * the crab scavenges fallen food and raises its claws at passing fish;
//! * the snail grazes, and pulls into its shell when the crab comes by;
//! * the octopus leaves its amphora to explore, matches its surroundings,
//!   and inks and jets home if the shark finds it.
//!
//! Everything is drawn with the signed-distance painter in `canvas`, so
//! the tank is sharp at any resolution.

use crate::canvas::{
    cover, hash, hsv, mix, scale, sd_box, sd_capsule, sd_chain, sd_circle, sd_ellipse,
    sd_triangle, smooth_min, smoothstep, Canvas, Rgb, V2,
};
use crate::effect::{Effect, ParamDesc};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::f32::consts::{PI, TAU};

/// The tank is 100 units tall; its width follows the screen.
const TANK_H: f32 = 100.0;
const SURFACE: f32 = 5.0;
const TETRAS: usize = 9;
const MAX_BUBBLES: usize = 260;

const SAND: Rgb = [0.80, 0.70, 0.50];
const TERRACOTTA: Rgb = [0.70, 0.40, 0.26];

// Where the furniture stands, as fractions of the tank width.
const CHEST_X: f32 = 0.21;
const STONE_X: f32 = 0.46;
const ANEMONE_X: f32 = 0.58;
const CASTLE_X: f32 = 0.76;
const AMPHORA_X: f32 = 0.93;
// The toys are drawn larger than they were modelled.
const CASTLE_SIZE: f32 = 1.5;
const CHEST_SIZE: f32 = 1.6;
const AMPHORA_SIZE: f32 = 1.35;

fn sand_y(x: f32) -> f32 {
    88.0 + 2.2 * (x * 0.045 + 1.0).sin() + 1.0 * (x * 0.13).sin()
}

fn len(v: V2) -> f32 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

fn towards(from: V2, to: V2) -> V2 {
    let d = [to[0] - from[0], to[1] - from[1]];
    let l = len(d).max(1e-4);
    [d[0] / l, d[1] / l]
}

fn dist(a: V2, b: V2) -> f32 {
    len([a[0] - b[0], a[1] - b[1]])
}

fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / 16_777_216.0
}

// --- Light ------------------------------------------------------------------

/// The state of the day: how bright, how warm, and the water's colours.
struct Light {
    day: f32,
    night: f32,
    ambient: Rgb,
    top: Rgb,
    bottom: Rgb,
}

impl Light {
    /// `phase` runs 0..1 over a day: 0 midnight, 0.25 sunrise, 0.5 noon.
    fn at(phase: f32) -> Self {
        let sun = -(phase * TAU).cos();
        let day = smoothstep(-0.3, 0.3, sun);
        let warm = (-(sun / 0.28) * (sun / 0.28)).exp();
        let top = mix([0.03, 0.075, 0.21], [0.26, 0.64, 0.82], day);
        let bottom = mix([0.008, 0.02, 0.078], [0.03, 0.20, 0.40], day);
        Light {
            day,
            night: 1.0 - day,
            ambient: [
                0.38 + 0.62 * day + 0.14 * warm,
                (0.46 + 0.54 * day) * (1.0 - 0.08 * warm),
                (0.72 + 0.28 * day) * (1.0 - 0.28 * warm),
            ],
            top: [top[0] + warm * 0.55, top[1] + warm * 0.15, (top[2] - warm * 0.12).max(0.0)],
            bottom: [bottom[0] + warm * 0.14, bottom[1] + warm * 0.02, bottom[2] + warm * 0.05],
        }
    }

    fn water(&self, y: f32) -> Rgb {
        mix(self.top, self.bottom, (y / TANK_H).powf(0.8))
    }

    /// Lighting for something at depth `z` (0 = back glass, 1 = front).
    fn shade(&self, z: f32, y: f32) -> Shade {
        let dim = 1.0 - 0.28 * (y / TANK_H);
        Shade {
            ambient: scale(self.ambient, dim),
            fog: self.water(y),
            amount: (1.0 - z) * 0.5,
        }
    }
}

#[derive(Clone, Copy)]
struct Shade {
    ambient: Rgb,
    fog: Rgb,
    amount: f32,
}

impl Shade {
    /// Light a surface colour; `glow` (0..1) is how much it shines by itself.
    fn lit(&self, c: Rgb, glow: f32) -> Rgb {
        let lit = [
            c[0] * (self.ambient[0] * (1.0 - glow) + glow),
            c[1] * (self.ambient[1] * (1.0 - glow) + glow),
            c[2] * (self.ambient[2] * (1.0 - glow) + glow),
        ];
        mix(lit, self.fog, self.amount * (1.0 - glow * 0.7))
    }
}

// --- Inhabitants ------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Tetra,
    Angelfish,
    Clownfish,
    Puffer,
    Shark,
    Jellyfish,
    Seahorse,
    Crab,
    Snail,
    Octopus,
}

impl Kind {
    /// Half body length in tank units, cruising speed in units per second.
    fn build(self) -> (f32, f32) {
        match self {
            Kind::Tetra => (2.7, 14.0),
            Kind::Angelfish => (6.0, 6.0),
            Kind::Clownfish => (4.0, 9.0),
            Kind::Puffer => (4.6, 5.5),
            Kind::Shark => (17.0, 12.0),
            Kind::Jellyfish => (4.4, 1.0),
            Kind::Seahorse => (5.6, 4.5),
            Kind::Crab => (3.8, 5.0),
            Kind::Snail => (2.8, 0.9),
            Kind::Octopus => (4.6, 7.0),
        }
    }

    fn swims(self) -> bool {
        matches!(
            self,
            Kind::Tetra | Kind::Angelfish | Kind::Clownfish | Kind::Puffer | Kind::Shark
        )
    }
}

#[derive(Clone)]
struct Creature {
    kind: Kind,
    pos: V2,
    vel: V2,
    /// -1 facing left .. 1 facing right; passes through 0 while turning.
    facing: f32,
    heading: f32,
    // Traits, fixed for the creature's life.
    size: f32,
    speed: f32,
    bold: f32,
    curious: f32,
    appetite: f32,
    hue: f32,
    // State.
    hunger: f32,
    phase: f32,
    swim: f32,
    z: f32,
    home: V2,
    mode: u8,
    timer: f32,
    /// Species-specific 0..1: inflation, claw raise, retraction, alarm.
    extra: f32,
    tint: Rgb,
    target: V2,
}

struct Bubble {
    pos: V2,
    radius: f32,
    wobble: f32,
    /// Seconds since it burst; negative while it is still whole.
    popped: f32,
}

struct Food {
    pos: V2,
    flutter: f32,
    landed: f32,
}

struct Ink {
    pos: V2,
    vel: V2,
    age: f32,
    size: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum PlantKind {
    Kelp,
    Grass,
    Sword,
    Coral,
}

struct Plant {
    kind: PlantKind,
    x: f32,
    z: f32,
    height: f32,
    hue: f32,
    phase: f32,
    /// Coral only: branches relative to its base.
    twigs: Vec<(V2, V2, f32)>,
}

#[derive(Clone, Copy)]
enum Item {
    Creature(usize),
    Plant(usize),
    Castle,
    Chest,
    Amphora,
    Stone,
    Rock(usize),
    Anemone,
}

const ROCKS: [(f32, f32); 4] = [(ANEMONE_X, 7.0), (0.505, 4.0), (0.865, 5.5), (0.27, 3.6)];

pub struct Aquarium {
    width: u32,
    height: u32,
    speed: f64,
    day_length: f64,
    bubble_rate: f64,
    creatures: Vec<Creature>,
    plants: Vec<Plant>,
    bubbles: Vec<Bubble>,
    food: Vec<Food>,
    ink: Vec<Ink>,
    rng: u32,
    last_t: f64,
    next_feed: f32,
    feeding: f32,
    feed_x: f32,
    stone_debt: f32,
    chest_debt: f32,
}

impl Aquarium {
    pub fn new() -> Self {
        let mut tank = Self {
            width: 0,
            height: 0,
            speed: 1.0,
            day_length: 46.0,
            bubble_rate: 1.0,
            creatures: Vec::new(),
            plants: Vec::new(),
            bubbles: Vec::new(),
            food: Vec::new(),
            ink: Vec::new(),
            rng: 0x2545_f491,
            last_t: -1.0,
            next_feed: 5.0,
            feeding: 0.0,
            feed_x: 0.5,
            stone_debt: 0.0,
            chest_debt: 0.0,
        };
        tank.populate(&mut StdRng::seed_from_u64(7));
        tank
    }

    fn tank_width(&self) -> f32 {
        if self.height == 0 {
            return TANK_H;
        }
        (TANK_H * self.width as f32 / self.height as f32).max(20.0)
    }

    /// Stock the tank: every creature and plant gets its traits here.
    fn populate(&mut self, rng: &mut StdRng) {
        let w = self.tank_width();
        self.rng = rng.gen::<u32>() | 1;
        self.creatures.clear();
        self.bubbles.clear();
        self.food.clear();
        self.ink.clear();
        self.next_feed = 5.0;
        self.feeding = 0.0;

        let creatures = &mut self.creatures;
        let mut add = |kind: Kind, pos: V2, z: f32, rng: &mut StdRng| creatures.push(spawn(kind, pos, z, rng));

        for _ in 0..TETRAS {
            let pos = [w * rng.gen_range(0.25..0.45), rng.gen_range(30.0..50.0)];
            let z = rng.gen_range(0.45..0.8);
            add(Kind::Tetra, pos, z, rng);
        }
        for i in 0..2 {
            add(Kind::Angelfish, [w * 0.62 + i as f32 * 9.0, 34.0 + i as f32 * 6.0], 0.66 + 0.04 * i as f32, rng);
        }
        let anemone = [w * ANEMONE_X, sand_y(w * ANEMONE_X) - 15.0];
        for i in 0..2 {
            add(Kind::Clownfish, [anemone[0] + 6.0 - 12.0 * i as f32, anemone[1] - 6.0], 0.63, rng);
        }
        add(Kind::Puffer, [w * 0.4, 62.0], 0.7, rng);
        add(Kind::Shark, [w * 0.86, 30.0], 0.44, rng);
        add(Kind::Jellyfish, [w * 0.12, 50.0], 0.36, rng);
        add(Kind::Jellyfish, [w * 0.83, 66.0], 0.84, rng);
        add(Kind::Seahorse, [w * 0.39, 58.0], 0.34, rng);
        add(Kind::Crab, [w * 0.52, 0.0], 0.82, rng);
        add(Kind::Snail, [w * 0.33, 0.0], 0.86, rng);
        let den = [w * AMPHORA_X - 8.6 * AMPHORA_SIZE, sand_y(w * AMPHORA_X) - 3.4 * AMPHORA_SIZE];
        add(Kind::Octopus, den, 0.5, rng);
        for c in self.creatures.iter_mut() {
            match c.kind {
                Kind::Clownfish => c.home = anemone,
                Kind::Shark => c.timer = 7.5,
                Kind::Octopus => {
                    c.timer = 3.0;
                    c.tint = TERRACOTTA;
                }
                _ => {}
            }
        }

        self.plants.clear();
        let mut plant = |kind, x: f32, z: f32, height: f32, rng: &mut StdRng| {
            let mut twigs = Vec::new();
            if kind == PlantKind::Coral {
                grow_coral(&mut twigs, [0.0, 0.0], -PI / 2.0, height * 0.36, 1.1, 4, rng);
            }
            self.plants.push(Plant {
                kind,
                x: x + rng.gen_range(-0.012..0.012),
                z,
                height: height * rng.gen_range(0.85..1.15),
                hue: rng.gen_range(-1.0..1.0),
                phase: rng.gen_range(0.0..TAU),
                twigs,
            });
        };
        for (x, z, height) in [
            (0.05, 0.16, 58.0),
            (0.09, 0.24, 44.0),
            (0.37, 0.20, 50.0),
            (0.41, 0.28, 38.0),
            (0.655, 0.14, 62.0),
            (0.985, 0.22, 52.0),
        ] {
            plant(PlantKind::Kelp, x, z, height, rng);
        }
        for (x, z) in [(0.02, 0.9), (0.16, 0.3), (0.30, 0.93), (0.44, 0.9), (0.55, 0.32), (0.70, 0.95), (0.84, 0.92)] {
            plant(PlantKind::Grass, x, z, 9.0, rng);
        }
        plant(PlantKind::Sword, 0.665, 0.46, 17.0, rng);
        plant(PlantKind::Sword, 0.13, 0.9, 13.0, rng);
        plant(PlantKind::Coral, 0.315, 0.42, 16.0, rng);
        plant(PlantKind::Coral, 0.875, 0.6, 12.0, rng);

        // The seahorse starts on a kelp.
        let kelp = &self.plants[2];
        let grip = [kelp.x * w + 2.0, sand_y(kelp.x * w) - kelp.height * 0.55];
        if let Some(seahorse) = self.creatures.iter_mut().find(|c| c.kind == Kind::Seahorse) {
            seahorse.pos = grip;
            seahorse.home = grip;
        }
    }

    fn chest_open(time: f32) -> f32 {
        let phase = (time + 10.0).rem_euclid(13.0);
        smoothstep(0.0, 0.7, phase) * (1.0 - smoothstep(3.2, 4.0, phase))
    }

    fn emit_bubble(&mut self, pos: V2, radius: f32) {
        if self.bubbles.len() < MAX_BUBBLES {
            let wobble = random(&mut self.rng) * TAU;
            self.bubbles.push(Bubble { pos, radius, wobble, popped: -1.0 });
        }
    }

    // --- Simulation ----------------------------------------------------------

    fn step(&mut self, time: f32, dt: f32, light: &Light) {
        let w = self.tank_width();
        let open = Self::chest_open(time);

        // Bubbles from the air stone and, in bursts, from the chest.
        self.stone_debt += dt * 13.0 * self.bubble_rate as f32;
        while self.stone_debt >= 1.0 {
            self.stone_debt -= 1.0;
            let x = w * STONE_X + (random(&mut self.rng) - 0.5) * 2.0;
            let r = 0.3 + random(&mut self.rng) * 0.7;
            self.emit_bubble([x, sand_y(w * STONE_X) - 2.5], r);
        }
        self.chest_debt += dt * open * open * 30.0 * self.bubble_rate as f32;
        while self.chest_debt >= 1.0 {
            self.chest_debt -= 1.0;
            let x = w * CHEST_X + (random(&mut self.rng) - 0.5) * 7.0 * CHEST_SIZE;
            let r = 0.4 + random(&mut self.rng) * 1.1;
            self.emit_bubble([x, sand_y(w * CHEST_X) - 5.5 * CHEST_SIZE], r);
        }
        for b in &mut self.bubbles {
            if b.popped >= 0.0 {
                b.popped += dt;
                continue;
            }
            b.wobble += dt * (3.0 + b.radius * 2.0);
            b.pos[0] += b.wobble.sin() * dt * 2.2;
            b.pos[1] -= (7.0 + b.radius * 9.0) * dt;
            if b.pos[1] < SURFACE + 0.5 {
                b.popped = 0.0;
            }
        }
        self.bubbles.retain(|b| b.popped < 0.35);

        // Feeding time: flakes sprinkled on the surface.
        if time >= self.next_feed {
            self.next_feed += 15.0;
            self.feeding = 1.0;
            self.feed_x = 0.3 + random(&mut self.rng) * 0.38;
        }
        if self.feeding > 0.0 {
            self.feeding -= dt;
            if random(&mut self.rng) < dt * 17.0 {
                let x = w * self.feed_x + (random(&mut self.rng) - 0.5) * 26.0;
                let flutter = random(&mut self.rng) * TAU;
                self.food.push(Food { pos: [x, SURFACE + 1.0], flutter, landed: 0.0 });
            }
        }
        for f in &mut self.food {
            if f.landed > 0.0 {
                f.landed += dt;
                continue;
            }
            f.flutter += dt * 3.0;
            f.pos[0] += f.flutter.sin() * dt * 2.5;
            f.pos[1] += dt * (3.6 + 0.8 * (f.flutter * 0.7).cos());
            if f.pos[1] >= sand_y(f.pos[0]) - 0.6 {
                f.landed = 0.01;
            }
        }
        self.food.retain(|f| f.landed < 22.0);

        for cloud in &mut self.ink {
            cloud.age += dt;
            cloud.pos[0] += cloud.vel[0] * dt;
            cloud.pos[1] += cloud.vel[1] * dt;
            let drag = (-dt * 1.6).exp();
            cloud.vel = [cloud.vel[0] * drag, cloud.vel[1] * drag - dt * 0.4];
        }
        self.ink.retain(|cloud| cloud.age < 6.0);

        // Everyone decides what to do from a snapshot of everyone else.
        let seen: Vec<(Kind, V2, V2, f32)> =
            self.creatures.iter().map(|c| (c.kind, c.pos, c.vel, c.extra)).collect();
        let shark = seen.iter().find(|s| s.0 == Kind::Shark).map(|s| s.1);
        let crab = seen.iter().find(|s| s.0 == Kind::Crab).map(|s| s.1);
        let lead_angel = seen.iter().position(|s| s.0 == Kind::Angelfish);
        let kelps: Vec<V2> = self
            .plants
            .iter()
            .filter(|p| p.kind == PlantKind::Kelp)
            .map(|p| [p.x * w + 2.0, sand_y(p.x * w) - p.height * 0.55])
            .collect();
        let asleep = light.day < 0.3;
        let chest = [w * CHEST_X, sand_y(w * CHEST_X) - 22.0];

        let mut new_bubbles: Vec<(V2, f32)> = Vec::new();
        let mut new_ink: Vec<Ink> = Vec::new();
        let Self { creatures, food, bubbles, ink, rng, .. } = self;

        for (index, c) in creatures.iter_mut().enumerate() {
            let (half, _) = c.kind.build();
            let half = half * c.size;
            let floor = sand_y(c.pos[0]);
            let danger = shark.map(|s| dist(s, c.pos)).unwrap_or(f32::MAX);
            c.hunger = (c.hunger + dt * 0.05 * c.appetite).min(1.0);

            if c.kind.swims() {
                let mut pace = c.speed;
                // Idle: wander along a slowly turning heading.
                c.heading += (random(rng) - 0.5) * dt * 2.2;
                let (hs, hc) = c.heading.sin_cos();
                if (c.pos[0] < 16.0 && hc < 0.0) || (c.pos[0] > w - 16.0 && hc > 0.0) {
                    c.heading = PI - c.heading;
                }
                if (c.pos[1] < 18.0 && hs < 0.0) || (c.pos[1] > floor - 14.0 && hs > 0.0) {
                    c.heading = -c.heading;
                }
                let mut want = [c.heading.cos(), c.heading.sin() * 0.35];
                let mut busy = false;

                match c.kind {
                    Kind::Tetra => {
                        let goal = if asleep {
                            [w * 0.70, 73.0]
                        } else {
                            [w * (0.5 + 0.36 * (time * 0.23).sin()), 42.0 + 24.0 * (time * 0.31 + 1.0).sin()]
                        };
                        let (mut centre, mut flow, mut apart, mut n) = ([0.0; 2], [0.0; 2], [0.0; 2], 0.0);
                        for (i, other) in seen.iter().enumerate() {
                            let d = dist(other.1, c.pos);
                            if other.0 == Kind::Tetra && i != index && d < 32.0 {
                                centre = [centre[0] + other.1[0], centre[1] + other.1[1]];
                                flow = [flow[0] + other.2[0], flow[1] + other.2[1]];
                                n += 1.0;
                                if d < 5.0 {
                                    let k = 1.0 / d.max(0.3);
                                    apart = [apart[0] + (c.pos[0] - other.1[0]) * k, apart[1] + (c.pos[1] - other.1[1]) * k];
                                }
                            }
                            // Give the bigger fish some room.
                            if matches!(other.0, Kind::Angelfish | Kind::Puffer) && d < 8.0 {
                                let away = towards(other.1, c.pos);
                                apart = [apart[0] + away[0] * 1.5, apart[1] + away[1] * 1.5];
                            }
                        }
                        let to_goal = towards(c.pos, goal);
                        let pull = (dist(c.pos, goal) / 25.0).min(1.0);
                        want = [to_goal[0] * pull + apart[0] * 0.8, to_goal[1] * pull + apart[1] * 0.8];
                        if n > 0.0 {
                            let mid = [centre[0] / n, centre[1] / n];
                            let together = towards(c.pos, mid);
                            let join = (dist(c.pos, mid) / 14.0).min(1.0) * 0.7;
                            let stream = len(flow).max(1e-3);
                            want[0] += together[0] * join + flow[0] / stream * 0.5;
                            want[1] += together[1] * join + flow[1] / stream * 0.5;
                        }
                        want[0] += (time * 1.3 + c.phase * 7.0).sin() * 0.3;
                        want[1] += (time * 1.1 + c.phase * 5.0).cos() * 0.3;
                        if asleep {
                            pace *= 0.3;
                        }
                    }
                    Kind::Angelfish => {
                        pace *= if asleep { 0.5 } else { 1.0 };
                        if asleep {
                            let nook = [w * 0.64 + c.phase.sin() * 5.0, 68.0];
                            want = towards(c.pos, nook);
                            pace *= (dist(c.pos, nook) / 8.0).min(1.0);
                        } else if open > 0.4 && dist(c.pos, chest) < 90.0 * c.curious {
                            let spot = [chest[0] + c.phase.cos() * 7.0, chest[1] + c.phase.sin() * 4.0];
                            want = towards(c.pos, spot);
                            pace *= (dist(c.pos, spot) / 5.0).min(1.3);
                        } else if let Some(lead) = lead_angel.filter(|&l| l != index) {
                            // The second angelfish keeps its partner company.
                            let partner = seen[lead];
                            let side = if partner.2[0] >= 0.0 { -1.0 } else { 1.0 };
                            let spot = [partner.1[0] + side * 9.0, partner.1[1] + 5.0];
                            if dist(c.pos, spot) > 4.0 {
                                want = towards(c.pos, spot);
                                pace *= (dist(c.pos, spot) / 10.0).clamp(0.5, 1.6);
                            }
                        }
                    }
                    Kind::Clownfish => {
                        let hide = asleep || danger < 34.0;
                        c.mode = hide as u8;
                        c.z = if hide { 0.57 } else { 0.63 };
                        let spot = if hide {
                            [c.home[0] + c.phase.sin() * 1.5, c.home[1] + 3.0]
                        } else {
                            let roam = 7.0 + 9.0 * c.bold;
                            [
                                c.home[0] + (time * 0.5 + c.phase).cos() * roam,
                                c.home[1] - 5.0 + (time * 0.8 + c.phase * 2.0).sin() * roam * 0.5,
                            ]
                        };
                        want = towards(c.pos, spot);
                        pace *= (dist(c.pos, spot) / 4.0).min(if hide { 2.2 } else { 1.0 });
                        busy = hide;
                    }
                    Kind::Puffer => {
                        if danger < 26.0 {
                            c.timer = 3.5;
                        }
                        let was = c.timer;
                        c.timer -= dt;
                        if was > 0.0 && c.timer <= 0.0 {
                            for _ in 0..6 {
                                let at = [c.pos[0] + (random(rng) - 0.5) * 4.0, c.pos[1] - 2.0];
                                new_bubbles.push((at, 0.4 + random(rng) * 0.5));
                            }
                        }
                        let puffed = c.timer > 0.0;
                        c.extra += ((puffed as u8 as f32) - c.extra) * (dt * 4.0).min(1.0);
                        if puffed {
                            pace *= 0.25;
                            busy = true;
                        } else {
                            // Bubbles are irresistible.
                            let mut nearest = (38.0 * c.curious, None);
                            for (i, b) in bubbles.iter().enumerate() {
                                let d = dist(b.pos, c.pos);
                                if b.popped < 0.0 && b.pos[1] > 16.0 && d < nearest.0 {
                                    nearest = (d, Some(i));
                                }
                            }
                            if let (d, Some(i)) = nearest {
                                want = towards(c.pos, [bubbles[i].pos[0], bubbles[i].pos[1] - 3.0]);
                                pace *= 1.7;
                                busy = true;
                                if d < 3.2 * c.size {
                                    bubbles[i].popped = 0.0;
                                }
                            }
                        }
                    }
                    Kind::Shark => {
                        want[1] *= 0.6;
                        if c.pos[1] > 66.0 {
                            want[1] -= 0.6;
                        }
                        c.timer -= dt;
                        if c.mode == 0 && c.timer <= 0.0 && !asleep {
                            c.mode = 1;
                            c.timer = 2.6;
                        } else if c.mode == 1 && c.timer <= 0.0 {
                            c.mode = 0;
                            c.timer = 8.0 + random(rng) * 6.0;
                        }
                        if c.mode == 1 {
                            let prey = seen
                                .iter()
                                .filter(|s| s.0 == Kind::Tetra)
                                .min_by(|a, b| dist(a.1, c.pos).total_cmp(&dist(b.1, c.pos)));
                            if let Some(prey) = prey {
                                want = towards(c.pos, prey.1);
                                c.heading = want[1].atan2(want[0]);
                                pace *= 2.3;
                            }
                        }
                        if asleep {
                            pace *= 0.6;
                        }
                        // Spines and ink are both best avoided.
                        for other in &seen {
                            if other.0 == Kind::Puffer && other.3 > 0.4 && dist(other.1, c.pos) < 24.0 {
                                want = towards(other.1, c.pos);
                                c.heading = want[1].atan2(want[0]);
                            }
                        }
                        for cloud in ink.iter() {
                            if cloud.age < 4.0 && dist(cloud.pos, c.pos) < 20.0 {
                                want = towards(cloud.pos, c.pos);
                                c.heading = want[1].atan2(want[0]);
                                c.mode = 0;
                                c.timer = c.timer.max(5.0);
                            }
                        }
                    }
                    _ => {}
                }

                if c.kind != Kind::Shark {
                    // Jellyfish sting.
                    for other in &seen {
                        if other.0 == Kind::Jellyfish && dist(other.1, c.pos) < 9.0 {
                            let away = towards(other.1, c.pos);
                            want = [want[0] + away[0] * 2.0, want[1] + away[1] * 2.0];
                        }
                    }
                    // Food, if hungry and not otherwise occupied.
                    if c.hunger > 0.25 && !busy && !asleep {
                        let mut nearest = (55.0, None);
                        for (i, f) in food.iter().enumerate() {
                            let d = dist(f.pos, c.pos);
                            if f.landed == 0.0 && d < nearest.0 {
                                nearest = (d, Some(i));
                            }
                        }
                        if let (d, Some(i)) = nearest {
                            want = towards(c.pos, food[i].pos);
                            pace *= 1.0 + 0.5 * c.appetite;
                            if d < 2.0 + half * 0.4 {
                                food.swap_remove(i);
                                c.hunger = 0.0;
                            }
                        }
                    }
                    // The shark trumps everything; the bold wait longer.
                    let fright = 20.0 + 16.0 * (1.0 - c.bold);
                    if c.kind != Kind::Puffer && c.mode == 0 && danger < fright {
                        want = towards(shark.unwrap_or(c.pos), c.pos);
                        want[1] *= 0.6;
                        pace = c.speed * 2.1;
                        c.heading = want[1].atan2(want[0]);
                    }
                }

                // Keep off the glass, the surface and the sand.
                let edge = |d: f32| (1.0 - d / 9.0).max(0.0) * 2.5;
                want[0] += edge(c.pos[0]) - edge(w - c.pos[0]);
                want[1] += edge(c.pos[1] - SURFACE - 3.0) - edge(floor - half * 0.5 - c.pos[1]);

                let l = len(want).max(1.0);
                let goal = [want[0] / l * pace, want[1] / l * pace];
                let ease = (dt * if c.kind == Kind::Shark { 1.6 } else { 3.2 }).min(1.0);
                c.vel = [c.vel[0] + (goal[0] - c.vel[0]) * ease, c.vel[1] + (goal[1] - c.vel[1]) * ease];
                c.pos = [c.pos[0] + c.vel[0] * dt, c.pos[1] + c.vel[1] * dt];
                c.swim += dt * (2.5 + len(c.vel) * 0.7 / c.size);
            } else {
                match c.kind {
                    Kind::Jellyfish => {
                        if c.mode == 0 && c.pos[1] < 20.0 {
                            c.mode = 1;
                        } else if c.mode == 1 && c.pos[1] > 60.0 + 8.0 * c.hue {
                            c.mode = 0;
                        }
                        let beat = if c.mode == 0 { 1.5 } else { 0.5 };
                        c.phase += dt * beat * c.speed;
                        let squeeze = c.phase.sin();
                        if c.mode == 0 && squeeze > 0.55 {
                            c.vel[1] -= 24.0 * dt;
                        }
                        c.vel[1] += 4.6 * dt;
                        let drift = (time * 0.13 + c.hue * 9.0).sin() * 2.6;
                        let drag = (-dt * 1.3).exp();
                        c.vel = [c.vel[0] + (drift - c.vel[0]) * dt, c.vel[1] * drag];
                        c.pos = [(c.pos[0] + c.vel[0] * dt).clamp(8.0, w - 8.0), c.pos[1] + c.vel[1] * dt];
                        c.extra = 0.5 + 0.5 * squeeze;
                    }
                    Kind::Seahorse => {
                        c.timer -= dt;
                        if c.mode == 0 && c.timer <= 0.0 && !kelps.is_empty() {
                            c.home = kelps[(random(rng) * kelps.len() as f32) as usize % kelps.len()];
                            c.home[1] += (random(rng) - 0.5) * 12.0;
                            c.mode = 1;
                        }
                        let bob = [c.home[0] + (time * 0.6).sin(), c.home[1] + (time * 0.9 + c.phase).sin() * 1.6];
                        let far = dist(c.pos, bob);
                        if c.mode == 1 && far < 1.5 {
                            c.mode = 0;
                            c.timer = 9.0 + random(rng) * 8.0;
                        }
                        let dir = towards(c.pos, bob);
                        let pace = c.speed * (far / 3.0).min(1.0);
                        c.vel = [dir[0] * pace, dir[1] * pace];
                        c.pos = [c.pos[0] + c.vel[0] * dt, c.pos[1] + c.vel[1] * dt];
                        // Shy: slips behind the kelp when the shark is close.
                        c.z = if danger < 30.0 + 14.0 * (1.0 - c.bold) { 0.08 } else { 0.34 };
                        c.swim += dt * 9.0;
                    }
                    Kind::Crab => {
                        let night_owl = 1.0 + 0.9 * light.night;
                        let mut goal = None;
                        let mut nearest = 60.0 * night_owl;
                        for (i, f) in food.iter().enumerate() {
                            let d = (f.pos[0] - c.pos[0]).abs();
                            if f.landed > 0.0 && d < nearest {
                                nearest = d;
                                goal = Some(i);
                            }
                        }
                        if let Some(i) = goal {
                            c.target[0] = food[i].pos[0];
                            if nearest < 2.2 {
                                food.swap_remove(i);
                                c.hunger = 0.0;
                            }
                        } else {
                            c.timer -= dt;
                            if c.timer <= 0.0 || (c.target[0] - c.pos[0]).abs() < 1.0 {
                                let range = if light.night > 0.5 { w * 0.45 } else { 22.0 };
                                c.target[0] = (c.home[0] + (random(rng) - 0.5) * 2.0 * range).clamp(8.0, w - 8.0);
                                c.timer = 3.0 + random(rng) * 5.0;
                            }
                        }
                        let gap = c.target[0] - c.pos[0];
                        c.vel[0] = gap.clamp(-1.0, 1.0) * c.speed * night_owl;
                        c.pos[0] += c.vel[0] * dt;
                        c.pos[1] = sand_y(c.pos[0]) - 1.5 * half * 0.45;
                        c.swim += dt * c.vel[0].abs() * 1.6;
                        let company = seen.iter().any(|s| s.0.swims() && dist(s.1, c.pos) < 13.0);
                        c.extra += ((company as u8 as f32) - c.extra) * (dt * 5.0).min(1.0);
                    }
                    Kind::Snail => {
                        if crab.map(|p| dist(p, c.pos) < 10.0).unwrap_or(false) {
                            c.timer = 3.0;
                        }
                        c.timer -= dt;
                        let hiding = c.timer > 0.0 && c.timer <= 3.0;
                        c.extra += ((hiding as u8 as f32) - c.extra) * (dt * 3.0).min(1.0);
                        if c.pos[0] < 6.0 {
                            c.facing = 1.0;
                        } else if c.pos[0] > w - 6.0 {
                            c.facing = -1.0;
                        }
                        let dir = if c.facing >= 0.0 { 1.0 } else { -1.0 };
                        c.vel[0] = dir * c.speed * (1.0 - c.extra);
                        c.pos[0] += c.vel[0] * dt;
                        c.pos[1] = sand_y(c.pos[0]) - 0.45 * half;
                        c.facing = dir;
                    }
                    Kind::Octopus => {
                        let own = hsv(0.02 + 0.06 * c.hue, 0.75, 0.9);
                        let mut colour = own;
                        match c.mode {
                            0 => {
                                colour = TERRACOTTA;
                                c.z = 0.5;
                                c.target = c.home;
                                c.timer -= dt * (1.0 + light.night);
                                if c.timer <= 0.0 {
                                    c.mode = 1;
                                    c.timer = 15.0;
                                    c.target[0] = if open > 0.2 { w * CHEST_X + 13.0 } else { w * (0.2 + 0.6 * random(rng)) };
                                }
                            }
                            1 => {
                                c.z = 0.74;
                                colour = mix(own, SAND, 0.5 + 0.5 * (time * 0.5).sin());
                                c.timer -= dt;
                                if (c.target[0] - c.pos[0]).abs() < 2.0 {
                                    c.target[0] = w * (0.15 + 0.7 * random(rng));
                                }
                                let hop = 2.5 + 2.0 * (time * 1.3 + c.phase).sin().abs();
                                c.target[1] = sand_y(c.pos[0]) - half * 0.55 - hop;
                                if c.timer <= 0.0 {
                                    c.mode = 2;
                                    c.heading = 13.0;
                                }
                                if danger < 26.0 {
                                    // Caught in the open: ink, blanch, jet for home.
                                    for _ in 0..16 {
                                        let a = random(rng) * TAU;
                                        let v = random(rng) * 9.0;
                                        new_ink.push(Ink {
                                            pos: c.pos,
                                            vel: [a.cos() * v, a.sin() * v * 0.7],
                                            age: 0.0,
                                            size: 3.0 + random(rng) * 4.0,
                                        });
                                    }
                                    c.extra = 1.0;
                                    c.mode = 2;
                                    c.heading = 30.0;
                                }
                            }
                            _ => {
                                c.target = c.home;
                                if dist(c.pos, c.home) < 2.0 {
                                    c.mode = 0;
                                    c.timer = 6.0 + random(rng) * 6.0;
                                }
                            }
                        }
                        c.extra = (c.extra - dt * 0.35).max(0.0);
                        let colour = mix(colour, [1.0, 0.96, 0.9], c.extra);
                        c.tint = mix(c.tint, colour, dt * 1.6);
                        let pace = match c.mode {
                            0 => 6.0,
                            1 => c.speed * (1.0 + 0.5 * light.night),
                            _ => c.heading,
                        };
                        let far = dist(c.pos, c.target);
                        let dir = towards(c.pos, c.target);
                        let goal = [dir[0] * pace * (far / 2.0).min(1.0), dir[1] * pace * (far / 2.0).min(1.0)];
                        let ease = (dt * 3.0).min(1.0);
                        c.vel = [c.vel[0] + (goal[0] - c.vel[0]) * ease, c.vel[1] + (goal[1] - c.vel[1]) * ease];
                        c.pos = [c.pos[0] + c.vel[0] * dt, c.pos[1] + c.vel[1] * dt];
                        c.swim += dt * (1.5 + len(c.vel) * 0.1);
                    }
                    _ => {}
                }
            }

            if c.kind != Kind::Snail && c.vel[0].abs() > 0.4 {
                let turn = if c.vel[0] > 0.0 { 1.0 } else { -1.0 };
                c.facing += (turn - c.facing) * (dt * 6.0).min(1.0);
            }
            c.pos[0] = c.pos[0].clamp(2.0, w - 2.0);
            c.pos[1] = c.pos[1].clamp(SURFACE + 2.0, TANK_H - 2.0);
        }

        self.ink.extend(new_ink);
        for (pos, radius) in new_bubbles {
            self.emit_bubble(pos, radius);
        }
    }

    // --- Drawing ---------------------------------------------------------------

    fn draw_plant(&self, cv: &mut Canvas, plant: &Plant, time: f32, light: &Light, w: f32) {
        let x0 = plant.x * w;
        let base = [x0, sand_y(x0) + 0.8];
        let sh = light.shade(plant.z, base[1] - plant.height * 0.5);
        match plant.kind {
            PlantKind::Kelp => {
                let nodes = (plant.height / 4.0) as usize + 1;
                let stem = hsv(0.27 + 0.04 * plant.hue, 0.75, 0.38);
                let leaf = hsv(0.25 + 0.05 * plant.hue, 0.7, 0.62);
                let node = |j: usize| -> V2 {
                    let f = j as f32 / nodes as f32;
                    let sway = (time * 0.7 + plant.phase + j as f32 * 0.35).sin();
                    [x0 + sway * f.powf(1.4) * 5.0 + plant.hue * f * 4.0, base[1] - j as f32 * 4.0]
                };
                for j in 0..nodes {
                    let (a, b) = (node(j), node(j + 1));
                    tube(cv, &sh, a, b, 0.55, 0.45, stem, 0.0);
                    let side = if j % 2 == 0 { 1.0 } else { -1.0 };
                    let flutter = (time * 1.1 + plant.phase + j as f32).sin() * 0.8;
                    let tip = [b[0] + side * 3.6, b[1] - 1.6 + flutter];
                    tube(cv, &sh, b, tip, 1.0, 0.15, leaf, 0.0);
                }
            }
            PlantKind::Grass => {
                for k in 0..7 {
                    let kf = k as f32;
                    let root = [x0 + (kf - 3.0) * 0.9, base[1]];
                    let tall = plant.height * (0.6 + 0.4 * hash(k, (plant.phase * 100.0) as i32));
                    let lean = (kf - 3.0) * 0.5 + (time * 1.1 + plant.phase + kf).sin() * 1.3;
                    let mid = [root[0] + lean * 0.35, root[1] - tall * 0.55];
                    let tip = [root[0] + lean, root[1] - tall];
                    let colour = hsv(0.3 + 0.04 * plant.hue, 0.7, 0.45 + 0.05 * kf);
                    tube(cv, &sh, root, mid, 0.42, 0.3, colour, 0.0);
                    tube(cv, &sh, mid, tip, 0.3, 0.05, colour, 0.0);
                }
            }
            PlantKind::Sword => {
                for k in 0..7 {
                    let angle = (k as f32 - 3.0) * 0.3 + (time * 0.5 + k as f32 + plant.phase).sin() * 0.05;
                    let tall = plant.height * (1.0 - 0.06 * (k as f32 - 3.0).abs());
                    let dir = [angle.sin(), -angle.cos()];
                    let mid = [base[0] + dir[0] * tall * 0.5, base[1] + dir[1] * tall * 0.5];
                    let tip = [base[0] + dir[0] * tall + angle * 2.0, base[1] + dir[1] * tall + angle.abs() * 3.0];
                    let colour = hsv(0.33 + 0.03 * plant.hue, 0.72, 0.42 + 0.03 * k as f32);
                    tube(cv, &sh, base, mid, 0.4, 1.7, colour, 0.0);
                    tube(cv, &sh, mid, tip, 1.7, 0.1, colour, 0.0);
                }
            }
            PlantKind::Coral => {
                let colour = hsv(0.95 + 0.07 * plant.hue, 0.6, 0.95);
                for &(a, b, r) in &plant.twigs {
                    let (a, b) = ([base[0] + a[0], base[1] + a[1]], [base[0] + b[0], base[1] + b[1]]);
                    tube(cv, &sh, a, b, r, r * 0.75, colour, 0.12 * light.night);
                }
            }
        }
    }

    fn draw_item(&self, cv: &mut Canvas, item: Item, z: f32, time: f32, light: &Light, w: f32) {
        let px = cv.pixel();
        match item {
            Item::Creature(i) => draw_creature(cv, &self.creatures[i], time, light),
            Item::Plant(i) => self.draw_plant(cv, &self.plants[i], time, light, w),
            Item::Rock(i) => {
                let (fx, r) = ROCKS[i];
                let (x, y) = (fx * w, sand_y(fx * w) + 1.0);
                let sh = light.shade(z, y);
                cv.paint(x - r * 2.0, y - r * 1.6, x + r * 2.0, y + 1.0, |wx, wy| {
                    let p = [wx, wy];
                    let mut sd = sd_ellipse(p, [x, y - r * 0.45], r * 1.25, r * 0.95);
                    sd = smooth_min(sd, sd_circle(p, [x - r * 0.9, y - r * 0.2], r * 0.6), r * 0.4);
                    sd = smooth_min(sd, sd_circle(p, [x + r * 0.95, y - r * 0.3], r * 0.7), r * 0.4);
                    let grain = 0.8 + 0.2 * hash((wx * 1.3) as i32, (wy * 1.3) as i32);
                    let lift = 0.6 + 0.5 * ((y - wy) / (r * 1.4)).clamp(0.0, 1.0);
                    Some((sh.lit(scale([0.42, 0.40, 0.40], grain * lift), 0.0), cover(sd, px)))
                });
            }
            Item::Stone => {
                let (x, y) = (w * STONE_X, sand_y(w * STONE_X) + 0.5);
                let sh = light.shade(z, y);
                cv.paint(x - 4.0, y - 3.5, x + 4.0, y + 1.0, |wx, wy| {
                    let sd = sd_ellipse([wx, wy], [x, y - 0.8], 3.0, 1.9);
                    let holes = if hash((wx * 2.0) as i32, (wy * 2.0) as i32) > 0.8 { 0.7 } else { 1.0 };
                    Some((sh.lit(scale([0.55, 0.62, 0.72], holes), 0.0), cover(sd, px)))
                });
            }
            Item::Castle => {
                let (cx, by) = (w * CASTLE_X, sand_y(w * CASTLE_X) + 1.5);
                let sh = light.shade(z, by - 10.0);
                let lamp = light.night * (0.85 + 0.15 * (time * 7.0).sin());
                let k = CASTLE_SIZE;
                cv.paint(cx - 13.0 * k, by - 23.0 * k, cx + 13.0 * k, by, |wx, wy| {
                    let (qx, qy) = ((wx - cx) / k, (by - wy) / k);
                    let ax = qx.abs();
                    let teeth = |x: f32, pitch: f32| (x / pitch).rem_euclid(1.0) < 0.5;
                    let tower = (ax - 9.0).abs() < 3.2;
                    let solid = (ax < 8.0 && (qy < 11.0 || (qy < 12.6 && teeth(qx, 2.0))))
                        || (tower && (qy < 19.0 || (qy < 21.0 && teeth(ax - 5.8, 2.13))))
                        || (ax < 3.6 && (qy < 16.0 || (qy < 17.6 && teeth(qx + 0.6, 2.4))));
                    if !solid || qy < 0.0 {
                        return None;
                    }
                    let door = ax < 2.3 && (qy < 4.0 || sd_circle([qx, qy], [0.0, 4.0], 2.3) < 0.0);
                    let window = ((ax - 9.0).abs() < 0.9 && (qy - 13.5).abs() < 1.5)
                        || (ax < 0.9 && (qy - 11.5).abs() < 1.5);
                    if window {
                        let dark = sh.lit([0.05, 0.06, 0.09], 0.0);
                        return Some((mix(dark, [1.0, 0.74, 0.32], lamp), 1.0));
                    }
                    if door {
                        return Some((mix(sh.lit([0.03, 0.04, 0.06], 0.0), [0.5, 0.3, 0.1], lamp * 0.35), 1.0));
                    }
                    let course = (qy / 1.6).floor();
                    let brick = hash(((qx + course * 1.3) / 2.6).floor() as i32, course as i32);
                    let mortar = (qy / 1.6).rem_euclid(1.0) < 0.14
                        || ((qx + course * 1.3) / 2.6).rem_euclid(1.0) < 0.09;
                    let mut stone = scale([0.56, 0.56, 0.53], 0.78 + 0.22 * brick);
                    if mortar {
                        stone = scale(stone, 0.7);
                    }
                    let algae = smoothstep(7.0, 0.0, qy) * 0.55;
                    Some((sh.lit(mix(stone, [0.2, 0.42, 0.2], algae), 0.0), 1.0))
                });
            }
            Item::Chest => {
                let (cx, by) = (w * CHEST_X, sand_y(w * CHEST_X) + 1.2);
                let sh = light.shade(z, by - 4.0);
                let open = Self::chest_open(time);
                let (ls, lc) = (open * 1.15).sin_cos();
                let k = CHEST_SIZE;
                cv.paint(cx - 12.0 * k, by - 16.0 * k, cx + 7.0 * k, by, |wx, wy| {
                    let (qx, qy) = ((wx - cx) / k, (by - wy) / k);
                    let wood = |x: f32, y: f32| {
                        let plank = if (y / 1.5).rem_euclid(1.0) < 0.12 { 0.7 } else { 1.0 };
                        let band = (x.abs() - 3.0).abs() < 0.55 || x.abs() > 4.5;
                        if band { [0.92, 0.72, 0.22] } else { scale([0.45, 0.26, 0.11], plank) }
                    };
                    // The lid swings on a hinge at the back.
                    let (hx, hy) = (qx + 5.0, qy - 4.5);
                    let (lx, ly) = (hx * lc + hy * ls, -hx * ls + hy * lc);
                    let arch = 0.5 + 2.3 * (1.0 - ((lx - 5.0) / 5.0).powi(2)).max(0.0).sqrt();
                    if (0.0..=10.0).contains(&lx) && ly >= 0.0 && ly < arch {
                        return Some((sh.lit(wood(lx - 5.0, ly), 0.0), 1.0));
                    }
                    if qx.abs() < 5.0 && (0.0..4.5).contains(&qy) {
                        let lock = qx.abs() < 0.7 && (qy - 3.4).abs() < 0.8;
                        let c = if lock { [0.95, 0.8, 0.3] } else { wood(qx, qy) };
                        return Some((sh.lit(c, 0.0), 1.0));
                    }
                    let heap = 4.5 + 2.0 * open * (1.0 - (qx / 4.4).powi(2));
                    if open > 0.05 && qx.abs() < 4.4 && qy >= 4.5 && qy < heap {
                        let glint = hash((wx * 2.0) as i32, (wy * 2.0 + time * 3.0) as i32);
                        return Some((sh.lit(scale([1.0, 0.8, 0.22], 0.7 + 0.5 * glint), 0.6), 1.0));
                    }
                    None
                });
            }
            Item::Amphora => {
                let (ax, by) = (w * AMPHORA_X, sand_y(w * AMPHORA_X) + 1.0);
                let k = AMPHORA_SIZE;
                let cy = by - 4.4 * k;
                let px = px / k;
                let sh = light.shade(z, cy);
                cv.paint(ax - 10.0 * k, cy - 5.0 * k, ax + 9.0 * k, by, |wx, wy| {
                    let p = [(wx - ax) / k, (wy - cy) / k];
                    let mut sd = sd_ellipse(p, [1.2, 0.0], 6.4, 3.9);
                    sd = smooth_min(sd, sd_box(p, [-5.6, 0.0], 1.8, 1.9), 0.8);
                    sd = sd.min(sd_box(p, [-7.7, 0.0], 0.5, 2.5) - 0.2);
                    let a = cover(sd, px);
                    if a <= 0.0 {
                        return None;
                    }
                    let band = (p[0] - 1.0).abs() < 0.35 || (p[0] - 2.6).abs() < 0.35 || (p[0] + 0.6).abs() < 0.35;
                    let round = 1.1 - 0.5 * ((p[1] + 1.0) / 4.0).clamp(-1.0, 1.0).abs() - 0.25 * (p[1] / 4.0).max(0.0);
                    let mut c = scale(TERRACOTTA, round);
                    if band {
                        c = scale(c, 0.55);
                    }
                    if sd_ellipse(p, [-8.2, 0.0], 0.55, 1.9) < 0.0 {
                        c = [0.05, 0.03, 0.03];
                    }
                    Some((sh.lit(c, 0.0), a))
                });
            }
            Item::Anemone => {
                let x = w * ANEMONE_X;
                let foot = [x, sand_y(x) - 7.5];
                let sh = light.shade(z, foot[1]);
                tube(cv, &sh, [x, foot[1] + 3.0], foot, 2.6, 2.2, [0.55, 0.2, 0.35], 0.0);
                for k in 0..11 {
                    let kf = k as f32;
                    let angle = (kf - 5.0) * 0.21 + (time * 1.2 + kf * 0.8).sin() * 0.16;
                    let reach = 6.0 + 1.2 * (kf * 2.3).sin();
                    let mid = [foot[0] + angle.sin() * reach * 0.5, foot[1] - angle.cos() * reach * 0.5];
                    let bend = angle + (time * 1.5 + kf).sin() * 0.4;
                    let tip = [mid[0] + bend.sin() * reach * 0.55, mid[1] - bend.cos() * reach * 0.55];
                    let colour = hsv(0.92 + 0.012 * kf, 0.5, 0.95);
                    tube(cv, &sh, foot, mid, 0.7, 0.5, colour, 0.1);
                    tube(cv, &sh, mid, tip, 0.5, 0.45, colour, 0.1);
                    tube(cv, &sh, tip, tip, 0.62, 0.62, [1.0, 0.9, 0.75], 0.25 + 0.4 * light.night);
                }
            }
        }
    }
}

fn spawn(kind: Kind, pos: V2, z: f32, rng: &mut StdRng) -> Creature {
    let (_, speed) = kind.build();
    Creature {
        kind,
        pos,
        vel: [0.0, 0.0],
        facing: if rng.gen_bool(0.5) { 1.0 } else { -1.0 },
        heading: rng.gen_range(0.0..TAU),
        size: rng.gen_range(0.82..1.22),
        speed: speed * rng.gen_range(0.8..1.25),
        bold: rng.gen_range(0.0..1.0),
        curious: rng.gen_range(0.3..1.0),
        appetite: rng.gen_range(0.5..1.5),
        hue: rng.gen_range(-1.0..1.0),
        hunger: rng.gen_range(0.3..0.9),
        phase: rng.gen_range(0.0..TAU),
        swim: 0.0,
        z,
        home: pos,
        mode: 0,
        timer: rng.gen_range(2.0..7.0),
        extra: 0.0,
        tint: [0.8, 0.3, 0.3],
        target: pos,
    }
}

fn grow_coral(out: &mut Vec<(V2, V2, f32)>, from: V2, angle: f32, length: f32, radius: f32, depth: u32, rng: &mut StdRng) {
    let to = [from[0] + angle.cos() * length, from[1] + angle.sin() * length];
    out.push((from, to, radius));
    if depth == 0 {
        return;
    }
    for side in [-1.0, 1.0] {
        let spread = side * rng.gen_range(0.3..0.7);
        grow_coral(out, to, angle + spread, length * rng.gen_range(0.6..0.8), radius * 0.75, depth - 1, rng);
    }
}

/// Paint a tapered tube in tank space.
#[allow(clippy::too_many_arguments)]
fn tube(cv: &mut Canvas, sh: &Shade, a: V2, b: V2, r0: f32, r1: f32, colour: Rgb, glow: f32) {
    let r = r0.max(r1) + cv.pixel();
    let px = cv.pixel();
    let c = sh.lit(colour, glow);
    cv.paint(a[0].min(b[0]) - r, a[1].min(b[1]) - r, a[0].max(b[0]) + r, a[1].max(b[1]) + r, |wx, wy| {
        Some((c, cover(sd_capsule([wx, wy], a, b, r0, r1).0, px)))
    });
}

// --- Creature portraits -------------------------------------------------------

/// What one point of a creature looks like: colour, opacity, own glow.
type Paint = Option<(Rgb, f32, f32)>;

struct FishShape {
    height: f32,
    tail_len: f32,
    tail_h: f32,
    dorsal: f32,
    anal: f32,
    pectoral: f32,
}

/// Distances to a fish's body and fins, and the point after tail sway.
fn fish_sd(p: V2, wag: f32, s: &FishShape) -> (f32, f32, V2) {
    let rear = (-p[0] - 0.1).max(0.0);
    let q = [p[0], p[1] - wag * rear * rear * 0.6];
    let h = s.height;
    let trunk = sd_ellipse(q, [0.18, 0.0], 0.8, h);
    let stock = sd_capsule(q, [-0.3, 0.0], [-0.9, 0.0], h * 0.62, h * 0.2).0;
    let body = smooth_min(trunk, stock, 0.12);

    let root = -0.84;
    let tail = sd_triangle(q, [root, 0.0], [root - s.tail_len, -s.tail_h], [root - s.tail_len, s.tail_h])
        .max(-sd_circle(q, [root - s.tail_len * 1.35, 0.0], s.tail_h * 0.8));
    let mut fin = tail;
    if s.dorsal > 0.0 {
        fin = fin.min(sd_triangle(q, [0.4, -h * 0.7], [-0.5, -h * 0.55], [-0.4 - s.dorsal * 0.35, -h - s.dorsal]));
    }
    if s.anal > 0.0 {
        fin = fin.min(sd_triangle(q, [0.05, h * 0.7], [-0.5, h * 0.55], [-0.4 - s.anal * 0.35, h + s.anal]));
    }
    if s.pectoral > 0.0 {
        fin = fin.min(sd_triangle(q, [0.3, h * 0.5], [0.0, h * 0.6], [-0.12, h + s.pectoral]));
    }
    (body, fin, q)
}

fn eye(q: V2, at: V2, r: f32, px: f32, base: Rgb) -> Rgb {
    let d = sd_circle(q, at, r);
    if d > px {
        return base;
    }
    let white = mix(base, [1.0, 1.0, 1.0], cover(d, px));
    mix(white, [0.02, 0.02, 0.04], cover(sd_circle(q, [at[0] + r * 0.15, at[1]], r * 0.55), px))
}

fn paint_fish(c: &Creature, p: V2, px: f32) -> Paint {
    let wag = c.swim.sin() * 0.55;
    let shape = match c.kind {
        Kind::Tetra => FishShape { height: 0.27, tail_len: 0.42, tail_h: 0.3, dorsal: 0.2, anal: 0.16, pectoral: 0.0 },
        Kind::Angelfish => FishShape { height: 0.56, tail_len: 0.4, tail_h: 0.42, dorsal: 0.95, anal: 0.9, pectoral: 0.0 },
        Kind::Clownfish => FishShape { height: 0.4, tail_len: 0.3, tail_h: 0.33, dorsal: 0.16, anal: 0.14, pectoral: 0.1 },
        _ => FishShape { height: 0.2, tail_len: 0.42, tail_h: 0.42, dorsal: 0.34, anal: 0.0, pectoral: 0.3 },
    };
    let (body, fin, q) = fish_sd(p, wag, &shape);
    let a = cover(body.min(fin), px);
    if a <= 0.0 {
        return None;
    }
    let h = shape.height;
    let on_body = body <= fin.max(-px) || body < 0.0;
    let top_light = 1.08 - 0.3 * (q[1] / h).clamp(-1.0, 1.0);

    let (colour, glow, opacity) = match c.kind {
        Kind::Tetra => {
            if !on_body {
                ([0.75, 0.8, 0.8], 0.0, 0.5)
            } else if (q[1] + 0.05).abs() < 0.085 && q[0] > -0.55 {
                (hsv(0.53 + 0.05 * c.hue, 0.85, 1.0), 0.85, 1.0)
            } else if q[0] < -0.1 && q[1] > 0.0 {
                ([0.98, 0.16, 0.12], 0.45, 1.0)
            } else {
                (scale([0.62, 0.68, 0.62], top_light), 0.0, 1.0)
            }
        }
        Kind::Angelfish => {
            let silver = mix([0.9, 0.9, 0.84], hsv(0.12, 0.7, 1.0), 0.25 + 0.25 * c.hue.max(0.0));
            let bar = [0.45, 0.02, -0.42].iter().any(|b| (q[0] - b + q[1] * 0.08).abs() < 0.085);
            let base = if bar { [0.08, 0.08, 0.1] } else { silver };
            (scale(base, if on_body { top_light } else { 0.85 }), 0.0, if on_body { 1.0 } else { 0.8 })
        }
        Kind::Clownfish => {
            let orange = hsv(0.065 + 0.02 * c.hue, 0.95, 1.0);
            if !on_body {
                (if fin > -0.07 { [0.06, 0.05, 0.05] } else { orange }, 0.0, 1.0)
            } else {
                let band = [0.4, -0.08, -0.62]
                    .iter()
                    .map(|b| (q[0] - b - 0.04 * (q[1] * 9.0).sin()).abs())
                    .fold(f32::MAX, f32::min);
                let base = if band < 0.085 {
                    [1.0, 1.0, 1.0]
                } else if band < 0.125 {
                    [0.06, 0.05, 0.05]
                } else {
                    orange
                };
                (scale(base, top_light), 0.0, 1.0)
            }
        }
        _ => {
            // Shark: grey above, pale below, gill slits behind the head.
            let belly = smoothstep(-0.02, 0.07, q[1] - 0.03 * (q[0] * 3.0).sin());
            let mut base = mix([0.36, 0.43, 0.5], [0.9, 0.93, 0.94], belly);
            let gill = [0.3, 0.22, 0.14].iter().any(|g| (q[0] - g).abs() < 0.013) && q[1].abs() < 0.1;
            if gill || !on_body {
                base = scale([0.3, 0.36, 0.42], if gill { 0.6 } else { 1.0 });
            }
            (base, 0.0, 1.0)
        }
    };

    let mut colour = colour;
    if on_body {
        let eye_at = [0.66, -h * 0.25];
        let r = if c.kind == Kind::Shark { 0.035 } else { 0.1 };
        colour = if c.kind == Kind::Shark {
            mix(colour, [0.0, 0.0, 0.0], cover(sd_circle(q, eye_at, r), px))
        } else {
            eye(q, eye_at, r, px, colour)
        };
    }
    Some((colour, a * opacity, glow))
}

fn paint_puffer(c: &Creature, p: V2, px: f32) -> Paint {
    let puff = c.extra;
    let r = 0.52 + 0.36 * puff;
    let centre = [0.08, 0.0];
    let d = [p[0] - centre[0], p[1] - centre[1]];
    let angle = d[1].atan2(d[0]);
    let spike = puff * 0.2 * (angle * 9.0).cos().max(0.0).powi(5);
    let body = len(d) - r - spike;
    let wag = c.swim.sin() * 0.14;
    let root = centre[0] - r + 0.08;
    let tail = sd_triangle(p, [root, 0.0], [root - 0.42, -0.24 + wag], [root - 0.42, 0.24 + wag]);
    let flap = 0.1 + 0.05 * (c.swim * 2.0).sin();
    let fin = sd_ellipse(p, [-0.05, 0.12], 0.2, flap);
    let a = cover(body.min(tail), px);
    if a <= 0.0 {
        return None;
    }
    let tan = hsv(0.13 + 0.03 * c.hue, 0.62, 0.96);
    let mut colour = if body < tail {
        let belly = smoothstep(0.05, 0.28, d[1] / r);
        let spots = (d[0] * 13.0 / r).sin() * (d[1] * 13.0 / r + 1.0).sin() > 0.5 && d[1] < r * 0.2;
        let top = if spots { scale(tan, 0.55) } else { tan };
        let skin = mix(top, [1.0, 0.98, 0.92], belly);
        if spike > 0.03 && body > -0.05 { [1.0, 0.97, 0.85] } else { skin }
    } else {
        scale(tan, 0.8)
    };
    colour = mix(colour, scale(tan, 0.7), cover(fin, px) * 0.9);
    let eye_at = [centre[0] + r * 0.55, -r * 0.3];
    colour = eye(p, eye_at, 0.14, px, colour);
    let mouth = sd_ellipse(p, [centre[0] + r - 0.03, r * 0.15], 0.07, 0.045);
    colour = mix(colour, [0.35, 0.15, 0.1], cover(mouth, px));
    Some((colour, a, 0.0))
}

fn paint_jelly(c: &Creature, p: V2, px: f32, time: f32, night: f32) -> Paint {
    let squeeze = c.extra;
    let (rx, ry) = (1.0 - 0.18 * squeeze, 0.72 + 0.16 * squeeze);
    let colour = hsv(0.82 + 0.12 * c.hue, 0.5, 1.0);
    let glow = 0.45 + 0.5 * night;
    let dome = sd_ellipse(p, [0.0, 0.0], rx, ry);
    let scallop = 0.12 + 0.05 * (p[0] * 14.0 / rx).cos();
    if p[1] < scallop && dome < px {
        let rim = (1.0 + dome / 0.3).clamp(0.0, 1.0);
        let inner = sd_ellipse(p, [0.0, -0.05], rx * 0.5, ry * 0.45);
        let a = (0.32 + 0.5 * rim * rim + 0.25 * cover(inner, 0.2)) * cover(dome, px);
        return Some((mix(colour, [1.0, 1.0, 1.0], rim * 0.45), a, glow));
    }
    if p[1] < 0.1 || p[1] > 3.0 {
        return None;
    }
    // Trailing tentacles: thin wavy strands, frilly arms in the middle.
    let fall = p[1] - 0.1;
    let mut best = 0.0_f32;
    for k in 0..7 {
        let kf = k as f32 - 3.0;
        let arm = kf.abs() < 1.5;
        let reach = if arm { 1.5 } else { 2.3 + 0.5 * (kf * 1.7 + c.phase).sin() };
        if fall > reach {
            continue;
        }
        let sway = (fall * 3.2 - time * 2.4 + kf * 1.3 + c.phase).sin() * 0.13 * (0.4 + fall);
        let x = kf * 0.27 * rx + sway - c.vel[0] * 0.02 * fall;
        let thick = (if arm { 0.11_f32 } else { 0.035 }).max(px * 0.55);
        let fade = 1.0 - fall / reach;
        best = best.max(cover((p[0] - x).abs() - thick, px) * (0.35 + 0.5 * fade));
    }
    (best > 0.0).then_some((colour, best, glow))
}

fn paint_seahorse(c: &Creature, p: V2, px: f32) -> Paint {
    let curl = (c.swim * 0.11).sin() * 0.06;
    let body: [(V2, f32); 9] = [
        ([0.14, -0.78], 0.2),
        ([0.0, -0.52], 0.17),
        ([0.1, -0.18], 0.29),
        ([0.08, 0.12], 0.27),
        ([-0.06, 0.42], 0.17),
        ([-0.1 + curl, 0.66], 0.11),
        ([0.06 + curl, 0.86], 0.085),
        ([0.24 + curl, 0.8], 0.065),
        ([0.2 + curl, 0.66], 0.05),
    ];
    let (trunk, along) = sd_chain(p, &body);
    let snout = sd_capsule(p, [0.2, -0.76], [0.6, -0.68], 0.085, 0.06).0;
    let crown = sd_triangle(p, [0.0, -0.95], [0.2, -0.95], [0.06, -1.14]);
    let flutter = (c.swim * 3.0).sin() * 0.05;
    let fin = sd_triangle(p, [-0.14, -0.3], [-0.14, 0.1], [-0.42 + flutter, -0.12]);
    let sd = trunk.min(snout).min(crown);
    let a = cover(sd.min(fin), px);
    if a <= 0.0 {
        return None;
    }
    let base = hsv(0.12 + 0.08 * c.hue, 0.8, 1.0);
    if fin < sd {
        return Some((mix(base, [1.0, 1.0, 1.0], 0.5), a * 0.7, 0.0));
    }
    let rings = 0.82 + 0.18 * (along * 60.0).sin().signum();
    let shade = 1.0 - 0.3 * (1.0 + trunk / 0.2).clamp(0.0, 1.0);
    let colour = eye(p, [0.2, -0.82], 0.065, px, scale(base, rings * shade));
    Some((colour, a, 0.0))
}

fn paint_crab(c: &Creature, p: V2, px: f32) -> Paint {
    let x = p[0].abs();
    let side = if p[0] < 0.0 { 1.0 } else { 0.0 };
    let q = [x, p[1]];
    let shell = sd_ellipse(q, [0.0, 0.0], 0.62, 0.38);
    let mut limbs = f32::MAX;
    for k in 0..3 {
        let kf = k as f32;
        let step = (c.swim + kf * 2.1 + side * PI).sin() * 0.1;
        let knee = [0.72 + kf * 0.13, -0.05 + kf * 0.06 - step.max(0.0)];
        let foot = [0.9 + kf * 0.16 + step, 0.42];
        limbs = limbs.min(sd_capsule(q, [0.45, 0.1], knee, 0.07, 0.06).0);
        limbs = limbs.min(sd_capsule(q, knee, foot, 0.06, 0.03).0);
    }
    // Claws lift and open when someone swims by.
    let raise = c.extra;
    let elbow = [0.78, -0.2 - 0.25 * raise];
    let hand = [0.95 - 0.2 * raise, -0.48 - 0.5 * raise];
    let arm = sd_capsule(q, [0.5, -0.12], elbow, 0.09, 0.08).0.min(sd_capsule(q, elbow, hand, 0.08, 0.08).0);
    let snap = 0.5 + 0.5 * (c.swim * 0.6 + side).sin() * raise;
    let notch = sd_triangle(q, hand, [hand[0] - 0.1 - 0.2 * snap, hand[1] - 0.4], [hand[0] + 0.25, hand[1] - 0.38]);
    let claw = sd_circle(q, hand, 0.22).max(-notch);
    let stalk = sd_capsule(q, [0.2, -0.3], [0.24, -0.58], 0.035, 0.035).0;
    let sd = shell.min(limbs).min(arm).min(claw).min(stalk);
    let a = cover(sd, px);
    if a <= 0.0 {
        return None;
    }
    let red = hsv(0.02 + 0.03 * c.hue, 0.85, 0.95);
    let mut colour = if shell <= sd + 1e-4 {
        scale(red, 1.05 - 0.4 * (p[1] / 0.38).clamp(-1.0, 1.0).max(0.0) + 0.1 * (x * 16.0).sin().max(0.0))
    } else if claw <= sd + 1e-4 {
        mix(red, [1.0, 0.85, 0.7], 0.35)
    } else {
        scale(red, 0.75)
    };
    colour = mix(colour, [1.0, 1.0, 1.0], cover(sd_circle(q, [0.24, -0.62], 0.075), px));
    colour = mix(colour, [0.0, 0.0, 0.0], cover(sd_circle(q, [0.25, -0.62], 0.04), px));
    Some((colour, a, 0.0))
}

fn paint_snail(c: &Creature, p: V2, px: f32, time: f32) -> Paint {
    let out = 1.0 - c.extra;
    let foot = sd_capsule(p, [-0.75 * out - 0.1, 0.36], [0.85 * out, 0.36], 0.1, 0.15).0;
    let head = sd_circle(p, [0.8 * out, 0.22], 0.17 * out);
    let wave = (time * 1.4 + c.phase).sin() * 0.06;
    let tips = [[0.98 * out + wave, 0.22 - 0.5 * out], [0.72 * out - wave, 0.2 - 0.55 * out]];
    let mut feelers = f32::MAX;
    for tip in tips {
        feelers = feelers.min(sd_capsule(p, [0.8 * out, 0.2], tip, 0.035, 0.03).0);
    }
    let soft = if out > 0.15 { foot.min(head).min(feelers) } else { foot };
    let centre = [-0.15, -0.12];
    let shell = sd_circle(p, centre, 0.52);
    let a = cover(soft.min(shell), px);
    if a <= 0.0 {
        return None;
    }
    if shell < px * 0.5 {
        let d = [p[0] - centre[0], p[1] - centre[1]];
        let r = len(d).max(0.02);
        let spiral = ((r.ln() * 4.2 + d[1].atan2(d[0])) * 1.0).sin();
        let base = hsv(0.08 + 0.1 * c.hue, 0.6, 0.85);
        let colour = mix(scale(base, 0.5), base, smoothstep(-0.3, 0.3, spiral));
        return Some((scale(colour, 1.1 - 0.35 * (d[1] / 0.52).max(0.0)), cover(shell, px), 0.0));
    }
    let mut colour = [0.78, 0.72, 0.55];
    for tip in tips {
        colour = mix(colour, [0.05, 0.05, 0.05], cover(sd_circle(p, tip, 0.05), px) * out);
    }
    Some((colour, a, 0.0))
}

fn paint_octopus(c: &Creature, p: V2, px: f32, time: f32) -> Paint {
    // Arms trail behind when it jets, and curl about when it crawls.
    let stream = (len(c.vel) / 16.0).min(1.0);
    let mut arms = f32::MAX;
    for k in 0..6 {
        let kf = k as f32;
        let rest = (kf - 2.5) * 0.42;
        let mut at = [(kf - 2.5) * 0.22, 0.3];
        let mut chain = [(at, 0.2); 5];
        for (j, link) in chain.iter_mut().enumerate().skip(1) {
            let jf = j as f32;
            let curl = (time * 1.7 + c.phase + kf * 1.3 + jf * 0.9).sin() * (0.25 + 0.14 * jf);
            let crawl = rest + curl;
            // Angle 0 points down; streaming arms swing to the rear.
            let angle = crawl * (1.0 - stream) + (-1.35 + 0.12 * (kf - 2.5) + curl * 0.3) * stream;
            at = [at[0] + angle.sin() * 0.42, at[1] + angle.cos() * 0.42];
            *link = (at, 0.2 - 0.04 * jf);
        }
        arms = arms.min(sd_chain(p, &chain).0);
    }
    let throb = 1.0 + 0.05 * (time * 2.0 + c.phase).sin();
    let mantle = sd_ellipse(p, [-0.18, -0.55], 0.72 * throb, 0.88);
    let face = sd_ellipse(p, [0.1, 0.1], 0.62, 0.42);
    let head = smooth_min(mantle, face, 0.3);
    let sd = smooth_min(head, arms, 0.15);
    let a = cover(sd, px);
    if a <= 0.0 {
        return None;
    }
    let mottle = 0.9 + 0.1 * (p[0] * 7.0 + c.phase).sin() * (p[1] * 6.0).cos();
    let lift = if head < arms { 1.1 - 0.3 * ((p[1] + 0.5) / 0.9).clamp(-1.0, 1.0).max(0.0) } else { 0.85 };
    let mut colour = scale(c.tint, mottle * lift);
    for ex in [0.42, -0.08] {
        let at = [ex, 0.02];
        colour = mix(colour, [0.98, 0.95, 0.7], cover(sd_ellipse(p, at, 0.13, 0.11), px));
        colour = mix(colour, [0.02, 0.02, 0.03], cover(sd_box(p, at, 0.09, 0.025), px));
    }
    Some((colour, a, 0.0))
}

fn draw_creature(cv: &mut Canvas, c: &Creature, time: f32, light: &Light) {
    let (half, _) = c.kind.build();
    let mut half = half * c.size;
    if c.kind == Kind::Octopus && c.mode == 0 {
        half *= 0.8;
    }
    let extent = match c.kind {
        Kind::Jellyfish => 3.2,
        Kind::Octopus => 2.7,
        Kind::Angelfish => 1.9,
        _ => 1.6,
    } * half;
    let sh = light.shade(c.z, c.pos[1]);
    let px = cv.pixel() / half;
    let flip = if c.facing < 0.0 { -1.0 } else { 1.0 };
    let squash = c.facing.abs().max(0.3);
    let lean = if c.kind.swims() {
        (c.vel[1].atan2(c.vel[0].abs().max(0.5)) * 0.6).clamp(-0.5, 0.5)
    } else if c.kind == Kind::Seahorse {
        (c.vel[0] * 0.05).clamp(-0.3, 0.3) * flip
    } else {
        0.0
    };
    let (ls, lc) = lean.sin_cos();
    let night = light.night;

    cv.paint(c.pos[0] - extent, c.pos[1] - extent, c.pos[0] + extent, c.pos[1] + extent, |wx, wy| {
        let (dx, dy) = ((wx - c.pos[0]) * flip / half, (wy - c.pos[1]) / half);
        let p = [(dx * lc + dy * ls) / squash, -dx * ls + dy * lc];
        let (colour, a, glow) = match c.kind {
            Kind::Tetra | Kind::Angelfish | Kind::Clownfish | Kind::Shark => paint_fish(c, p, px),
            Kind::Puffer => paint_puffer(c, p, px),
            Kind::Jellyfish => paint_jelly(c, p, px, time, night),
            Kind::Seahorse => paint_seahorse(c, p, px),
            Kind::Crab => paint_crab(c, p, px),
            Kind::Snail => paint_snail(c, p, px, time),
            Kind::Octopus => paint_octopus(c, p, px, time),
        }?;
        Some((sh.lit(colour, glow), a))
    });
}

// --- The water itself ---------------------------------------------------------

fn backdrop(x: f32, y: f32, w: f32, time: f32, light: &Light) -> Rgb {
    let surface = SURFACE + 0.7 * (x * 0.12 + time * 1.4).sin() + 0.4 * (x * 0.31 - time * 2.1).sin();
    let floor = sand_y(x);
    let mut c = light.water(y);

    if y < surface {
        // Above the waterline: the bright underside of the surface.
        let c = mix(c, scale(light.ambient, 0.9), 0.3);
        let line = smoothstep(1.4, 0.0, surface - y);
        return mix(c, mix(light.top, [1.0, 1.0, 1.0], 0.7 * light.day + 0.2), line);
    }

    // Shafts of light slanting down from the surface.
    let slant = x + y * 0.55;
    let mut rays = 0.0;
    for (freq, drift, phase) in [(0.11, 0.35, 0.0), (0.23, -0.22, 2.1), (0.37, 0.5, 4.4)] {
        rays += (slant * freq + time * drift + phase).sin().max(0.0).powi(6);
    }
    let depth = (1.0 - (y - surface) / (TANK_H - surface)).max(0.0);
    let beam = rays * depth.powf(1.3) * (0.20 * light.day + 0.09 * light.night);
    c = [c[0] + beam * light.ambient[0], c[1] + beam * light.ambient[1], c[2] + beam * light.ambient[2]];

    // Rockwork far behind, almost lost in the water.
    let ridge = 70.0 - 9.0 * (x * 0.031 + 2.0).sin() - 5.0 * (x * 0.097).sin() - 2.0 * (x * 0.31).sin();
    if y > ridge {
        c = mix(c, scale(light.bottom, 0.55), 0.55 * smoothstep(0.0, 4.0, y - ridge));
    }

    if y > floor {
        let grain = hash((x * 1.7) as i32, (y * 1.7) as i32);
        let ripple = 0.5 + 0.5 * (x * 0.6 + (y - floor) * 2.2).sin();
        let pebble = if hash((x * 0.45) as i32, (y * 0.45) as i32) > 0.9 { 0.7 } else { 1.0 };
        let caustic = ((x * 0.35 + time * 0.9).sin()
            + (x * 0.23 - time * 0.6 + (time * 0.3).sin() * 2.0).sin()
            + ((x + y) * 0.5 + time * 1.3).sin())
            / 3.0;
        let sparkle = (caustic * 0.5 + 0.5).powi(4) * 0.5 * light.day;
        let sand = scale(SAND, (0.74 + 0.16 * grain + 0.1 * ripple) * pebble * (1.0 - 0.012 * (y - floor)));
        let lit = [
            sand[0] * light.ambient[0] * 0.8 + sparkle,
            sand[1] * light.ambient[1] * 0.8 + sparkle,
            sand[2] * light.ambient[2] * 0.8 + sparkle * 0.8,
        ];
        c = mix(c, lit, smoothstep(0.0, 0.8, y - floor));
    }

    // Darker towards the corners, like looking into a real tank.
    let (vx, vy) = (x / w - 0.5, y / TANK_H - 0.5);
    scale(c, 1.0 - 0.45 * (vx * vx + vy * vy))
}

impl Effect for Aquarium {
    fn name(&self) -> &str {
        "Aquarium"
    }

    fn init(&mut self, width: u32, height: u32) {
        let before = self.tank_width();
        self.width = width;
        self.height = height;
        // A resize changes the tank's width: move everyone proportionally.
        let after = self.tank_width();
        if (after - before).abs() > 0.01 {
            let k = after / before;
            for c in &mut self.creatures {
                c.pos[0] *= k;
                c.home[0] *= k;
                c.target[0] *= k;
            }
            for b in &mut self.bubbles {
                b.pos[0] *= k;
            }
            for f in &mut self.food {
                f.pos[0] *= k;
            }
            for cloud in &mut self.ink {
                cloud.pos[0] *= k;
            }
        }
    }

    fn randomize_init(&mut self, rng: &mut StdRng) {
        self.populate(rng);
    }

    fn update(&mut self, t: f64, dt: f64, pixels: &mut [(u8, u8, u8)]) {
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || h == 0 || pixels.len() < w * h {
            return;
        }
        if t < self.last_t {
            self.populate(&mut StdRng::seed_from_u64(self.rng as u64));
        }
        self.last_t = t;

        let time = (t * self.speed) as f32;
        let dt = ((dt * self.speed) as f32).clamp(0.0, 0.1);
        // The show opens just after sunrise.
        let light = Light::at((time / self.day_length as f32 + 0.27).rem_euclid(1.0));
        self.step(time, dt, &light);

        let tank_w = self.tank_width();
        let unit = h as f32 / TANK_H;
        crate::parallel::par_rows(&mut pixels[..w * h], w, |y, row| {
            let wy = (y as f32 + 0.5) / unit;
            for (x, out) in row.iter_mut().enumerate() {
                let c = backdrop((x as f32 + 0.5) / unit, wy, tank_w, time, &light);
                *out = (
                    (c[0].clamp(0.0, 1.0) * 255.0) as u8,
                    (c[1].clamp(0.0, 1.0) * 255.0) as u8,
                    (c[2].clamp(0.0, 1.0) * 255.0) as u8,
                );
            }
        });

        let mut cv = Canvas { pixels: &mut pixels[..w * h], width: w, height: h, scale: unit };
        let px = cv.pixel();

        // Everything solid, back to front.
        let mut items: Vec<(f32, Item)> = vec![
            (0.36, Item::Castle),
            (0.52, Item::Chest),
            (0.55, Item::Amphora),
            (0.5, Item::Stone),
            (0.6, Item::Anemone),
        ];
        items.extend((0..ROCKS.len()).map(|i| (0.4 + 0.04 * i as f32, Item::Rock(i))));
        items.extend(self.plants.iter().enumerate().map(|(i, p)| (p.z, Item::Plant(i))));
        items.extend(self.creatures.iter().enumerate().map(|(i, c)| (c.z, Item::Creature(i))));
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (z, item) in items {
            self.draw_item(&mut cv, item, z, time, &light, tank_w);
        }

        // Ink hangs in the water and thins out.
        for cloud in &self.ink {
            let r = cloud.size * (0.5 + cloud.age * 0.35);
            let strength = 0.75 * (1.0 - cloud.age / 6.0).max(0.0).powf(1.5);
            let at = cloud.pos;
            cv.paint(at[0] - r, at[1] - r, at[0] + r, at[1] + r, |wx, wy| {
                let d = dist([wx, wy], at) / r;
                Some(([0.02, 0.01, 0.04], (1.0 - d * d).max(0.0).powi(2) * strength))
            });
        }

        // Food flakes.
        for f in &self.food {
            let r = 0.42_f32.max(px * 0.6);
            let fade = 1.0 - smoothstep(18.0, 22.0, f.landed);
            let sh = light.shade(0.8, f.pos[1]);
            let c = sh.lit(if (f.flutter * 3.0).sin() > 0.0 { [0.95, 0.55, 0.2] } else { [0.8, 0.3, 0.15] }, 0.2);
            let at = f.pos;
            cv.paint(at[0] - r - px, at[1] - r - px, at[0] + r + px, at[1] + r + px, |wx, wy| {
                Some((c, cover(sd_circle([wx, wy], at, r), px) * fade))
            });
        }

        // Bubbles: a bright ring with a glint, or a spreading ring when popped.
        for b in &self.bubbles {
            let at = b.pos;
            let sh = light.shade(0.9, at[1]);
            let c = sh.lit([0.9, 1.0, 1.0], 0.35);
            if b.popped >= 0.0 {
                let r = b.radius + b.popped * 9.0;
                let fade = 0.7 * (1.0 - b.popped / 0.35);
                cv.paint(at[0] - r - px, at[1] - 1.0, at[0] + r + px, at[1] + 1.0, |wx, wy| {
                    let d = (dist([wx, at[1] + (wy - at[1]) * 3.0], at) - r).abs();
                    Some((c, cover(d - px * 0.5, px) * fade))
                });
                continue;
            }
            let r = b.radius;
            let line = (r * 0.22).max(px * 0.45);
            cv.paint(at[0] - r - px, at[1] - r - px, at[0] + r + px, at[1] + r + px, |wx, wy| {
                let d = dist([wx, wy], at);
                let ring = cover((d - r + line).abs() - line, px) * 0.85;
                let fill = cover(d - r, px) * 0.14;
                let glint = cover(dist([wx, wy], [at[0] - r * 0.35, at[1] - r * 0.35]) - r * 0.2, px);
                Some((c, ring.max(fill).max(glint)))
            });
        }

        // Motes drifting in the water catch the light.
        for i in 0..46 {
            let (a, b) = (hash(i, 11), hash(i, 29));
            let x = (a * tank_w + (time * 0.4 + b * TAU).sin() * 3.0).rem_euclid(tank_w);
            let y = SURFACE + 2.0 + (b * 90.0 + time * (0.6 + a)).rem_euclid(TANK_H - SURFACE - 14.0);
            let r = px * 0.6;
            let strength = 0.08 + 0.14 * light.day * hash(i, 53);
            cv.paint(x - r, y - r, x + r, y + r, |_, _| Some(([0.9, 0.95, 1.0], strength)));
        }
    }

    fn params(&self) -> Vec<ParamDesc> {
        vec![
            ParamDesc { name: "speed".to_string(), min: 0.3, max: 3.0, value: self.speed },
            ParamDesc { name: "day_length".to_string(), min: 12.0, max: 180.0, value: self.day_length },
            ParamDesc { name: "bubbles".to_string(), min: 0.0, max: 3.0, value: self.bubble_rate },
        ]
    }

    fn set_param(&mut self, name: &str, value: f64) {
        match name {
            "speed" => self.speed = value,
            "day_length" => self.day_length = value.max(1.0),
            "bubbles" => self.bubble_rate = value,
            _ => {}
        }
    }
}
