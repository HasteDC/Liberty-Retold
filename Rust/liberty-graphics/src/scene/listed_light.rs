use std::rc::Rc;

use glam::Vec4;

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
