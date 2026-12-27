use crate::Surface;

/** Which of the listed lights shine on what is drawn next. */
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LightSelection {
    pub group: u8,
    /** Whether the lights of effects do as well. */
    pub effects: bool,
    /** What it is made of, where its materials do not know better. */
    pub surface: Option<Surface>,
    /** How much the light from all sides has the colours of the sky, up to 255. */
    pub sky: u8,
}
