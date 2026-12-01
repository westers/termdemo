#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub enum TransitionKind {
    Cut,
    Fade,
    Dissolve,
    WipeLeft,
    WipeDown,
    /// The new scene opens as a growing circle from the centre.
    Iris,
    /// The old scene breaks into ever larger blocks, then the new one
    /// sharpens out of them.
    Pixelate,
    /// The new scene appears tile by tile in a scattered order.
    Blocks,
}

/// Largest block size, in pixels, at the midpoint of `Pixelate`.
const PIXELATE_MAX_BLOCK: f64 = 14.0;
/// Tile size, in pixels, for `Blocks`.
const BLOCK_TILE: u32 = 8;

/// Scattered but repeatable value in 0..1 for a tile position.
fn tile_order(tx: u32, ty: u32) -> f64 {
    let h = tx
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(ty.wrapping_mul(0x85EB_CA6B));
    let h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    ((h ^ (h >> 13)) & 0xFFFF) as f64 / 65536.0
}

fn lerp_color(a: (u8, u8, u8), b: (u8, u8, u8), t: f64) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let r = a.0 as f64 * (1.0 - t) + b.0 as f64 * t;
    let g = a.1 as f64 * (1.0 - t) + b.1 as f64 * t;
    let bl = a.2 as f64 * (1.0 - t) + b.2 as f64 * t;
    (r as u8, g as u8, bl as u8)
}

pub fn apply_transition(
    kind: TransitionKind,
    from: &[(u8, u8, u8)],
    to: &[(u8, u8, u8)],
    output: &mut [(u8, u8, u8)],
    width: u32,
    height: u32,
    progress: f64,
) {
    let progress = progress.clamp(0.0, 1.0);
    let len = output.len().min(from.len()).min(to.len());
    if width == 0 || len == 0 {
        return;
    }

    match kind {
        TransitionKind::Cut => {
            if progress < 0.5 {
                output[..len].copy_from_slice(&from[..len]);
            } else {
                output[..len].copy_from_slice(&to[..len]);
            }
        }
        TransitionKind::Fade => {
            // Fade out to black, then fade in from black
            let black = (0u8, 0u8, 0u8);
            if progress < 0.5 {
                let t = progress * 2.0;
                for i in 0..len {
                    output[i] = lerp_color(from[i], black, t);
                }
            } else {
                let t = (progress - 0.5) * 2.0;
                for i in 0..len {
                    output[i] = lerp_color(black, to[i], t);
                }
            }
        }
        TransitionKind::Dissolve => {
            for i in 0..len {
                output[i] = lerp_color(from[i], to[i], progress);
            }
        }
        TransitionKind::WipeLeft => {
            let threshold = (width as f64 * progress) as u32;
            for i in 0..len {
                let x = (i as u32) % width;
                output[i] = if x < threshold { to[i] } else { from[i] };
            }
        }
        TransitionKind::WipeDown => {
            let threshold = (height as f64 * progress) as u32;
            for i in 0..len {
                let y = (i as u32) / width;
                output[i] = if y < threshold { to[i] } else { from[i] };
            }
        }
        TransitionKind::Iris => {
            let cx = width as f64 / 2.0;
            let cy = height as f64 / 2.0;
            // Reaches the corners exactly when progress hits 1
            let radius = (cx * cx + cy * cy).sqrt() * progress;
            let radius_sq = radius * radius;
            for i in 0..len {
                let dx = (i as u32 % width) as f64 + 0.5 - cx;
                let dy = (i as u32 / width) as f64 + 0.5 - cy;
                output[i] = if dx * dx + dy * dy < radius_sq { to[i] } else { from[i] };
            }
        }
        TransitionKind::Pixelate => {
            // Block size rises to the midpoint and falls back to one pixel;
            // the source switches from old to new at the midpoint, where
            // the blocks are coarsest and the swap is least visible.
            let coarseness = 1.0 - (progress * 2.0 - 1.0).abs();
            let block = (1.0 + coarseness * (PIXELATE_MAX_BLOCK - 1.0)).round() as u32;
            let source = if progress < 0.5 { from } else { to };
            for i in 0..len {
                let x = i as u32 % width;
                let y = i as u32 / width;
                // Sample the centre of the block this pixel falls in
                let sx = (x / block * block + block / 2).min(width - 1);
                let sy = (y / block * block + block / 2).min(height.saturating_sub(1));
                let si = (sy * width + sx) as usize;
                output[i] = if si < len { source[si] } else { source[i] };
            }
        }
        TransitionKind::Blocks => {
            for i in 0..len {
                let tx = (i as u32 % width) / BLOCK_TILE;
                let ty = (i as u32 / width) / BLOCK_TILE;
                output[i] = if tile_order(tx, ty) < progress { to[i] } else { from[i] };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [TransitionKind; 8] = [
        TransitionKind::Cut,
        TransitionKind::Fade,
        TransitionKind::Dissolve,
        TransitionKind::WipeLeft,
        TransitionKind::WipeDown,
        TransitionKind::Iris,
        TransitionKind::Pixelate,
        TransitionKind::Blocks,
    ];

    fn run(kind: TransitionKind, width: u32, height: u32, progress: f64) -> Vec<(u8, u8, u8)> {
        let len = (width * height) as usize;
        let from = vec![(200, 10, 10); len];
        let to = vec![(10, 10, 200); len];
        let mut out = vec![(0, 0, 0); len];
        apply_transition(kind, &from, &to, &mut out, width, height, progress);
        out
    }

    /// Every transition must start on the old scene and end on the new one,
    /// or the hand-over to normal rendering shows as a jump.
    #[test]
    fn starts_on_old_scene_and_ends_on_new() {
        for kind in KINDS {
            for (w, h) in [(1, 1), (1, 2), (7, 3), (80, 48), (33, 90)] {
                let start = run(kind, w, h, 0.0);
                assert!(
                    start.iter().all(|&p| p == (200, 10, 10)),
                    "{:?} at {}x{}: progress 0 is not the old scene",
                    kind, w, h
                );
                let end = run(kind, w, h, 1.0);
                assert!(
                    end.iter().all(|&p| p == (10, 10, 200)),
                    "{:?} at {}x{}: progress 1 is not the new scene",
                    kind, w, h
                );
            }
        }
    }

    #[test]
    fn midway_does_not_panic_at_any_size() {
        for kind in KINDS {
            for (w, h) in [(1, 1), (2, 1), (1, 9), (5, 5), (300, 4)] {
                for step in 0..=20 {
                    run(kind, w, h, step as f64 / 20.0);
                }
            }
        }
    }

    const OLD: (u8, u8, u8) = (200, 10, 10);
    const NEW: (u8, u8, u8) = (10, 10, 200);

    /// Halfway through, the transitions that reveal the new scene region by
    /// region must be showing a substantial share of each scene, with no
    /// pixel that belongs to neither.
    #[test]
    fn reveal_transitions_show_both_scenes_midway() {
        for kind in [
            TransitionKind::WipeLeft,
            TransitionKind::WipeDown,
            TransitionKind::Iris,
            TransitionKind::Blocks,
        ] {
            for (w, h) in [(80, 48), (160, 90), (211, 67)] {
                let out = run(kind, w, h, 0.5);
                let new = out.iter().filter(|&&p| p == NEW).count() as f64 / out.len() as f64;
                let old = out.iter().filter(|&&p| p == OLD).count() as f64 / out.len() as f64;
                assert!(
                    (old + new - 1.0).abs() < 1e-9,
                    "{:?} at {}x{}: pixel from neither scene",
                    kind, w, h
                );
                assert!(
                    (0.2..=0.8).contains(&new),
                    "{:?} at {}x{}: {:.0}% new scene at the midpoint",
                    kind, w, h, new * 100.0
                );
            }
        }
    }

    /// A pixel that has switched to the new scene must not switch back, or
    /// the transition flickers.
    #[test]
    fn reveal_transitions_never_go_backwards() {
        for kind in [
            TransitionKind::WipeLeft,
            TransitionKind::WipeDown,
            TransitionKind::Iris,
            TransitionKind::Blocks,
        ] {
            let mut previous = run(kind, 97, 54, 0.0);
            for step in 1..=50 {
                let current = run(kind, 97, 54, step as f64 / 50.0);
                for (i, (&was, &now)) in previous.iter().zip(&current).enumerate() {
                    assert!(
                        !(was == NEW && now == OLD),
                        "{:?}: pixel {} reverted at step {}",
                        kind, i, step
                    );
                }
                previous = current;
            }
        }
    }

    /// Pixelate shows coarse blocks of the old scene before the midpoint and
    /// of the new scene after it, and never invents a colour.
    #[test]
    fn pixelate_coarsens_then_sharpens() {
        let (w, h) = (96u32, 54u32);
        let len = (w * h) as usize;
        // Every pixel distinct, and the two scenes share no colour
        let from: Vec<_> = (0..len).map(|i| ((i % 256) as u8, (i / 256) as u8, 0)).collect();
        let to: Vec<_> = (0..len).map(|i| ((i % 256) as u8, (i / 256) as u8, 255)).collect();
        let distinct = |progress: f64, expect_blue: u8| {
            let mut out = vec![(0, 0, 0); len];
            apply_transition(TransitionKind::Pixelate, &from, &to, &mut out, w, h, progress);
            assert!(
                out.iter().all(|p| p.2 == expect_blue),
                "progress {}: wrong source scene",
                progress
            );
            out.iter().collect::<std::collections::HashSet<_>>().len()
        };

        let near_start = distinct(0.05, 0);
        let quarter = distinct(0.25, 0);
        let before_mid = distinct(0.49, 0);
        let after_mid = distinct(0.51, 255);
        let three_quarters = distinct(0.75, 255);
        assert!(near_start > quarter && quarter > before_mid, "blocks grow toward the midpoint");
        assert!(after_mid < three_quarters, "blocks shrink after the midpoint");
        assert!(before_mid < len / 100, "blocks are coarse at the midpoint");
    }

    /// Fade passes through black; Dissolve is an even mix.
    #[test]
    fn blend_transitions_midpoints() {
        assert!(run(TransitionKind::Fade, 40, 20, 0.5).iter().all(|&p| p == (0, 0, 0)));
        assert!(run(TransitionKind::Dissolve, 40, 20, 0.5).iter().all(|&p| p == (105, 10, 105)));
    }

    #[test]
    fn empty_buffers_are_a_no_op() {
        for kind in KINDS {
            apply_transition(kind, &[], &[], &mut [], 0, 0, 0.5);
        }
    }
}
