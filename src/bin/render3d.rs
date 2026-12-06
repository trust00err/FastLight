//! Standalone 3D renderer for the FastLight voxel scene.
//!
//! This is a second binary target: `src/main.rs` is not touched at all. It
//! imports the very same [`engine`] module, runs the same light propagation and
//! then raycasts the resulting voxel grid with a perspective camera.
//!
//! Usage:
//!
//! ```text
//! cargo run --release --bin render3d
//! cargo run --release --bin render3d -- --out shot.bmp --size 1600x1000
//! cargo run --release --bin render3d -- --preview
//! ```
//!
//! The picture is written as a plain 24-bit BMP, so no image crates are needed.

#[path = "../engine.rs"]
mod engine;

use engine::{Pos, Voxel, update_scene};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, IsTerminal, Write};
use std::time::Instant;

/// Room size in blocks: width (x), height (y), depth (z).
const SIZE: (i32, i32, i32) = (27, 7, 13);

/// How much of its colour air passes to the next block.
const AIR_DISTRO: f32 = 0.85;

/// How much of its colour stone passes to the next block.
const STONE_DISTRO: f32 = 0.22;

/// A torch: a block that emits its own colour.
struct Torch {
    pos: Pos,
    color: [f32; 3],
}

/// The torches of the demo scene.
const TORCHES: [Torch; 4] = [
    Torch { pos: [1, 1, 1], color: [255.0, 40.0, 20.0] },
    Torch { pos: [25, 1, 1], color: [40.0, 255.0, 70.0] },
    Torch { pos: [25, 1, 11], color: [60.0, 90.0, 255.0] },
    Torch { pos: [1, 1, 11], color: [255.0, 220.0, 150.0] },
];

/// Light propagation steps before the shot is taken.
const DEFAULT_STEPS: usize = 80;

/// Albedo of the stone in the 0..1 range.
const STONE_ALBEDO: [f64; 3] = [0.42, 0.405, 0.38];

/// HDR strength of a torch core.
const TORCH_EMISSION: f64 = 3.0;

/// How much light one air block adds to the volumetric haze.
const VOLUME_DENSITY: f64 = 0.013;

/// How much of the haze survives one block of travel.
const VOLUME_ABSORPTION: f64 = 0.994;

/// Camera settings: eye, look-at point and vertical field of view in degrees.
const EYE: [f64; 3] = [13.5, 14.0, 40.0];
const TARGET: [f64; 3] = [13.5, 1.0, 5.0];
const FOV: f64 = 34.0;

/// Very dim sky light, so unlit stone never goes fully black.
const AMBIENT: f64 = 0.055;

/// Film exposure of the tone mapper.
const EXPOSURE: f64 = 2.1;

/// Bloom: threshold, strength and blur radii.
const BLOOM_THRESHOLD: f64 = 0.35;
const BLOOM_STRENGTH: f64 = 1.1;

/// Builds the room with the front wall removed, so the camera can look inside.
///
/// The cut is what a dollhouse model looks like: it keeps the floor and three
/// walls for both the light simulation and the render, and opens the side that
/// faces the camera.
fn build_scene() -> HashMap<Pos, Voxel> {
    let (w, h, d) = SIZE;
    let mut scene = HashMap::new();

    for x in 0..w {
        for y in 0..h {
            for z in 0..d {
                let is_stone = y == 0 || x == 0 || x == w - 1 || z == 0;

                let voxel = if is_stone {
                    Voxel::new([x, y, z], 0.0, STONE_DISTRO, [0.0, 0.0, 0.0])
                } else {
                    Voxel::new([x, y, z], 0.0, AIR_DISTRO, [0.0, 0.0, 0.0])
                };

                scene.insert([x, y, z], voxel);
            }
        }
    }

    for torch in &TORCHES {
        scene.insert(torch.pos, Voxel::new(torch.pos, 1.0, AIR_DISTRO, torch.color));
    }

    scene
}

/// Fills in the neighbour lists of every block.
fn link_neighbors(scene: &mut HashMap<Pos, Voxel>) {
    let snapshot = scene.clone();
    for voxel in scene.values_mut() {
        voxel.look_for_neighbors(&snapshot);
    }
}

/// Returns `true` for blocks that make up the stone shell.
fn is_stone(pos: Pos) -> bool {
    let (w, _, _) = SIZE;
    pos[1] == 0 || pos[0] == 0 || pos[0] == w - 1 || pos[2] == 0
}

/// Returns the emitted colour if a torch stands on `pos`.
fn torch_color(pos: Pos) -> Option<[f32; 3]> {
    TORCHES.iter().find(|t| t.pos == pos).map(|t| t.color)
}

/// Deterministic pseudo-random value in `0..1` for a block, used to break up
/// perfectly flat surfaces.
fn jitter(pos: Pos) -> f64 {
    let mut h = (pos[0] as u32).wrapping_mul(73856093)
        ^ (pos[1] as u32).wrapping_mul(19349663)
        ^ (pos[2] as u32).wrapping_mul(83492791);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_ee95);
    h ^= h >> 15;
    (h % 1000) as f64 / 1000.0
}

/// A simple pinhole camera.
struct Camera {
    eye: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    tan_half: f64,
    aspect: f64,
}

impl Camera {
    fn new(eye: [f64; 3], target: [f64; 3], fov_deg: f64, aspect: f64) -> Self {
        let forward = normalize(sub(target, eye));
        let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
        let up = cross(right, forward);
        let tan_half = (fov_deg.to_radians() * 0.5).tan();

        Self {
            eye,
            forward,
            right,
            up,
            tan_half,
            aspect,
        }
    }

    /// Direction of the ray going through the centre of pixel `(px, py)`.
    fn ray(&self, px: usize, py: usize, width: usize, height: usize) -> [f64; 3] {
        let u = (2.0 * (px as f64 + 0.5) / width as f64 - 1.0) * self.tan_half * self.aspect;
        let v = (1.0 - 2.0 * (py as f64 + 0.5) / height as f64) * self.tan_half;

        let mut dir = [0.0; 3];
        for i in 0..3 {
            dir[i] = self.forward[i] + self.right[i] * u + self.up[i] * v;
        }
        normalize(dir)
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-12 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Shading factor for a face with the given outward normal: the top is bright,
/// vertical faces are darker and the bottom is in shadow.
fn face_shade(normal: [f64; 3]) -> f64 {
    if normal[1] > 0.5 {
        1.0
    } else if normal[1] < -0.5 {
        0.40
    } else if normal[2].abs() > 0.5 {
        if normal[2] > 0.0 { 0.80 } else { 0.62 }
    } else {
        0.70
    }
}

/// Background gradient: darker at the horizon, faintly blue at the zenith.
fn sky(dir: [f64; 3]) -> [f64; 3] {
    let t = (dir[1] * 0.5 + 0.5).clamp(0.0, 1.0);
    let low = [0.010, 0.012, 0.018];
    let high = [0.045, 0.055, 0.085];

    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = low[i] + (high[i] - low[i]) * t;
    }
    out
}

/// Intersects a ray with the scene bounding box.
///
/// Returns the entry and exit distances plus the axis through which the ray
/// entered, which is needed for the first face normal.
fn clip_aabb(
    ro: [f64; 3],
    rd: [f64; 3],
    bmin: [f64; 3],
    bmax: [f64; 3],
) -> Option<(f64, f64, usize)> {
    let mut tmin = f64::NEG_INFINITY;
    let mut tmax = f64::INFINITY;
    let mut entry_axis = 0;

    for i in 0..3 {
        if rd[i].abs() < 1e-12 {
            if ro[i] < bmin[i] || ro[i] > bmax[i] {
                return None;
            }
            continue;
        }

        let inv = 1.0 / rd[i];
        let mut t1 = (bmin[i] - ro[i]) * inv;
        let mut t2 = (bmax[i] - ro[i]) * inv;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }

        if t1 > tmin {
            tmin = t1;
            entry_axis = i;
        }
        if t2 < tmax {
            tmax = t2;
        }
        if tmin > tmax {
            return None;
        }
    }

    if tmax < 0.0 {
        return None;
    }

    Some((tmin.max(0.0), tmax, entry_axis))
}

/// Walks the ray through the voxel grid and shades the first opaque block.
///
/// Air is transparent and only contributes to a faint coloured haze, so the
/// light that fills the room stays visible as a soft glow around the torches.
fn trace(scene: &HashMap<Pos, Voxel>, ro: [f64; 3], rd: [f64; 3]) -> [f64; 3] {
    let (w, h, d) = SIZE;
    let bmin = [0.0; 3];
    let bmax = [w as f64, h as f64, d as f64];

    let Some((t_enter, t_exit, entry_axis)) = clip_aabb(ro, rd, bmin, bmax) else {
        return sky(rd);
    };

    let t_start = t_enter + 1e-4;
    let mut cell = [0i32; 3];
    for i in 0..3 {
        cell[i] = (ro[i] + rd[i] * t_start).floor() as i32;
    }

    let mut step = [0i32; 3];
    let mut t_max = [f64::INFINITY; 3];
    let mut t_delta = [f64::INFINITY; 3];

    for i in 0..3 {
        if rd[i] > 1e-9 {
            step[i] = 1;
            t_delta[i] = 1.0 / rd[i];
            t_max[i] = ((cell[i] + 1) as f64 - ro[i]) / rd[i];
        } else if rd[i] < -1e-9 {
            step[i] = -1;
            t_delta[i] = -1.0 / rd[i];
            t_max[i] = (cell[i] as f64 - ro[i]) / rd[i];
        }
    }

    let mut normal = [0.0; 3];
    if rd[entry_axis].abs() > 1e-9 {
        normal[entry_axis] = -rd[entry_axis].signum();
    }

    let mut haze = [0.0; 3];
    let mut transmittance = 1.0;

    for _ in 0..512 {
        if cell[0] < 0
            || cell[0] >= w
            || cell[1] < 0
            || cell[1] >= h
            || cell[2] < 0
            || cell[2] >= d
        {
            break;
        }

        let pos = [cell[0], cell[1], cell[2]];
        let torch = torch_color(pos);

        if torch.is_some() || is_stone(pos) {
            let mut surface = [0.0; 3];

            if let Some(color) = torch {
                for i in 0..3 {
                    surface[i] = color[i] as f64 / 255.0 * TORCH_EMISSION;
                }
            } else {
                // A stone face is lit by the air block it looks into, not by the
                // stone itself: the torch light lives in the open cells.
                let mut inside = pos;
                for i in 0..3 {
                    inside[i] += normal[i].round() as i32;
                }
                let light = scene
                    .get(&inside)
                    .map(|v| v.color)
                    .unwrap_or([0.0, 0.0, 0.0]);

                let shade = face_shade(normal);
                let grain = 0.94 + 0.10 * jitter(pos);
                for i in 0..3 {
                    let direct = light[i] as f64 / 255.0;
                    surface[i] = STONE_ALBEDO[i] * (direct + AMBIENT) * shade * grain;
                }
            }

            let mut out = [0.0; 3];
            for i in 0..3 {
                out[i] = surface[i] * transmittance + haze[i];
            }
            return out;
        }

        if let Some(voxel) = scene.get(&pos) {
            for i in 0..3 {
                haze[i] += voxel.color[i] as f64 / 255.0 * VOLUME_DENSITY * transmittance;
            }
            transmittance *= VOLUME_ABSORPTION;
        }

        let axis = if t_max[0] < t_max[1] {
            if t_max[0] < t_max[2] { 0 } else { 2 }
        } else if t_max[1] < t_max[2] {
            1
        } else {
            2
        };

        if t_max[axis] > t_exit {
            break;
        }

        cell[axis] += step[axis];
        t_max[axis] += t_delta[axis];
        normal = [0.0; 3];
        normal[axis] = -(step[axis] as f64);
    }

    let background = sky(rd);
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = background[i] * transmittance + haze[i];
    }
    out
}

/// Separable box blur on a flat RGB buffer, used for the bloom pass.
fn box_blur(src: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    let mut tmp = vec![0.0f32; src.len()];
    let mut out = vec![0.0f32; src.len()];
    let window = (2 * radius + 1) as f32;

    for y in 0..height {
        let mut sum = [0.0f32; 3];
        for k in 0..=(2 * radius) {
            let x = (k as isize - radius as isize).clamp(0, width as isize - 1) as usize;
            let i = (y * width + x) * 3;
            for c in 0..3 {
                sum[c] += src[i + c];
            }
        }

        for x in 0..width {
            let i = (y * width + x) * 3;
            for c in 0..3 {
                tmp[i + c] = sum[c] / window;
            }

            let x_out = (x as isize - radius as isize).clamp(0, width as isize - 1) as usize;
            let x_in = (x as isize + radius as isize + 1).clamp(0, width as isize - 1) as usize;
            let i_out = (y * width + x_out) * 3;
            let i_in = (y * width + x_in) * 3;
            for c in 0..3 {
                sum[c] += src[i_in + c] - src[i_out + c];
            }
        }
    }

    for x in 0..width {
        let mut sum = [0.0f32; 3];
        for k in 0..=(2 * radius) {
            let y = (k as isize - radius as isize).clamp(0, height as isize - 1) as usize;
            let i = (y * width + x) * 3;
            for c in 0..3 {
                sum[c] += tmp[i + c];
            }
        }

        for y in 0..height {
            let i = (y * width + x) * 3;
            for c in 0..3 {
                out[i + c] = sum[c] / window;
            }

            let y_out = (y as isize - radius as isize).clamp(0, height as isize - 1) as usize;
            let y_in = (y as isize + radius as isize + 1).clamp(0, height as isize - 1) as usize;
            let i_out = (y_out * width + x) * 3;
            let i_in = (y_in * width + x) * 3;
            for c in 0..3 {
                sum[c] += tmp[i_in + c] - tmp[i_out + c];
            }
        }
    }

    out
}

/// Extracts bright areas of the HDR frame and blurs them into a glow.
fn bloom(image: &[f32], width: usize, height: usize) -> Vec<f32> {
    let mut bright = vec![0.0f32; image.len()];

    for i in (0..image.len()).step_by(3) {
        let peak = image[i].max(image[i + 1]).max(image[i + 2]);
        if peak > BLOOM_THRESHOLD as f32 {
            let weight = (peak - BLOOM_THRESHOLD as f32) / peak.max(1e-6);
            for c in 0..3 {
                bright[i + c] = image[i + c] * weight;
            }
        }
    }

    let small = box_blur(&bright, width, height, 4);
    let wide = box_blur(&small, width, height, 14);

    let mut out = vec![0.0f32; image.len()];
    for i in 0..image.len() {
        out[i] = wide[i] * BLOOM_STRENGTH as f32;
    }
    out
}

/// Tone maps the HDR frame into 8-bit sRGB-ish pixels.
fn tonemap(hdr: &[f32], width: usize, height: usize) -> Vec<u8> {
    let glow = bloom(hdr, width, height);
    let mut pixels = vec![0u8; width * height * 3];

    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) * 3;

            // Soft vignette, so the eye stays on the room.
            let nx = x as f64 / width as f64 * 2.0 - 1.0;
            let ny = y as f64 / height as f64 * 2.0 - 1.0;
            let vignette = 1.0 - 0.28 * (nx * nx + ny * ny).min(1.0);

            for c in 0..3 {
                let value = (hdr[i + c] + glow[i + c]) as f64 * vignette;
                let mapped = 1.0 - (-value * EXPOSURE).exp();
                pixels[i + c] = (mapped.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }

    pixels
}

/// Writes a 24-bit BMP file, which every Windows viewer opens without plugins.
fn write_bmp(path: &str, width: usize, height: usize, rgb: &[u8]) -> io::Result<()> {
    let row = width * 3;
    let padding = (4 - row % 4) % 4;
    let data_size = (row + padding) * height;
    let file_size = 54 + data_size;

    let mut out = BufWriter::new(File::create(path)?);

    out.write_all(b"BM")?;
    out.write_all(&(file_size as u32).to_le_bytes())?;
    out.write_all(&[0u8; 4])?;
    out.write_all(&54u32.to_le_bytes())?;

    out.write_all(&40u32.to_le_bytes())?;
    out.write_all(&(width as i32).to_le_bytes())?;
    out.write_all(&(height as i32).to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&24u16.to_le_bytes())?;
    out.write_all(&0u32.to_le_bytes())?;
    out.write_all(&(data_size as u32).to_le_bytes())?;
    out.write_all(&2835i32.to_le_bytes())?;
    out.write_all(&2835i32.to_le_bytes())?;
    out.write_all(&0u32.to_le_bytes())?;
    out.write_all(&0u32.to_le_bytes())?;

    let mut line = vec![0u8; row + padding];
    for y in (0..height).rev() {
        let start = y * row;
        for x in 0..width {
            let src = start + x * 3;
            line[x * 3] = rgb[src + 2];
            line[x * 3 + 1] = rgb[src + 1];
            line[x * 3 + 2] = rgb[src];
        }
        out.write_all(&line)?;
    }

    out.flush()
}

/// Prints a small ANSI true-colour preview into the terminal.
fn preview(rgb: &[u8], width: usize, height: usize) {
    let columns = 110.min(width);
    let scale = width as f64 / columns as f64;
    let rows = ((height as f64 / scale) / 2.0) as usize;
    let mut out = io::stdout().lock();

    for row in 0..rows {
        for column in 0..columns {
            let sample = |cy: usize| -> [u8; 3] {
                let x = ((column as f64 + 0.5) * scale) as usize;
                let y = ((cy as f64 + 0.5) * scale) as usize;
                let x = x.min(width - 1);
                let y = y.min(height - 1);
                let i = (y * width + x) * 3;
                [rgb[i], rgb[i + 1], rgb[i + 2]]
            };

            let top = sample(row * 2);
            let bottom = sample(row * 2 + 1);
            let _ = write!(
                out,
                "\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m\u{2580}",
                top[0], top[1], top[2], bottom[0], bottom[1], bottom[2]
            );
        }
        let _ = writeln!(out, "\x1b[0m");
    }
    let _ = out.flush();
}

fn main() {
    let mut path = String::from("render3d.bmp");
    let mut steps = DEFAULT_STEPS;
    let mut width = 1200usize;
    let mut height = 760usize;
    let mut show_preview = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => path = args.next().expect("--out needs a file name"),
            "--steps" => {
                steps = args
                    .next()
                    .expect("--steps needs a number")
                    .parse()
                    .expect("--steps must be a number")
            }
            "--size" => {
                let size = args.next().expect("--size needs WxH");
                let (w, h) = size.split_once('x').expect("--size expects WIDTHxHEIGHT");
                width = w.parse().expect("bad width");
                height = h.parse().expect("bad height");
            }
            "--preview" => show_preview = true,
            "--help" | "-h" => {
                println!("render3d [--out PATH] [--size WxH] [--steps N] [--preview]");
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    width = width.clamp(160, 4096);
    height = height.clamp(120, 4096);

    let started = Instant::now();

    let mut scene = build_scene();
    link_neighbors(&mut scene);

    for _ in 0..steps {
        update_scene(&mut scene);
    }

    let lit = scene
        .values()
        .filter(|v| v.color[0].max(v.color[1]).max(v.color[2]) > 0.0)
        .count();
    let brightest = scene
        .values()
        .max_by(|a, b| {
            let key = |v: &Voxel| v.color[0].max(v.color[1]).max(v.color[2]);
            key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("scene is never empty");
    println!("scene: {} blocks, {lit} lit, brightest {}", scene.len(), brightest.repr());

    let aspect = width as f64 / height as f64;
    let camera = Camera::new(EYE, TARGET, FOV, aspect);
    let mut hdr = vec![0.0f32; width * height * 3];

    for y in 0..height {
        for x in 0..width {
            let dir = camera.ray(x, y, width, height);
            let color = trace(&scene, camera.eye, dir);
            let i = (y * width + x) * 3;
            for c in 0..3 {
                hdr[i + c] = color[c] as f32;
            }
        }
    }

    let pixels = tonemap(&hdr, width, height);
    write_bmp(&path, width, height, &pixels).expect("cannot write the image");

    println!(
        "rendered {width}x{height} in {:.2?} -> {path}",
        started.elapsed()
    );

    if show_preview {
        if io::stdout().is_terminal() {
            preview(&pixels, width, height);
        } else {
            println!("(preview needs a terminal, image written anyway)");
        }
    }
}
