use std::cell::RefCell;
use std::rc::Rc;

use glam::Vec3;

use super::{AlchemyRenderer, FxCardPool, FxNodeRef, FxParticleMotion, FxPool};

pub(crate) trait FxParticleKind: Default + Sized + 'static {
    fn pool(renderer: &AlchemyRenderer) -> &RefCell<FxPool<Self>>;

    /** The pool on the graphics card, if it can move and draw this kind. */
    fn card_pool(_renderer: &AlchemyRenderer) -> Option<Rc<RefCell<FxCardPool>>> {
        None
    }

    /** Which way a new particle is turned, if that matters. */
    fn first_up_direction(_motion: &FxParticleMotion) -> Vec3 {
        Vec3::ZERO
    }
}

pub(crate) struct FxParticle<TData> {
    owner: Option<FxNodeRef>,
    pub next: Option<i32>,
    pub previous: Option<i32>,
    pub motion: FxParticleMotion,
    pub age: f32,
    pub life_span: f32,
    pub inverse_life_span: f32,
    pub data: TData,
}

impl<TData: Default> FxParticle<TData> {
    pub fn new() -> FxParticle<TData> {
        FxParticle {
            owner: None,
            next: None,
            previous: None,
            motion: FxParticleMotion::default(),
            age: 0.0,
            life_span: 0.0,
            inverse_life_span: 0.0,
            data: TData::default(),
        }
    }
}

impl<TData> FxParticle<TData> {
    pub fn owner(&self) -> FxNodeRef {
        self.owner
            .clone()
            .unwrap_or_else(|| panic!("The particle belongs to no appearance."))
    }

    pub fn set_owner(&mut self, owner: FxNodeRef) {
        self.owner = Some(owner);
    }
}
