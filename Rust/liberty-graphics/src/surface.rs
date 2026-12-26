use bytemuck::{Pod, Zeroable};

/** What something is made of, which decides how it answers light. The game has no maps for that, so it follows from
the kinds of its materials and their names. */
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Surface {
    /** Lit as the game lit it, with neither reflections nor shadows: planets, and rooms, whose light is painted on. */
    #[default]
    Plain,
    /** The hull of a ship or a station. */
    Paint,
    Metal,
    /** Lit as the game lit it as well, but it reflects. */
    Glass,
    Rock,
    Ice,
    /** What the Nomads grow. */
    Organic,
    /** Has lights of its own painted on, as windows. */
    Emissive,
    /** People and what they wear. */
    Cloth,
}

/** How a surface reflects light, as scene.wgsl reads it. */
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub(crate) struct Finish {
    pub roughness: f32,
    /** How much its colour is that of its reflections. */
    pub metalness: f32,
    /** The strength of the highlights that lights leave on it. */
    pub highlights: f32,
    /** How much it mirrors the sky. */
    pub reflections: f32,
}

impl Surface {
    pub(crate) fn is_lit_by_the_game(self) -> bool {
        matches!(self, Surface::Plain | Surface::Glass)
    }

    pub(crate) fn finish(self) -> Finish {
        let (roughness, metalness, highlights, reflections) = match self {
            Surface::Plain => (1.0, 0.0, 0.0, 0.0),
            Surface::Paint => (0.30, 0.30, 1.00, 0.35),
            Surface::Metal => (0.24, 0.85, 1.20, 0.60),
            Surface::Glass => (0.08, 0.00, 1.00, 0.80),
            Surface::Rock => (0.85, 0.00, 0.15, 0.04),
            Surface::Ice => (0.30, 0.00, 0.60, 0.35),
            Surface::Organic => (0.35, 0.00, 0.60, 0.25),
            Surface::Emissive => (0.55, 0.10, 0.35, 0.15),
            Surface::Cloth => (0.70, 0.00, 0.20, 0.03),
        };
        Finish {
            roughness,
            metalness,
            highlights,
            reflections,
        }
    }
}
