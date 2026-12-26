use liberty_files::profile::ProfileSection;
use liberty_platform::Settings;

pub(crate) struct GraphicsSettings;

const SECTION: &str = "Graphics";

impl GraphicsSettings {
    pub fn debug() -> bool {
        Self::number("Debug", 0) != 0
    }

    pub fn trace_frame() -> u32 {
        Self::number("Trace", 0)
    }

    /** Whether the world is drawn in high range where the device can. */
    pub fn high_range() -> bool {
        Self::number("HighRange", 1) != 0
    }

    /** Whether the world is lit for every pixel instead of every vertex. */
    pub fn pixel_lighting() -> bool {
        Self::number("PixelLighting", 1) != 0
    }

    /** Whether the light of the world adds up by its energy, as it does in nature, and what is brighter than white is
    brought back below it instead of being cut off. */
    pub fn linear_light() -> bool {
        Self::pixel_lighting() && Self::number("LinearLight", 1) != 0
    }

    /** Whether the particles of effects are moved by the graphics card where it can. */
    pub fn gpu_particles() -> bool {
        Self::number("GpuParticles", 1) != 0
    }

    /** From how many places along a surface seen at an angle its texture is read, up to 16. With more than one, a
    texture also passes smoothly from one of its sizes into the next. With less, it is read as the game did. */
    pub fn anisotropy() -> u32 {
        Self::number("Anisotropy", 16)
    }

    /** Whether bright light glows. */
    pub fn bloom() -> bool {
        Self::number("Bloom", 1) != 0
    }

    /** Whether metal reflects its lights as highlights. */
    pub fn highlights() -> bool {
        Self::linear_light() && Self::number("Highlights", 1) != 0
    }

    /** Whether the light from all sides takes on the colours of the sky. */
    pub fn surroundings() -> bool {
        Self::linear_light() && Self::number("Surroundings", 1) != 0
    }

    /** How finely things that stand in the light of the sun throw their shadows, from 1 to 3, or 0 for not at all. */
    pub fn shadows() -> u32 {
        if Self::linear_light() {
            Self::number("Shadows", 2)
        } else {
            0
        }
    }

    fn number(key: &str, default_value: u32) -> u32 {
        match Settings::get_value(SECTION, key) {
            None => default_value,
            Some(value) => ProfileSection::parse_unsigned(&value),
        }
    }
}
