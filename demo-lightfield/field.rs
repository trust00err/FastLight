use crate::engine::{Pos, Voxel, link_neighbors, update_scene};
use crate::world::{Material, SIZE, SOURCES, World};
use crate::{Vec3, add, scale};
use std::collections::HashMap;

const RESOLUTION: i32 = 2;
const STEPS: i32 = 30;
const TRANSMISSION: f32 = 0.896;
const GRID: Pos = [
    SIZE[0] * RESOLUTION,
    SIZE[1] * RESOLUTION,
    SIZE[2] * RESOLUTION,
];
const DARK: Vec3 = [0.0; 3];

struct Influence {
    index: usize,
    strength: f32,
    delay: usize,
}

pub struct LightField {
    colors: Vec<Vec3>,
    open: Vec<bool>,
    sources: Vec<Vec<Influence>>,
}

fn index([x, y, z]: Pos) -> Option<usize> {
    let [w, h, d] = GRID;
    if (0..w).contains(&x) && (0..h).contains(&y) && (0..d).contains(&z) {
        Some(((y * d + z) * w + x) as usize)
    } else {
        None
    }
}

fn parent(cell: Pos) -> Pos {
    cell.map(|c| c.div_euclid(RESOLUTION))
}

fn bake(world: &World, source: Pos) -> Vec<Influence> {
    let center = source.map(|c| c * RESOLUTION + RESOLUTION / 2);
    let mut scene = HashMap::new();
    for dy in -STEPS..=STEPS {
        for dz in -STEPS..=STEPS {
            let remaining = STEPS - dy.abs() - dz.abs();
            for dx in -remaining..=remaining {
                let cell = [center[0] + dx, center[1] + dy, center[2] + dz];
                let block = parent(cell);
                let emitting = block == source;
                if !emitting && world.material(block) != Some(Material::Air) {
                    continue;
                }
                let color = if emitting { [255.0; 3] } else { [0.0; 3] };
                let weight = if emitting { 1.0 } else { 0.0 };
                scene.insert(cell, Voxel::new(cell, weight, TRANSMISSION, color));
            }
        }
    }

    link_neighbors(&mut scene);
    for _ in 0..STEPS {
        update_scene(&mut scene);
    }
    let log_transmission = TRANSMISSION.ln();
    scene
        .into_iter()
        .filter_map(|(cell, voxel)| {
            let strength = voxel.linear_color()[0];
            if strength <= 0.0 {
                return None;
            }
            // Every air voxel uses the same transmission. The engine's attenuation
            // therefore also identifies the shortest path around solid geometry.
            let delay = (strength.ln() / log_transmission).round() as usize;
            Some(Influence {
                index: index(cell)?,
                strength,
                delay: delay.min(STEPS as usize),
            })
        })
        .collect()
}

fn wave(source: usize, time: f32) -> Vec3 {
    let color = SOURCES[source].color;
    let phase = source as f32 * 0.69;
    let wave = (time * 1.25 - phase).sin() * 0.5 + 0.5;
    let secondary = (time * 0.39 + phase * 1.4).sin() * 0.5 + 0.5;
    let intensity = 0.22 + 0.54 * wave.powi(3) + 0.18 * secondary;
    scale(color, intensity)
}

impl LightField {
    pub fn new(world: &World) -> Self {
        let [w, h, d] = GRID;
        let mut open = Vec::with_capacity((w * h * d) as usize);
        for y in 0..h {
            for z in 0..d {
                for x in 0..w {
                    open.push(world.material(parent([x, y, z])) == Some(Material::Air));
                }
            }
        }
        let sources = std::thread::scope(|scope| {
            let tasks: Vec<_> = SOURCES
                .iter()
                .map(|source| scope.spawn(|| bake(world, source.cell)))
                .collect();
            tasks
                .into_iter()
                .map(|task| task.join().expect("light propagation worker"))
                .collect()
        });
        Self {
            colors: vec![DARK; open.len()],
            open,
            sources,
        }
    }

    pub fn update(&mut self, time: f32) {
        self.colors.fill(DARK);
        for (i, source) in self.sources.iter().enumerate() {
            let waves: [Vec3; STEPS as usize + 1] =
                std::array::from_fn(|steps| wave(i, time - steps as f32 * 0.068));
            for influence in source {
                let light = scale(waves[influence.delay], influence.strength);
                let color = &mut self.colors[influence.index];
                for (channel, light) in color.iter_mut().zip(light) {
                    *channel = channel.max(light);
                }
            }
        }
    }

    pub fn emission(&self, cell: Pos) -> Vec3 {
        index(cell.map(|c| c * RESOLUTION + RESOLUTION / 2)).map_or(DARK, |i| self.colors[i])
    }

    pub fn sample(&self, point: Vec3, smooth: bool) -> Vec3 {
        let position = point.map(|c| c * RESOLUTION as f32 - 0.5);
        let nearest = position.map(|c| (c + 0.5).floor() as i32);
        if !smooth {
            return index(nearest)
                .filter(|&i| self.open[i])
                .map_or(DARK, |i| self.colors[i]);
        }

        let base = position.map(|c| c.floor() as i32);
        let fraction: Vec3 = std::array::from_fn(|axis| position[axis] - base[axis] as f32);
        let anchor = ((nearest[0] - base[0])
            | ((nearest[1] - base[1]) << 1)
            | ((nearest[2] - base[2]) << 2)) as usize;
        let indices: [Option<usize>; 8] = std::array::from_fn(|i| {
            let cell = std::array::from_fn(|axis| base[axis] + ((i >> axis) & 1) as i32);
            index(cell).filter(|&j| self.open[j])
        });
        let mask = indices.iter().enumerate().fold(0_u8, |mask, (i, cell)| {
            mask | (u8::from(cell.is_some()) << i)
        });
        let connected = connected_taps(mask, anchor);

        let mut color = DARK;
        let mut total = 0.0;
        for (i, cell) in indices.into_iter().enumerate() {
            if connected & (1 << i) == 0 {
                continue;
            }
            let weight: f32 = fraction
                .into_iter()
                .enumerate()
                .map(|(axis, v)| if i & (1 << axis) == 0 { 1.0 - v } else { v })
                .product();
            if let Some(j) = cell {
                color = add(color, scale(self.colors[j], weight));
                total += weight;
            }
        }
        if total > 0.0 {
            scale(color, total.recip())
        } else {
            DARK
        }
    }
}

fn connected_taps(mask: u8, anchor: usize) -> u8 {
    if mask == 0xff {
        return mask;
    }
    let mut reached = mask & (1 << anchor);
    loop {
        let adjacent = ((reached & 0x55) << 1)
            | ((reached & 0xaa) >> 1)
            | ((reached & 0x33) << 2)
            | ((reached & 0xcc) >> 2)
            | ((reached & 0x0f) << 4)
            | ((reached & 0xf0) >> 4);
        let next = reached | (mask & adjacent);
        if next == reached {
            return reached;
        }
        reached = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_disconnected_cells_across_solid_corner() {
        assert_eq!(connected_taps(0b0000_1001, 0), 0b0000_0001);
        assert_eq!(connected_taps(0b0000_1011, 0), 0b0000_1011);
    }

    #[test]
    fn interpolates_between_voxel_centers() {
        let count = GRID.into_iter().product::<i32>() as usize;
        let mut field = LightField {
            colors: vec![DARK; count],
            open: vec![false; count],
            sources: Vec::new(),
        };
        for x in 0..=1 {
            for y in 0..=1 {
                for z in 0..=1 {
                    let i = index([x, y, z]).expect("test cell");
                    field.open[i] = true;
                    field.colors[i] = [x as f32, y as f32, z as f32];
                }
            }
        }
        assert_eq!(field.sample([0.5; 3], true), [0.5; 3]);
        assert_eq!(field.sample([0.5; 3], false), [1.0; 3]);
        assert_eq!(field.sample([0.25; 3], true), DARK);
    }
}
