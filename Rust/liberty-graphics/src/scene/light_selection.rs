/** Which of the listed lights shine on what is drawn next. */
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LightSelection {
    pub group: u8,
    /** Whether the lights of effects do as well. */
    pub effects: bool,
    /** How much of them it reflects as highlights, like METAL if it is 255 and not at all if it is 0. */
    pub gloss: u8,
    /** How much the light from all sides has the colours of the sky, up to 255. */
    pub sky: u8,
}

impl LightSelection {
    pub const METAL: u8 = 255;
    /** What rooms are made of. */
    pub const FURNISHING: u8 = 110;
    pub const STONE: u8 = 60;
    pub const CLOTH: u8 = 30;
    pub const DULL: u8 = 0;
}
