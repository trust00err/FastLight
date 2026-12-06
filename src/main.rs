//! Console demo of the light engine.
//!
//! A small stone room is filled with air blocks and a few coloured torches.
//! Every step each block takes the light of its neighbours, so the coloured
//! light flows through the room from block to block. The scene is rendered from
//! above with ANSI true colour (or with an ASCII gradient when the output is not
//! a terminal), one frame per propagation step.

mod engine;

use engine::{Pos, Voxel, update_scene};
use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::thread::sleep;
use std::time::Duration;

/// Room size in blocks: width (x), height (y), depth (z).
const SIZE: (i32, i32, i32) = (27, 7, 13);

/// How much of its colour air passes to the next block.
const AIR_DISTRO: f32 = 0.85;

/// How much of its colour stone passes to the next block. A wall swallows
/// almost all of the light, so it casts a shadow.
const STONE_DISTRO: f32 = 0.22;

/// A torch standing in the room: a block that emits its own colour.
struct Torch {
    /// Where the torch stands.
    pos: Pos,
    /// Colour the torch emits, one value per RGB channel in `0..=255`.
    color: [f32; 3],
}

/// The torches of the demo scene.
const TORCHES: [Torch; 4] = [
    // Red torch in the far-left corner.
    Torch { pos: [1, 1, 1], color: [255.0, 40.0, 20.0] },
    // Green torch in the far-right corner.
    Torch { pos: [25, 1, 1], color: [40.0, 255.0, 70.0] },
    // Blue torch in the near-right corner.
    Torch { pos: [25, 1, 11], color: [60.0, 90.0, 255.0] },
    // Warm white torch in the near-left corner.
    Torch { pos: [1, 1, 11], color: [255.0, 220.0, 150.0] },
];

/// Builds the room: stone floor and stone walls, air inside, torches on top.
fn build_room() -> HashMap<Pos, Voxel> {
    let (w, h, d) = SIZE;
    let mut scene = HashMap::new();

    for x in 0..w {
        for y in 0..h {
            for z in 0..d {
                let is_stone = y == 0 || x == 0 || x == w - 1 || z == 0 || z == d - 1;

                let voxel = if is_stone {
                    // Stone does not shine and barely passes light on.
                    Voxel::new([x, y, z], 0.0, STONE_DISTRO, [0.0, 0.0, 0.0])
                } else {
                    // Air carries light without emitting its own.
                    Voxel::new([x, y, z], 0.0, AIR_DISTRO, [0.0, 0.0, 0.0])
                };

                scene.insert([x, y, z], voxel);
            }
        }
    }

    // A torch is a block with `weight == 1.0`: it always keeps its own colour.
    for torch in &TORCHES {
        scene.insert(
            torch.pos,
            Voxel::new(torch.pos, 1.0, AIR_DISTRO, torch.color),
        );
    }

    scene
}

/// Finds the neighbours for every block of the scene.
///
/// A snapshot is used as the lookup table, so the scene is not borrowed twice at
/// the same time.
fn link_neighbors(scene: &mut HashMap<Pos, Voxel>) {
    let snapshot = scene.clone();
    for voxel in scene.values_mut() {
        voxel.look_for_neighbors(&snapshot);
    }
}

/// Perceived brightness of a colour: the strongest channel.
fn brightness(color: [f32; 3]) -> f32 {
    color[0].max(color[1]).max(color[2])
}

/// Renders the scene from above as a grid of colours.
///
/// For every column `(x, z)` the brightest block is taken, so torches, the floor
/// and the walls all show up in one flat top view.
fn top_view(scene: &HashMap<Pos, Voxel>) -> Vec<Vec<[f32; 3]>> {
    let (w, _, d) = SIZE;
    let mut rows = vec![vec![[0.0f32; 3]; w as usize]; d as usize];

    for (pos, voxel) in scene {
        let row = &mut rows[pos[2] as usize][pos[0] as usize];
        if brightness(voxel.color) >= brightness(*row) {
            *row = voxel.color;
        }
    }

    rows
}

/// Builds one full frame of the top view.
///
/// With `ansi` every cell is painted with a 24-bit background colour, otherwise
/// the brightness is mapped onto an ASCII gradient so the frame also reads well
/// in logs and pipes.
fn render(rows: &[Vec<[f32; 3]>], ansi: bool) -> String {
    const RAMP: [char; 10] = [' ', '.', ':', '-', '=', '+', '*', '#', '%', '@'];

    let mut out = String::new();

    for row in rows {
        for cell in row {
            if ansi {
                out.push_str(&format!(
                    "\x1b[48;2;{};{};{}m  \x1b[0m",
                    cell[0].clamp(0.0, 255.0) as u8,
                    cell[1].clamp(0.0, 255.0) as u8,
                    cell[2].clamp(0.0, 255.0) as u8
                ));
            } else {
                let step = (brightness(*cell).clamp(0.0, 255.0) as usize) * (RAMP.len() - 1) / 255;
                out.push(RAMP[step]);
                out.push(RAMP[step]);
            }
        }
        out.push('\n');
    }

    out
}

/// Prints one frame.
///
/// When `animate` is set the cursor is moved to the top of the screen before the
/// frame, so the previous step is overwritten and the scene looks alive. Without
/// a terminal the frame is simply written once.
fn draw(step: usize, frame: &str, animate: bool) {
    let mut out = io::stdout().lock();

    if animate {
        let _ = write!(out, "\x1b[H");
        let _ = writeln!(out, "FastLight — top view, step {step} of {FRAMES}");
    } else {
        let _ = writeln!(out, "FastLight — top view, settled after {step} steps");
    }

    let _ = write!(out, "{frame}");
    let _ = out.flush();
}

/// Number of propagation steps the animated demo runs.
const FRAMES: usize = 24;

fn main() {
    let force_plain = std::env::args().skip(1).any(|a| a == "--plain");
    let animate = !force_plain && io::stdout().is_terminal();

    let mut scene = build_room();
    link_neighbors(&mut scene);

    if animate {
        // Hide the cursor and clear the screen once before the animation.
        print!("\x1b[?25l\x1b[2J");

        for step in 0..FRAMES {
            let frame = render(&top_view(&scene), true);
            draw(step, &frame, true);
            sleep(Duration::from_millis(180));
            update_scene(&mut scene);
        }

        // Show the cursor again.
        print!("\x1b[?25h");
    } else {
        // No terminal: settle the scene silently and print one final frame.
        for _ in 0..FRAMES {
            update_scene(&mut scene);
        }
        let frame = render(&top_view(&scene), false);
        draw(FRAMES, &frame, false);
    }

    // The brightest block of the scene, printed with the engine's own `repr`.
    let brightest = scene
        .values()
        .max_by(|a, b| {
            brightness(a.color)
                .partial_cmp(&brightness(b.color))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("scene is never empty");

    let lit = scene.values().filter(|v| brightness(v.color) > 0.0).count();
    println!("brightest: {}", brightest.repr());
    println!("lit blocks: {lit} / {}", scene.len());
}
