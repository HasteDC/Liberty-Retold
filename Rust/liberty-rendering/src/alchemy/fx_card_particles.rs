use std::cell::RefCell;
use std::rc::Rc;

use liberty_graphics::{ParticleForce, ParticleSprites, ParticleStart, SpriteRange};

use super::{AlchemyRenderer, FxCardPool, FxNode};

struct CardParticle {
    slot: u32,
    age: f32,
    life_span: f32,
}

/** The particles of an appearance that the graphics card moves and draws. Only their number and their age are known
here, which decide when they end. */
pub(crate) struct FxCardParticles {
    pool: Rc<RefCell<FxCardPool>>,
    /** From the oldest to the newest, which is the order they are drawn in. */
    particles: RefCell<Vec<CardParticle>>,
}

impl FxCardParticles {
    pub fn new(pool: Rc<RefCell<FxCardPool>>) -> FxCardParticles {
        FxCardParticles {
            pool,
            particles: RefCell::new(Vec::new()),
        }
    }

    pub fn count(&self) -> i32 {
        self.particles.borrow().len() as i32
    }

    /** Adds a particle in a slot of the pool, whatever slot `start` names. */
    pub fn start(
        &self,
        node: &FxNode,
        renderer: &AlchemyRenderer,
        start: ParticleStart,
        life_span: f32,
    ) {
        let Some((slot, displaced)) = self.pool.borrow_mut().take(node.self_rc()) else {
            return;
        };
        if let Some(owner) = displaced {
            owner.appearance().forget_card_particle(slot);
        }
        renderer
            .pipeline
            .borrow_mut()
            .start_particle(ParticleStart { slot, ..start });
        self.particles.borrow_mut().push(CardParticle {
            slot,
            age: start.age,
            life_span,
        });
    }

    /** Moves the particles, and ends the ones that are too old. */
    pub fn step(&self, renderer: &AlchemyRenderer, seconds: f32, forces: &[ParticleForce]) {
        if self.particles.borrow().is_empty() {
            return;
        }
        let mut slots = renderer.slots.borrow_mut();
        slots.clear();
        let mut pool = self.pool.borrow_mut();
        self.particles.borrow_mut().retain_mut(|particle| {
            particle.age += seconds;
            let ended = particle.age > particle.life_span;
            if ended {
                pool.give_back(particle.slot);
            } else {
                slots.push(particle.slot);
            }
            !ended
        });
        renderer
            .pipeline
            .borrow_mut()
            .step_particles(&slots, seconds, forces);
    }

    /** Has the graphics card make the sprites, and returns where they are. */
    pub fn make_sprites(
        &self,
        renderer: &AlchemyRenderer,
        sprites: &ParticleSprites,
    ) -> Option<SpriteRange> {
        let mut slots = renderer.slots.borrow_mut();
        slots.clear();
        slots.extend(self.particles.borrow().iter().map(|particle| particle.slot));
        renderer.pipeline.borrow_mut().make_sprites(sprites, &slots)
    }

    /** Another appearance has taken this slot. */
    pub fn forget(&self, slot: u32) {
        let mut particles = self.particles.borrow_mut();
        if let Some(place) = particles.iter().position(|particle| particle.slot == slot) {
            particles.remove(place);
        }
    }

    pub fn clear(&self) {
        let particles = std::mem::take(&mut *self.particles.borrow_mut());
        let mut pool = self.pool.borrow_mut();
        for particle in particles {
            pool.give_back(particle.slot);
        }
    }
}
