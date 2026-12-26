use liberty_graphics::Surface;

/** Tells what a material is made of from its type and its name. */
pub(crate) struct SurfaceRules;

impl SurfaceRules {
    /** Parts of the names of materials, the first that is found decides. */
    const NAMES: [(&str, Surface); 13] = [
        ("nomad", Surface::Organic),
        ("rock", Surface::Rock),
        ("asteroid", Surface::Rock),
        ("ast_ice", Surface::Ice),
        ("_ice", Surface::Ice),
        ("metal", Surface::Metal),
        ("steel", Surface::Metal),
        ("chrome", Surface::Metal),
        ("grill", Surface::Metal),
        ("girder", Surface::Metal),
        ("engine", Surface::Metal),
        ("pipe", Surface::Metal),
        ("tank", Surface::Metal),
    ];

    pub fn surface_of(type_name: &str, name: &str) -> Surface {
        let by_type = match type_name {
            "SinglePassMaterial" | "SinglePassTwoMaterial" | "GlassMaterial" => Surface::Paint,
            "DcDtEtMaterial" | "EcEtMaterial" | "EcEtTwoMaterial" => Surface::Emissive,
            // Only rock, ice and what the Nomads grow have a detail map in space.
            "BtDetailMapMaterial" | "BtDetailMapTwoMaterial" => Surface::Rock,
            "NomadMaterial" => return Surface::Organic,
            _ => return Surface::Plain,
        };
        let name = name.to_ascii_lowercase();
        Self::NAMES
            .iter()
            .find(|(part, _)| name.contains(part))
            .map_or(by_type, |&(_, surface)| surface)
    }
}
