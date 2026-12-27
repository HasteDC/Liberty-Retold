use glam::{Mat3, Vec3};
use liberty_graphics::TextureGlow;

/** What colours are raised to for their energy. */
const DISPLAY_GAMMA: f32 = 2.2;

/** Where a light can be seen from, and so where it shines. */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowCone {
    pub direction: Vec3,
    /** The cosines of the angles to the direction up to which it shines fully, and from which on it does not. */
    pub full: f32,
    pub none: f32,
}

impl GlowCone {
    /** The cone of a flare that is seen by who looks along the z axis of its orientation. None if it is seen from all
    around. */
    pub fn of_flare(orientation: Mat3, full: f32, none: f32) -> Option<Self> {
        (full > none).then(|| Self {
            direction: -orientation.z_axis,
            full,
            none,
        })
    }
}

/** The light that an effect or a lamp casts on what is around it, as if from one glowing disc. */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxGlow {
    /** Where the middle of the light is, in the world. */
    pub position: Vec3,
    /** How much energy the disc gives off for its size, where 1 is white. */
    pub energy: Vec3,
    pub radius: f32,
    /** None if it shines all around. */
    pub cone: Option<GlowCone>,
    /** The way from the position to the other end, if it is stretched to a line. */
    pub line: Vec3,
}

impl FxGlow {
    /** How much wider than what glows around it a lamp is taken to be. */
    const LAMP_WIDTH: f32 = 2.0;

    /** The glow of a lamp, given by the colour and the radius of what glows around it. That is drawn once and no brighter
    than white, but the lamp would be, so it shines as if it were white and wider. A lamp is mostly fixed to a wall,
    and lights it from the middle of what glows before the wall. */
    pub fn of_lamp(position: Vec3, color: Vec3, radius: f32, cone: Option<GlowCone>) -> Self {
        Self {
            position: position + cone.map_or(Vec3::ZERO, |cone| cone.direction * radius),
            energy: color.clamp(Vec3::ZERO, Vec3::ONE).powf(DISPLAY_GAMMA),
            radius: radius * Self::LAMP_WIDTH,
            cone,
            line: Vec3::ZERO,
        }
    }

    /** The glow of a beam between two places, given by its colour and half its width. It shines like a lamp. */
    pub fn of_beam(start: Vec3, end: Vec3, color: Vec3, half_width: f32) -> Self {
        Self {
            line: end - start,
            ..Self::of_lamp(start, color, half_width, None)
        }
    }

    /** The place on it that is nearest to another. */
    pub fn nearest(&self, place: Vec3) -> Vec3 {
        let along = (place - self.position).dot(self.line) / self.line.length_squared();
        self.position + self.line * if along > 0.0 { along.min(1.0) } else { 0.0 }
    }
}

/** Adds up the light of glowing sprites. Sprites on top of each other add their colours, as they are drawn, so that
ten of them give much more than ten times the energy of one. */
#[derive(Default)]
pub(crate) struct FxGlowSum {
    /** The colours of the sprites times the square of their radius. */
    color: Vec3,
    /** How much more energy the textures give than if they were as bright everywhere. */
    peak: f32,
    /** The sums of the positions, their squares and the squares of the radii, by weight. */
    position: Vec3,
    position_square: f32,
    radius_square: f32,
    weight: f32,
}

impl FxGlowSum {
    /** Ever more sprites on top of each other get close to this energy, but not beyond it. */
    const MOST_ENERGY: f32 = 6.0;

    /** Adds as many sprites as `count` says, of a colour and an area. */
    pub fn add(
        &mut self,
        count: f32,
        position: Vec3,
        color: Vec3,
        texture: &TextureGlow,
        area: f32,
    ) {
        let square = area * std::f32::consts::FRAC_1_PI;
        let color = color.max(Vec3::ZERO) * texture.color * square * count;
        let weight = color.max_element();
        if weight > 0.0 && weight.is_finite() && position.is_finite() {
            self.color += color;
            self.peak += texture.peak * weight;
            self.position += position * weight;
            self.position_square += position.length_squared() * weight;
            self.radius_square += square * weight;
            self.weight += weight;
        }
    }

    pub fn glow(&self) -> Option<FxGlow> {
        if self.weight <= 0.0 {
            return None;
        }
        let position = self.position / self.weight;
        let spread = (self.position_square / self.weight - position.length_squared()).max(0.0);
        // Sprites that are spread out are mostly in a line, like a flame: as wide as they are, and 3.5 times as long as
        // their positions deviate.
        let square = self.radius_square / self.weight;
        let square = square + 2.2 * (square * spread).sqrt();
        let energy = (self.color / square).powf(DISPLAY_GAMMA) * (self.peak / self.weight);
        let brightest = energy.max_element();
        Some(FxGlow {
            position,
            energy: energy / (1.0 + brightest / Self::MOST_ENERGY),
            radius: square.sqrt(),
            cone: None,
            line: Vec3::ZERO,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: f32 = std::f32::consts::PI * 4.0;

    fn even(color: f32) -> TextureGlow {
        TextureGlow {
            color: Vec3::splat(color),
            peak: 1.0,
        }
    }

    #[test]
    fn a_beam_is_nearest_somewhere_along_it() {
        let beam = FxGlow::of_beam(Vec3::ZERO, Vec3::X * 10.0, Vec3::ONE, 1.0);
        assert_eq!(beam.nearest(Vec3::new(4.0, 3.0, 0.0)), Vec3::X * 4.0);
        assert_eq!(beam.nearest(Vec3::new(-4.0, 3.0, 0.0)), Vec3::ZERO);
        assert_eq!(beam.nearest(Vec3::new(40.0, 3.0, 0.0)), Vec3::X * 10.0);
        let point = FxGlow::of_lamp(Vec3::Y, Vec3::ONE, 1.0, None);
        assert_eq!(point.nearest(Vec3::X), Vec3::Y);
    }

    #[test]
    fn sprites_in_one_place_add_their_colors() {
        let mut sum = FxGlowSum::default();
        assert_eq!(sum.glow(), None);
        sum.add(2.0, Vec3::X, Vec3::ONE, &even(0.1), AREA);
        let glow = sum.glow().expect("it glows");
        assert!((glow.radius - 2.0).abs() < 0.001);
        let energy = 0.2f32.powf(2.2);
        let limited = energy / (1.0 + energy / FxGlowSum::MOST_ENERGY);
        assert!(glow.energy.abs_diff_eq(Vec3::splat(limited), 0.0001));
    }

    #[test]
    fn sprites_apart_make_a_larger_and_fainter_glow() {
        let glow = |distance: f32| {
            let mut sum = FxGlowSum::default();
            sum.add(1.0, Vec3::X * -distance, Vec3::ONE, &even(0.3), AREA);
            sum.add(1.0, Vec3::X * distance, Vec3::ONE, &even(0.3), AREA);
            sum.glow().expect("it glows")
        };
        let (together, apart) = (glow(0.0), glow(5.0));
        assert!(apart.position.abs_diff_eq(Vec3::ZERO, 0.001));
        assert!(apart.radius > together.radius * 1.5);
        assert!(apart.energy.x < together.energy.x * 0.2);
    }
}
