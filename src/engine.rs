//! Voxel scene with colour light propagation.
//!
//! Every [`Voxel`] is both a light source and a light carrier. On each
//! propagation step a block looks at its six axis-aligned neighbours, takes the
//! light they shine on it (their colour scaled by their `distro_weight`) and
//! keeps the brightest value per colour channel. That way light travels from
//! block to block together with its colour, one step per update.

use std::collections::{HashMap, HashSet};
use std::fmt;

/// World position of a voxel.
///
/// Integer coordinates keep the values `Hash + Eq`, so the type can be used as a
/// `HashMap` key (unlike `[f32; 3]`).
pub type Pos = [i32; 3];

/// Number of colour channels a light value has: red, green, blue.
const CHANNELS: usize = 3;

/// The six axis-aligned neighbours of a voxel: +X, -X, +Y, -Y, +Z, -Z.
const DIRECTIONS: [Pos; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

/// A single block of the scene.
#[derive(Clone, Debug)]
pub struct Voxel {
    /// Position of the block inside the scene.
    pub pos: Pos,
    /// Own brightness of the block.
    pub weight: f32,
    /// How much of this block's light reaches the next block (0.0..=1.0).
    pub distro_weight: f32,
    /// Current light colour of the block, one value per RGB channel.
    pub color: [f32; 3],
    /// Positions of all existing axis-aligned neighbours.
    pub neighbors: Vec<Pos>,
}

fn to_linear(srgb: f32) -> f32 {
    (srgb.clamp(0.0, 255.0) / 255.0).powf(2.2)
}

fn to_srgb(linear: f32) -> f32 {
    linear.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0
}

impl Voxel {
    /// Creates a voxel with the given position, light and no neighbours yet.
    ///
    /// `neighbors` starts empty; call [`Voxel::look_for_neighbors`] once the
    /// scene is built to fill it in.
    pub fn new(pos: Pos, weight: f32, distro_weight: f32, color: [f32; 3]) -> Self {
        Self {
            pos,
            weight,
            distro_weight,
            color,
            neighbors: Vec::new(),
        }
    }

    /// Fills `self.neighbors` with the positions of the blocks around this one.
    ///
    /// The method rewrites the neighbour list from scratch, so it is safe to call
    /// again after the scene has changed.
    #[allow(dead_code)]
    pub fn look_for_neighbors(&mut self, scene: &HashMap<Pos, Voxel>) {
        self.find_neighbors(|key| scene.contains_key(key));
    }

    fn find_neighbors(&mut self, contains: impl Fn(&Pos) -> bool) {
        self.neighbors.clear();

        for dir in DIRECTIONS {
            let key: Pos = [
                self.pos[0] + dir[0],
                self.pos[1] + dir[1],
                self.pos[2] + dir[2],
            ];

            if contains(&key) {
                self.neighbors.push(key);
            }
        }
    }

    /// Returns the current light colour in linear RGB.
    #[allow(dead_code)]
    pub fn linear_color(&self) -> [f32; CHANNELS] {
        self.color.map(to_linear)
    }

    /// The light this block shines onto its neighbours.
    ///
    /// Its own colour scaled by `distro_weight`, so a block that barely passes
    /// light on gives away only a fraction of its colour.
    fn spread(&self) -> [f32; CHANNELS] {
        let mut light = [0.0f32; CHANNELS];
        for c in 0..CHANNELS {
            light[c] = to_linear(self.color[c]) * self.distro_weight;
        }
        light
    }

    /// The light the block emits by itself.
    ///
    /// `weight` scales the block's own colour: a block with `weight == 0.0` does
    /// not shine at all and only relays light coming from its neighbours.
    fn own_light(&self) -> [f32; CHANNELS] {
        let mut light = [0.0f32; CHANNELS];
        for c in 0..CHANNELS {
            light[c] = to_linear(self.color[c]) * self.weight;
        }
        light
    }

    /// Computes the colour this block would have after one propagation step,
    /// without changing the block.
    ///
    /// For every channel the result is the brightest of the light the block emits
    /// by itself and the light arriving from all neighbours, clamped to the
    /// `0..=255` range the colours use. Colours stay `f32` so a beam can fade
    /// smoothly instead of snapping to whole numbers at every step.
    pub fn next_color(&self, scene: &HashMap<Pos, Voxel>) -> [f32; 3] {
        self.next_color_with_occlusion(scene, &|_| false)
    }

    fn next_color_with_occlusion(
        &self,
        scene: &HashMap<Pos, Voxel>,
        is_opaque: &impl Fn(Pos) -> bool,
    ) -> [f32; 3] {
        let own = self.own_light();
        let mut incoming = [0.0f32; CHANNELS];

        for pos in &self.neighbors {
            if is_opaque(*pos) {
                continue;
            }

            let Some(neighbor) = scene.get(pos) else {
                continue;
            };

            let light = neighbor.spread();
            for c in 0..CHANNELS {
                incoming[c] = incoming[c].max(light[c]);
            }
        }

        let mut color = [0.0f32; CHANNELS];
        for c in 0..CHANNELS {
            let linear_result = own[c].max(incoming[c]);
            color[c] = to_srgb(linear_result);
        }
        color
    }

    /// Updates the block colour with one propagation step.
    ///
    /// Light spreads from block to block together with its colour: this voxel
    /// takes whatever its neighbours shine on it and keeps the brightest value.
    #[allow(dead_code)]
    pub fn update(&mut self, scene: &HashMap<Pos, Voxel>) {
        self.color = self.next_color(scene);
    }

    /// Convenience string form of the block, e.g.
    /// `LightVoxel(Pos=[0, 0, 0], Light=[255, 40, 0])`.
    pub fn repr(&self) -> String {
        self.to_string()
    }
}

/// Prints a voxel the same way [`Voxel::repr`] does.
impl fmt::Display for Voxel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "LightVoxel(Pos={:?}, Light=[{:.0}, {:.0}, {:.0}])",
            self.pos, self.color[0], self.color[1], self.color[2]
        )
    }
}

/// Rebuilds the neighbour lists using the occupied positions of the scene.
pub fn link_neighbors(scene: &mut HashMap<Pos, Voxel>) {
    let positions: HashSet<_> = scene.keys().copied().collect();
    for voxel in scene.values_mut() {
        voxel.find_neighbors(|key| positions.contains(key));
    }
}

/// Advances the whole scene by one propagation step.
///
/// Compute the new colours before writing any of them, so the result does not
/// depend on HashMap iteration order.
pub fn update_scene(scene: &mut HashMap<Pos, Voxel>) {
    update_scene_with_occlusion(scene, |_| false);
}

/// Advances the scene while blocking light transfer out of opaque voxels.
///
/// An opaque voxel still records the light that reaches its surface. Its colour
/// is excluded when computing the incoming light of neighbouring voxels.
pub fn update_scene_with_occlusion(
    scene: &mut HashMap<Pos, Voxel>,
    is_opaque: impl Fn(Pos) -> bool,
) {
    let colors: Vec<_> = scene
        .iter()
        .map(|(&key, voxel)| (key, voxel.next_color_with_occlusion(scene, &is_opaque)))
        .collect();
    for (key, color) in colors {
        scene.get_mut(&key).expect("existing scene key").color = color;
    }
}

/// The first opaque voxel intersected by a ray.
#[allow(dead_code)]
pub struct Hit {
    pub cell: Pos,
    pub distance: f32,
    pub normal: [f32; 3],
}

/// Walks the voxels along a ray starting inside the grid.
///
/// Use a unit direction to express the limit and hit distance in voxel units.
/// The occupancy callback returns None outside the grid, Some(false) for a
/// transparent cell and Some(true) for an opaque cell.
#[allow(dead_code)]
pub fn trace(
    origin: [f32; 3],
    ray: [f32; 3],
    limit: f32,
    mut cell_state: impl FnMut(Pos) -> Option<bool>,
) -> Option<Hit> {
    let mut cell = origin.map(|x| x.floor() as i32);
    let step = ray.map(|d| if d < 0.0 { -1 } else { 1 });
    let delta = ray.map(|d| d.abs().recip());
    let mut next = std::array::from_fn::<_, 3, _>(|axis| {
        if ray[axis] == 0.0 {
            return f32::INFINITY;
        }
        let boundary = cell[axis] + i32::from(step[axis] > 0);
        (boundary as f32 - origin[axis]) / ray[axis]
    });
    let mut normal = [0.0, 1.0, 0.0];
    let mut distance = 0.0;
    while distance < limit {
        if cell_state(cell)? {
            return Some(Hit {
                cell,
                distance,
                normal,
            });
        }
        let axis = if next[0] <= next[1] && next[0] <= next[2] {
            0
        } else if next[1] <= next[2] {
            1
        } else {
            2
        };
        distance = next[axis];
        next[axis] += delta[axis];
        cell[axis] += step[axis];
        let sign = -step[axis] as f32;
        normal = match axis {
            0 => [sign, 0.0, 0.0],
            1 => [0.0, sign, 0.0],
            _ => [0.0, 0.0, sign],
        };
    }
    None
}

/// Tests the segment between two points for opaque voxels.
#[allow(dead_code)]
pub fn visible(from: [f32; 3], to: [f32; 3], cell_state: impl FnMut(Pos) -> Option<bool>) -> bool {
    let offset: [f32; 3] = std::array::from_fn(|axis| to[axis] - from[axis]);
    let distance = offset.iter().map(|value| value * value).sum::<f32>().sqrt();
    distance == 0.0
        || trace(
            from,
            offset.map(|value| value / distance),
            distance,
            cell_state,
        )
        .is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn propagates_one_voxel_per_step() {
        let source = [0, 0, 0];
        let near = [1, 0, 0];
        let far = [2, 0, 0];
        let mut scene = HashMap::from([
            (source, Voxel::new(source, 1.0, 0.8, [255.0, 80.0, 0.0])),
            (near, Voxel::new(near, 0.0, 0.8, [0.0; 3])),
            (far, Voxel::new(far, 0.0, 0.8, [0.0; 3])),
        ]);
        link_neighbors(&mut scene);

        for step in 0..3 {
            let expected: HashMap<_, _> = scene
                .iter()
                .map(|(&key, voxel)| {
                    let mut reference = voxel.clone();
                    reference.look_for_neighbors(&scene);
                    reference.update(&scene);
                    (key, reference.color)
                })
                .collect();
            update_scene(&mut scene);
            for (key, color) in expected {
                assert_eq!(scene[&key].color, color);
            }
            if step == 0 {
                assert_eq!(scene[&far].color, [0.0; 3]);
            }
        }
        assert!(scene[&near].color[0] > scene[&far].color[0]);
    }

    #[test]
    fn opaque_voxel_receives_light_without_relaying_it() {
        let source = [0, 0, 0];
        let wall = [1, 0, 0];
        let behind = [2, 0, 0];
        let mut scene = HashMap::from([
            (source, Voxel::new(source, 1.0, 0.8, [255.0, 0.0, 0.0])),
            (wall, Voxel::new(wall, 0.0, 0.8, [0.0; 3])),
            (behind, Voxel::new(behind, 0.0, 0.8, [0.0; 3])),
        ]);
        link_neighbors(&mut scene);

        for _ in 0..3 {
            update_scene_with_occlusion(&mut scene, |pos| pos == wall);
        }

        assert!(scene[&wall].color[0] > 0.0);
        assert_eq!(scene[&behind].color, [0.0; 3]);

        update_scene(&mut scene);
        assert!(scene[&behind].color[0] > 0.0);
    }

    #[test]
    fn segment_is_blocked_only_before_the_endpoint() {
        let cells = |[x, _, _]: Pos| (0..5).contains(&x).then_some(x == 2);
        let from = [0.5, 0.5, 0.5];
        assert!(visible(from, [1.5, 0.5, 0.5], cells));
        assert!(visible(from, [2.0, 0.5, 0.5], cells));
        assert!(!visible(from, [4.5, 0.5, 0.5], cells));

        let hit = trace(from, [1.0, 0.0, 0.0], 5.0, cells).expect("opaque voxel");
        assert_eq!(hit.cell, [2, 0, 0]);
        assert_eq!(hit.distance, 1.5);
        assert_eq!(hit.normal, [-1.0, 0.0, 0.0]);
    }
}
