//! Voxel scene with colour light propagation.
//!
//! Every [`Voxel`] is both a light source and a light carrier. On each
//! propagation step a block looks at its six axis-aligned neighbours, takes the
//! light they shine on it (their colour scaled by their `distro_weight`) and
//! keeps the brightest value per colour channel. That way light travels from
//! block to block together with its colour, one step per update.

use std::collections::HashMap;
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
    pub color: [u8; 3],
    /// Positions of all existing axis-aligned neighbours.
    pub neighbors: Vec<Pos>,
}

impl Voxel {
    /// Creates a voxel with the given position, light and no neighbours yet.
    ///
    /// `neighbors` starts empty; call [`Voxel::look_for_neighbors`] once the
    /// scene is built to fill it in.
    pub fn new(pos: Pos, weight: f32, distro_weight: f32, color: [u8; 3]) -> Self {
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
    pub fn look_for_neighbors(&mut self, scene: &HashMap<Pos, Voxel>) {
        self.neighbors.clear();

        for dir in DIRECTIONS {
            let key: Pos = [
                self.pos[0] + dir[0],
                self.pos[1] + dir[1],
                self.pos[2] + dir[2],
            ];

            if scene.contains_key(&key) {
                self.neighbors.push(key);
            }
        }
    }

    /// The light this block shines onto its neighbours.
    ///
    /// Its own colour scaled by `distro_weight`, so a block that barely passes
    /// light on gives away only a fraction of its colour.
    fn spread(&self) -> [f32; CHANNELS] {
        let mut light = [0.0f32; CHANNELS];
        for c in 0..CHANNELS {
            light[c] = self.color[c] as f32 * self.distro_weight;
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
            light[c] = self.color[c] as f32 * self.weight;
        }
        light
    }

    /// Computes the colour this block would have after one propagation step,
    /// without changing the block.
    ///
    /// For every channel the result is the maximum of the light the block emits
    /// by itself and the light arriving from all neighbours, clamped back into
    /// the `u8` range.
    pub fn next_color(&self, scene: &HashMap<Pos, Voxel>) -> [u8; 3] {
        let own = self.own_light();
        let mut incoming = [0.0f32; CHANNELS];

        for pos in &self.neighbors {
            let Some(neighbor) = scene.get(pos) else {
                continue;
            };

            let light = neighbor.spread();
            for c in 0..CHANNELS {
                // Python's `max(incoming[c], light[c])`.
                incoming[c] = incoming[c].max(light[c]);
            }
        }

        let mut color = [0u8; CHANNELS];
        for c in 0..CHANNELS {
            let lit = own[c].max(incoming[c]);
            color[c] = lit.clamp(0.0, u8::MAX as f32) as u8;
        }
        color
    }

    /// Updates the block colour with one propagation step.
    ///
    /// Light spreads from block to block together with its colour: this voxel
    /// takes whatever its neighbours shine on it and keeps the brightest value.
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
            "LightVoxel(Pos={:?}, Light={:?})",
            self.pos, self.color
        )
    }
}

/// Advances the whole scene by one propagation step.
///
/// A snapshot of the scene is taken first, so every block is updated from the
/// same state and the result does not depend on `HashMap` iteration order.
pub fn update_scene(scene: &mut HashMap<Pos, Voxel>) {
    let snapshot = scene.clone();
    for voxel in scene.values_mut() {
        voxel.update(&snapshot);
    }
}
