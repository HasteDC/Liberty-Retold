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

    /** Whether bright light glows. */
    pub fn bloom() -> bool {
        Self::number("Bloom", 1) != 0
    }

    /** How finely things that stand in the light of the sun throw their shadows, from 1 to 3, or 0 for not at all. */
    pub fn shadows() -> u32 {
        Self::number("Shadows", 2)
    }

    fn number(key: &str, default_value: u32) -> u32 {
        match Settings::get_value(SECTION, key) {
            None => default_value,
            Some(value) => ProfileSection::parse_unsigned(&value),
        }
    }
}
