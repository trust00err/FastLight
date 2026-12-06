use crate::engine::{self, Pos, Voxel, link_neighbors, update_scene};
use std::collections::HashMap;

const WIDTH: i32 = 94;
const HEIGHT: i32 = 44;
const DEPTH: i32 = 154;
pub const GROUND: i32 = 13;
pub const SUN: [f32; 3] = [-0.536, 0.772, 0.343];
const STEPS: i32 = 15;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Material {
    Air,
    Sand,
    Stone,
    Trim,
    Basalt,
    Gold,
    Glaze,
    Cloth,
    Clay,
    Flame,
    Crystal,
    Water,
}

impl Material {
    pub fn albedo(self, [x, y, z]: Pos) -> [f32; 3] {
        let grain = ((x * 747 + y * 991 + z * 3137) & 31) as f32 / 31.0;
        let base = match self {
            Self::Air => [0.0; 3],
            Self::Sand => [0.62, 0.32, 0.15],
            Self::Stone => [0.56, 0.34, 0.19],
            Self::Trim => [0.69, 0.49, 0.29],
            Self::Basalt => [0.18, 0.21, 0.24],
            Self::Gold => [0.81, 0.44, 0.095],
            Self::Glaze => [0.075, 0.42, 0.46],
            Self::Cloth => [0.39, 0.052, 0.043],
            Self::Clay => [0.44, 0.19, 0.09],
            Self::Water => [0.20, 0.38, 0.41],
            Self::Flame | Self::Crystal => [0.33, 0.31, 0.26],
        };
        let mortar = if self == Self::Stone && y % 4 == 0 {
            0.80
        } else {
            1.0
        };
        base.map(|c| c * (0.85 + grain * 0.15) * mortar)
    }
}

struct Lamp {
    cell: Pos,
    color: [f32; 3],
    material: Material,
}

pub struct Temple {
    cells: Vec<Material>,
    lamps: Vec<Lamp>,
    light: Vec<[f32; 3]>,
    daylight: Vec<[f32; 3]>,
    elevation: i32,
}

fn index([x, y, z]: Pos) -> Option<usize> {
    if (0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y) && (0..DEPTH).contains(&z) {
        Some(((y * DEPTH + z) * WIDTH + x) as usize)
    } else {
        None
    }
}

impl Temple {
    pub fn new() -> Self {
        let count = (WIDTH * HEIGHT * DEPTH) as usize;
        let mut temple = Self {
            cells: vec![Material::Air; count],
            lamps: Vec::new(),
            light: vec![[0.0; 3]; count],
            daylight: vec![[0.0; 3]; count],
            elevation: GROUND,
        };
        temple.build();
        temple.elevation = 0;
        temple.desert();
        temple.basements();
        temple
    }

    pub fn material(&self, cell: Pos) -> Option<Material> {
        index(cell).map(|i| self.cells[i])
    }

    fn set(&mut self, [x, y, z]: Pos, material: Material) {
        if let Some(i) = index([x, y + self.elevation, z]) {
            self.cells[i] = material;
        }
    }

    fn block(&mut self, from: Pos, to: Pos, material: Material) {
        for y in from[1]..=to[1] {
            for z in from[2]..=to[2] {
                for x in from[0]..=to[0] {
                    self.set([x, y, z], material);
                }
            }
        }
    }

    fn column(&mut self, x: i32, z: i32, top: i32) {
        self.block([x - 2, 1, z - 2], [x + 2, 2, z + 2], Material::Trim);
        self.block([x - 1, 3, z - 1], [x + 1, top - 3, z + 1], Material::Stone);
        self.block([x - 1, 6, z - 1], [x + 1, 6, z + 1], Material::Glaze);
        self.block(
            [x - 2, top - 2, z - 2],
            [x + 2, top - 1, z + 2],
            Material::Trim,
        );
        self.block([x - 2, top, z - 2], [x + 2, top, z + 2], Material::Glaze);
    }

    fn statue(&mut self, x: i32, z: i32) {
        self.block([x - 3, 1, z - 2], [x + 3, 2, z + 2], Material::Trim);
        for side in [-2, 2] {
            self.block(
                [x + side - 1, 3, z - 1],
                [x + side + 1, 6, z + 1],
                Material::Basalt,
            );
            self.block(
                [x + side - 1, 3, z + 2],
                [x + side + 1, 3, z + 2],
                Material::Basalt,
            );
            self.block([x + side, 7, z], [x + side, 10, z + 1], Material::Basalt);
        }
        self.block([x - 1, 6, z - 1], [x + 1, 10, z + 1], Material::Basalt);
        self.block([x - 2, 10, z + 1], [x + 2, 10, z + 1], Material::Gold);
        self.block([x - 1, 11, z - 1], [x + 1, 13, z + 1], Material::Basalt);
        self.block([x - 2, 13, z - 1], [x + 2, 13, z + 1], Material::Gold);
        self.set([x, 12, z + 2], Material::Gold);
        self.set([x - 1, 12, z + 1], Material::Glaze);
        self.set([x + 1, 12, z + 1], Material::Glaze);
    }

    fn gate(&mut self, z: i32, top: i32) {
        self.block([9, 1, z], [45, top, z + 3], Material::Stone);
        self.block([21, 1, z], [33, 11, z + 3], Material::Air);
        self.block([23, 12, z], [31, 13, z + 3], Material::Air);
        self.block([9, top - 1, z - 1], [45, top, z + 4], Material::Trim);
        self.block([11, top + 1, z], [43, top + 1, z + 3], Material::Glaze);
        for x in 12..=42 {
            if x % 4 <= 1 {
                self.set([x, top - 3, z + 4], Material::Gold);
            }
        }
        for x in [20, 34] {
            self.block([x, 2, z + 4], [x, 12, z + 4], Material::Trim);
            self.block([x, 4, z + 5], [x, 10, z + 5], Material::Glaze);
        }
        self.block([25, 15, z + 4], [29, 15, z + 4], Material::Gold);
        self.block([27, 16, z + 4], [27, 17, z + 4], Material::Gold);
    }

    fn jar(&mut self, x: i32, z: i32) {
        self.block([x - 1, 1, z - 1], [x + 1, 1, z + 1], Material::Clay);
        self.block([x - 1, 2, z - 1], [x + 1, 2, z + 1], Material::Clay);
        self.block([x - 1, 2, z + 1], [x + 1, 2, z + 1], Material::Glaze);
        self.set([x, 3, z], Material::Clay);
    }

    fn lamp(&mut self, cell: Pos, material: Material, color: [f32; 3]) {
        self.set(cell, material);
        self.lamps.push(Lamp {
            cell: [cell[0], cell[1] + self.elevation, cell[2]],
            color,
            material,
        });
    }

    fn build(&mut self) {
        self.block([0, 0, 0], [54, 0, 101], Material::Sand);
        self.block([18, 0, 4], [36, 0, 92], Material::Trim);
        for z in 10..=89 {
            for x in [22, 32] {
                self.set([x, 0, z], Material::Glaze);
            }
            if z % 7 == 0 {
                for x in 24..=30 {
                    self.set([x, 0, z], Material::Gold);
                }
            }
        }

        self.gate(77, 20);
        self.gate(49, 19);
        for x in [12, 42] {
            self.block([x - 1, 1, 47], [x + 1, 8, 77], Material::Stone);
            self.block([x - 2, 8, 47], [x + 2, 9, 77], Material::Trim);
            for z in [59, 70] {
                self.column(x + (27 - x).signum() * 4, z, 15);
            }
        }
        self.statue(15, 85);
        self.statue(39, 85);
        self.statue(17, 54);
        self.statue(37, 54);
        for (x, z) in [
            (16, 79),
            (38, 82),
            (16, 62),
            (38, 56),
            (16, 44),
            (38, 36),
            (14, 22),
            (40, 15),
        ] {
            self.jar(x, z);
        }
        for z in [43, 35, 27] {
            for x in [20, 34] {
                self.block([x, 13, z], [x + 1, 17, z], Material::Cloth);
                self.set([x, 15, z], Material::Gold);
                self.set([x + 1, 16, z], Material::Gold);
                self.set([x, 12, z], Material::Cloth);
            }
        }
        for x in [13, 39] {
            for z in [31, 32, 33, 40] {
                self.set([x, 1, z], Material::Stone);
            }
        }

        for x in [10, 44] {
            self.block([x - 1, 1, 5], [x + 1, 19, 50], Material::Stone);
            for z in [17, 25, 33, 41] {
                self.column(x + (27 - x).signum() * 8, z, 17);
                self.block([11, 18, z - 1], [43, 19, z + 1], Material::Trim);
                self.block(
                    [x + (27 - x).signum() * 2, 4, z - 2],
                    [x + (27 - x).signum() * 2, 11, z + 2],
                    Material::Glaze,
                );
            }
        }
        self.block([9, 20, 5], [45, 21, 49], Material::Stone);
        for z in [24, 35] {
            self.block([25, 20, z], [29, 21, z + 3], Material::Air);
            self.block([24, 19, z - 1], [30, 19, z - 1], Material::Glaze);
        }
        self.block([9, 1, 4], [45, 20, 6], Material::Stone);
        self.block([19, 1, 7], [35, 1, 16], Material::Trim);
        self.block([21, 2, 7], [33, 2, 14], Material::Trim);
        self.block([23, 3, 7], [31, 3, 12], Material::Glaze);
        self.statue(27, 9);
        self.block([25, 15, 8], [29, 15, 10], Material::Gold);
        self.set([27, 16, 9], Material::Gold);
        for x in [19, 35] {
            self.block([x, 4, 7], [x, 15, 7], Material::Glaze);
        }

        for z in [12, 20, 30, 40, 52, 65, 75, 88] {
            for x in [20, 34] {
                self.block([x, 1, z], [x, 2, z], Material::Trim);
                self.set([x, 3, z], Material::Gold);
                let (material, color) = if z <= 20 {
                    (Material::Crystal, [65.0, 225.0, 255.0])
                } else {
                    (Material::Flame, [255.0, 162.0, 64.0])
                };
                self.lamp([x, 4, z], material, color);
            }
        }
        self.lamp([27, 7, 12], Material::Crystal, [80.0, 235.0, 255.0]);
        for cell in [[27, 19, 25], [27, 19, 36]] {
            let from = [
                cell[0] as f32 + 0.5,
                (cell[1] + GROUND) as f32 + 0.5,
                cell[2] as f32 + 0.5,
            ];
            if self.trace(from, SUN).is_none() {
                self.lamp(cell, Material::Air, [240.0, 208.0, 155.0]);
            }
        }
    }

    fn desert(&mut self) {
        for z in 0..DEPTH {
            for x in 0..WIDTH {
                if x < 55 && z < 102 {
                    continue;
                }
                let clearance = ((x - 27).abs() as f32 / 22.0).clamp(0.0, 1.0);
                let ridge = (x as f32 * 0.19 + z as f32 * 0.14 + (z as f32 * 0.052).sin() * 1.4)
                    .sin()
                    .max(0.0)
                    .powi(3);
                let top = GROUND + (ridge * clearance * 6.0) as i32;
                self.block([x, GROUND, z], [x, top, z], Material::Sand);
            }
        }
        self.block([24, GROUND, 93], [30, GROUND, 141], Material::Trim);
        for z in (95..=139).step_by(7) {
            for x in [23, 31] {
                self.set([x, GROUND, z], Material::Basalt);
            }
        }
        for (x, z, height) in [(12, 113, 8), (41, 118, 11), (16, 132, 5), (37, 100, 7)] {
            self.block(
                [x - 1, GROUND, z - 1],
                [x + 1, GROUND + 1, z + 1],
                Material::Trim,
            );
            self.block([x, GROUND + 2, z], [x, GROUND + height, z], Material::Stone);
            self.set([x, GROUND + height + 1, z], Material::Gold);
        }
    }

    fn basements(&mut self) {
        // Solid rock around the chambers keeps light out of the underground level.
        self.block([36, 0, 10], [92, 12, 95], Material::Basalt);
        self.block([42, 13, 14], [74, 22, 21], Material::Stone);
        self.block([39, 14, 15], [46, 20, 20], Material::Air);

        for x in 45..=69 {
            let floor = (GROUND - (x - 45) / 2).max(1);
            self.block([x, floor + 1, 15], [x, floor + 6, 20], Material::Air);
            self.block([x, floor, 15], [x, floor, 20], Material::Trim);
            if x % 6 == 1 {
                self.lamp([x, floor + 3, 15], Material::Flame, [227.0, 116.0, 41.0]);
            }
        }

        // Cistern, narrow silt gallery, side chapels and a second flooded crypt.
        for (from, to) in [
            ([65, 2, 13], [89, 11, 34]),
            ([73, 2, 35], [77, 7, 42]),
            ([63, 2, 43], [88, 10, 59]),
            ([74, 2, 60], [79, 7, 66]),
            ([65, 2, 67], [90, 11, 91]),
            ([57, 2, 48], [62, 7, 52]),
            ([49, 2, 44], [56, 9, 56]),
            ([89, 2, 48], [91, 8, 54]),
        ] {
            self.block(from, to, Material::Air);
        }

        for (from, to) in [
            ([66, 2, 22], [72, 2, 33]),
            ([78, 2, 14], [88, 2, 33]),
            ([66, 2, 68], [72, 2, 89]),
            ([81, 2, 68], [89, 2, 89]),
        ] {
            self.block(from, to, Material::Water);
        }
        for (from, to) in [
            ([73, 2, 22], [77, 2, 33]),
            ([73, 2, 68], [80, 2, 89]),
            ([64, 1, 50], [87, 1, 54]),
        ] {
            self.block(from, to, Material::Trim);
        }

        for (x, z, color) in [
            (69, 25, [45.0, 213.0, 255.0]),
            (83, 20, [32.0, 177.0, 255.0]),
            (84, 30, [68.0, 255.0, 201.0]),
            (75, 38, [142.0, 69.0, 211.0]),
            (65, 49, [212.0, 67.0, 255.0]),
            (54, 51, [185.0, 50.0, 244.0]),
            (86, 54, [255.0, 57.0, 42.0]),
            (79, 57, [255.0, 132.0, 56.0]),
            (69, 72, [58.0, 249.0, 127.0]),
            (85, 75, [92.0, 76.0, 255.0]),
            (69, 83, [27.0, 221.0, 255.0]),
            (85, 86, [240.0, 69.0, 255.0]),
            (77, 90, [255.0, 197.0, 76.0]),
        ] {
            self.block([x, 2, z], [x, 3, z], Material::Trim);
            self.lamp([x, 4, z], Material::Crystal, color);
        }

        for z in [24, 31, 72, 81, 87] {
            for x in [67, 87] {
                self.block([x, 2, z], [x + 1, 9, z + 1], Material::Stone);
                self.block([x - 1, 9, z - 1], [x + 2, 10, z + 2], Material::Glaze);
            }
        }
        // A wall divides the two colours in the gallery, with openings at its ends.
        self.block([72, 2, 47], [72, 9, 55], Material::Stone);
        self.block([71, 2, 50], [73, 6, 52], Material::Air);
        for z in [45, 59, 67, 89] {
            self.block([73, 7, z], [81, 7, z], Material::Trim);
            self.block([74, 8, z], [80, 8, z], Material::Glaze);
        }
        self.block([74, 3, 90], [80, 3, 91], Material::Gold);
        self.block([76, 5, 91], [78, 8, 91], Material::Glaze);
    }

    fn prepare_daylight(&mut self) {
        const FACES: [Pos; 6] = [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ];
        let mut scene = HashMap::new();
        for y in GROUND + 1..HEIGHT {
            for z in 0..DEPTH {
                for x in 0..WIDTH {
                    let cell = [x, y, z];
                    if self.material(cell) != Some(Material::Air) {
                        continue;
                    }
                    let from = [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5];
                    let mut source = [0.0_f32; 3];
                    let mut beside_surface = false;
                    for normal in FACES {
                        let surface = std::array::from_fn(|i| cell[i] - normal[i]);
                        if !self.material(surface).is_some_and(|m| m != Material::Air) {
                            continue;
                        }
                        beside_surface = true;
                        let sun = (normal[0] as f32 * SUN[0]
                            + normal[1] as f32 * SUN[1]
                            + normal[2] as f32 * SUN[2])
                            .max(0.0);
                        let start = std::array::from_fn(|i| from[i] - normal[i] as f32 * 0.498);
                        let sky = self.trace(start, [0.0, 1.0, 0.0]).is_none();
                        let direct = if sun > 0.0 && self.trace(start, SUN).is_none() {
                            sun
                        } else {
                            0.0
                        };
                        let diffuse = if sky { 0.18 } else { 0.0 };
                        let daylight = [
                            0.98 * direct + diffuse * 0.52,
                            0.73 * direct + diffuse * 0.71,
                            0.43 * direct + diffuse,
                        ];
                        for (channel, light) in source.iter_mut().zip(daylight) {
                            *channel = channel.max(light);
                        }
                    }
                    if beside_surface {
                        let color = source.map(|c| c.powf(1.0 / 2.2) * 255.0);
                        scene.insert(cell, Voxel::new(cell, 1.0, 0.29, color));
                    }
                }
            }
        }
        link_neighbors(&mut scene);
        for _ in 0..3 {
            update_scene(&mut scene);
        }
        for (cell, voxel) in scene {
            self.daylight[index(cell).expect("daylight voxel in world")] = voxel.linear_color();
        }
    }

    pub fn prepare_light(&mut self) {
        let mut scene = HashMap::new();
        for lamp in &self.lamps {
            let [x, y, z] = lamp.cell;
            for dy in -STEPS..=STEPS {
                for dz in -STEPS..=STEPS {
                    for dx in -STEPS..=STEPS {
                        if dx.abs() + dy.abs() + dz.abs() > STEPS {
                            continue;
                        }
                        let cell = [x + dx, y + dy, z + dz];
                        if self.material(cell) == Some(Material::Air) {
                            scene
                                .entry(cell)
                                .or_insert_with(|| Voxel::new(cell, 0.0, 0.84, [0.0; 3]));
                        }
                    }
                }
            }
        }
        for lamp in &self.lamps {
            let weight = if lamp.material == Material::Air {
                0.98
            } else {
                1.0
            };
            scene.insert(lamp.cell, Voxel::new(lamp.cell, weight, 0.84, lamp.color));
        }
        link_neighbors(&mut scene);
        for _ in 0..STEPS {
            update_scene(&mut scene);
        }
        for (cell, voxel) in scene {
            self.light[index(cell).expect("light in temple")] = voxel.linear_color();
        }
        self.prepare_daylight();
    }

    pub fn trace(&self, origin: [f32; 3], ray: [f32; 3]) -> Option<engine::Hit> {
        engine::trace(origin, ray, 150.0, |cell| {
            self.material(cell)
                .map(|material| material != Material::Air)
        })
    }

    pub fn sky_color(&self, ray: [f32; 3]) -> [f32; 3] {
        let color = self.daylight[index([27, GROUND + 1, 138]).expect("outdoor sample")];
        let fade = (1.0 - ray[1].max(0.0) * 2.2).clamp(0.0, 1.0);
        color.map(|channel| channel * (0.32 + fade * 0.76))
    }

    pub fn face_light(&self, hit: &engine::Hit) -> [f32; 3] {
        let cell = std::array::from_fn(|axis| hit.cell[axis] + hit.normal[axis] as i32);
        self.voxel_light(cell)
    }

    pub fn voxel_light(&self, cell: Pos) -> [f32; 3] {
        index(cell).map_or([0.0; 3], |i| {
            std::array::from_fn(|channel| self.light[i][channel] + self.daylight[i][channel])
        })
    }

    pub fn flames(&self) -> impl Iterator<Item = Pos> + '_ {
        self.lamps
            .iter()
            .filter(|lamp| lamp.material == Material::Flame)
            .map(|lamp| lamp.cell)
    }

    pub fn emission(&self, cell: Pos, material: Material, time: f32) -> [f32; 3] {
        if matches!(material, Material::Flame | Material::Crystal) {
            let gain = match material {
                Material::Flame => 1.55 * crate::effects::flicker(cell, time),
                Material::Crystal if cell == [27, 7 + GROUND, 12] => {
                    2.5 + crate::effects::pulse(time) * 4.0
                }
                _ => 2.5,
            };
            return self.light[index(cell).expect("lamp in temple")].map(|c| c * gain);
        }
        [0.0; 3]
    }
}
