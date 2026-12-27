use super::{IFxCamera, ViewPane, Visibility};
use glam::{Vec2, Vec3};

pub trait IRenderCamera: IFxCamera {
    fn pane(&self) -> ViewPane;

    fn fov_x(&self) -> f32;

    fn fov_y(&self) -> f32;

    fn z_near(&self) -> f32;

    fn z_far(&self) -> f32;

    fn aspect(&self) -> f32;

    /** How far to the side and how far up it sees for each metre ahead. `fov_x` leaves out what a screen adds that is
    wider than the original ones. */
    fn seen_beside(&self) -> Vec2 {
        let high = self.fov_y().to_radians().tan();
        Vec2::new(high * self.aspect(), high)
    }

    fn horizontal_projection_constant(&self) -> f32;

    fn vertical_projection_constant(&self) -> f32;

    fn object_visibility(&self, view_position: Vec3, radius: f32) -> Visibility;

    fn point_to_screen(
        &self,
        screen_x: &mut f32,
        screen_y: &mut f32,
        depth: &mut f32,
        world_vector: Vec3,
    ) -> bool;

    fn screen_to_point(&self, world_vector: &mut Vec3, screen: Vec2) -> f32;
}
