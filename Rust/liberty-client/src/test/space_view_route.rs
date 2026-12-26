use crate::test::RouteSteps;
use crate::test::TestDriver;
use crate::test::TestRoute;
use liberty_rendering::interop::RenderHost;

/** Captures what the player sees from the ship of a save in space, to compare the look of a place between renderers. */
pub struct SpaceViewRoute;

impl SpaceViewRoute {
    pub const ROUTE: TestRoute = TestRoute {
        skips_menu: true,
        ..TestRoute::new("space_view", || Box::pin(Self::run()))
    };
    /** The frames until the scene is there and the brightness of the picture has settled. */
    const FRAMES: u32 = 150;
    async fn run() {
        let Some(folder) =
            TestDriver::variable("LIBERTY_USER_DATA").filter(|_| RenderHost::started())
        else {
            TestDriver::finish(false, Some("there is nowhere to capture to"));
            return;
        };
        RouteSteps::when(TestDriver::in_control_in_space).await;
        for _ in 0..Self::FRAMES {
            RouteSteps::next().await;
        }
        let captured = RenderHost::pipeline()
            .borrow_mut()
            .capture_next_frame(Some(&format!("{folder}\\space.bmp")));
        RouteSteps::next().await;
        TestDriver::finish(captured, (!captured).then_some("space was not captured"));
    }
}
