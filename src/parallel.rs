//! Row-parallel rendering for effects that compute each pixel independently.

use std::sync::{Mutex, OnceLock};
use std::thread;

/// Rows handed to a worker at a time. Small, so that cheap rows (sky) and
/// expensive rows (geometry) even out across workers.
const ROWS_PER_TASK: usize = 2;
/// More threads than this stop paying for themselves at terminal resolutions.
const MAX_THREADS: usize = 8;

fn worker_count() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| {
        thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(MAX_THREADS)
    })
}

/// Call `render(y, row)` for every row of a `width`-wide buffer (pixels, or
/// any other per-cell data), spreading the rows over several threads. Each
/// row is visited exactly once; the order is unspecified, so `render` must
/// not depend on it.
pub fn par_rows<T, F>(pixels: &mut [T], width: usize, render: F)
where
    T: Send,
    F: Fn(usize, &mut [T]) + Sync,
{
    if width == 0 {
        return;
    }
    let rows = pixels.len() / width;
    let workers = worker_count().min(rows.div_ceil(ROWS_PER_TASK));

    if workers <= 1 {
        for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
            render(y, row);
        }
        return;
    }

    // A shared queue of row bands; each worker takes the next one until none
    // are left.
    let tasks = Mutex::new(pixels.chunks_mut(width * ROWS_PER_TASK).enumerate());
    let run = || loop {
        let next = tasks.lock().unwrap().next();
        let Some((task, band)) = next else { break };
        for (i, row) in band.chunks_exact_mut(width).enumerate() {
            render(task * ROWS_PER_TASK + i, row);
        }
    };

    thread::scope(|scope| {
        for _ in 1..workers {
            scope.spawn(run);
        }
        run();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visits_every_row_once_with_its_own_index() {
        for (width, height) in [(1, 1), (3, 1), (5, 2), (7, 9), (16, 33), (2, 500)] {
            let mut pixels = vec![(0u8, 0u8, 0u8); width * height];
            par_rows(&mut pixels, width, |y, row| {
                assert_eq!(row.len(), width);
                for p in row.iter_mut() {
                    p.0 += 1;
                    p.1 = (y % 256) as u8;
                }
            });
            for (i, p) in pixels.iter().enumerate() {
                assert_eq!(p.0, 1, "{}x{}: pixel {} visited once", width, height, i);
                assert_eq!(p.1, ((i / width) % 256) as u8, "row index");
            }
        }
    }

    #[test]
    fn empty_buffer_is_a_no_op() {
        par_rows::<u8, _>(&mut [], 0, |_, _| panic!("no rows"));
        par_rows::<u8, _>(&mut [], 10, |_, _| panic!("no rows"));
    }
}
