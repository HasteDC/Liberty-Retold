use std::cell::RefCell;
use std::rc::Rc;

use super::{AlchemyRenderer, FxCardPool, FxParticleKind, FxPool};

#[derive(Default)]
pub(crate) struct RectParticle;

impl FxParticleKind for RectParticle {
    fn pool(renderer: &AlchemyRenderer) -> &RefCell<FxPool<RectParticle>> {
        &renderer.rect_pool
    }

    fn card_pool(renderer: &AlchemyRenderer) -> Option<Rc<RefCell<FxCardPool>>> {
        renderer.card_pools().map(|pools| pools.rect.clone())
    }
}
