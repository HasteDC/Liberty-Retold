use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec3};

/** Where one copy of something goes that is drawn many times at once. */
#[derive(Clone, Copy, Debug)]
pub struct CopyPlace {
    /** In the space of the object that is drawn. */
    pub position: Vec3,
    pub turn: Quat,
    /** How much of it shows, from 0 to 1. */
    pub shown: f32,
}

impl Default for CopyPlace {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            turn: Quat::IDENTITY,
            shown: 1.0,
        }
    }
}

/** What stays the same for all vertices of a copy: its place, and the values its vertices do not have themselves. */
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct CopyValues {
    normal: [f32; 3],
    diffuse: u32,
    specular: u32,
    texture: [f32; 4],
    position: [f32; 3],
    shown: f32,
    turn: [f32; 4],
}

impl CopyValues {
    pub const SIZE: u64 = size_of::<Self>() as u64;
    pub const NORMAL: u64 = 0;
    pub const DIFFUSE: u64 = 12;
    pub const SPECULAR: u64 = 16;
    pub const TEXTURE: u64 = 20;
    pub const POSITION_AND_SHOWN: u64 = 36;
    pub const TURN: u64 = 52;

    pub fn new(place: &CopyPlace) -> Self {
        Self {
            normal: [0.0; 3],
            diffuse: 0xFFFFFFFF,
            specular: 0,
            texture: [0.0; 4],
            position: place.position.to_array(),
            shown: place.shown,
            turn: place.turn.to_array(),
        }
    }
}
