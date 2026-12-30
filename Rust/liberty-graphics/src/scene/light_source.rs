/** What a light comes from. */
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LightSource {
    /** What shines all the time, such as the lamps of ships and stations. */
    #[default]
    Lamp,
    Engine,
    /** What a weapon fires, and the flash when it does. */
    Shot,
    /** Where a shot hits a hull or a shield. */
    Hit,
    /** What blows up or burns. */
    Explosion,
    /** Any other effect, such as those of trade lanes and jump gates. */
    Effect,
}
