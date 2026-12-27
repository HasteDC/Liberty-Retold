use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec4};

use crate::Light;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub(crate) struct LightConstants {
    pub position: Vec4,
    pub direction: Vec4,
    pub diffuse: Vec4,
    pub specular: Vec4,
    pub ambient: Vec4,
    pub attenuation: Vec4,
    pub spot: Vec4,
}

impl LightConstants {
    pub fn new(light: &Light, view: Mat4) -> Self {
        let position = view.transform_point3(light.position);
        let mut direction = view.transform_vector3(light.direction);
        if direction.length_squared() > 0.0 {
            direction = direction.normalize();
        }
        LightConstants {
            position: position.extend(light.r#type.0 as f32),
            direction: direction.extend(light.range),
            diffuse: light.diffuse,
            specular: light.specular,
            ambient: light.ambient,
            attenuation: Vec4::new(
                light.constant_attenuation,
                light.linear_attenuation,
                light.quadratic_attenuation,
                light.falloff,
            ),
            spot: Vec4::new((light.theta / 2.0).cos(), (light.phi / 2.0).cos(), 0.0, 0.0),
        }
    }
}
