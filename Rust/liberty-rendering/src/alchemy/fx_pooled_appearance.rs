use std::cell::{Cell, OnceCell};
use std::marker::PhantomData;

use glam::Vec3;
use liberty_graphics::ParticleStart;

use super::{
    AlchemyRenderer, FxAppearance, FxCardParticles, FxGlowSum, FxMath, FxNode, FxParticle,
    FxParticleChain, FxParticleKind, FxParticleMotion, FxSphere, FxTextureInfo,
    FxTexturedProperties,
};

/** A radius that is in view from everywhere. */
const ANYWHERE: f32 = 1.0e6;

pub(crate) struct FxPooledAppearance<TParticle> {
    pub particles: FxParticleChain,
    particle_count: Cell<i32>,
    /** The particles, if the graphics card moves and draws them, and not the ones above. */
    card: OnceCell<Option<FxCardParticles>>,
    kind: PhantomData<TParticle>,
}

impl<TParticle: FxParticleKind> FxPooledAppearance<TParticle> {
    pub fn new() -> FxPooledAppearance<TParticle> {
        FxPooledAppearance {
            particles: FxParticleChain::new(),
            particle_count: Cell::new(0),
            card: OnceCell::new(),
            kind: PhantomData,
        }
    }

    pub fn particle_count(&self) -> i32 {
        self.on_card()
            .map_or_else(|| self.particle_count.get(), FxCardParticles::count)
    }

    pub fn has_particles(&self) -> bool {
        self.particle_count() != 0
    }

    /** The particles, if the graphics card moves and draws them. */
    pub fn on_card(&self) -> Option<&FxCardParticles> {
        self.card.get().and_then(Option::as_ref)
    }

    /** Decides with the first particle whether the graphics card gets them all. */
    fn choose_card(&self, node: &FxNode, renderer: &AlchemyRenderer) -> Option<&FxCardParticles> {
        self.card
            .get_or_init(|| {
                let fields = node.appearance().fields.borrow();
                let possible = fields.iter().all(|field| field.field().runs_on_card());
                TParticle::card_pool(renderer)
                    .filter(|_| possible)
                    .map(FxCardParticles::new)
            })
            .as_ref()
    }

    pub fn make_room(&self, renderer: &AlchemyRenderer) -> bool {
        let (oldest, owner) = {
            let pool = TParticle::pool(renderer).borrow();
            if pool.free_count() != 0 {
                return true;
            }
            match pool.oldest() {
                None => return false,
                Some(oldest) => (oldest, pool.particle(oldest).owner()),
            }
        };
        owner.erase_particle(oldest);
        true
    }

    pub fn new_particle(
        &self,
        node: &FxNode,
        renderer: &AlchemyRenderer,
        motion: &FxParticleMotion,
        particle_age: f32,
        particle_life_span: f32,
        at_front: bool,
    ) -> Option<i32> {
        if let Some(card) = self.choose_card(node, renderer) {
            let start = ParticleStart {
                position: motion.position,
                age: particle_age,
                velocity: motion.velocity,
                inverse_life_span: 1.0 / particle_life_span,
                up: TParticle::first_up_direction(motion),
                slot: 0,
            };
            card.start(node, renderer, start, particle_life_span);
            return None;
        }
        if self.make_room(renderer) {
            Some(self.add_particle(
                node,
                renderer,
                motion,
                particle_age,
                particle_life_span,
                at_front,
            ))
        } else {
            None
        }
    }

    pub fn add_particle(
        &self,
        node: &FxNode,
        renderer: &AlchemyRenderer,
        motion: &FxParticleMotion,
        particle_age: f32,
        particle_life_span: f32,
        at_front: bool,
    ) -> i32 {
        let mut pool = TParticle::pool(renderer).borrow_mut();
        let particle = pool.allocate();
        {
            let entry = pool.particle_mut(particle);
            entry.set_owner(node.self_rc());
            entry.motion = *motion;
            entry.age = particle_age;
            entry.life_span = particle_life_span;
            entry.inverse_life_span = 1.0 / particle_life_span;
        }
        self.particle_count
            .set(self.particle_count.get().wrapping_add(1));
        if at_front {
            self.particles.push_front(&mut pool, particle);
        } else {
            self.particles.push_back(&mut pool, particle);
        }
        particle
    }

    pub fn unlink_particle(&self, renderer: &AlchemyRenderer, particle: i32) -> Option<i32> {
        let following = self
            .particles
            .unlink(&mut TParticle::pool(renderer).borrow_mut(), particle);
        self.particle_count
            .set(self.particle_count.get().wrapping_sub(1));
        following
    }

    pub fn erase_particle(&self, renderer: &AlchemyRenderer, particle: i32) -> Option<i32> {
        let following = self.unlink_particle(renderer, particle);
        TParticle::pool(renderer).borrow_mut().free(particle);
        following
    }

    /** Moves the particles by the fields and their velocity, and ends the ones that are too old. */
    pub fn move_particles(&self, node: &FxNode, appearance: &FxAppearance, seconds: f32) {
        let renderer = node.renderer();
        match self.on_card() {
            Some(card) => card.step(&renderer, seconds, &appearance.forces(node)),
            None => {
                appearance.apply_fields::<TParticle>(node, self.particles.head(), None);
                self.advance_particles(node, &renderer, seconds);
            }
        }
    }

    /** Calls for a few particles with the share of its life each has behind it and where it is, in the space of the
    appearance. */
    pub fn sample(&self, renderer: &AlchemyRenderer, most: usize, mut work: impl FnMut(f32, Vec3)) {
        if let Some(card) = self.on_card() {
            card.sample(most, work);
            return;
        }
        let pool = TParticle::pool(renderer).borrow();
        let step = (self.particle_count() as usize / most).max(1);
        let mut particle = self.particles.head();
        let mut index = 0;
        while let Some(slot) = particle {
            let entry = pool.particle(slot);
            if index % step == 0 && index / step < most {
                work(entry.age * entry.inverse_life_span, entry.motion.position);
            }
            index += 1;
            particle = entry.next;
        }
    }

    /** Adds the light of the sprites of the particles, whose area depends on their age. */
    pub fn add_glow(
        &self,
        node: &FxNode,
        properties: &FxTexturedProperties,
        texture: &FxTextureInfo,
        area: impl Fn(f32) -> f32,
        sum: &mut FxGlowSum,
    ) {
        const SAMPLES: usize = 4;
        let texture = texture.frame().texture().glow();
        let parameter = node.parameter.get();
        let world = node.world.get();
        let count = self.particle_count() as usize;
        let each = count as f32 / count.min(SAMPLES) as f32;
        self.sample(&node.renderer(), SAMPLES, |age, position| {
            let alpha = properties.alpha.sample(parameter, age).clamp(0.0, 1.0);
            let color = Vec3::from(properties.color.sample(parameter, age)) * alpha;
            let position = world.transform_point3(position);
            sum.add(each, position, color, &texture, area(age));
        });
    }

    pub fn advance_particles(&self, node: &FxNode, renderer: &AlchemyRenderer, seconds: f32) {
        let mut particle = self.particles.head();
        while let Some(slot) = particle {
            let expired = {
                let mut pool = TParticle::pool(renderer).borrow_mut();
                let entry = pool.particle_mut(slot);
                entry.age += seconds;
                if entry.age > entry.life_span {
                    true
                } else {
                    entry.motion.position += entry.motion.velocity * seconds;
                    particle = entry.next;
                    false
                }
            };
            if expired {
                particle = node.erase_particle(slot);
            }
        }
    }

    pub fn destroy(&self, node: &FxNode, appearance: &FxAppearance) {
        if let Some(card) = self.on_card() {
            card.clear();
        }
        let mut particle = self.particles.head();
        while let Some(slot) = particle {
            particle = node.erase_particle(slot);
        }
        appearance.destroy_base();
    }

    pub fn bound_particles(
        &self,
        node: &FxNode,
        renderer: &AlchemyRenderer,
        radius: impl Fn(&FxParticle<TParticle>) -> f32,
        last_first: bool,
    ) -> Option<FxSphere> {
        if let Some(card) = self.on_card() {
            // Only the graphics card knows where they are.
            return (card.count() != 0)
                .then(|| FxSphere::new(node.world.get().translation, ANYWHERE));
        }
        let pool = TParticle::pool(renderer).borrow();
        let (Some(first), Some(last)) = (self.particles.head(), self.particles.tail()) else {
            return None;
        };
        let first_particle = pool.particle(first);
        let mut sphere = FxSphere::new(first_particle.motion.position, radius(first_particle));
        if !last_first {
            let mut particle = first_particle.next;
            while let Some(slot) = particle {
                let entry = pool.particle(slot);
                FxMath::grow_sphere(
                    &mut sphere,
                    &FxSphere::new(entry.motion.position, radius(entry)),
                );
                particle = entry.next;
            }
        } else if first != last {
            let last_particle = pool.particle(last);
            FxMath::grow_sphere(
                &mut sphere,
                &FxSphere::new(last_particle.motion.position, radius(last_particle)),
            );
            let mut particle = first_particle.next;
            while let Some(slot) = particle {
                if slot == last {
                    break;
                }
                let entry = pool.particle(slot);
                FxMath::grow_sphere(
                    &mut sphere,
                    &FxSphere::new(entry.motion.position, radius(entry)),
                );
                particle = entry.next;
            }
        }
        sphere.center = node.world.get().transform_point3(sphere.center);
        Some(sphere)
    }
}
