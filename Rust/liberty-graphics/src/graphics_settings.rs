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

    fn number(key: &str, default_value: u32) -> u32 {
        match Settings::get_value(SECTION, key) {
            None => default_value,
            Some(value) => ProfileSection::parse_unsigned(&value),
        }
    }
}
