use crate::flight::PlayerControls;
use crate::test::RouteSteps;
use crate::test::TestDriver;
use crate::test::TestRoute;
use liberty_rendering::interop::RenderHost;

/** Captures what the player sees from the ship of a save in space, to compare the look of a place between renderers, or
in LIBERTY_TEST_PICTURES frames in a row, to see whether it is steady. LIBERTY_TEST_THROTTLE
has the ship fly at a share of its speed. */
pub struct SpaceViewRoute;

impl SpaceViewRoute {
    pub const ROUTE: TestRoute = TestRoute {
        skips_menu: true,
        ..TestRoute::new("space_view", || Box::pin(Self::run()))
    };
    /** The frames until the scene is there. LIBERTY_TEST_FRAMES waits for more, to measure how long they take. */
    const FRAMES: u32 = 150;
    async fn run() {
        let Some(folder) =
            TestDriver::variable("LIBERTY_USER_DATA").filter(|_| RenderHost::started())
        else {
            TestDriver::finish(false, Some("there is nowhere to capture to"));
            return;
        };
        RouteSteps::when(TestDriver::in_control_in_space).await;
        if let Some(throttle) =
            TestDriver::variable("LIBERTY_TEST_THROTTLE").and_then(|throttle| throttle.parse().ok())
        {
            PlayerControls::set_throttle(throttle);
        }
        let frames = TestDriver::variable("LIBERTY_TEST_FRAMES")
            .and_then(|frames| frames.parse().ok())
            .unwrap_or(Self::FRAMES);
        for _ in 0..frames {
            RouteSteps::next().await;
        }
        let count = TestDriver::variable("LIBERTY_TEST_PICTURES")
            .and_then(|count| count.parse().ok())
            .unwrap_or(1);
        for index in 0..count {
            let file = match index {
                0 => format!("{folder}\\space.bmp"),
                _ => format!("{folder}\\space_{index:02}.bmp"),
            };
            if !RenderHost::pipeline()
                .borrow_mut()
                .capture_next_frame(Some(&file))
            {
                TestDriver::finish(false, Some("space was not captured"));
                return;
            }
            RouteSteps::next().await;
        }
        TestDriver::finish(true, None);
    }
}
