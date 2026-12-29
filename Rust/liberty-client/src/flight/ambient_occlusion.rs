use crate::common::OpenGl;
use liberty_engine::cameras::IRenderCamera;
use liberty_rendering::interop::RenderHost;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static AMBIENT_OCCLUSION_SHOWN: Cell<bool> = const { Cell::new(true) };
}

/** Corners and recesses that light from all sides does not get into. */
pub struct AmbientOcclusion;

impl AmbientOcclusion {
    pub fn set_shown(shown: bool) {
        AMBIENT_OCCLUSION_SHOWN.set(shown);
    }

    /** Darkens them on all objects that are drawn already. */
    pub fn draw(camera: &Rc<dyn IRenderCamera>) {
        if AMBIENT_OCCLUSION_SHOWN.get() {
            OpenGl::set_camera(Some(camera));
            RenderHost::pipeline().borrow_mut().darken_corners();
        }
    }
}
