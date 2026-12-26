use std::cell::RefCell;
use std::rc::Rc;

use super::{AlchemyRenderer, FxCardPool, FxParticleKind, FxPool};

#[derive(Default)]
pub(crate) struct BasicParticle;

impl FxParticleKind for BasicParticle {
    fn pool(renderer: &AlchemyRenderer) -> &RefCell<FxPool<BasicParticle>> {
        &renderer.basic_pool
    }

    fn card_pool(renderer: &AlchemyRenderer) -> Option<Rc<RefCell<FxCardPool>>> {
        renderer.card_pools().map(|pools| pools.basic.clone())
    }
}
