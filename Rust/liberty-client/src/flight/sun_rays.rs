use crate::common::OpenGl;
use liberty_engine::cameras::IRenderCamera;
use liberty_rendering::interop::RenderHost;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static SUN_RAYS_SHOWN: Cell<bool> = const { Cell::new(true) };
}

/** The light of the sun that spills over what stands before it. */
pub struct SunRays;

impl SunRays {
    pub fn set_shown(shown: bool) {
        SUN_RAYS_SHOWN.set(shown);
    }

    /** Has it spill over the world that this camera sees. */
    pub fn spill(camera: &Rc<dyn IRenderCamera>) {
        if SUN_RAYS_SHOWN.get() {
            OpenGl::set_camera(Some(camera));
            RenderHost::pipeline().borrow_mut().spill_sunlight();
        }
    }
}
