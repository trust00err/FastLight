//! Prototype: additive (energy-conserving) light transport, to compare with the
//! current `max` model. Temporary, deleted after the experiment.

use std::collections::HashMap;

const N: i32 = 41;
const AIR_DISTRO: f32 = 0.86;

type P = [i32; 3];

fn neighbors(p: P) -> Vec<P> {
    let mut out = Vec::with_capacity(6);
    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
        let q = [p[0] + dx, p[1] + dy, p[2] + dz];
        if q[0] >= 0 && q[0] < N && q[1] >= 0 && q[1] < N && q[2] >= 0 && q[2] < N {
            out.push(q);
        }
    }
    out
}

/// Additive transport: L = E + distro * mean(neighbours).
///
/// `mean` is what keeps it stable: the neighbour operator has spectral radius 1,
/// so with `distro < 1` the iteration converges. Summing instead of averaging
/// would multiply by 6 each step and blow up in four iterations.
fn solve_additive(emitters: &[(P, [f32; 3])], steps: usize) -> HashMap<P, [f32; 3]> {
    let mut field: HashMap<P, [f32; 3]> = HashMap::new();
    let mut own: HashMap<P, [f32; 3]> = HashMap::new();
    let mut adj: HashMap<P, Vec<P>> = HashMap::new();

    for x in 0..N {
        for y in 0..N {
            for z in 0..N {
                let p = [x, y, z];
                // Half the volume is rock: it absorbs almost everything.
                let rock = (x + y + z) % 7 == 0;
                let distro = if rock { 0.10 } else { AIR_DISTRO };
                let _ = distro;
                adj.insert(p, neighbors(p));
                field.insert(p, [0.0; 3]);
                own.insert(p, [0.0; 3]);
            }
        }
    }

    for (p, c) in emitters {
        own.insert(*p, *c);
    }

    for step in 0..steps {
        let mut next = field.clone();
        let mut delta = 0.0f32;

        for (&p, value) in field.iter() {
            let ns = &adj[&p];
            let rock = (p[0] + p[1] + p[2]) % 7 == 0;
            let distro = if rock { 0.10 } else { AIR_DISTRO };

            let mut sum = [0.0f32; 3];
            for q in ns {
                let v = field[q];
                sum[0] += v[0];
                sum[1] += v[1];
                sum[2] += v[2];
            }
            let count = ns.len().max(1) as f32;

            let e = own[&p];
            let mut out = [0.0f32; 3];
            for c in 0..3 {
                out[c] = e[c] + distro * sum[c] / count;
            }

            for c in 0..3 {
                delta = delta.max((out[c] - value[c]).abs());
            }
            next.insert(p, out);
        }

        field = next;
        if step < 3 || step % 20 == 0 || delta < 1e-4 {
            println!("  additive step {step:>3}: max delta {delta:.5}");
        }
        if delta < 1e-4 {
            println!("  -> converged at step {step}");
            break;
        }
    }

    field
}

fn main() {
    // Four torches with distinct hues, mid-height.
    let emitters = vec![
        ([5, 5, 20], [4.0, 0.6, 0.3]),
        ([35, 5, 20], [0.6, 4.0, 1.1]),
        ([5, 35, 20], [0.9, 1.4, 4.0]),
        ([35, 35, 20], [4.0, 3.4, 2.3]),
    ];

    println!("=== additive transport ===");
    let field = solve_additive(&emitters, 400);

    // Where the four beams meet: do the colours actually add?
    let mid = [20, 20, 20];
    let v = field[&mid];
    println!(
        "\ncentre [20,20,20] = R {:.2}  G {:.2}  B {:.2}   (hue mixing works: {})",
        v[0],
        v[1],
        v[2],
        v[0] > 0.3 && v[1] > 0.3 && v[2] > 0.3
    );

    // Energy: enclosed rooms should be brighter than the open air, not equal.
    let mut peak = 0.0f32;
    for (_, v) in field.iter() {
        peak = peak.max(v[0].max(v[1]).max(v[2]));
    }
    println!("peak channel value in the volume: {peak:.2}");
}
