/** How the light of the world is drawn. */
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Lighting {
    /** By every light that reaches a surface, for every pixel, in high range. */
    #[default]
    Modern,
    /** As the game did: by a few lights for each object, for every vertex, and no brighter than white. */
    Original,
}

impl Lighting {
    pub const ALL: [Lighting; 2] = [Lighting::Modern, Lighting::Original];

    pub fn name(self) -> &'static str {
        match self {
            Lighting::Modern => "modern",
            Lighting::Original => "original",
        }
    }

    pub fn from_name(name: &str) -> Option<Lighting> {
        Self::ALL
            .into_iter()
            .find(|lighting| lighting.name().eq_ignore_ascii_case(name.trim()))
    }
}
