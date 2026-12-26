use glam::{Mat4, Vec3, Vec4, Vec4Swizzles};

/** What a light reaches: everything, or a sphere. */
#[derive(Clone, Copy, Debug)]
pub(crate) enum LightReach {
    Everything,
    Sphere { center: Vec3, radius: f32 },
}

/** The cells of one depth slice that a light reaches, from the first to the last column and row. */
#[derive(Clone, Copy)]
struct Block {
    light: u32,
    slice: usize,
    columns: [usize; 2],
    rows: [usize; 2],
}

/** Divides the view into cells and finds the lights that reach each of them, so that a pixel has to look at few. */
#[derive(Default)]
pub(crate) struct LightGrid {
    /** The first entry and the number of entries of every cell, and last of the lights that reach all cells. */
    pub cells: Vec<[u32; 2]>,
    /** Indices of lights. */
    pub entries: Vec<u32>,
    blocks: Vec<Block>,
    everywhere: Vec<u32>,
}

impl LightGrid {
    pub const COLUMNS: usize = 16;
    pub const ROWS: usize = 9;
    pub const SLICES: usize = 24;
    pub const CELLS: usize = Self::COLUMNS * Self::ROWS * Self::SLICES;
    /** The depth at which the second slice would start if the first were as deep as the others, as a power of two. */
    pub const FIRST_DEPTH: f32 = -1.0;
    pub const SLICES_PER_OCTAVE: f32 = 1.5;

    fn slice_start(slice: usize) -> f32 {
        match slice {
            0 => 0.0,
            Self::SLICES.. => f32::INFINITY,
            _ => (Self::FIRST_DEPTH + slice as f32 / Self::SLICES_PER_OCTAVE).exp2(),
        }
    }

    fn slice_of(depth: f32) -> usize {
        let slice = (depth.log2() - Self::FIRST_DEPTH) * Self::SLICES_PER_OCTAVE;
        (slice.max(0.0) as usize).min(Self::SLICES - 1)
    }

    /** The planes between the cells along one axis of the view, which face the later cells. */
    fn planes<const COUNT: usize>(axis: Vec4, depth: Vec4) -> [Vec4; COUNT] {
        std::array::from_fn(|index| {
            let edge = 2.0 * index as f32 / (COUNT - 1) as f32 - 1.0;
            let plane = axis - depth * edge;
            plane / plane.xyz().length().max(f32::MIN_POSITIVE)
        })
    }

    /** The first and the last cell along an axis that a sphere reaches. */
    fn span(planes: &[Vec4], center: Vec3, radius: f32) -> Option<[usize; 2]> {
        let distance = |plane: &Vec4| plane.dot(center.extend(1.0));
        let first = planes[1..]
            .iter()
            .position(|plane| distance(plane) < radius)?;
        let last = planes[..planes.len() - 1]
            .iter()
            .rposition(|plane| distance(plane) > -radius)?;
        (first <= last).then_some([first, last])
    }

    /** Finds the cells again for lights seen through a projection. */
    pub fn build(&mut self, projection: Mat4, lights: impl Iterator<Item = LightReach>) {
        let axes = projection.transpose();
        let depth = axes.w_axis;
        let columns: [Vec4; Self::COLUMNS + 1] = Self::planes(axes.x_axis, depth);
        let rows: [Vec4; Self::ROWS + 1] = Self::planes(axes.y_axis, depth);
        let depth_scale = depth.xyz().length();

        self.blocks.clear();
        self.everywhere.clear();
        for (light, reach) in lights.enumerate() {
            let light = light as u32;
            let LightReach::Sphere { center, radius } = reach else {
                self.everywhere.push(light);
                continue;
            };
            let first_block = self.blocks.len();
            let center_depth = depth.dot(center.extend(1.0));
            let radius_depth = radius * depth_scale;
            if center_depth + radius_depth <= 0.0 {
                continue;
            }
            for slice in Self::slice_of((center_depth - radius_depth).max(0.0))
                ..=Self::slice_of(center_depth + radius_depth)
            {
                // The part of the sphere in this slice fits a smaller one around the nearest point of the slice.
                let nearest =
                    center_depth.clamp(Self::slice_start(slice), Self::slice_start(slice + 1));
                let (center, radius) = if depth_scale > 0.0 {
                    let offset = (nearest - center_depth) / depth_scale;
                    (
                        center + depth.xyz() / depth_scale * offset,
                        (radius * radius - offset * offset).max(0.0).sqrt(),
                    )
                } else {
                    (center, radius)
                };
                if let (Some(columns), Some(rows)) = (
                    Self::span(&columns, center, radius),
                    Self::span(&rows, center, radius),
                ) {
                    self.blocks.push(Block {
                        light,
                        slice,
                        columns,
                        rows,
                    });
                }
            }
            let reached: usize = self.blocks[first_block..].iter().map(Block::size).sum();
            if reached == Self::CELLS {
                self.blocks.truncate(first_block);
                self.everywhere.push(light);
            }
        }
        self.fill();
    }

    fn fill(&mut self) {
        self.cells.clear();
        self.cells.resize(Self::CELLS + 1, [0, 0]);
        for block in &self.blocks {
            block.for_each_cell(|cell| self.cells[cell][1] += 1);
        }
        let mut start = 0;
        for cell in &mut self.cells {
            let count = std::mem::take(&mut cell[1]);
            cell[0] = start;
            start += count;
        }
        self.entries.clear();
        self.entries.resize(start as usize, 0);
        for block in &self.blocks {
            block.for_each_cell(|cell| {
                let [first, count] = &mut self.cells[cell];
                self.entries[(*first + *count) as usize] = block.light;
                *count += 1;
            });
        }
        self.cells[Self::CELLS] = [start, self.everywhere.len() as u32];
        self.entries.extend_from_slice(&self.everywhere);
    }
}

impl Block {
    fn size(&self) -> usize {
        (self.columns[1] - self.columns[0] + 1) * (self.rows[1] - self.rows[0] + 1)
    }

    fn for_each_cell(&self, mut visit: impl FnMut(usize)) {
        for row in self.rows[0]..=self.rows[1] {
            let start = (self.slice * LightGrid::ROWS + row) * LightGrid::COLUMNS;
            for column in self.columns[0]..=self.columns[1] {
                visit(start + column);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /** A small generator, so that a failure can be repeated. */
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }

        fn between(&mut self, low: f32, high: f32) -> f32 {
            low + (high - low) * self.next()
        }

        /** Small and large values are equally likely. */
        fn size(&mut self, low: f32, high: f32) -> f32 {
            self.between(low.log2(), high.log2()).exp2()
        }
    }

    fn perspective(cotangent: f32, aspect: f32) -> Mat4 {
        Mat4::from_cols(
            Vec4::new(cotangent / aspect, 0.0, 0.0, 0.0),
            Vec4::new(0.0, cotangent, 0.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0, 1.0),
            Vec4::new(0.0, 0.0, -1.0, 0.0),
        )
    }

    /** As in scene.wgsl. */
    fn cell_of(projection: Mat4, position: Vec3) -> usize {
        let clip = projection * position.extend(1.0);
        let along = |value: f32, count: usize| {
            (((value / clip.w * 0.5 + 0.5) * count as f32).max(0.0) as usize).min(count - 1)
        };
        (LightGrid::slice_of(clip.w) * LightGrid::ROWS + along(clip.y, LightGrid::ROWS))
            * LightGrid::COLUMNS
            + along(clip.x, LightGrid::COLUMNS)
    }

    fn lights_of(grid: &LightGrid, cell: usize) -> &[u32] {
        let [first, count] = grid.cells[cell];
        &grid.entries[first as usize..(first + count) as usize]
    }

    #[test]
    fn a_cell_has_every_light_that_reaches_a_point_in_it() {
        let mut random = Random(0x1234_5678_9ABC_DEF1);
        let mut grid = LightGrid::default();
        let (mut reached, mut listed, mut all) = (0, 0, 0);
        for _ in 0..40 {
            let projection = perspective(random.between(0.6, 4.0), random.between(1.0, 2.4));
            let inverse = projection.inverse();
            let point = |random: &mut Random, depth: f32| {
                let (x, y) = (random.between(-1.0, 1.0), random.between(-1.0, 1.0));
                let direction = inverse.project_point3(Vec3::new(x, y, 0.5));
                direction * (depth / direction.z)
            };
            let spheres: Vec<(Vec3, f32)> = (0..200)
                .map(|_| {
                    let depth = random.size(0.1, 200000.0);
                    let radius = random.size(0.5, 100000.0);
                    let offset = Vec3::new(random.next(), random.next(), random.next()) * 2.0 - 1.0;
                    (point(&mut random, depth) + offset * radius * 1.5, radius)
                })
                .collect();
            grid.build(
                projection,
                spheres
                    .iter()
                    .map(|&(center, radius)| LightReach::Sphere { center, radius }),
            );
            for _ in 0..2000 {
                let depth = random.size(0.05, 200000.0);
                let position = point(&mut random, depth);
                let own = lights_of(&grid, cell_of(projection, position));
                let everywhere = lights_of(&grid, LightGrid::CELLS);
                listed += own.len() + everywhere.len();
                all += spheres.len();
                for (index, (center, radius)) in spheres.iter().enumerate() {
                    if position.distance(*center) < radius * 0.9999 {
                        reached += 1;
                        let index = index as u32;
                        assert!(
                            own.contains(&index) || everywhere.contains(&index),
                            "light {index} at {center} with reach {radius} is missing at {position}"
                        );
                    }
                }
            }
        }
        assert!(reached > 100_000, "the test reaches too little: {reached}");
        assert!(
            listed < all / 5,
            "the cells are too coarse: {listed} of {all} lights listed, {reached} reach"
        );
    }

    #[test]
    fn a_light_is_listed_once() {
        let mut grid = LightGrid::default();
        let around = LightReach::Sphere {
            center: Vec3::new(3.0, -2.0, 40.0),
            radius: 500.0,
        };
        let behind = LightReach::Sphere {
            center: Vec3::new(0.0, 0.0, -100.0),
            radius: 50.0,
        };
        grid.build(
            perspective(1.5, 1.6),
            [LightReach::Everything, around, behind].into_iter(),
        );
        assert_eq!(lights_of(&grid, LightGrid::CELLS), &[0]);
        assert!(!grid.entries.contains(&2));
        for cell in 0..LightGrid::CELLS {
            assert!(lights_of(&grid, cell).len() <= 1);
        }
    }
}
