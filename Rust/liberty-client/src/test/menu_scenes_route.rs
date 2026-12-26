use crate::interface::Intro;
use crate::test::RouteSteps;
use crate::test::TestDriver;
use crate::test::TestRoute;
use liberty_rendering::interop::RenderHost;

/** Captures a menu's background scene at fixed frames. With Game.FixedFrameRate set, two runs of one program give
the same pictures, so that a change to the renderer can be compared by pixel. LIBERTY_TEST_SCENE is the scene. */
pub struct MenuScenesRoute;

impl MenuScenesRoute {
    pub const ROUTE: TestRoute = TestRoute {
        prepare: Some(Self::prepare),
        ..TestRoute::new("menu_scenes", || Box::pin(Self::run()))
    };
    const CAPTURED_FRAMES: [u32; 5] = [30, 300, 900, 1500, 2400];
    fn scene() -> i32 {
        TestDriver::variable("LIBERTY_TEST_SCENE")
            .and_then(|scene| scene.parse().ok())
            .unwrap_or(0)
    }
    fn prepare() {
        Intro::choose_scene(Self::scene());
    }
    async fn run() {
        let Some(folder) =
            TestDriver::variable("LIBERTY_USER_DATA").filter(|_| RenderHost::started())
        else {
            TestDriver::finish(false, Some("there is nowhere to capture to"));
            return;
        };
        let mut frame = 0;
        for captured in Self::CAPTURED_FRAMES {
            while frame < captured {
                RouteSteps::next().await;
                frame += 1;
            }
            let file = format!("{folder}\\scene{}_{captured:04}.bmp", Self::scene());
            if !RenderHost::pipeline()
                .borrow_mut()
                .capture_next_frame(Some(&file))
            {
                TestDriver::finish(false, Some("a frame could not be captured"));
                return;
            }
        }
        RouteSteps::next().await;
        TestDriver::finish(true, None);
    }
}
