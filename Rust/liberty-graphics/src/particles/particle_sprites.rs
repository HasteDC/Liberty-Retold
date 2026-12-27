use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

/** How a particle is drawn. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteShape {
    /** Faces the camera. With motion blur, it is drawn out along its movement. */
    Square { motion_blur: bool },
    /** Faces the camera. Its texture is half of a frame, or the triangle in the middle of one. */
    Triangle { half_frame: bool },
    /** Lies along the movement of the particle. */
    Streak {
        motion_blur: bool,
        /** Whether the particle is the middle of the streak, and not its start. */
        centered: bool,
        angle_fade: bool,
    },
    /** Lies across the movement of the particle. */
    Flat { angle_fade: bool },
}

impl SpriteShape {
    fn constants(self) -> (u32, u32) {
        let flags = |blur: bool, centered: bool, fade: bool, half: bool| {
            blur as u32 | (centered as u32) << 1 | (fade as u32) << 2 | (half as u32) << 3
        };
        match self {
            SpriteShape::Square { motion_blur } => (0, flags(motion_blur, false, false, false)),
            SpriteShape::Triangle { half_frame } => (1, flags(false, false, false, half_frame)),
            SpriteShape::Streak {
                motion_blur,
                centered,
                angle_fade,
            } => (2, flags(motion_blur, centered, angle_fade, false)),
            SpriteShape::Flat { angle_fade } => (3, flags(false, false, angle_fade, false)),
        }
    }

    /** Whether drawing a particle changes it: a flat sprite keeps which way it was turned. */
    pub(crate) fn changes_particles(self) -> bool {
        matches!(self, SpriteShape::Flat { .. })
    }
}

/** The curves of a sprite over the life of its particle, as `add_particle_curves` returned them. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpriteCurves {
    pub color: u32,
    pub alpha: u32,
    /** Which frame of the texture is shown, from the first at 0 to the last at 1. */
    pub frame: u32,
    /** The size of a square, triangle or flat sprite, or the scale of a streak. */
    pub size: u32,
    /** The rotation of a square or triangle, or the length of a streak. */
    pub second: u32,
    /** The width of a square against its height, or the width of a streak. */
    pub third: u32,
}

/** How the particles of one draw look. */
pub struct ParticleSprites<'a> {
    pub shape: SpriteShape,
    pub curves: SpriteCurves,
    /** Where between the curves of its ramps the effect is. */
    pub parameter: f32,
    /** What all sizes are multiplied by. */
    pub level: f32,
    /** Takes particles into the space of the camera. */
    pub to_view: Mat4,
    /** Where the camera is, in the space of the particles. */
    pub camera: Vec3,
    /** Left, top, right and bottom of every frame of the texture, or of the one that all particles show. */
    pub frames: &'a [[f32; 4]],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub(crate) struct SpritesConstants {
    to_view: Mat4,
    camera: Vec3,
    kind: u32,
    flags: u32,
    parameter: f32,
    level: f32,
    vertex_offset: u32,
    first_frame: u32,
    frames: u32,
    color: u32,
    alpha: u32,
    frame: u32,
    size: u32,
    second: u32,
    third: u32,
}

impl SpritesConstants {
    pub fn new(sprites: &ParticleSprites, vertex_offset: u32, first_frame: u32) -> Self {
        let (kind, flags) = sprites.shape.constants();
        let frames = sprites.frames.len() as u32;
        Self {
            to_view: sprites.to_view,
            camera: sprites.camera,
            kind,
            flags,
            parameter: sprites.parameter,
            level: sprites.level,
            vertex_offset,
            first_frame,
            frames: if frames > 1 { frames } else { 0 },
            color: sprites.curves.color,
            alpha: sprites.curves.alpha,
            frame: sprites.curves.frame,
            size: sprites.curves.size,
            second: sprites.curves.second,
            third: sprites.curves.third,
        }
    }
}
