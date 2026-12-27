use std::cell::RefCell;
use std::rc::Rc;

use super::{AlchemyRenderer, FxCardPool, FxParticleKind, FxParticleMotion, FxPool};
use glam::Vec3;

#[derive(Default)]
pub(crate) struct PerpParticle {
    pub up_direction: Vec3,
}

impl FxParticleKind for PerpParticle {
    fn pool(renderer: &AlchemyRenderer) -> &RefCell<FxPool<PerpParticle>> {
        &renderer.perp_pool
    }

    fn card_pool(renderer: &AlchemyRenderer) -> Option<Rc<RefCell<FxCardPool>>> {
        renderer.card_pools().map(|pools| pools.perp.clone())
    }

    fn first_up_direction(motion: &FxParticleMotion) -> Vec3 {
        if motion.velocity.abs_diff_eq(Vec3::X, 0.001) {
            Vec3::Z
        } else {
            Vec3::X
        }
    }
}
