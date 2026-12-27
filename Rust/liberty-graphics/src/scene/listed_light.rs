use std::rc::Rc;

use glam::Vec4;

use crate::Light;

/** One of the lights of a scene, which are given to the pipeline together, and not for every object. */
#[derive(Clone, Debug, Default)]
pub struct ListedLight {
    /** Its colours are energy, as `energy_of` makes them, and not as the display shows them. */
    pub light: Light,
    /** It shines on objects of the same group, or on all with `EVERY_GROUP`. */
    pub group: u8,
    pub from_effect: bool,
    /** How much of the light is left at `CURVE_STEPS` even steps from its position to its range. A directional light
    with a curve, such as a sun, shines from its position. */
    pub curve: Option<Rc<[f32]>>,
    /** How far it stretches from its position along its direction. It shines from all of that line. */
    pub length: f32,
}

impl ListedLight {
    /** The energy of light that the display shows in this colour. */
    pub fn energy_of(color: Vec4) -> Vec4 {
        color.max(Vec4::ZERO).powf(2.2)
    }

    pub const CURVE_STEPS: usize = 120;

    pub const EVERY_GROUP: u8 = u8::MAX;

    /** How far a light shines, in ranges: it fades out behind its range, because many lights are still bright there. */
    pub const REACH: f32 = 1.25;
}
