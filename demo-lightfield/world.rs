use crate::engine::{self, Pos};
use crate::{Vec3, add, scale};

pub const SIZE: Pos = [60, 23, 82];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Material {
    Air,
    Limestone,
    Basalt,
    Bronze,
    Tile,
    Crystal,
    Water,
}

impl Material {
    pub fn albedo(self, [x, y, z]: Pos) -> Vec3 {
        let grain = ((x * 739 + y * 911 + z * 577) & 31) as f32 / 31.0;
        let base = match self {
            Self::Air => [0.0; 3],
            Self::Limestone => [0.65, 0.53, 0.37],
            Self::Basalt => [0.22, 0.24, 0.29],
            Self::Bronze => [0.70, 0.45, 0.22],
            Self::Tile => [0.21, 0.42, 0.45],
            Self::Crystal => [0.46, 0.49, 0.52],
            Self::Water => [0.09, 0.23, 0.27],
        };
        let seam = if self == Self::Limestone && y % 3 == 0 {
            0.78
        } else {
            1.0
        };
        scale(base, (0.87 + grain * 0.13) * seam)
    }
}

pub struct Source {
    pub cell: Pos,
    pub color: Vec3,
}

pub const SOURCES: [Source; 7] = [
    Source {
        cell: [24, 5, 65],
        color: [1.0, 0.39, 0.072],
    },
    Source {
        cell: [36, 5, 64],
        color: [0.04, 0.61, 1.0],
    },
    Source {
        cell: [22, 6, 50],
        color: [0.34, 0.09, 1.0],
    },
    Source {
        cell: [38, 6, 49],
        color: [0.08, 1.0, 0.49],
    },
    Source {
        cell: [30, 8, 34],
        color: [1.0, 0.68, 0.26],
    },
    Source {
        cell: [20, 7, 27],
        color: [1.0, 0.12, 0.24],
    },
    Source {
        cell: [40, 7, 27],
        color: [0.07, 0.56, 1.0],
    },
];

pub struct World {
    cells: Vec<Material>,
}

fn index([x, y, z]: Pos) -> Option<usize> {
    let [w, h, d] = SIZE;
    if (0..w).contains(&x) && (0..h).contains(&y) && (0..d).contains(&z) {
        Some(((y * d + z) * w + x) as usize)
    } else {
        None
    }
}

impl World {
    pub fn new() -> Self {
        let mut world = Self {
            cells: vec![Material::Air; SIZE.into_iter().product::<i32>() as usize],
        };
        world.build();
        world
    }

    pub fn material(&self, cell: Pos) -> Option<Material> {
        index(cell).map(|i| self.cells[i])
    }

    fn set(&mut self, cell: Pos, material: Material) {
        if let Some(i) = index(cell) {
            self.cells[i] = material;
        }
    }

    fn block(&mut self, [x0, y0, z0]: Pos, [x1, y1, z1]: Pos, material: Material) {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    self.set([x, y, z], material);
                }
            }
        }
    }

    fn arch(&mut self, z: i32) {
        self.block([16, 1, z], [44, 16, z + 1], Material::Limestone);
        for y in 1..=15 {
            let crown = (y - 6).max(0);
            let half = ((82 - crown * crown).max(0) as f32).sqrt() as i32;
            self.block([30 - half, y, z], [30 + half, y, z + 1], Material::Air);
            let lip = if y >= 6 {
                Material::Bronze
            } else {
                Material::Basalt
            };
            for x in [29 - half, 31 + half] {
                self.set([x, y, z + 2], lip);
            }
        }
        self.block([16, 16, z + 2], [44, 16, z + 2], Material::Bronze);
    }

    fn build(&mut self) {
        self.block([11, 0, 7], [49, 0, 80], Material::Basalt);
        self.block([14, 17, 8], [46, 18, 79], Material::Basalt);
        self.block([13, 1, 8], [14, 17, 79], Material::Limestone);
        self.block([46, 1, 8], [47, 17, 79], Material::Limestone);
        self.block([14, 1, 8], [46, 17, 9], Material::Basalt);
        for z in [59, 43, 20] {
            self.arch(z);
        }

        for z in [25, 32, 38, 47, 54, 64, 71, 77] {
            for x in [17, 43] {
                self.block([x - 1, 1, z - 1], [x + 1, 2, z + 1], Material::Basalt);
                self.block([x, 3, z], [x, 14, z], Material::Limestone);
                self.block([x - 1, 15, z - 1], [x + 1, 15, z + 1], Material::Bronze);
            }
        }
        self.block([19, 1, 23], [25, 1, 74], Material::Water);
        self.block([35, 1, 23], [41, 1, 74], Material::Water);
        self.block([26, 1, 21], [34, 1, 78], Material::Limestone);
        for z in 23..=77 {
            for x in [26, 34] {
                self.set([x, 1, z], Material::Bronze);
            }
            if z % 4 == 0 {
                for x in 28..=32 {
                    self.set([x, 1, z], Material::Tile);
                }
            }
        }
        for z in [29, 47, 60] {
            self.block([18, 1, z], [42, 1, z + 1], Material::Limestone);
        }

        for source in &SOURCES {
            let [x, y, z] = source.cell;
            if [x, z] == [30, 34] {
                self.block([27, 2, 31], [33, 2, 37], Material::Bronze);
                self.block([29, 3, 33], [31, 4, 35], Material::Basalt);
            } else {
                self.block([x, 2, z], [x, y - 1, z], Material::Bronze);
            }
            self.set(source.cell, Material::Crystal);
        }

        for (dy, dx, radius, material) in [
            (0, 0, 7.0, Material::Bronze),
            (0, 0, 4.7, Material::Tile),
            (1, 0, 6.9, Material::Basalt),
        ] {
            for x in -8..=8 {
                for y in -7..=7 {
                    let distance = ((x * x + y * y) as f32).sqrt();
                    if (distance - radius).abs() < 0.47 {
                        self.set([30 + x + dx, 8 + y + dy, 34], material);
                    }
                }
            }
        }

        // Louver wall between the violet and green lights. The narrow slots
        // reveal where light can flow around stone.
        for x in [23, 26, 34, 37] {
            self.block([x, 2, 45], [x, 9, 45], Material::Basalt);
        }
        self.block([22, 10, 45], [38, 10, 45], Material::Bronze);
        for z in [13, 16, 19] {
            self.block([20, 1, z], [40, 1 + (20 - z) / 3, z], Material::Limestone);
        }
    }

    pub fn trace(&self, origin: Vec3, ray: Vec3, limit: f32) -> Option<engine::Hit> {
        engine::trace(origin, ray, limit, |cell| {
            self.material(cell).map(|m| m != Material::Air)
        })
    }

    pub fn reflection(&self, origin: Vec3, ray: Vec3) -> Option<engine::Hit> {
        self.trace(add(origin, [0.0, 0.002, 0.0]), ray, 90.0)
    }
}
