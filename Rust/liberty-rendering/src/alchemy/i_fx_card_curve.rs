/** A curve the graphics card can sample. */
pub(crate) trait IFxCardCurve {
    /** Its easing, the number of its keys, and for every key its time and its value. */
    fn card_words(&self) -> Vec<u32>;
}
