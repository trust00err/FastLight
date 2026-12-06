use crate::engine::{self, Pos, Voxel, link_neighbors, update_scene};
use crate::{SUN, Vec3};
use std::collections::HashMap;

const WIDTH: i32 = 120;
const HEIGHT: i32 = 34;
const DEPTH: i32 = 120;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Material {
    Air,
    Sand,
    Rock,
    Masonry,
    Trunk,
    Leaf,
    Water,
    Cyan,
    Amber,
}

impl Material {
    pub(super) fn albedo(self, cell: Pos) -> Vec3 {
        let grain = noise(cell);
        match self {
            Self::Air => Vec3(0.0, 0.0, 0.0),
            Self::Sand => {
                let [x, _, z] = cell.map(|v| v as f32);
                let ripple = (x * 0.81 + z * 1.21 + (x * 0.23).sin()).sin();
                Vec3(0.68, 0.32, 0.115) * (0.92 + grain * 0.16 + ripple * 0.045)
            }
            Self::Rock => {
                Vec3(0.36, 0.145, 0.071) * (0.66 + grain * 0.32 + (cell[1] % 3) as f32 * 0.1)
            }
            Self::Masonry => Vec3(0.61, 0.35, 0.17) * (0.76 + grain * 0.26),
            Self::Trunk => {
                Vec3(0.27, 0.111, 0.044) * (0.72 + grain * 0.25 + (cell[1] % 2) as f32 * 0.2)
            }
            Self::Leaf => Vec3(0.062, 0.24, 0.077).mix(Vec3(0.23, 0.40, 0.088), grain),
            Self::Water => Vec3(0.019, 0.22, 0.23) * (0.78 + grain * 0.35),
            Self::Cyan | Self::Amber => Vec3(0.23, 0.23, 0.23),
        }
    }
}

pub(super) struct Emitter {
    pub cell: Pos,
    color: [f32; 3],
}

impl Emitter {
    pub(super) fn center(&self) -> Vec3 {
        let [x, y, z] = self.cell.map(|v| v as f32 + 0.5);
        Vec3(x, y, z)
    }
}

pub(super) struct Hit {
    pub cell: Pos,
    pub material: Material,
    pub distance: f32,
    pub normal: Vec3,
}

const LIGHT_RESOLUTION: i32 = 2;
const FACES: [Pos; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];
const BLACK: Vec3 = Vec3(0.0, 0.0, 0.0);

type LightField = HashMap<Pos, Vec3>;

struct LightMaps {
    lamps: LightField,
    daylight: LightField,
}

fn geometry_cell(light_cell: Pos) -> Pos {
    light_cell.map(|axis| axis.div_euclid(LIGHT_RESOLUTION))
}

fn light_cell(point: Vec3) -> Pos {
    point
        .array()
        .map(|axis| (axis * LIGHT_RESOLUTION as f32).floor() as i32)
}

fn face_light_cell(cell: Pos, point: Vec3, normal: Vec3) -> Pos {
    let point = light_cell(point);
    let normal = normal.array();
    std::array::from_fn(|axis| {
        let start = cell[axis] * LIGHT_RESOLUTION;
        if normal[axis] < 0.0 {
            start - 1
        } else if normal[axis] > 0.0 {
            start + LIGHT_RESOLUTION
        } else {
            point[axis].clamp(start, start + LIGHT_RESOLUTION - 1)
        }
    })
}

fn light_field(scene: HashMap<Pos, Voxel>) -> LightField {
    scene
        .into_iter()
        .filter_map(|(cell, voxel)| {
            let [r, g, b] = voxel.linear_color();
            (r > 0.0 || g > 0.0 || b > 0.0).then_some((cell, Vec3(r, g, b)))
        })
        .collect()
}

pub(super) struct World {
    cells: Vec<Material>,
    lighting: Option<LightMaps>,
    pub emitters: [Emitter; 2],
}

fn index([x, y, z]: Pos) -> Option<usize> {
    if (0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y) && (0..DEPTH).contains(&z) {
        Some(((y * DEPTH + z) * WIDTH + x) as usize)
    } else {
        None
    }
}

fn noise([x, y, z]: Pos) -> f32 {
    let mut hash = (x as u32).wrapping_mul(73_856_093)
        ^ (y as u32).wrapping_mul(19_349_663)
        ^ (z as u32).wrapping_mul(83_492_791);
    hash = (hash ^ (hash >> 13)).wrapping_mul(0x5bd1_ee95);
    ((hash ^ (hash >> 15)) & 1023) as f32 / 1023.0
}

fn pond(x: i32, z: i32) -> f32 {
    let dx = (x - 34) as f32 / 13.0;
    let dz = (z - 65) as f32 / 9.0;
    dx * dx + dz * dz + (dx * 5.0 + dz * 4.0).sin() * 0.10
}

fn terrain(x: i32, z: i32) -> i32 {
    if pond(x, z) < 1.12 {
        return 2;
    }
    let (x, z) = (x as f32, z as f32);
    let wave = (x * 0.085 + z * 0.095 + (z * 0.046).cos() * 1.7)
        .sin()
        .max(0.0);
    let flats = (1.0 - ((x - 51.0) / 26.0).powi(2) - ((z - 60.0) / 26.0).powi(2)).clamp(0.0, 1.0);
    let dunes = (1.0 - z / 95.0).max(0.0) * wave.powi(3) * 9.0;
    (3.3 + (1.0 - flats) * (wave * 2.4 + dunes) + (z * 0.155 - x * 0.053).sin() * 0.85).round()
        as i32
}

impl World {
    pub(super) fn new() -> Self {
        let count = (WIDTH * HEIGHT * DEPTH) as usize;
        let mut world = Self {
            cells: vec![Material::Air; count],
            lighting: None,
            emitters: [
                Emitter {
                    cell: [46, 9, 60],
                    color: [65.0, 200.0, 255.0],
                },
                Emitter {
                    cell: [60, 9, 60],
                    color: [255.0, 146.0, 49.0],
                },
            ],
        };

        for z in 0..DEPTH {
            for x in 0..WIDTH {
                for y in 0..=terrain(x, z) {
                    world.put([x, y, z], Material::Sand);
                }
                if pond(x, z) < 1.0 {
                    world.put([x, 3, z], Material::Water);
                }
            }
        }

        for (x, z, height, twist) in [
            (26, 74, 12, 0.2),
            (36, 73, 9, 1.3),
            (25, 58, 8, 2.1),
            (68, 76, 13, 0.8),
            (77, 67, 10, 0.0),
            (66, 52, 9, 2.6),
            (42, 44, 8, 1.1),
            (12, 63, 10, 1.8),
        ] {
            world.palm(x, z, height, twist);
        }

        for (x, z, radius, height) in [
            (19, 28, 12, 11),
            (88, 30, 13, 13),
            (104, 49, 9, 10),
            (6, 43, 9, 8),
            (33, 23, 6, 7),
            (80, 84, 5, 5),
            (21, 86, 4, 3),
            (66, 78, 4, 2),
        ] {
            world.outcrop(x, z, radius, height);
        }

        world.ruins();

        world
    }

    fn put(&mut self, cell: Pos, material: Material) {
        if let Some(i) = index(cell) {
            self.cells[i] = material;
        }
    }

    fn palm(&mut self, x: i32, z: i32, height: i32, twist: f32) {
        let base = terrain(x, z);
        let lean_x = |t: f32| (twist.cos() * t * t * 2.2).round() as i32;
        let lean_z = |t: f32| (twist.sin() * t * t * 2.2).round() as i32;
        for dy in 1..=height {
            let t = dy as f32 / height as f32;
            let (cx, cz) = (x + lean_x(t), z + lean_z(t));
            self.put([cx, base + dy, cz], Material::Trunk);
            if dy < height / 3 {
                self.put([cx + 1, base + dy, cz], Material::Trunk);
            }
            if dy > 1 {
                self.put([cx, base + dy - 1, cz], Material::Trunk);
            }
        }
        let [cx, cy, cz] = [x + lean_x(1.0), base + height, z + lean_z(1.0)];
        for frond in 0..8 {
            let angle = twist + std::f32::consts::TAU * frond as f32 / 8.0;
            let (sin, cos) = angle.sin_cos();
            let length = 4.6 + noise([x, frond, z]) * 2.3;
            for step in 0..=24 {
                let t = step as f32 / 24.0;
                let rise = 0.5 + 6.4 * t - 8.5 * t * t;
                let span = if (0.18..0.75).contains(&t) { 1 } else { 0 };
                for side in -span..=span {
                    self.put(
                        [
                            cx + (cos * t * length - sin * side as f32).round() as i32,
                            cy + rise.round() as i32,
                            cz + (sin * t * length + cos * side as f32).round() as i32,
                        ],
                        Material::Leaf,
                    );
                }
            }
        }
    }

    fn outcrop(&mut self, x: i32, z: i32, radius: i32, height: i32) {
        let base = terrain(x, z);
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let distance = ((dx * dx + dz * dz * 2) as f32).sqrt() / radius as f32;
                let edge = (1.0 - distance).max(0.0);
                let top = base
                    + (height as f32 * edge.sqrt() * (0.73 + 0.27 * noise([x + dx, 0, z + dz])))
                        .round() as i32;
                let ground = terrain(x + dx, z + dz);
                if distance < 1.0 {
                    for y in ground + 1..=top {
                        self.put([x + dx, y, z + dz], Material::Rock);
                    }
                }
            }
        }
    }

    fn ruins(&mut self) {
        for z in 47..=60 {
            for x in 43..=63 {
                if z >= 51 || (46..=60).contains(&x) {
                    self.put([x, 4, z], Material::Masonry);
                }
            }
        }
        for z in 52..=55 {
            for y in 5..=17 {
                for x in 43..=63 {
                    let dx = (x - 53_i32).abs();
                    let arch_y = (y - 10_i32).max(0);
                    let arch = dx * dx + arch_y * arch_y;
                    if (arch > 24 && arch < 60) || (y <= 8 && (5..=8).contains(&dx)) {
                        self.put([x, y, z], Material::Masonry);
                    }
                }
            }
        }
        for (x, z, top) in [(42, 50, 11), (64, 51, 10), (45, 47, 9), (61, 47, 8)] {
            for y in 4..=top {
                for dx in 0..=1 {
                    for dz in 0..=1 {
                        self.put([x + dx, y, z + dz], Material::Masonry);
                    }
                }
            }
        }
        for i in 0..2 {
            let cell @ [x, y, z] = self.emitters[i].cell;
            for dy in 4..y {
                self.put([x, dy, z], Material::Masonry);
                if dy <= 6 {
                    self.put([x, dy, z + 1], Material::Masonry);
                    self.put([x + 1, dy, z], Material::Masonry);
                }
            }
            self.put(cell, [Material::Cyan, Material::Amber][i]);
        }
    }

    pub(super) fn prepare_lighting(&mut self) {
        if self.lighting.is_some() {
            return;
        }

        self.lighting = Some(LightMaps {
            lamps: self.propagate_lamps(),
            daylight: self.daylight(),
        });
    }

    fn propagate_lamps(&self) -> LightField {
        let mut scene = HashMap::new();
        const STEPS: i32 = 11 * LIGHT_RESOLUTION;
        let distro = 0.77_f32.powf(1.0 / LIGHT_RESOLUTION as f32);
        for emitter in &self.emitters {
            let [cx, cy, cz] = light_cell(emitter.center());
            for dy in -STEPS..=STEPS {
                for dz in -STEPS..=STEPS {
                    for dx in -STEPS..=STEPS {
                        if dx.abs() + dy.abs() + dz.abs() > STEPS {
                            continue;
                        }
                        let cell = [cx + dx, cy + dy, cz + dz];
                        let Some(i) = index(geometry_cell(cell)) else {
                            continue;
                        };
                        let (weight, color) = match self.cells[i] {
                            Material::Air => (0.0, [0.0; 3]),
                            Material::Cyan => (1.0, self.emitters[0].color),
                            Material::Amber => (1.0, self.emitters[1].color),
                            _ => continue,
                        };
                        scene
                            .entry(cell)
                            .or_insert_with(|| Voxel::new(cell, weight, distro, color));
                    }
                }
            }
        }
        link_neighbors(&mut scene);
        for _ in 0..STEPS {
            // Opaque geometry has no nodes in this field, so it blocks propagation.
            update_scene(&mut scene);
        }
        light_field(scene)
    }

    fn daylight(&self) -> LightField {
        // Each exposed face seeds only its neighbouring air layer, at light-grid
        // resolution. A subcell shared by two faces keeps the brighter source.
        let mut scene: HashMap<Pos, Voxel> = HashMap::new();
        for y in 0..HEIGHT {
            for z in 0..DEPTH {
                for x in 0..WIDTH {
                    let cell = [x, y, z];
                    if self.cell_blocks(cell) != Some(true) {
                        continue;
                    }
                    for (face, [dx, dy, dz]) in FACES.into_iter().enumerate() {
                        let air = [x + dx, y + dy, z + dz];
                        if self.cell_blocks(air) != Some(false) {
                            continue;
                        }

                        let axis = face / 2;
                        let sides = [(axis + 1) % 3, (axis + 2) % 3];
                        let normal = Vec3(dx as f32, dy as f32, dz as f32);
                        let diffuse = normal.dot(SUN).max(0.0);
                        for v in 0..LIGHT_RESOLUTION {
                            for u in 0..LIGHT_RESOLUTION {
                                let mut sample = cell.map(|c| c * LIGHT_RESOLUTION);
                                sample[axis] += if face % 2 == 0 { LIGHT_RESOLUTION } else { -1 };
                                sample[sides[0]] += u;
                                sample[sides[1]] += v;
                                let [sx, sy, sz] =
                                    sample.map(|c| (c as f32 + 0.5) / LIGHT_RESOLUTION as f32);
                                let start = Vec3(sx, sy, sz)
                                    - normal * (0.5 / LIGHT_RESOLUTION as f32 - 0.001);
                                let sun =
                                    diffuse > 0.0 && self.visible(start, start + SUN * 180.0, None);
                                let sky = self.visible(
                                    start,
                                    start + Vec3(0.0, HEIGHT as f32, 0.0),
                                    None,
                                );
                                let ambient = if sky { 0.30 } else { 0.08 };
                                let sunlight = if sun { diffuse * 0.77 } else { 0.0 };
                                let radiance = Vec3(0.42, 0.49, 0.64) * ambient
                                    + Vec3(0.97, 0.66, 0.37) * sunlight;
                                let color =
                                    radiance.array().map(|value| value.powf(1.0 / 2.2) * 255.0);
                                let voxel = scene
                                    .entry(sample)
                                    .or_insert_with(|| Voxel::new(sample, 1.0, 0.27, [0.0; 3]));
                                for (current, source) in voxel.color.iter_mut().zip(color) {
                                    *current = current.max(source);
                                }
                            }
                        }
                    }
                }
            }
        }
        link_neighbors(&mut scene);
        for _ in 0..3 {
            update_scene(&mut scene);
        }
        light_field(scene)
    }

    pub(super) fn face_light(&self, hit: &Hit, point: Vec3) -> Vec3 {
        let cell = face_light_cell(hit.cell, point, hit.normal);
        let maps = self.lighting.as_ref().expect("prepared lighting");
        maps.daylight.get(&cell).copied().unwrap_or(BLACK)
            + maps.lamps.get(&cell).copied().unwrap_or(BLACK)
    }

    pub(super) fn lamp_light(&self, position: Vec3) -> Vec3 {
        self.lighting
            .as_ref()
            .and_then(|maps| maps.lamps.get(&light_cell(position)))
            .copied()
            .unwrap_or(BLACK)
    }

    pub(super) fn trace(&self, origin: Vec3, ray: Vec3, limit: f32) -> Option<Hit> {
        let hit = engine::trace(origin.array(), ray.array(), limit, |cell| {
            self.cell_blocks(cell)
        })?;
        let [nx, ny, nz] = hit.normal;
        Some(Hit {
            cell: hit.cell,
            material: self.cells[index(hit.cell)?],
            distance: hit.distance,
            normal: Vec3(nx, ny, nz),
        })
    }

    fn cell_blocks(&self, cell: Pos) -> Option<bool> {
        Some(self.cells[index(cell)?] != Material::Air)
    }

    pub(super) fn visible(&self, from: Vec3, to: Vec3, ignore: Option<Pos>) -> bool {
        engine::visible(from.array(), to.array(), |cell| {
            self.cell_blocks(cell)
                .map(|blocks| blocks && Some(cell) != ignore)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_sample_air_on_their_own_side() {
        let cell = [5, 6, 7];
        assert_eq!(
            face_light_cell(cell, Vec3(6.0, 6.25, 7.25), Vec3(1.0, 0.0, 0.0)),
            [12, 12, 14]
        );
        assert_eq!(
            face_light_cell(cell, Vec3(6.0, 6.75, 7.25), Vec3(1.0, 0.0, 0.0)),
            [12, 13, 14]
        );
        assert_eq!(
            face_light_cell(cell, Vec3(5.0, 6.25, 7.25), Vec3(-1.0, 0.0, 0.0)),
            [9, 12, 14]
        );
    }
}
