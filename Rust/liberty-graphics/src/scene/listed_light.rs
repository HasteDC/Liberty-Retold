use std::rc::Rc;

use glam::{Affine3, Vec3, Vec4};
use liberty_platform::LightType;

use crate::Light;
use crate::scene::LightSource;

/** One of the lights of a scene, which are given to the pipeline together, and not for every object. */
#[derive(Clone, Debug, Default)]
pub struct ListedLight {
    /** Its colours are energy, as `energy_of` makes them, and not as the display shows them. */
    pub light: Light,
    /** It shines on objects of the same group, or on all with `EVERY_GROUP`. */
    pub group: u8,
    pub from_effect: bool,
    pub source: LightSource,
    /** How much of the light is left at `CURVE_STEPS` even steps from its position to its range. A directional light
    with a curve, such as a sun, shines from its position. */
    pub curve: Option<Rc<[f32]>>,
    /** How far it stretches from its position along its direction. It shines from all of that line. */
    pub length: f32,
}

impl ListedLight {
    /** The energy of light that the display shows in this colour. */
    pub fn energy_of(color: Vec4) -> Vec4 {
        color.max(Vec4::ZERO).powf(2.2)
    }

    pub const CURVE_STEPS: usize = 120;

    pub const EVERY_GROUP: u8 = u8::MAX;

    /** Whether it shines along its direction and as brightly everywhere, wherever its position is. */
    pub fn is_parallel(&self) -> bool {
        self.light.r#type == LightType::Directional && self.curve.is_none()
    }

    /** The place that its light comes from, seen from the camera like its position. */
    pub fn origin(&self, camera: &Affine3) -> Vec3 {
        // As far away as other suns are, and it only moves on with the camera in steps, so that no shadow crawls.
        const DISTANCE: f32 = 100_000.0;
        const STEP: f32 = 500.0;
        if !self.is_parallel() {
            return self.light.position;
        }
        let held = (camera.translation / STEP).round() * STEP;
        let held = camera.matrix3.transpose() * (held - camera.translation);
        Vec3::new(held.x, held.y, -held.z) - self.light.direction * DISTANCE
    }

    /** The distance at which half of its energy is left. */
    pub fn half_distance(&self) -> f32 {
        // What the display shows of half of the energy.
        const HALF: f32 = 0.73;
        let light = &self.light;
        if let Some(curve) = &self.curve {
            let least = curve.first().map_or(0.0, |first| first * HALF);
            let steps = curve.iter().take_while(|value| **value > least).count();
            return light.range * steps as f32 / Self::CURVE_STEPS as f32;
        }
        // Where the divisor has grown by as much.
        let grown = light.constant_attenuation * (1.0 / HALF - 1.0);
        let (linear, quadratic) = (light.linear_attenuation, light.quadratic_attenuation);
        let distance = if quadratic > 0.0 {
            ((linear * linear + 4.0 * quadratic * grown).sqrt() - linear) / (2.0 * quadratic)
        } else {
            grown / linear
        };
        // Some lose nothing at all up to their range.
        distance.min(light.range)
    }

    /** How far a light shines, in ranges: it fades out behind its range, because many lights are still bright there. */
    pub const REACH: f32 = 1.25;
}

#[cfg(test)]
mod tests {
    use super::ListedLight;
    use crate::Light;
    use glam::{Affine3, Mat3, Vec3};
    use liberty_platform::LightType;

    #[test]
    fn a_light_without_a_curve_comes_from_where_it_shines_from() {
        let position = Vec3::new(0.0, 0.0, 7000.0);
        let lit = |r#type, curve| ListedLight {
            light: Light {
                r#type,
                position,
                direction: Vec3::X,
                ..Light::default()
            },
            curve,
            ..ListedLight::default()
        };
        let at =
            |x| Affine3::from_mat3_translation(Mat3::from_rotation_y(0.5), Vec3::new(x, 0.0, 0.0));
        let parallel = lit(LightType::Directional, None);
        let way = -parallel.origin(&at(40.0)).normalize();
        assert!(way.dot(Vec3::X) > 0.9999, "{way}");
        // In the world it stays where it is until the camera has moved on.
        let in_world = |camera: Affine3, place: Vec3| {
            camera.transform_point3(Vec3::new(place.x, place.y, -place.z))
        };
        let [first, second, far] =
            [40.0, 90.0, 900.0].map(|x| in_world(at(x), parallel.origin(&at(x))));
        assert!(first.distance(second) < 0.1);
        assert!(first.distance(far) > 400.0);

        let sun = lit(LightType::Directional, Some([1.0].into()));
        let lamp = lit(LightType::Point, None);
        assert_eq!(sun.origin(&at(40.0)), position);
        assert_eq!(lamp.origin(&at(40.0)), position);
    }

    #[test]
    fn half_of_the_energy_is_left_at_the_half_distance() {
        let lamp = |constant, linear, quadratic| ListedLight {
            light: Light {
                range: 1000.0,
                constant_attenuation: constant,
                linear_attenuation: linear,
                quadratic_attenuation: quadratic,
                ..Light::default()
            },
            ..ListedLight::default()
        };
        for (constant, linear, quadratic) in
            [(1.0, 0.0, 0.001), (1.0, 0.01, 0.0), (2.0, 0.02, 0.0005)]
        {
            let distance = lamp(constant, linear, quadratic).half_distance();
            let divisor = constant + linear * distance + quadratic * distance * distance;
            let energy = (constant / divisor).powf(2.2);
            assert!((energy - 0.5).abs() < 0.01, "{energy}");
        }
        assert_eq!(lamp(1.0, 0.0, 0.0).half_distance(), 1000.0);
        let steps = ListedLight::CURVE_STEPS;
        let falling: Vec<f32> = (0..=steps)
            .map(|step| 1.0 - step as f32 / steps as f32)
            .collect();
        let light = ListedLight {
            curve: Some(falling.into()),
            ..lamp(1.0, 0.0, 0.0)
        };
        assert!((light.half_distance() - 270.0).abs() < 10.0);
    }
}
