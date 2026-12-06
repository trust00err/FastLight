#[allow(dead_code)]
#[path = "../src/engine.rs"]
mod engine;

mod world;

use minifb::{Key, KeyRepeat, ScaleMode, Window, WindowOptions};
use std::io::{self, Write};
use std::time::Instant;
use world::{Material, World};

const WIDTH: usize = 480;
const HEIGHT: usize = 270;
const SUN: Vec3 = Vec3(-0.36, 0.15, -0.920815);
const HORIZON: Vec3 = Vec3(0.84, 0.39, 0.20);

#[derive(Clone, Copy)]
struct Vec3(f32, f32, f32);

impl std::ops::Add for Vec3 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0, self.1 + rhs.1, self.2 + rhs.2)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0, self.1 - rhs.1, self.2 - rhs.2)
    }
}

impl std::ops::Mul<f32> for Vec3 {
    type Output = Self;

    fn mul(self, gain: f32) -> Self {
        Self(self.0 * gain, self.1 * gain, self.2 * gain)
    }
}

impl Vec3 {
    fn array(self) -> [f32; 3] {
        [self.0, self.1, self.2]
    }

    fn dot(self, rhs: Self) -> f32 {
        self.0 * rhs.0 + self.1 * rhs.1 + self.2 * rhs.2
    }

    fn unit(self) -> Self {
        self * self.dot(self).sqrt().recip()
    }

    fn cross(self, rhs: Self) -> Self {
        Self(
            self.1 * rhs.2 - self.2 * rhs.1,
            self.2 * rhs.0 - self.0 * rhs.2,
            self.0 * rhs.1 - self.1 * rhs.0,
        )
    }

    fn mix(self, rhs: Self, t: f32) -> Self {
        self * (1.0 - t) + rhs * t
    }

    fn tint(self, rhs: Self) -> Self {
        Self(self.0 * rhs.0, self.1 * rhs.1, self.2 * rhs.2)
    }
}

#[derive(Clone, Copy)]
struct Beam {
    origin: Vec3,
    source: engine::Pos,
    direction: Vec3,
    color: Vec3,
    length: f32,
}

impl Beam {
    fn volume(self, world: &World, eye: Vec3, ray: Vec3, end: f32) -> Vec3 {
        // Integrate a quadratic density across the visible chord of the cone.
        let offset = eye - self.origin;
        let depth = offset.dot(self.direction);
        let slope = ray.dot(self.direction);
        let mut start = 0.0_f32;
        let mut stop = end;
        if slope.abs() < 1e-5 {
            if !(0.0..=self.length).contains(&depth) {
                return Vec3(0.0, 0.0, 0.0);
            }
        } else {
            let a = -depth / slope;
            let b = (self.length - depth) / slope;
            start = start.max(a.min(b));
            stop = stop.min(a.max(b));
        }
        if stop <= start {
            return Vec3(0.0, 0.0, 0.0);
        }

        let radial = offset - self.direction * depth;
        let velocity = ray - self.direction * slope;
        let radius = 0.28 + depth * 0.074;
        let widening = slope * 0.074;
        // Positive values are inside the cone. The axial interval excludes its back side.
        let a = widening * widening - velocity.dot(velocity);
        let b = 2.0 * (radius * widening - radial.dot(velocity));
        let c = radius * radius - radial.dot(radial);
        let mut cuts = [start, stop, stop, stop];
        if a.abs() > 1e-6 {
            let discriminant = b * b - 4.0 * a * c;
            if discriminant > 0.0 {
                let root = discriminant.sqrt();
                cuts[1] = ((-b - root) / (2.0 * a)).clamp(start, stop);
                cuts[2] = ((-b + root) / (2.0 * a)).clamp(start, stop);
            }
        } else if b.abs() > 1e-6 {
            cuts[1] = (-c / b).clamp(start, stop);
        }
        if cuts[1] > cuts[2] {
            cuts.swap(1, 2);
        }

        let mut light = 0.0;
        for pair in cuts.windows(2) {
            let half = (pair[1] - pair[0]) * 0.5;
            let middle = pair[0] + half;
            if half <= 0.0 || (a * middle + b) * middle + c <= 0.0 {
                continue;
            }
            // Keep visibility samples close enough to resolve voxel-sized blockers.
            let samples = (half * 4.0).ceil() as usize;
            let step = 2.0 * half / samples as f32;
            for sample in 0..samples {
                let t = pair[0] + (sample as f32 + 0.5) * step;
                let radius = radius + widening * t;
                let density = ((a * t + b) * t + c).max(0.0) / (radius * radius);
                if density > 0.0 && world.visible(self.origin, eye + ray * t, Some(self.source)) {
                    let axial = depth + slope * t;
                    let fade = (1.0 - axial / self.length).max(0.0);
                    light += density * fade * step / (1.0 + axial * 0.045);
                }
            }
        }
        self.color * (light * 0.93)
    }
}

fn display_color(color: Vec3, aces: bool) -> u32 {
    let encode = |linear: f32| {
        let x = (linear * 1.15).max(0.0);
        let mapped = if aces {
            // Fitted ACES filmic curve (Narkowicz), applied in linear RGB.
            (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)
        } else {
            x
        }
        .clamp(0.0, 1.0);
        let srgb = if mapped <= 0.003_130_8 {
            mapped * 12.92
        } else {
            1.055 * mapped.powf(1.0 / 2.4) - 0.055
        };
        (srgb * 255.0 + 0.5) as u32
    };
    (encode(color.0) << 16) | (encode(color.1) << 8) | encode(color.2)
}

fn sky(ray: Vec3) -> Vec3 {
    let horizon = (ray.1.max(0.0) * 2.3).powf(0.58).min(1.0);
    let sunlight = ray.dot(SUN).max(0.0);
    HORIZON.mix(Vec3(0.068, 0.193, 0.31), horizon)
        + Vec3(1.0, 0.53, 0.23) * (sunlight.powf(19.0) * 0.53)
        + Vec3(7.0, 4.8, 2.7) * ((sunlight - 0.9991) / 0.00025).clamp(0.0, 1.0)
}

fn render(
    world: &World,
    pixels: &mut [u32],
    time: f32,
    angle: f32,
    aces: bool,
    engine_enabled: bool,
) {
    let target = Vec3(52.0, 8.0, 57.0);
    let eye = target + Vec3(angle.sin() * 47.0, 10.0, angle.cos() * 47.0);
    let forward = (target - eye).unit();
    let right = forward.cross(Vec3(0.0, 1.0, 0.0)).unit();
    let up = right.cross(forward);
    let beams = [
        Beam {
            origin: world.emitters[0].center(),
            source: world.emitters[0].cell,
            direction: Vec3(-0.63 + (time * 0.73).sin() * 0.36, 0.33, 0.75).unit(),
            color: world.lamp_light(world.emitters[0].center()) * 0.72,
            length: 49.0,
        },
        Beam {
            origin: world.emitters[1].center(),
            source: world.emitters[1].cell,
            direction: Vec3(0.54 + (time * 0.54 + 1.0).sin() * 0.38, 0.48, 0.66).unit(),
            color: world.lamp_light(world.emitters[1].center()) * 0.72,
            length: 46.0,
        },
    ];
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(12);
    let rows = HEIGHT.div_ceil(workers);
    std::thread::scope(|scope| {
        for (band, pixels) in pixels.chunks_mut(rows * WIDTH).enumerate() {
            scope.spawn(move || {
                for (i, pixel) in pixels.iter_mut().enumerate() {
                    let x = (i % WIDTH) as f32 + 0.5 - WIDTH as f32 / 2.0;
                    let y = HEIGHT as f32 / 2.0 - (band * rows + i / WIDTH) as f32 - 0.5;
                    let ray = (forward + right * (x * 0.00325) + up * (y * 0.00325)).unit();
                    let mut color = sky(ray);
                    let mut end = 140.0;
                    if let Some(hit) = world.trace(eye, ray, end) {
                        end = hit.distance;
                        let point = eye + ray * end;
                        let albedo = hit.material.albedo(hit.cell);
                        color = albedo;
                        if engine_enabled {
                            let illumination = world.face_light(&hit, point);
                            color = albedo.tint(illumination) * 1.60;
                            match hit.material {
                                Material::Cyan => color = color + beams[0].color * 3.4,
                                Material::Amber => color = color + beams[1].color * 3.4,
                                _ => {}
                            }
                            if hit.material == Material::Water && hit.normal.1 > 0.0 {
                                let ripple_x = (point.0 * 1.65 + point.2 * 0.59 + time * 2.2).sin();
                                let ripple_z = (point.2 * 1.37 - point.0 * 0.74 - time * 1.8).cos();
                                let normal = Vec3(ripple_x * 0.035, 1.0, ripple_z * 0.026).unit();
                                let reflected = ray - normal * (2.0 * ray.dot(normal));
                                let fresnel = 0.035 + 0.68 * (1.0 + ray.dot(normal)).powi(5);
                                color = color.mix(
                                    sky(reflected).tint(illumination),
                                    fresnel.clamp(0.0, 0.78),
                                );
                            }
                            let fog = 1.0 - (-end * 0.0044).exp();
                            color = color.mix(HORIZON * 0.78, fog);
                        }
                    }
                    if engine_enabled {
                        for beam in beams {
                            color = color + beam.volume(world, eye, ray, end);
                        }
                    }
                    *pixel = display_color(color, aces);
                }
            });
        }
    });
}

fn title(aces: bool, paused: bool, engine_enabled: bool) -> String {
    format!(
        "FastLight | Desert ruins | FastLight lighting {} | ACES {} | E: lighting  A: ACES  Space: {}  Left/Right: orbit  Esc: close",
        if engine_enabled { "ON" } else { "OFF" },
        if aces { "ON" } else { "OFF" },
        if paused { "resume" } else { "pause" }
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut aces = true;
    let mut engine_enabled = true;
    let mut output = None;
    let mut time = 0.0_f32;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--no-aces") => aces = false,
            Some("--no-engine") => engine_enabled = false,
            Some("--frame") => output = Some(args.next().ok_or("--frame expects a PPM path")?),
            Some("--time") => {
                let value = args.next().ok_or("--time expects seconds")?;
                time = value.to_str().ok_or("invalid time")?.parse()?;
                if !time.is_finite() || time < 0.0 {
                    return Err("--time must be finite and non-negative".into());
                }
            }
            Some("-h" | "--help") => {
                println!(
                    "cargo run --release --bin demo -- [--no-aces] [--no-engine] [--frame path.ppm] [--time seconds]"
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {}", arg.to_string_lossy()).into()),
        }
    }

    let mut world = World::new();
    if engine_enabled {
        world.prepare_lighting();
    }
    let mut pixels = vec![0; WIDTH * HEIGHT];
    let mut angle = -0.17;
    if let Some(path) = output {
        render(&world, &mut pixels, time, angle, aces, engine_enabled);
        let mut file = io::BufWriter::new(std::fs::File::create(path)?);
        write!(file, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
        for pixel in pixels {
            file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])?;
        }
        file.flush()?;
        return Ok(());
    }

    let mut paused = false;
    let mut window = Window::new(
        &title(aces, paused, engine_enabled),
        WIDTH * 2,
        HEIGHT * 2,
        WindowOptions {
            resize: true,
            scale_mode: ScaleMode::AspectRatioStretch,
            ..WindowOptions::default()
        },
    )?;
    window.set_target_fps(60);
    let mut last = Instant::now();
    let mut dirty = true;
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now = Instant::now();
        let delta = now.duration_since(last).as_secs_f32();
        last = now;
        let toggle_aces = window.is_key_pressed(Key::A, KeyRepeat::No);
        let toggle_pause = window.is_key_pressed(Key::Space, KeyRepeat::No);
        let toggle_engine = window.is_key_pressed(Key::E, KeyRepeat::No);
        if toggle_aces || toggle_pause || toggle_engine {
            engine_enabled ^= toggle_engine;
            if engine_enabled {
                world.prepare_lighting();
            }
            aces ^= toggle_aces;
            paused ^= toggle_pause;
            window.set_title(&title(aces, paused, engine_enabled));
            dirty = true;
        }

        let turn =
            i32::from(window.is_key_down(Key::Right)) - i32::from(window.is_key_down(Key::Left));
        if turn != 0 {
            angle = (angle + turn as f32 * delta * 0.55).clamp(-0.78, 0.78);
            dirty = true;
        }
        if !paused {
            time += delta;
            dirty = true;
        }
        if dirty {
            render(&world, &mut pixels, time, angle, aces, engine_enabled);
            dirty = false;
        }
        window.update_with_buffer(&pixels, WIDTH, HEIGHT)?;
    }
    Ok(())
}
