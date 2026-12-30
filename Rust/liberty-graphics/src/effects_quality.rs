/** How much of effects may be lost by drawing them smaller where that is faster. */
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EffectsQuality {
    Low,
    Medium,
    /** Only what hardly anyone would see. */
    #[default]
    High,
    /** Nothing. */
    Ultra,
}

impl EffectsQuality {
    pub const ALL: [EffectsQuality; 4] = [
        EffectsQuality::Low,
        EffectsQuality::Medium,
        EffectsQuality::High,
        EffectsQuality::Ultra,
    ];

    /** How far a sprite may be off on average, where 1 is from black to white. None if it is never drawn smaller. */
    pub fn most_lost(self) -> Option<f32> {
        match self {
            EffectsQuality::Low => Some(0.3),
            EffectsQuality::Medium => Some(0.04),
            EffectsQuality::High => Some(0.01),
            EffectsQuality::Ultra => None,
        }
    }
}

/** What there has to be known to choose sprites that can be drawn smaller. */
#[derive(Clone, Copy, Debug)]
pub struct SmallEffectsView {
    /** The size of the frame, and how many pixels of the world are across one of its pixels. */
    pub frame: [f32; 2],
    pub scale: f32,
    pub most_lost: f32,
}
