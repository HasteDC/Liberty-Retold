use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/** A new particle, and the slot of the pool it takes. */
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct ParticleStart {
    pub position: Vec3,
    pub age: f32,
    pub velocity: Vec3,
    pub inverse_life_span: f32,
    /** Which way a flat sprite is turned at first. */
    pub up: Vec3,
    pub slot: u32,
}

/** What changes the velocity of particles, in their own space. */
#[derive(Clone, Copy, Debug)]
pub enum ParticleForce {
    /** Takes them a share of the way to a velocity. */
    Toward { velocity: Vec3, share: f32 },
    /** Adds to their velocity. */
    Push { velocity: Vec3 },
    /** Throws them back from a plane they passed in the seconds before. */
    Bounce {
        point: Vec3,
        normal: Vec3,
        reflectivity: f32,
        seconds: f32,
    },
    /** Draws them to a centre, by a curve of the distance. */
    Radial {
        center: Vec3,
        inverse_radius: f32,
        magnitude: f32,
        share: f32,
        curve: u32,
        parameter: f32,
    },
    /** Takes them a share of the way to a velocity that is random every time. */
    Turbulence { magnitude: f32, share: f32 },
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub(crate) struct ForceConstants {
    vector: Vec3,
    kind: u32,
    point: Vec3,
    share: f32,
    magnitude: f32,
    inverse_radius: f32,
    parameter: f32,
    curve: u32,
}

impl ForceConstants {
    pub fn new(force: &ParticleForce) -> Self {
        match *force {
            ParticleForce::Toward { velocity, share } => Self {
                vector: velocity,
                kind: 0,
                share,
                ..Default::default()
            },
            ParticleForce::Push { velocity } => Self {
                vector: velocity,
                kind: 1,
                ..Default::default()
            },
            ParticleForce::Bounce {
                point,
                normal,
                reflectivity,
                seconds,
            } => Self {
                vector: normal,
                kind: 2,
                point,
                share: reflectivity,
                magnitude: seconds,
                ..Default::default()
            },
            ParticleForce::Radial {
                center,
                inverse_radius,
                magnitude,
                share,
                curve,
                parameter,
            } => Self {
                vector: center,
                kind: 3,
                share,
                magnitude,
                inverse_radius,
                parameter,
                curve,
                ..Default::default()
            },
            ParticleForce::Turbulence { magnitude, share } => Self {
                kind: 4,
                share,
                magnitude,
                ..Default::default()
            },
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub(crate) struct StepConstants {
    pub seconds: f32,
    pub first_force: u32,
    pub forces: u32,
    /** Makes the turbulence of every step another. */
    pub seed: u32,
}
