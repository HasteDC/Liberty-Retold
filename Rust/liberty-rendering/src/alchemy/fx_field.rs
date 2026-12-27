use std::rc::Rc;

use liberty_graphics::ParticleForce;

use super::{
    FLBeamField, FLDustField, FxAirField, FxCollideField, FxGravityField, FxNode, FxNodeProperties,
    FxNodePropertiesBase, FxParticleMotion, FxRadialField, FxTurbulenceField,
};

pub(crate) enum FxField {
    Air(FxAirField),
    Gravity(FxGravityField),
    Collide(FxCollideField),
    Radial(FxRadialField),
    Turbulence(FxTurbulenceField),
    FLDust(FLDustField),
    FLBeam(FLBeamField),
}

impl FxField {
    pub const CLASS_ID: i32 = 200;

    pub fn type_name(&self) -> &'static str {
        match self {
            FxField::Air(_) => "Liberty.Rendering.Alchemy.FxAirField",
            FxField::Gravity(_) => "Liberty.Rendering.Alchemy.FxGravityField",
            FxField::Collide(_) => "Liberty.Rendering.Alchemy.FxCollideField",
            FxField::Radial(_) => "Liberty.Rendering.Alchemy.FxRadialField",
            FxField::Turbulence(_) => "Liberty.Rendering.Alchemy.FxTurbulenceField",
            FxField::FLDust(_) => "Liberty.Rendering.Alchemy.FLDustField",
            FxField::FLBeam(_) => "Liberty.Rendering.Alchemy.FLBeamField",
        }
    }

    pub fn create_properties(&self) -> Rc<dyn FxNodeProperties> {
        match self {
            FxField::Air(field) => field.create_properties(),
            FxField::Gravity(field) => field.create_properties(),
            FxField::Collide(field) => field.create_properties(),
            FxField::Radial(field) => field.create_properties(),
            FxField::Turbulence(field) => field.create_properties(),
            FxField::FLDust(field) => field.create_properties(),
            FxField::FLBeam(_) => Rc::new(FxNodePropertiesBase::new()),
        }
    }

    pub fn clone_field(&self) -> FxField {
        match self {
            FxField::Air(field) => FxField::Air(field.clone_field()),
            FxField::Gravity(_) => FxField::Gravity(FxGravityField::new()),
            FxField::Collide(_) => FxField::Collide(FxCollideField::new()),
            FxField::Radial(_) => FxField::Radial(FxRadialField::new()),
            FxField::Turbulence(_) => FxField::Turbulence(FxTurbulenceField::new()),
            FxField::FLDust(_) => FxField::FLDust(FLDustField::new()),
            FxField::FLBeam(_) => FxField::FLBeam(FLBeamField::new()),
        }
    }

    pub fn update(&self, node: &FxNode, seconds: f32) {
        match self {
            FxField::Air(field) => field.update(node, seconds),
            FxField::Gravity(field) => field.update(node, seconds),
            FxField::Collide(field) => field.update(node, seconds),
            FxField::Radial(field) => field.update(node, seconds),
            FxField::Turbulence(field) => field.update(node, seconds),
            FxField::FLDust(field) => field.update(node, seconds),
            FxField::FLBeam(_) => node.advance(seconds),
        }
    }

    pub fn prepare(&self, node: &FxNode, appearance: &FxNode) {
        match self {
            FxField::Air(field) => field.prepare(node, appearance),
            FxField::Gravity(field) => field.prepare(node, appearance),
            FxField::Collide(field) => field.prepare(node, appearance),
            FxField::Radial(field) => field.prepare(node, appearance),
            FxField::Turbulence(_) | FxField::FLDust(_) | FxField::FLBeam(_) => {}
        }
    }

    pub fn affect(&self, node: &FxNode, particle: &mut FxParticleMotion, particle_age: &mut f32) {
        match self {
            FxField::Air(field) => field.affect(particle),
            FxField::Gravity(field) => field.affect(particle),
            FxField::Collide(field) => field.affect(particle),
            FxField::Radial(field) => field.affect(node, particle),
            FxField::Turbulence(field) => field.affect(particle),
            FxField::FLDust(field) => field.affect(node, particle, particle_age),
            FxField::FLBeam(_) => {}
        }
    }

    /** Whether the graphics card can do what the field does. */
    pub fn runs_on_card(&self) -> bool {
        !matches!(self, FxField::FLDust(_))
    }

    /** What the field does to particles, as it was last prepared, for the graphics card. */
    pub fn force(&self, node: &FxNode) -> Option<ParticleForce> {
        match self {
            FxField::Air(field) => Some(field.force()),
            FxField::Gravity(field) => Some(field.force()),
            FxField::Collide(field) => Some(field.force()),
            FxField::Radial(field) => Some(field.force(node)),
            FxField::Turbulence(field) => Some(field.force()),
            FxField::FLDust(_) | FxField::FLBeam(_) => None,
        }
    }

    pub fn end_pass(&self) {}
}
