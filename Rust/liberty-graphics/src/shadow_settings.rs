/** How finely things throw their shadows in the light of the sun. */
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ShadowQuality {
    Off,
    Low,
    Medium,
    #[default]
    High,
}

impl ShadowQuality {
    pub const ALL: [ShadowQuality; 4] = [
        ShadowQuality::Off,
        ShadowQuality::Low,
        ShadowQuality::Medium,
        ShadowQuality::High,
    ];
}

/** How things throw their shadows in the light of the sun. */
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShadowSettings {
    pub quality: ShadowQuality,
    /** How far from the player shadows are seen, in metres. */
    pub distance: f64,
    /** Whether small things, such as asteroids, throw short ones. */
    pub short: bool,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            quality: ShadowQuality::default(),
            distance: 4096.0,
            short: true,
        }
    }
}
