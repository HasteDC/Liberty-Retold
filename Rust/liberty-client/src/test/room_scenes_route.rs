use crate::test::Autopilot;
use crate::test::RouteSteps;
use crate::test::TestDriver;
use crate::test::TestRoute;
use crate::test::VendorsRoute;
use liberty_rendering::interop::RenderHost;

/** Captures the room a base is entered in, and then the rooms named in LIBERTY_TEST_ROOMS, to compare the look of
rooms between renderers. Characters and traffic move, so two runs give nearly the same pictures, not equal ones. */
pub struct RoomScenesRoute;

impl RoomScenesRoute {
    pub const ROUTE: TestRoute = TestRoute::new("room_scenes", || Box::pin(Self::run()));
    const SHOWN_TIME: u64 = 1000;

    async fn capture(folder: &str, place: &str) -> bool {
        let shown = Autopilot::game_now();
        RouteSteps::when(|| Autopilot::game_now().wrapping_sub(shown) > Self::SHOWN_TIME).await;
        let file = format!("{folder}\\room_{}.bmp", place.to_lowercase());
        if !RenderHost::pipeline()
            .borrow_mut()
            .capture_next_frame(Some(&file))
        {
            return false;
        }
        RouteSteps::next().await;
        true
    }

    async fn run() {
        let Some(folder) =
            TestDriver::variable("LIBERTY_USER_DATA").filter(|_| RenderHost::started())
        else {
            TestDriver::finish(false, Some("there is nowhere to capture to"));
            return;
        };
        if !TestDriver::load_save() {
            return;
        }
        RouteSteps::when(TestDriver::idle_in_base).await;
        let mut captured = Self::capture(&folder, "start").await;
        let rooms = TestDriver::variable("LIBERTY_TEST_ROOMS").unwrap_or_default();
        for place in rooms.split(',').filter(|place| !place.is_empty()) {
            VendorsRoute::enter(place).await;
            captured &= Self::capture(&folder, place).await;
        }
        TestDriver::finish(captured, (!captured).then_some("a room was not captured"));
    }
}
