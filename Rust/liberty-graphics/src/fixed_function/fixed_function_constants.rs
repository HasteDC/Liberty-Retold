use glam::Vec4;

pub(crate) struct FixedFunctionConstants;

impl FixedFunctionConstants {
    pub const LIGHTS: usize = 8;

    /** Of the eight that Direct3D had, no material of the game uses more than two. */
    pub const STAGES: usize = 4;

    pub const TRANSFORM_SLOT: usize = 0;

    pub const LIGHTING_SLOT: usize = 1;

    pub const PIXEL_SLOT: usize = 2;

    pub const DRAW_SLOT: usize = 3;

    pub const NO_TEXTURE: Vec4 = Vec4::new(1.0, 1.0, 1.0, 1.0);
}
