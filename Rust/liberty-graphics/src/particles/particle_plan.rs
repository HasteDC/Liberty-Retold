use super::{ForceConstants, StepConstants};
use super::{ParticleStart, SpritesConstants};

/** What can be done to a particle, in the order it is done within a phase. */
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Step,
    Start,
    Sprites,
}

/** Sprites that are written into the same chunk of vertices. */
#[derive(Clone, Copy, Debug)]
pub(crate) struct SpriteRun {
    pub chunk: usize,
    pub first: u32,
    pub count: u32,
}

/** Work on particles that can be done at the same time, one stage after the other. */
#[derive(Default)]
pub(crate) struct ParticlePhase {
    /** The slot of a particle, and the number of its step. */
    pub steps: Vec<[u32; 2]>,
    pub starts: Vec<ParticleStart>,
    /** The slot of a particle, and the number of its sprites. */
    pub sprites: Vec<[u32; 2]>,
    pub runs: Vec<SpriteRun>,
}

/** What the graphics card is to do with the particles before the next draws.

The game moves and draws effects one after the other, while the card works on many particles at once. So the work is
put into phases: two things done to the same particle never share a stage of a phase, and what was asked for later
is done later. */
#[derive(Default)]
pub(crate) struct ParticlePlan {
    pub phases: Vec<ParticlePhase>,
    pub steps: Vec<StepConstants>,
    pub forces: Vec<ForceConstants>,
    pub draws: Vec<SpritesConstants>,
    pub frames: Vec<[f32; 4]>,
    /** For every slot, when it was last worked on, counted in stages. */
    stamps: Vec<u64>,
    /** Stamps up to this one belong to work that is already with the card. */
    past: u64,
}

const STAGES: u64 = 3;

impl ParticlePlan {
    pub fn new(slots: u32) -> Self {
        Self {
            stamps: vec![0; slots as usize],
            ..Default::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.phases.is_empty()
    }

    /** Begins an empty plan, once the card has this one. */
    pub fn clear(&mut self) {
        self.past += self.phases.len() as u64 * STAGES;
        self.phases.clear();
        self.steps.clear();
        self.forces.clear();
        self.draws.clear();
        self.frames.clear();
    }

    /** The first phase in which a stage can work on all these slots. If it only reads them, others that do can share
    the stage. */
    fn phase_for(
        &mut self,
        slots: impl Iterator<Item = u32> + Clone,
        stage: Stage,
        reads: bool,
    ) -> usize {
        let mut phase = 0;
        for slot in slots.clone() {
            let stamp = self.stamps[slot as usize];
            if stamp > self.past {
                let order = stamp - self.past - 1;
                let (last_phase, last_stage) = (order / STAGES, order % STAGES);
                let shared = last_stage < stage as u64 || (reads && last_stage == stage as u64);
                phase = phase.max(last_phase as usize + usize::from(!shared));
            }
        }
        let stamp = self.past + phase as u64 * STAGES + stage as u64 + 1;
        for slot in slots {
            self.stamps[slot as usize] = stamp;
        }
        if self.phases.len() <= phase {
            self.phases.resize_with(phase + 1, ParticlePhase::default);
        }
        phase
    }

    pub fn start(&mut self, start: ParticleStart) {
        let phase = self.phase_for(std::iter::once(start.slot), Stage::Start, false);
        self.phases[phase].starts.push(start);
    }

    pub fn step(
        &mut self,
        slots: &[u32],
        seconds: f32,
        seed: u32,
        forces: impl Iterator<Item = ForceConstants>,
    ) {
        let phase = self.phase_for(slots.iter().copied(), Stage::Step, false);
        let first_force = self.forces.len() as u32;
        self.forces.extend(forces);
        let step = self.steps.len() as u32;
        self.steps.push(StepConstants {
            seconds,
            first_force,
            forces: self.forces.len() as u32 - first_force,
            seed,
        });
        self.phases[phase]
            .steps
            .extend(slots.iter().map(|&slot| [slot, step]));
    }

    /** Adds sprites whose vertices begin at `first_vertex` of a chunk. `changes` tells that drawing them changes the
    particles. `constants` gets the offset of the vertices and the first frame. */
    pub fn draw(
        &mut self,
        slots: &[u32],
        changes: bool,
        (chunk, first_vertex): (usize, u32),
        frames: &[[f32; 4]],
        constants: impl FnOnce(u32, u32) -> SpritesConstants,
    ) {
        let phase = self.phase_for(slots.iter().copied(), Stage::Sprites, !changes);
        let phase = &mut self.phases[phase];
        let first = phase.sprites.len() as u32;
        let count = slots.len() as u32;
        let draw = self.draws.len() as u32;
        self.draws.push(constants(
            first_vertex.wrapping_sub(first * 4),
            self.frames.len() as u32,
        ));
        self.frames.extend_from_slice(frames);
        phase.sprites.extend(slots.iter().map(|&slot| [slot, draw]));
        match phase.runs.last_mut() {
            Some(run) if run.chunk == chunk => run.count += count,
            _ => phase.runs.push(SpriteRun {
                chunk,
                first,
                count,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(plan: &mut ParticlePlan, slot: u32) {
        plan.start(ParticleStart {
            slot,
            ..Default::default()
        });
    }

    fn step(plan: &mut ParticlePlan, slots: &[u32]) {
        plan.step(slots, 0.1, 0, std::iter::empty());
    }

    fn draw(plan: &mut ParticlePlan, slots: &[u32], changes: bool) {
        plan.draw(slots, changes, (0, 0), &[[0.0; 4]], |vertex_offset, _| {
            let _ = vertex_offset;
            SpritesConstants::default()
        });
    }

    fn shape(plan: &ParticlePlan) -> Vec<(usize, usize, usize)> {
        let count =
            |phase: &ParticlePhase| (phase.steps.len(), phase.starts.len(), phase.sprites.len());
        plan.phases.iter().map(count).collect()
    }

    #[test]
    fn a_usual_frame_is_one_phase() {
        let mut plan = ParticlePlan::new(8);
        for effect in 0..2 {
            step(&mut plan, &[effect * 4, effect * 4 + 1]);
            start(&mut plan, effect * 4 + 2);
            draw(
                &mut plan,
                &[effect * 4, effect * 4 + 1, effect * 4 + 2],
                true,
            );
        }
        assert_eq!(shape(&plan), [(4, 2, 6)]);
    }

    #[test]
    fn what_comes_later_is_done_later() {
        let mut plan = ParticlePlan::new(4);
        step(&mut plan, &[0]);
        draw(&mut plan, &[0], false);
        // Another effect takes the place of a particle that was drawn already.
        start(&mut plan, 0);
        draw(&mut plan, &[0], false);
        step(&mut plan, &[0]);
        assert_eq!(shape(&plan), [(1, 0, 1), (0, 1, 1), (1, 0, 0)]);
    }

    #[test]
    fn a_place_taken_twice_keeps_the_last() {
        let mut plan = ParticlePlan::new(4);
        start(&mut plan, 3);
        start(&mut plan, 3);
        assert_eq!(shape(&plan), [(0, 1, 0), (0, 1, 0)]);
    }

    #[test]
    fn only_draws_that_change_nothing_share_a_stage() {
        let mut plan = ParticlePlan::new(4);
        draw(&mut plan, &[1], false);
        draw(&mut plan, &[1], false);
        assert_eq!(shape(&plan), [(0, 0, 2)]);
        draw(&mut plan, &[1], true);
        draw(&mut plan, &[1], true);
        assert_eq!(shape(&plan), [(0, 0, 2), (0, 0, 1), (0, 0, 1)]);
    }

    #[test]
    fn a_new_plan_forgets_the_old() {
        let mut plan = ParticlePlan::new(4);
        step(&mut plan, &[0]);
        step(&mut plan, &[0]);
        plan.clear();
        assert!(plan.is_empty());
        step(&mut plan, &[0]);
        assert_eq!(shape(&plan), [(1, 0, 0)]);
    }
}
