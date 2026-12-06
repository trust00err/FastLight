#[allow(dead_code)]
#[path = "../src/engine.rs"]
mod engine;
mod field;
mod world;

use field::LightField;
use minifb::{Key, KeyRepeat, ScaleMode, Window, WindowOptions};
use std::io::{BufWriter, Write};
use std::time::Instant;
use world::{Material, World};

const WIDTH: usize = 560;
const HEIGHT: usize = 315;
const DURATION: f32 = 26.0;
type Vec3 = [f32; 3];

fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn scale(a: Vec3, gain: f32) -> Vec3 {
    a.map(|channel| channel * gain)
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: Vec3) -> Vec3 {
    scale(a, dot(a, a).sqrt().recip())
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn spline(points: &[Vec3], t: f32) -> Vec3 {
    let i = (t as usize).min(points.len() - 2);
    let u = (t - i as f32).clamp(0.0, 1.0);
    let a = points[i.saturating_sub(1)];
    let b = points[i];
    let c = points[i + 1];
    let d = points[(i + 2).min(points.len() - 1)];
    std::array::from_fn(|axis| {
        let (a, b, c, d) = (a[axis], b[axis], c[axis], d[axis]);
        b + 0.5
            * u
            * ((c - a) + u * ((2.0 * a - 5.0 * b + 4.0 * c - d) + u * (3.0 * (b - c) + d - a)))
    })
}

fn camera(time: f32) -> (Vec3, Vec3) {
    const PATH: [Vec3; 7] = [
        [30.5, 6.4, 76.0],
        [28.8, 5.0, 67.0],
        [31.5, 4.4, 58.2],
        [30.0, 5.1, 50.7],
        [29.7, 5.8, 45.9],
        [31.8, 6.8, 41.0],
        [34.5, 7.5, 37.7],
    ];
    const AIM: [Vec3; 7] = [
        [30.5, 6.0, 62.0],
        [32.0, 5.4, 53.0],
        [26.8, 5.4, 48.0],
        [29.5, 6.4, 40.0],
        [30.5, 7.0, 33.0],
        [30.5, 8.0, 32.0],
        [29.4, 8.0, 33.5],
    ];
    let t = (time / DURATION).clamp(0.0, 1.0) * (PATH.len() - 1) as f32;
    (spline(&PATH, t), spline(&AIM, t))
}

#[derive(Clone, Copy)]
struct Settings {
    smooth: bool,
    light_only: bool,
}

struct View<'a> {
    world: &'a World,
    field: &'a LightField,
    time: f32,
    settings: Settings,
}

impl View<'_> {
    fn shade(&self, hit: &engine::Hit, point: Vec3) -> Vec3 {
        let light = self
            .field
            .sample(add(point, scale(hit.normal, 0.25)), self.settings.smooth);
        if self.settings.light_only {
            return light;
        }

        let material = self.world.material(hit.cell).expect("ray hit geometry");
        let albedo = material.albedo(hit.cell);
        let color = std::array::from_fn(|i| albedo[i] * light[i] * 2.8);
        if material == Material::Crystal {
            add(color, scale(self.field.emission(hit.cell), 3.8))
        } else {
            color
        }
    }

    fn trace(&self, eye: Vec3, ray: Vec3) -> Vec3 {
        let hit = self.world.trace(eye, ray, 120.0);
        let mut color = [0.0; 3];
        let mut distance = 80.0;
        if let Some(hit) = hit {
            distance = hit.distance;
            let point = add(eye, scale(ray, distance));
            color = self.shade(&hit, point);
            if !self.settings.light_only
                && hit.normal[1] > 0.5
                && self.world.material(hit.cell) == Some(Material::Water)
            {
                let t = self.time;
                let [x, _, z] = point;
                let n = unit([
                    (x * 1.8 + z * 0.62 + t * 1.9).sin() * 0.045,
                    1.0,
                    (z * 1.5 - x * 0.75 - t * 1.3).cos() * 0.035,
                ]);
                let reflected = add(ray, scale(n, -2.0 * dot(ray, n)));
                if reflected[1] > 0.0 {
                    if let Some(mirror) = self.world.reflection(point, reflected) {
                        let mirror_point = add(
                            add(point, [0.0, 0.002, 0.0]),
                            scale(reflected, mirror.distance),
                        );
                        let fresnel = 0.25 + 0.60 * (1.0 + dot(ray, n)).clamp(0.0, 1.0).powi(5);
                        color = add(
                            scale(color, 1.0 - fresnel),
                            scale(self.shade(&mirror, mirror_point), fresnel),
                        );
                    }
                }
            }
        }

        if !self.settings.light_only {
            let end = distance.min(52.0);
            let step = end / 9.0;
            let mut atmosphere = [0.0; 3];
            for sample in 0..9 {
                let t = (sample as f32 + 0.5) * step;
                let light = self.field.sample(add(eye, scale(ray, t)), false);
                atmosphere = add(atmosphere, scale(light, step * 0.019));
            }
            color = add(scale(color, (-distance * 0.0045).exp()), atmosphere);
        }

        color
    }
}

fn display(color: Vec3) -> u32 {
    let [r, g, b] = color.map(|x| {
        let mapped = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
        let srgb = if mapped <= 0.0031308 {
            mapped * 12.92
        } else {
            1.055 * mapped.powf(1.0 / 2.4) - 0.055
        };
        (srgb * 255.0 + 0.5) as u32
    });
    (r << 16) | (g << 8) | b
}

fn render(view: &View<'_>, pixels: &mut [u32]) {
    let (eye, target) = camera(view.time);
    let forward = unit(add(target, scale(eye, -1.0)));
    let right = unit(cross(forward, [0.0, 1.0, 0.0]));
    let up = cross(right, forward);
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(12);
    let rows = HEIGHT.div_ceil(workers);
    std::thread::scope(|scope| {
        for (band, pixels) in pixels.chunks_mut(rows * WIDTH).enumerate() {
            scope.spawn(move || {
                for (i, pixel) in pixels.iter_mut().enumerate() {
                    let x = (i % WIDTH) as f32 + 0.5 - WIDTH as f32 * 0.5;
                    let y = HEIGHT as f32 * 0.5 - (band * rows + i / WIDTH) as f32 - 0.5;
                    let ray = unit(add(
                        forward,
                        add(scale(right, x * 0.00348), scale(up, y * 0.00348)),
                    ));
                    *pixel = display(view.trace(eye, ray));
                }
            });
        }
    });
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut time = 0.0_f32;
    let mut settings = Settings {
        smooth: true,
        light_only: false,
    };
    let mut output = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--frame") => output = Some(args.next().ok_or("--frame expects a PPM path")?),
            Some("--time") => {
                let value = args.next().ok_or("--time expects seconds")?;
                time = value.to_str().ok_or("invalid time")?.parse()?;
                if !time.is_finite() || !(0.0..=DURATION).contains(&time) {
                    return Err(
                        format!("--time must be between 0 and {DURATION:.0} seconds").into(),
                    );
                }
            }
            Some("--nearest") => settings.smooth = false,
            Some("--light-only") => settings.light_only = true,
            Some("-h" | "--help") => {
                println!(
                    "cargo run --release --bin demo-lightfield -- [--time seconds] [--frame path.ppm] [--nearest] [--light-only]"
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {}", arg.to_string_lossy()).into()),
        }
    }

    let world = World::new();
    let mut field = LightField::new(&world);
    let mut pixels = vec![0; WIDTH * HEIGHT];
    if let Some(path) = output {
        field.update(time);
        render(
            &View {
                world: &world,
                field: &field,
                time,
                settings,
            },
            &mut pixels,
        );
        let mut writer = BufWriter::new(std::fs::File::create(path)?);
        write!(writer, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
        for pixel in pixels {
            writer.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])?;
        }
        writer.flush()?;
        return Ok(());
    }

    let mut window = Window::new(
        "FastLight | Observatory",
        WIDTH * 2,
        HEIGHT * 2,
        WindowOptions {
            resize: true,
            scale_mode: ScaleMode::AspectRatioStretch,
            ..WindowOptions::default()
        },
    )?;
    window.set_target_fps(60);
    let mut paused = false;
    let mut previous = Instant::now();
    let mut dirty = true;
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now = Instant::now();
        let delta = now.duration_since(previous).as_secs_f32();
        previous = now;
        let old_time = time;
        if window.is_key_pressed(Key::Space, KeyRepeat::No) {
            paused = !paused;
        }
        if window.is_key_pressed(Key::I, KeyRepeat::No) {
            settings.smooth = !settings.smooth;
            dirty = true;
        }
        if window.is_key_pressed(Key::L, KeyRepeat::No) {
            settings.light_only = !settings.light_only;
            dirty = true;
        }
        if window.is_key_pressed(Key::R, KeyRepeat::No) {
            time = 0.0;
            paused = false;
        }
        let seek =
            i32::from(window.is_key_down(Key::Right)) - i32::from(window.is_key_down(Key::Left));
        if seek != 0 {
            time = (time + delta * seek as f32 * 4.0).clamp(0.0, DURATION);
            paused = true;
        } else if !paused {
            time = (time + delta).min(DURATION);
        }
        if dirty || time != old_time {
            field.update(time);
            render(
                &View {
                    world: &world,
                    field: &field,
                    time,
                    settings,
                },
                &mut pixels,
            );
            window.set_title(&format!(
                "FastLight | Observatory | {time:04.1}/{DURATION:.0}s | I: {}  L: {}  Space: pause  R: replay",
                if settings.smooth { "smooth" } else { "nearest" },
                if settings.light_only { "light only" } else { "scene" }
            ));
            dirty = false;
        }
        window.update_with_buffer(&pixels, WIDTH, HEIGHT)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_path_stays_in_air() {
        let world = World::new();
        for i in 0..=520 {
            let time = DURATION * i as f32 / 520.0;
            let (eye, _) = camera(time);
            assert!(
                world.material(eye.map(|axis| axis.floor() as i32)) == Some(Material::Air),
                "camera blocked at {time}"
            );
        }
    }
}
