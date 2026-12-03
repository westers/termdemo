//! The running order: every effect, its duration and its transition.

use crate::effects::apollonian::Apollonian;
use crate::effects::aquarium::Aquarium;
use crate::effects::attractor::Attractor;
use crate::effects::aurora::Aurora;
use crate::effects::boids::Boids;
use crate::effects::boingball::BoingBall;
use crate::effects::bumpmapping::BumpMapping;
use crate::effects::cellular::CellularAutomata;
use crate::effects::chrome::Chrome;
use crate::effects::clothsim::ClothSim;
use crate::effects::copperbars::CopperBars;
use crate::effects::copperflag::CopperFlag;
use crate::effects::cubefield::CubeField;
use crate::effects::dotsphere::DotSphere;
use crate::effects::dottunnel::DotTunnel;
use crate::effects::filledvector::FilledVector;
use crate::effects::fire::Fire;
use crate::effects::fireworks::Fireworks;
use crate::effects::flowfield::FlowField;
use crate::effects::fluidsim::FluidSim;
use crate::effects::fountain::Fountain;
use crate::effects::fractalzoom::FractalZoom;
use crate::effects::galaxy::Galaxy;
use crate::effects::gameoflife::GameOfLife;
use crate::effects::glenz::Glenz;
use crate::effects::interference::Interference;
use crate::effects::julia::Julia;
use crate::effects::kaleidoscope::Kaleidoscope;
use crate::effects::kefrensbars::KefrensBars;
use crate::effects::kleinbottle::KleinBottle;
use crate::effects::lavalamp::LavaLamp;
use crate::effects::lens::Lens;
use crate::effects::leviathan::Leviathan;
use crate::effects::lightning::Lightning;
use crate::effects::lissajous::Lissajous3D;
use crate::effects::lsystem::LSystem;
use crate::effects::matrix::Matrix;
use crate::effects::metaballs::Metaballs;
use crate::effects::moire::Moire;
use crate::effects::morph::Morph;
use crate::effects::neon::Neon;
use crate::effects::oscilloscope::Oscilloscope;
use crate::effects::parallax::Parallax;
use crate::effects::pendulum::PendulumWave;
use crate::effects::phong::Phong;
use crate::effects::pixelsort::PixelSort;
use crate::effects::plasma::Plasma;
use crate::effects::rain::Rain;
use crate::effects::rasterbars::RasterBars;
use crate::effects::raymarcher::Raymarcher;
use crate::effects::reaction::ReactionDiffusion;
use crate::effects::rotozoom::Rotozoom;
use crate::effects::scroller::Scroller;
use crate::effects::shadebobs::Shadebobs;
use crate::effects::sierpinski::Sierpinski;
use crate::effects::sinescroller::SineScroller;
use crate::effects::snowfall::Snowfall;
use crate::effects::spirograph::Spirograph;
use crate::effects::starfield::Starfield;
use crate::effects::terrain::Terrain;
use crate::effects::torusknot::TorusKnot;
use crate::effects::truchet::Truchet;
use crate::effects::tunnel::Tunnel;
use crate::effects::twister::Twister;
use crate::effects::voronoi::Voronoi;
use crate::effects::voxel::VoxelLandscape;
use crate::effects::water::Water;
use crate::effects::wireframe::Wireframe;
use crate::effects::wobbler::Wobbler;
use crate::effects::wolfenstein::Wolfenstein;
use crate::scene::Scene;
use crate::transition::TransitionKind;

/// Text of the closing scroller. The leading number must equal the number
/// of scenes; `tests::effect_counts_agree` checks it.
pub const FINALE_TEXT: &str =
    "70 EFFECTS IN YOUR TERMINAL *** TERMDEMO *** GREETS TO ALL DEMOSCENERS!   ";

pub fn build_scenes() -> Vec<Scene> {
    vec![
        // ACT 1 — Classic Patterns
        Scene::new(Box::new(Plasma::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(CopperBars::new()))
            .with_duration(10.0)
            .with_transition(TransitionKind::WipeDown, 1.5),
        Scene::new(Box::new(Moire::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Iris, 1.5),
        Scene::new(Box::new(Shadebobs::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(RasterBars::new()))
            .with_duration(10.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(Kaleidoscope::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(KefrensBars::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(Truchet::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Iris, 1.5),
        Scene::new(Box::new(CopperFlag::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(Interference::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        // ACT 2 — Heat & Motion
        Scene::new(Box::new(Fire::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::WipeDown, 1.5),
        Scene::new(Box::new(Tunnel::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(Twister::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(Lightning::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(DotTunnel::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(Rotozoom::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Iris, 1.5),
        Scene::new(Box::new(LavaLamp::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        // ACT 3 — 3D Geometry
        Scene::new(Box::new(Starfield::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(DotSphere::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(FilledVector::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(Galaxy::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 2.0),
        Scene::new(Box::new(Phong::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Iris, 1.5),
        Scene::new(Box::new(Lissajous3D::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(BoingBall::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(Glenz::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(CubeField::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(TorusKnot::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 2.0),
        Scene::new(Box::new(Terrain::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Iris, 2.0),
        Scene::new(Box::new(Morph::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(Chrome::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(Wireframe::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(Wolfenstein::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(KleinBottle::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(Raymarcher::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 2.0),
        Scene::new(Box::new(VoxelLandscape::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Iris, 2.0),
        // ACT 4 — Fractals
        Scene::new(Box::new(Julia::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 2.0),
        Scene::new(Box::new(FractalZoom::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Pixelate, 2.0),
        Scene::new(Box::new(Sierpinski::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Blocks, 2.0),
        Scene::new(Box::new(Apollonian::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 2.0),
        Scene::new(Box::new(Attractor::new()))
            .with_duration(16.0)
            .with_transition(TransitionKind::Iris, 2.0),
        // ACT 5 — Simulations
        Scene::new(Box::new(Metaballs::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(Voronoi::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(CellularAutomata::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(FluidSim::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(ClothSim::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(ReactionDiffusion::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Iris, 1.5),
        Scene::new(Box::new(Fountain::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(Boids::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(Water::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(GameOfLife::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(Aquarium::new()))
            .with_duration(36.0)
            .with_transition(TransitionKind::Dissolve, 2.0),
        // ACT 6 — Natural / Atmospheric
        Scene::new(Box::new(Aurora::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Fade, 2.0),
        Scene::new(Box::new(Rain::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(Parallax::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Iris, 2.0),
        Scene::new(Box::new(Snowfall::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(LSystem::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(Neon::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(Leviathan::new()))
            .with_duration(22.0)
            .with_transition(TransitionKind::Fade, 2.5),
        // ACT 7 — Retro / Text
        Scene::new(Box::new(Lens::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(BumpMapping::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(SineScroller::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Iris, 1.5),
        Scene::new(Box::new(Oscilloscope::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(PendulumWave::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Pixelate, 1.5),
        Scene::new(Box::new(Spirograph::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Fade, 1.5),
        Scene::new(Box::new(FlowField::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Blocks, 1.5),
        Scene::new(Box::new(PixelSort::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Dissolve, 1.5),
        Scene::new(Box::new(Matrix::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Fade, 2.0),
        Scene::new(Box::new(Wobbler::new()))
            .with_duration(12.0)
            .with_transition(TransitionKind::Iris, 1.5),
        // FINALE
        Scene::new(Box::new(Fireworks::new()))
            .with_duration(14.0)
            .with_transition(TransitionKind::Fade, 2.0),
        Scene::new(Box::new(Scroller::new(FINALE_TEXT)))
            .with_duration(16.0)
            .with_transition(TransitionKind::WipeLeft, 2.0),
    ]
}

/// Reduce a name to lowercase alphanumerics so "Dot Tunnel", "dot-tunnel"
/// and "dottunnel" all compare equal.
fn normalize_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Resolve a user-supplied effect selector to a scene index. Accepts a
/// 1-based number, an exact name, or an unambiguous part of a name.
pub fn find_scene(scenes: &[Scene], query: &str) -> Result<usize, String> {
    if let Ok(n) = query.parse::<usize>() {
        return if (1..=scenes.len()).contains(&n) {
            Ok(n - 1)
        } else {
            Err(format!("effect number must be 1-{}, got {}", scenes.len(), n))
        };
    }

    let wanted = normalize_name(query);
    if wanted.is_empty() {
        return Err(format!("unknown effect '{}'", query));
    }
    let names: Vec<String> = scenes
        .iter()
        .map(|s| normalize_name(s.effect.name()))
        .collect();

    if let Some(i) = names.iter().position(|n| *n == wanted) {
        return Ok(i);
    }
    let partial: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, n)| n.contains(&wanted))
        .map(|(i, _)| i)
        .collect();
    match partial.as_slice() {
        [i] => Ok(*i),
        [] => Err(format!(
            "unknown effect '{}' (run with --list to see them all)",
            query
        )),
        many => Err(format!(
            "'{}' matches several effects: {}",
            query,
            many.iter()
                .map(|&i| scenes[i].effect.name())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    const DT: f64 = 1.0 / 60.0;

    /// Init one scene at the given size and run it for `frames` frames.
    fn run_scene(scene: &mut Scene, width: u32, height: u32, frames: usize) -> Vec<(u8, u8, u8)> {
        let mut rng = StdRng::seed_from_u64(42);
        let mut pixels = vec![(0, 0, 0); (width * height) as usize];
        scene.effect.init(width, height);
        scene.effect.randomize_init(&mut rng);
        for frame in 1..=frames {
            scene.effect.update(frame as f64 * DT, DT, &mut pixels);
        }
        pixels
    }

    /// The count is repeated in several places (see CLAUDE.md); they must agree.
    #[test]
    fn effect_counts_agree() {
        let scenes = build_scenes().len();

        let finale: usize = FINALE_TEXT
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .expect("FINALE_TEXT starts with the effect count");
        assert_eq!(finale, scenes, "count in FINALE_TEXT");

        let readme = include_str!("../README.md");
        let intro: usize = readme
            .split(" real-time visual effects")
            .next()
            .and_then(|before| before.split_whitespace().last())
            .and_then(|n| n.parse().ok())
            .expect("README intro states the effect count");
        assert_eq!(intro, scenes, "count in the README intro");

        let sections = readme.lines().filter(|l| l.starts_with("#### ")).count();
        assert_eq!(sections, scenes, "'#### N. Name' sections in the README");

        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/effects");
        let files = std::fs::read_dir(dir)
            .expect("src/effects is readable")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".rs") && name != "mod.rs")
            .count();
        assert_eq!(files, scenes, "files in src/effects (excluding mod.rs)");
    }

    #[test]
    fn every_effect_is_selectable_by_name_and_number() {
        let scenes = build_scenes();
        for (i, scene) in scenes.iter().enumerate() {
            let name = scene.effect.name();
            assert_eq!(find_scene(&scenes, name), Ok(i), "by name: {}", name);
            assert_eq!(find_scene(&scenes, &(i + 1).to_string()), Ok(i));
        }
    }

    #[test]
    fn find_scene_matches_loosely_and_rejects_bad_input() {
        let scenes = build_scenes();
        let dot_tunnel = find_scene(&scenes, "Dot Tunnel").unwrap();
        assert_eq!(find_scene(&scenes, "dot-tunnel"), Ok(dot_tunnel));
        assert_eq!(find_scene(&scenes, "DOTTUN"), Ok(dot_tunnel));
        // An exact name wins even when it is part of another name.
        assert_ne!(find_scene(&scenes, "tunnel"), Ok(dot_tunnel));

        assert!(find_scene(&scenes, "0").is_err());
        assert!(find_scene(&scenes, &(scenes.len() + 1).to_string()).is_err());
        assert!(find_scene(&scenes, "no-such-effect").is_err());
        assert!(find_scene(&scenes, "").is_err());
        assert!(find_scene(&scenes, "bars").is_err(), "ambiguous");
    }

    /// Terminals get resized to anything, including a few cells; no effect
    /// may panic (index out of range, empty random range, overflow, ...).
    #[test]
    fn effects_survive_any_size() {
        let sizes = [(1, 2), (2, 2), (3, 4), (7, 6), (9, 10), (20, 10), (300, 8), (4, 120), (80, 48)];
        for mut scene in build_scenes() {
            for (width, height) in sizes {
                let name = scene.effect.name().to_string();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_scene(&mut scene, width, height, 20);
                }));
                assert!(result.is_ok(), "{} panicked at {}x{}", name, width, height);
            }
        }
    }

    /// Catches an effect that runs but leaves the frame flat. The bar is low
    /// on purpose: some effects are dim between events (Lightning), so this
    /// cannot tell "quiet" from "dead". Simulations that can die out need a
    /// test of their own state, as Reaction-Diffusion has.
    #[test]
    fn effects_draw_something() {
        // Smallest acceptable gap between the lowest and highest value.
        const MIN_CONTRAST: u8 = 8;

        let mut blank = Vec::new();
        for mut scene in build_scenes() {
            let pixels = run_scene(&mut scene, 80, 48, 240);
            // Widest spread in any one colour channel. (Brightness alone
            // would reject effects like Plasma that vary only in hue.)
            let spread = [|p: &(u8, u8, u8)| p.0, |p: &(u8, u8, u8)| p.1, |p: &(u8, u8, u8)| p.2]
                .iter()
                .map(|channel| {
                    let low = pixels.iter().map(channel).min().unwrap();
                    let high = pixels.iter().map(channel).max().unwrap();
                    high - low
                })
                .max()
                .unwrap();
            if spread < MIN_CONTRAST {
                blank.push(format!("{} (spread {})", scene.effect.name(), spread));
            }
        }
        assert!(blank.is_empty(), "flat frame after 4 s: {}", blank.join(", "));
    }
}
