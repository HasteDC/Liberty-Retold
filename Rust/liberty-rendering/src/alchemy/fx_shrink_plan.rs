/** What is done to draw groups of sprites, some of them into smaller images. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FxShrinkWork {
    /** Draws a group into an image that is halved so many times, or into the world itself. */
    Draw { group: usize, step: u32 },
    /** Lays what is in such an image over the world. */
    Lay { step: u32 },
}

/** The order in which groups of sprites are drawn so that the picture is the same as if they went into the world one after
the other. */
pub(crate) struct FxShrinkPlan {
    pub works: Vec<FxShrinkWork>,
}

impl FxShrinkPlan {
    /** Every step makes the image half as wide and high. */
    const STEPS: usize = 2;
    /** If images were laid over the world as often as this in one frame, time counts for more than the order. */
    const MOST_LAID: u32 = 6;

    /** Each group comes with the step it could go to and whether it only adds light. What does can be drawn in any order, but
    not before or after what covers it. `laid` is how often images were laid over this world already. */
    pub fn new(groups: impl Iterator<Item = (u32, bool)>, laid: u32) -> Self {
        let mut plan = Self { works: Vec::new() };
        // Whether something in an image that waits to be laid covers what is behind it.
        let mut waiting: [Option<bool>; Self::STEPS + 1] = [None; Self::STEPS + 1];
        let mut last = Vec::new();
        'groups: for (group, (step, only_adds)) in groups.enumerate() {
            let mut chosen = step as usize;
            for (other, waits) in waiting.iter_mut().enumerate().skip(1) {
                let is_ordered = waits.is_some_and(|covers| covers || !only_adds);
                if other == chosen || !is_ordered {
                    continue;
                }
                let is_late = laid + plan.laid() >= Self::MOST_LAID;
                if other < chosen || is_late && (chosen > 0 || !only_adds) {
                    // It can as well go into that image, and comes after what is there.
                    chosen = other;
                } else if is_late {
                    last.push(group);
                    continue 'groups;
                } else {
                    plan.works.push(FxShrinkWork::Lay { step: other as u32 });
                    *waits = None;
                }
            }
            if chosen > 0 {
                waiting[chosen] = Some(waiting[chosen] == Some(true) || !only_adds);
            }
            plan.works.push(FxShrinkWork::Draw {
                group,
                step: chosen as u32,
            });
        }
        for (step, _) in waiting.iter().enumerate().filter(|(_, at)| at.is_some()) {
            plan.works.push(FxShrinkWork::Lay { step: step as u32 });
        }
        let last = last.into_iter();
        plan.works
            .extend(last.map(|group| FxShrinkWork::Draw { group, step: 0 }));
        plan
    }

    /** How often an image is laid over the world. */
    pub fn laid(&self) -> u32 {
        let is_laid = |work: &&FxShrinkWork| matches!(work, FxShrinkWork::Lay { .. });
        self.works.iter().filter(is_laid).count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDS: bool = true;
    const COVERS: bool = false;

    fn plan(groups: &[(u32, bool)], laid: u32) -> Vec<FxShrinkWork> {
        FxShrinkPlan::new(groups.iter().copied(), laid).works
    }

    fn draw(group: usize, step: u32) -> FxShrinkWork {
        FxShrinkWork::Draw { group, step }
    }

    fn lay(step: u32) -> FxShrinkWork {
        FxShrinkWork::Lay { step }
    }

    #[test]
    fn what_only_adds_is_laid_once() {
        let works = plan(&[(1, ADDS), (0, ADDS), (2, ADDS), (1, ADDS)], 0);
        assert_eq!(
            works,
            [
                draw(0, 1),
                draw(1, 0),
                draw(2, 2),
                draw(3, 1),
                lay(1),
                lay(2)
            ]
        );
    }

    #[test]
    fn sharp_sprites_come_after_the_smoke_before_them() {
        let works = plan(&[(1, COVERS), (0, ADDS), (1, ADDS)], 0);
        assert_eq!(works, [draw(0, 1), lay(1), draw(1, 0), draw(2, 1), lay(1)]);
    }

    #[test]
    fn smoke_joins_a_larger_image_that_waits() {
        let works = plan(&[(1, COVERS), (2, COVERS)], 0);
        assert_eq!(works, [draw(0, 1), draw(1, 1), lay(1)]);
        let works = plan(&[(2, COVERS), (1, COVERS)], 0);
        assert_eq!(works, [draw(0, 2), lay(2), draw(1, 1), lay(1)]);
    }

    #[test]
    fn after_too_many_layings_there_is_only_one_more_of_each() {
        let groups = [(1, COVERS), (0, ADDS), (0, COVERS), (2, ADDS)];
        let works = plan(&groups, FxShrinkPlan::MOST_LAID);
        assert_eq!(
            works,
            [draw(0, 1), draw(2, 1), draw(3, 1), lay(1), draw(1, 0)]
        );
    }

    #[test]
    fn every_group_is_drawn_once_and_nothing_is_left() {
        for number in 0..6usize.pow(5) {
            let kind = |place: u32| {
                let kind = number / 6usize.pow(place) % 6;
                (kind as u32 / 2, kind.is_multiple_of(2))
            };
            let groups: Vec<(u32, bool)> = (0..5).map(kind).collect();
            let (mut drawn, mut waiting) = ([0; 5], [false; 3]);
            for work in plan(&groups, number as u32 % 8) {
                match work {
                    FxShrinkWork::Draw { group, step } => {
                        drawn[group] += 1;
                        waiting[step as usize] = step > 0;
                    }
                    FxShrinkWork::Lay { step } => waiting[step as usize] = false,
                }
            }
            assert_eq!((drawn, waiting), ([1; 5], [false; 3]), "{groups:?}");
        }
    }
}
