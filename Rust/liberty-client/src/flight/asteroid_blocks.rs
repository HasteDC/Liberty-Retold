use std::collections::HashMap;

use glam::{IVec3, Quat, Vec3};

/** A block of an asteroid field that has asteroids in it. */
#[derive(Clone, Copy, Debug)]
pub struct AsteroidBlock {
    pub center: Vec3,
    pub turn: Quat,
}

/** The filled blocks of an asteroid field around the camera, in groups that are found, drawn and forgotten as one. */
#[derive(Default)]
pub struct AsteroidBlocks {
    groups: HashMap<IVec3, Vec<AsteroidBlock>>,
    /** The groups to be found, the nearest one last. */
    missing: Vec<IVec3>,
    /** The group of the camera, and how far the blocks have to reach from there. */
    around: Option<(IVec3, f32)>,
}

impl AsteroidBlocks {
    /** The number of blocks along each side of a group. */
    const SIDE: i32 = 4;
    /** So many groups are found in a frame, but after a jump all of them. */
    const AT_ONCE: usize = 16;

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /** Finds the blocks whose places come into reach. `find` tells for such a place whether a block is there, which may be
    beside it by up to half of its size along each axis. */
    pub fn follow(
        &mut self,
        position: Vec3,
        reach: f32,
        block_size: f32,
        jumped: bool,
        find: impl Fn(Vec3) -> Option<AsteroidBlock>,
    ) {
        let size = block_size * Self::SIDE as f32;
        let here = (position / size).floor().as_ivec3();
        if self.around != Some((here, reach)) {
            self.around = Some((here, reach));
            // The camera may be anywhere in its group.
            let steps = (reach / size).ceil() as i32 + 1;
            let is_near = |group: IVec3| {
                let gap = ((group - here).abs() - IVec3::ONE).max(IVec3::ZERO);
                gap.as_vec3().length() * size <= reach
            };
            self.groups.retain(|&group, _| is_near(group));
            self.missing.clear();
            for x in -steps..=steps {
                for y in -steps..=steps {
                    for z in -steps..=steps {
                        let group = here + IVec3::new(x, y, z);
                        if is_near(group) && !self.groups.contains_key(&group) {
                            self.missing.push(group);
                        }
                    }
                }
            }
            self.missing
                .sort_by_key(|&group| std::cmp::Reverse((group - here).length_squared()));
        }
        let count = if jumped {
            self.missing.len()
        } else {
            self.missing.len().min(Self::AT_ONCE)
        };
        for group in self.missing.drain(self.missing.len() - count..).rev() {
            let blocks = (0..Self::SIDE.pow(3))
                .map(|index| {
                    let place = IVec3::new(
                        index % Self::SIDE,
                        index / Self::SIDE % Self::SIDE,
                        index / Self::SIDE.pow(2),
                    );
                    (group * Self::SIDE + place).as_vec3() + 0.5
                })
                .filter_map(|place| find(place * block_size))
                .collect();
            self.groups.insert(group, blocks);
        }
    }

    /** The blocks of the groups of which something may be seen, the nearest group first. `is_seen` tells it for a
    sphere, by its centre and its radius. A block reaches `block_radius` from its centre. */
    pub fn seen(
        &self,
        position: Vec3,
        block_size: f32,
        block_radius: f32,
        is_seen: impl Fn(Vec3, f32) -> bool,
    ) -> impl Iterator<Item = &AsteroidBlock> {
        let size = block_size * Self::SIDE as f32;
        let radius = size * 0.5 * 3.0f32.sqrt() + block_radius;
        let mut seen: Vec<(f32, &Vec<AsteroidBlock>)> = self
            .groups
            .iter()
            .filter(|(_, blocks)| !blocks.is_empty())
            .map(|(group, blocks)| ((group.as_vec3() + 0.5) * size, blocks))
            .filter(|&(center, _)| is_seen(center, radius))
            .map(|(center, blocks)| (center.distance_squared(position), blocks))
            .collect();
        seen.sort_by(|(first, _), (second, _)| first.total_cmp(second));
        seen.into_iter().flat_map(|(_, blocks)| blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::{AsteroidBlock, AsteroidBlocks};
    use glam::{Quat, Vec3};

    const SIZE: f32 = 400.0;

    fn every_block(center: Vec3) -> Option<AsteroidBlock> {
        Some(AsteroidBlock {
            center,
            turn: Quat::IDENTITY,
        })
    }

    fn centers(blocks: &AsteroidBlocks) -> Vec<[i32; 3]> {
        let mut centers: Vec<[i32; 3]> = blocks
            .seen(Vec3::ZERO, SIZE, SIZE, |_, _| true)
            .map(|block| block.center.as_ivec3().to_array())
            .collect();
        centers.sort_unstable();
        centers
    }

    #[test]
    fn all_blocks_in_reach_are_there_once() {
        let mut blocks = AsteroidBlocks::default();
        let position = Vec3::new(-900.0, 130.0, 5000.0);
        blocks.follow(position, 2000.0, SIZE, true, every_block);
        let found = centers(&blocks);
        let mut once = found.clone();
        once.dedup();
        assert_eq!(found.len(), once.len());
        for x in -20..20 {
            for y in -20..20 {
                for z in -5..30 {
                    let center = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * SIZE;
                    if center.distance(position) <= 2000.0 {
                        let center = center.as_ivec3().to_array();
                        assert!(found.binary_search(&center).is_ok(), "{center:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn flying_finds_the_same_as_jumping() {
        let (mut flown, mut jumped) = (AsteroidBlocks::default(), AsteroidBlocks::default());
        for step in 0..200 {
            let position = Vec3::new(step as f32 * 60.0, step as f32 * -25.0, 0.0);
            flown.follow(position, 1500.0, SIZE, false, every_block);
        }
        let position = Vec3::new(199.0 * 60.0, 199.0 * -25.0, 0.0);
        jumped.follow(position, 1500.0, SIZE, true, every_block);
        assert_eq!(centers(&flown), centers(&jumped));
    }
}
