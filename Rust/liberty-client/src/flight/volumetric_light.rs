use crate::flight::CameraNebula;
use liberty_engine::cameras::IRenderCamera;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static VOLUMETRIC_LIGHT_SHOWN: Cell<bool> = const { Cell::new(true) };
}

/** The light of the sun and of lamps that the fog of a nebula scatters. */
pub struct VolumetricLight;

impl VolumetricLight {
    pub fn set_shown(shown: bool) {
        VOLUMETRIC_LIGHT_SHOWN.set(shown);
    }

    /** Lights the fog between the camera and all that is drawn already. */
    pub fn draw(camera: &Rc<dyn IRenderCamera>) {
        if VOLUMETRIC_LIGHT_SHOWN.get() {
            CameraNebula::required_current().light_fog(camera);
        }
    }
}
