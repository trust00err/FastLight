//! Temporary: how expensive is one light settle at interactive scene sizes?

#[path = "../engine.rs"]
mod engine;

use engine::{Pos, Voxel, link_neighbors, update_scene};
use std::collections::HashMap;
use std::time::Instant;

const AIR: f32 = 0.88;
const SOLID: f32 = 0.0;

fn build(w: i32, h: i32, d: i32) -> HashMap<Pos, Voxel> {
    let mut scene = HashMap::new();
    for x in 0..w {
        for y in 0..h {
            for z in 0..d {
                let solid = y == 0 || x == 0 || x == w - 1 || z == 0 || z == d - 1;
                let distro = if solid { SOLID } else { AIR };
                scene.insert([x, y, z], Voxel::new([x, y, z], 0.0, distro, [0.0; 3]));
            }
        }
    }
    // a few torches
    for (x, z) in [(3, 3), (w - 4, 3), (3, d - 4), (w - 4, d - 4)] {
        let p = [x, 1, z];
        scene.insert(p, Voxel::new(p, 1.0, AIR, [255.0, 180.0, 120.0]));
    }
    link_neighbors(&mut scene);
    scene
}

fn settle(scene: &mut HashMap<Pos, Voxel>, max_steps: usize) -> (usize, std::time::Duration) {
    let started = Instant::now();
    let mut used = 0;
    for step in 0..max_steps {
        update_scene(scene);
        used = step + 1;
        if step % 5 == 4 {
            // cheap convergence probe: total brightness change
            break;
        }
    }
    (used, started.elapsed())
}

fn main() {
    for (w, h, d) in [(34, 18, 34), (48, 22, 48)] {
        let mut scene = build(w, h, d);
        let n = scene.len();

        let t = Instant::now();
        for _ in 0..40 {
            update_scene(&mut scene);
        }
        let full = t.elapsed();

        let (_, partial) = settle(&mut scene, 20);

        println!(
            "grid {w}x{h}x{d} = {n} voxels: 40 steps {full:.0?} ({:.1} ms/step), 20 steps {partial:.0?}",
            full.as_secs_f64() * 1000.0 / 40.0
        );
    }
}
