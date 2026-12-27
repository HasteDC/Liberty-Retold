use glam::Vec4;

use crate::Surface;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Material {
    pub diffuse: Vec4,
    pub ambient: Vec4,
    pub specular: Vec4,
    pub emissive: Vec4,
    pub power: f32,
    pub surface: Surface,
}
