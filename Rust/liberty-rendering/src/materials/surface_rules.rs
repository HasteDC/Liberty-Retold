use liberty_graphics::Surface;

/** Tells what a material is made of from its type and its name. */
pub(crate) struct SurfaceRules;

impl SurfaceRules {
    /** Parts of the names of materials, the first that is found decides. */
    const NAMES: [(&str, Surface); 14] = [
        ("nomad", Surface::Organic),
        ("rock", Surface::Rock),
        ("asteroid", Surface::Rock),
        ("_ice", Surface::Ice),
        ("ast_", Surface::Rock),
        ("debris", Surface::Metal),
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
            "SinglePassMaterial" | "SinglePassTwoMaterial" => Surface::Paint,
            "DcDtEt" | "EcEt" | "EcEtTwo" => Surface::Emissive,
            // In space it is mostly rock that has a detail map.
            "BtDetailMapMaterial" | "BtDetailMapTwoMaterial" => Surface::Rock,
            "GlassMaterial" => return Surface::Glass,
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

#[cfg(test)]
mod tests {
    use super::SurfaceRules;
    use crate::materials::MaterialTypes;
    use liberty_graphics::Surface;

    fn surface_of(type_name: &str, name: &str) -> Surface {
        let material = MaterialTypes::create(type_name).expect("the type exists");
        SurfaceRules::surface_of(material.type_name(), name)
    }

    #[test]
    fn hulls_are_painted_whatever_their_type() {
        for type_name in [
            "DcDt",
            "DcDtTwo",
            "DcDtEc",
            "DcDtEcTwo",
            "DcDtOcOt",
            "DcDtOcOtTwo",
            "DcDtEcOcOt",
            "DcDtEcOcOtTwo",
        ] {
            assert_eq!(surface_of(type_name, "li_hull"), Surface::Paint);
            assert_eq!(surface_of(type_name, "li_metal_01"), Surface::Metal);
        }
    }

    #[test]
    fn the_type_tells_the_rest() {
        for type_name in ["DcDtEt", "EcEt", "EcEtTwo"] {
            assert_eq!(surface_of(type_name, "windows"), Surface::Emissive);
        }
        for type_name in ["BtDetailMapMaterial", "BtDetailMapTwoMaterial"] {
            assert_eq!(surface_of(type_name, "detailmap_b"), Surface::Rock);
            let scrap = surface_of(type_name, "detailmap_debrisfield");
            assert_eq!(scrap, Surface::Metal);
        }
        assert_eq!(surface_of("HighGlassMaterial", "x"), Surface::Glass);
        assert_eq!(surface_of("NomadMaterial", "x"), Surface::Organic);
        for type_name in ["DetailMapMaterial", "AtmosphereMaterial", "Nebula"] {
            assert_eq!(surface_of(type_name, "planet_metal"), Surface::Plain);
        }
    }
}
