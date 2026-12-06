mod effects;
#[allow(dead_code)]
#[path = "../src/engine.rs"]
mod engine;
mod temple;

use minifb::{Key, KeyRepeat, ScaleMode, Window, WindowOptions};
use std::io::{BufWriter, Write};
use std::time::Instant;
use temple::Temple;

const WIDTH: usize = 640;
const HEIGHT: usize = 360;
const PIXEL_SCALE: f32 = 0.002925;
const DURATION: f32 = 63.0;
type Vector = [f32; 3];

fn add(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] + b[i])
}

fn scale(a: Vector, gain: f32) -> Vector {
    a.map(|c| c * gain)
}

fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: Vector) -> Vector {
    scale(a, dot(a, a).sqrt().recip())
}

fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn spline(points: &[Vector], t: f32) -> Vector {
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

fn camera(time: f32) -> (Vector, Vector) {
    const PATH: [Vector; 20] = [
        [27.5, 23.5, 139.0],
        [25.0, 22.0, 119.0],
        [27.5, 21.0, 98.0],
        [26.2, 20.0, 85.0],
        [28.8, 19.0, 71.0],
        [30.5, 20.4, 58.0],
        [27.0, 19.3, 46.0],
        [24.5, 19.1, 34.0],
        [27.5, 20.4, 22.2],
        [38.5, 19.0, 21.0],
        [45.0, 17.4, 18.0],
        [53.0, 13.6, 18.0],
        [63.0, 8.7, 18.0],
        [74.9, 6.3, 19.0],
        [75.3, 5.3, 34.0],
        [75.5, 5.3, 47.0],
        [75.0, 5.1, 50.9],
        [77.1, 5.3, 54.8],
        [76.5, 5.2, 61.5],
        [76.7, 6.1, 83.3],
    ];
    const AIM: [Vector; 20] = [
        [27.5, 18.8, 78.0],
        [27.5, 19.5, 78.0],
        [27.5, 24.6, 77.0],
        [27.5, 22.8, 62.0],
        [29.0, 23.1, 48.0],
        [26.0, 21.8, 40.0],
        [26.0, 21.0, 25.0],
        [28.0, 22.3, 15.0],
        [29.0, 21.9, 10.0],
        [47.0, 18.0, 18.3],
        [57.0, 12.0, 18.0],
        [66.0, 8.0, 18.0],
        [76.0, 5.0, 22.0],
        [82.0, 4.0, 27.0],
        [75.0, 4.8, 44.0],
        [74.0, 5.2, 55.0],
        [55.0, 4.8, 50.9],
        [87.0, 5.4, 54.0],
        [77.0, 4.2, 77.0],
        [77.0, 5.3, 91.0],
    ];
    const TIMES: [f32; PATH.len()] = [
        0.0, 3.7, 7.4, 11.1, 14.8, 18.5, 22.2, 25.9, 29.6, 33.3, 37.0, 40.8, 44.5, 48.2, 50.8,
        52.3, 54.0, 55.8, 58.2, DURATION,
    ];
    let i = TIMES
        .partition_point(|&key| key <= time)
        .saturating_sub(1)
        .min(TIMES.len() - 2);
    let t = i as f32 + ((time - TIMES[i]) / (TIMES[i + 1] - TIMES[i])).clamp(0.0, 1.0);
    (spline(&PATH, t), spline(&AIM, t))
}

fn shading(temple: &Temple, hit: &engine::Hit, time: f32) -> Vector {
    let material = temple.material(hit.cell).expect("hit inside temple");
    let albedo = material.albedo(hit.cell);
    let light = temple.face_light(hit);
    add(
        std::array::from_fn(|axis| albedo[axis] * light[axis] * 2.1),
        temple.emission(hit.cell, material, time),
    )
}

fn surface(temple: &Temple, hit: &engine::Hit, point: Vector, ray: Vector, time: f32) -> Vector {
    let color = shading(temple, hit, time);
    if temple.material(hit.cell) != Some(temple::Material::Water) || hit.normal[1] < 0.5 {
        return color;
    }

    let wave_x = (point[0] * 2.0 + point[2] * 0.42 + time * 1.9).sin() * 0.038;
    let wave_z = (point[2] * 1.66 - point[0] * 0.61 - time * 1.45).cos() * 0.030;
    let normal = unit([wave_x, 1.0, wave_z]);
    let reflected = add(ray, scale(normal, -2.0 * dot(ray, normal)));
    let reflected_color = if reflected[1] > 0.0 {
        temple
            .trace(add(point, [0.0, 0.003, 0.0]), reflected)
            .map_or([0.0; 3], |reflection| shading(temple, &reflection, time))
    } else {
        [0.0; 3]
    };
    let fresnel = 0.18 + 0.67 * (1.0 + dot(ray, normal)).clamp(0.0, 1.0).powi(5);
    add(scale(color, 1.0 - fresnel), scale(reflected_color, fresnel))
}

fn render(temple: &Temple, hdr: &mut [Vector], depth: &mut [f32], time: f32, light_only: bool) {
    let (eye, target) = camera(time);
    let forward = unit(add(target, scale(eye, -1.0)));
    let right = unit(cross(forward, [0.0, 1.0, 0.0]));
    let up = cross(right, forward);
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(12);
    let rows = HEIGHT.div_ceil(workers);
    std::thread::scope(|scope| {
        for (band, (pixels, distances)) in hdr
            .chunks_mut(rows * WIDTH)
            .zip(depth.chunks_mut(rows * WIDTH))
            .enumerate()
        {
            scope.spawn(move || {
                for (i, (pixel, distance)) in pixels.iter_mut().zip(distances).enumerate() {
                    let x = (i % WIDTH) as f32 + 0.5 - WIDTH as f32 * 0.5;
                    let y = HEIGHT as f32 * 0.5 - (band * rows + i / WIDTH) as f32 - 0.5;
                    let ray = unit(add(
                        forward,
                        add(scale(right, x * PIXEL_SCALE), scale(up, y * PIXEL_SCALE)),
                    ));
                    let color = if let Some(hit) = temple.trace(eye, ray) {
                        *distance = hit.distance;
                        if light_only {
                            temple.face_light(&hit)
                        } else {
                            surface(temple, &hit, add(eye, scale(ray, hit.distance)), ray, time)
                        }
                    } else {
                        *distance = f32::INFINITY;
                        if light_only {
                            [0.0; 3]
                        } else {
                            temple.sky_color(ray)
                        }
                    };
                    *pixel = add(
                        color,
                        effects::shafts(temple, eye, ray, distance.min(150.0)),
                    );
                }
            });
        }
    });
    let view = effects::View {
        eye,
        forward,
        right,
        up,
    };
    if !light_only {
        effects::particles(temple, hdr, depth, &view, time);
    }
}

fn present(hdr: &[Vector], bloom: &mut [Vector], pixels: &mut [u32], aces: bool) {
    let encode = |linear: f32| {
        let x = linear.max(0.0);
        let x = if aces {
            (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)
        } else {
            x
        }
        .clamp(0.0, 1.0);
        let srgb = if x <= 0.0031308 {
            x * 12.92
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (srgb * 255.0 + 0.5) as u32
    };
    const RADIUS: usize = 6;
    let highlights = |color: Vector| {
        let peak = color[0].max(color[1]).max(color[2]);
        scale(color, (peak - 0.88).clamp(0.0, 1.0) / peak.max(1.0))
    };

    for (source, row) in hdr.chunks_exact(WIDTH).zip(bloom.chunks_exact_mut(WIDTH)) {
        let mut sum = source[..RADIUS]
            .iter()
            .copied()
            .map(highlights)
            .fold([0.0; 3], add);
        for (x, pixel) in row.iter_mut().enumerate() {
            if x + RADIUS < WIDTH {
                sum = add(sum, highlights(source[x + RADIUS]));
            }
            if x > RADIUS {
                sum = add(sum, scale(highlights(source[x - RADIUS - 1]), -1.0));
            }
            *pixel = sum;
        }
    }

    let mut columns = [[0.0; 3]; WIDTH];
    for y in 0..HEIGHT {
        for (x, sum) in columns.iter_mut().enumerate() {
            if y == 0 {
                for row in 0..RADIUS {
                    *sum = add(*sum, bloom[row * WIDTH + x]);
                }
            }
            if y + RADIUS < HEIGHT {
                *sum = add(*sum, bloom[(y + RADIUS) * WIDTH + x]);
            }
            if y > RADIUS {
                *sum = add(*sum, scale(bloom[(y - RADIUS - 1) * WIDTH + x], -1.0));
            }
            let i = y * WIDTH + x;
            let area = ((RADIUS * 2 + 1) * (RADIUS * 2 + 1)) as f32;
            let glow = scale(*sum, 0.78 / area);
            let [r, g, b] = add(hdr[i], glow).map(encode);
            pixels[i] = (r << 16) | (g << 8) | b;
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut output = None;
    let mut time = 0.0_f32;
    let mut aces = true;
    let mut light_only = false;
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
            Some("--no-aces") => aces = false,
            Some("--light-only") => light_only = true,
            Some("-h" | "--help") => {
                println!(
                    "cargo run --release --bin demo-temple -- [--time seconds] [--frame path.ppm] [--no-aces] [--light-only]"
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {}", arg.to_string_lossy()).into()),
        }
    }

    let mut temple = Temple::new();
    temple.prepare_light();
    let mut hdr = vec![[0.0; 3]; WIDTH * HEIGHT];
    let mut pixels = vec![0; WIDTH * HEIGHT];
    let mut depth = vec![0.0; WIDTH * HEIGHT];
    let mut bloom = vec![[0.0; 3]; WIDTH * HEIGHT];
    if let Some(path) = output {
        render(&temple, &mut hdr, &mut depth, time, light_only);
        present(&hdr, &mut bloom, &mut pixels, aces);
        let mut writer = BufWriter::new(std::fs::File::create(path)?);
        write!(writer, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
        for pixel in pixels {
            writer.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])?;
        }
        writer.flush()?;
        return Ok(());
    }

    let mut window = Window::new(
        "FastLight | Temple",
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
        if window.is_key_pressed(Key::A, KeyRepeat::No) {
            aces = !aces;
            dirty = true;
        }
        if window.is_key_pressed(Key::L, KeyRepeat::No) {
            light_only = !light_only;
            dirty = true;
        }
        if window.is_key_pressed(Key::R, KeyRepeat::No) {
            time = 0.0;
            paused = false;
        }
        let scrub =
            i32::from(window.is_key_down(Key::Right)) - i32::from(window.is_key_down(Key::Left));
        if scrub != 0 {
            time = (time + delta * 4.0 * scrub as f32).clamp(0.0, DURATION);
            paused = true;
        } else if !paused {
            time = (time + delta).min(DURATION);
        }

        if dirty || time != old_time {
            render(&temple, &mut hdr, &mut depth, time, light_only);
            present(&hdr, &mut bloom, &mut pixels, aces);
            dirty = false;
        }
        window.set_title(&format!(
            "FastLight | Temple | {time:04.1}/{DURATION:.0}s | Space: pause   Left/Right: seek   R: replay   L: {}   A: ACES {}",
            if light_only { "light only" } else { "scene" },
            if aces { "ON" } else { "OFF" }
        ));
        window.update_with_buffer(&pixels, WIDTH, HEIGHT)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use temple::Material;

    #[test]
    fn camera_path_stays_in_air() {
        let temple = Temple::new();
        for step in 0..=1040 {
            let time = DURATION * step as f32 / 1040.0;
            let (eye, target) = camera(time);
            assert!(
                temple.material(eye.map(|v| v.floor() as i32)) == Some(Material::Air),
                "camera blocked at {time}s"
            );
            assert!(dot(add(target, scale(eye, -1.0)), add(target, scale(eye, -1.0))) > 1.0);
        }
    }
}
