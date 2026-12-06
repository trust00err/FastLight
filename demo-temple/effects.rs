use crate::temple::Temple;
use crate::{HEIGHT, PIXEL_SCALE, Vector, WIDTH, add, dot, scale, unit};

const BURST_TIME: f32 = 29.0;
const ALTAR_CELL: [i32; 3] = [27, 7 + crate::temple::GROUND, 12];
const ALTAR: Vector = [27.5, ALTAR_CELL[1] as f32 + 0.5, 13.12];

pub fn pulse(time: f32) -> f32 {
    let age = time - BURST_TIME;
    if age < 0.0 {
        return 0.0;
    }
    (1.0 - (-age * 26.0).exp()) * (-age * 2.4).exp()
}

pub fn flicker([x, _, z]: [i32; 3], time: f32) -> f32 {
    let phase = x as f32 * 0.49 + z as f32 * 0.81;
    0.92 + 0.16 * (time * 9.0 + phase).sin() + 0.10 * (time * 17.3 - phase).sin()
}

pub fn shafts(temple: &Temple, eye: Vector, ray: Vector, limit: f32) -> Vector {
    if eye[1] < crate::temple::GROUND as f32 {
        return [0.0; 3];
    }
    let sun = crate::temple::SUN;
    let axis = scale(sun, -1.0);
    let along = dot(ray, axis);
    let velocity = add(ray, scale(axis, -along));
    let a = dot(velocity, velocity);
    if a < 0.0001 {
        return [0.0; 3];
    }

    let mut scatter = [0.0; 3];
    for z in [25.8, 36.8] {
        let offset = add(eye, [-27.5, -(20.0 + crate::temple::GROUND as f32), -z]);
        let depth = dot(offset, axis);
        let radial = add(offset, scale(axis, -depth));
        let b = dot(radial, velocity);
        let c = dot(radial, radial) - 2.25;
        let discriminant = b * b - a * c;
        if discriminant <= 0.0 {
            continue;
        }
        let root = discriminant.sqrt();
        let start = ((-b - root) / a).max(0.0);
        let end = ((-b + root) / a).min(limit);
        if end <= start {
            continue;
        }
        let step = (end - start) / 5.0;
        for i in 0..5 {
            let t = start + (i as f32 + 0.5) * step;
            let axial = depth + along * t;
            if !(0.0..24.0).contains(&axial) {
                continue;
            }
            let point = add(eye, scale(ray, t));
            if temple.trace(point, sun).is_none() {
                let radius = add(radial, scale(velocity, t));
                let density = (1.0 - dot(radius, radius) / 2.25).max(0.0);
                let cell = point.map(|axis| axis.floor() as i32);
                let light = temple.voxel_light(cell);
                scatter = add(scatter, scale(light, density * (1.0 - axial / 24.0) * step));
            }
        }
    }
    scale(scatter, 0.25)
}

pub struct View {
    pub eye: Vector,
    pub forward: Vector,
    pub right: Vector,
    pub up: Vector,
}

struct Particles<'a> {
    hdr: &'a mut [Vector],
    depth: &'a [f32],
    view: &'a View,
}

impl Particles<'_> {
    fn draw(&mut self, position: Vector, size: f32, color: Vector) {
        let relative = add(position, scale(self.view.eye, -1.0));
        let z = dot(relative, self.view.forward);
        if z <= 0.15 {
            return;
        }

        let focal = 1.0 / (z * PIXEL_SCALE);
        let x = WIDTH as f32 * 0.5 + dot(relative, self.view.right) * focal - 0.5;
        let y = HEIGHT as f32 * 0.5 - dot(relative, self.view.up) * focal - 0.5;
        let radius = (size * focal).clamp(0.65, 36.0);
        let range = |center: f32, limit: usize| {
            (center - radius).floor().max(0.0) as usize
                ..((center + radius).ceil().max(0.0) as usize).min(limit)
        };
        let distance = dot(relative, relative).sqrt();
        for row in range(y, HEIGHT) {
            for column in range(x, WIDTH) {
                let i = row * WIDTH + column;
                if distance > self.depth[i] + 0.04 {
                    continue;
                }
                let dx = (column as f32 - x) / radius;
                let dy = (row as f32 - y) / radius;
                let alpha = (1.0 - dx * dx - dy * dy).max(0.0);
                self.hdr[i] = add(self.hdr[i], scale(color, alpha * alpha));
            }
        }
    }
}

fn noise(seed: u32) -> f32 {
    let hash = seed.wrapping_mul(0x9E37_79B9);
    ((hash ^ (hash >> 16)) & 0xFFFF) as f32 / 65535.0
}

pub fn particles(temple: &Temple, hdr: &mut [Vector], depth: &[f32], view: &View, time: f32) {
    let mut canvas = Particles { hdr, depth, view };

    for (i, [x, y, z]) in temple.flames().enumerate() {
        let origin = [x as f32 + 0.5, y as f32 + 0.89, z as f32 + 0.5];
        let brightness = flicker([x, y, z], time);
        for j in 0..14 {
            let seed = (i * 43 + j * 7) as u32;
            let age = (time * (0.65 + noise(seed) * 0.46) + noise(seed + 1)).fract();
            let sway = (time * 3.8 + noise(seed + 2) * 9.5).sin();
            let offset = [
                (noise(seed + 3) - 0.5) * (0.29 + age * 0.58) + sway * age * 0.18,
                age * (0.55 + noise(seed + 4) * 1.22),
                (noise(seed + 5) - 0.5) * (0.29 + age * 0.70),
            ];
            let orange = scale(temple.voxel_light([x, y, z]), 2.8 - age);
            let life = ((1.0 - age) * 3.0).min(1.0);
            let size = (0.14 - 0.10 * age) * (0.55 + noise(seed + 6) * 0.8);
            canvas.draw(add(origin, offset), size, scale(orange, life * brightness));
        }
    }

    let age = time - BURST_TIME;
    if !(0.0..2.65).contains(&age) {
        return;
    }
    let flash = pulse(time);
    let crystal = temple.voxel_light(ALTAR_CELL);
    canvas.draw(ALTAR, 0.64 + age * 0.92, scale(crystal, flash * 14.0));

    for i in 0..105 {
        let seed = i * 7 + 909;
        let direction = unit([
            noise(seed) - 0.5,
            noise(seed + 1) * 0.86 + 0.06,
            noise(seed + 2) * 0.75 - 0.18,
        ]);
        let speed = 1.6 + noise(seed + 3) * 5.6;
        let mut position = add(ALTAR, scale(direction, speed * age));
        position[1] -= age * age * 1.48;
        let point = position.map(|axis| axis.floor() as i32);
        if temple.material(point) != Some(crate::temple::Material::Air)
            || !crate::engine::visible(ALTAR, position, |cell| {
                temple
                    .material(cell)
                    .map(|material| material != crate::temple::Material::Air)
            })
        {
            continue;
        }
        let color = scale(crystal, 2.6 + noise(seed + 6) * 1.7);
        let fade = (1.0 - age / (1.75 + noise(seed + 4) * 0.9)).max(0.0);
        canvas.draw(
            position,
            0.05 + noise(seed + 5) * 0.13,
            scale(color, fade * fade * 2.0),
        );
    }
}
