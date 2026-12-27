use std::collections::HashMap;

use glam::{IVec3, Quat, Vec3};

/** A block of an asteroid field that has asteroids in it. */
#[derive(Clone, Copy, Debug)]
pub struct AsteroidBlock {
    pub center: Vec3,
    pub turn: Quat,
    /** From how far away it is seen at most. */
    pub reach: f32,
}

/** How a field thins out with distance. All of its blocks are seen up to `start`, and from there on half as many for
each further `half`. */
#[derive(Clone, Copy, Debug)]
pub struct AsteroidThinning {
    pub start: f32,
    pub half: f32,
}

impl AsteroidThinning {
    /** From how far away a block is seen, by a number that is different for each. */
    pub fn reach(self, number: u32) -> f32 {
        let share = (number as f32 / u32::MAX as f32).max(f32::MIN_POSITIVE);
        self.start - share.log2() * self.half.max(0.0)
    }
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
    /** This part of the missing groups is found in a frame. The blocks around the place where one enters a system are
    found while it loads, so in flight it is only what comes into reach. */
    const SHARE_AT_ONCE: usize = 60;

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
        // A camera that zooms in will zoom out again.
        let reach = self.around.map_or(reach, |(_, known)| known.max(reach));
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
        // A jump to a place that was made ready before is not one here.
        let count = if jumped && self.missing.len() > self.groups.len() {
            self.missing.len()
        } else {
            self.missing.len().div_ceil(Self::SHARE_AT_ONCE)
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
    use super::{AsteroidBlock, AsteroidBlocks, AsteroidThinning};
    use glam::{Quat, Vec3};
    use liberty_game::common::CommonAsteroids;

    const SIZE: f32 = 400.0;

    fn every_block(center: Vec3) -> Option<AsteroidBlock> {
        Some(AsteroidBlock {
            center,
            turn: Quat::IDENTITY,
            reach: f32::INFINITY,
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
    fn half_as_many_blocks_are_seen_with_each_step() {
        let thinning = AsteroidThinning {
            start: 2000.0,
            half: 1500.0,
        };
        let reaches: Vec<f32> = (1..=100_000)
            .map(|id| thinning.reach(CommonAsteroids::scatter(id)))
            .collect();
        let seen = |distance: f32| {
            let count = reaches.iter().filter(|&&reach| reach > distance).count();
            count as f32 / reaches.len() as f32
        };
        assert_eq!(seen(1999.0), 1.0);
        for (step, share) in [(1.0, 0.5), (2.0, 0.25), (4.0, 0.0625)] {
            assert!((seen(2000.0 + 1500.0 * step) - share).abs() < 0.01);
        }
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
    fn a_place_made_ready_is_left_little_by_little() {
        let mut blocks = AsteroidBlocks::default();
        blocks.follow(Vec3::ZERO, 8000.0, SIZE, true, every_block);
        let known = centers(&blocks).len();
        assert!(known > 20_000);
        // Next to it, even if the camera got there by a jump.
        blocks.follow(Vec3::X * 2000.0, 8000.0, SIZE, true, every_block);
        assert!(!blocks.missing.is_empty() && centers(&blocks).len() < known);
        // Somewhere else.
        blocks.follow(Vec3::X * 100_000.0, 8000.0, SIZE, true, every_block);
        assert!(blocks.missing.is_empty() && centers(&blocks).len() == known);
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
        // Only the farthest are still to be found.
        let near = |blocks: &AsteroidBlocks| {
            let mut near = centers(blocks);
            near.retain(|&center| {
                Vec3::from(center.map(|it| it as f32)).distance(position) < 1500.0
            });
            near
        };
        assert_eq!(near(&flown), near(&jumped));
        while !flown.missing.is_empty() {
            flown.follow(position, 1500.0, SIZE, false, every_block);
        }
        assert_eq!(centers(&flown), centers(&jumped));
    }
}
