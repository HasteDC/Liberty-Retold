/** Which of the listed lights shine on what is drawn next. */
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LightSelection {
    pub group: u8,
    /** Whether the lights of effects do as well. */
    pub effects: bool,
}
