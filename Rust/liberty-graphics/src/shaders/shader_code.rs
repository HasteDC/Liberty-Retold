pub(crate) struct ShaderCode;

impl ShaderCode {
    pub fn load(file: &str) -> &'static str {
        match file {
            "AmbientOcclusion" => concat!(
                include_str!("screen.wgsl"),
                include_str!("ambient_occlusion.wgsl")
            ),
            "Bloom" => include_str!("bloom.wgsl"),
            "FixedFunction" => include_str!("fixed_function.wgsl"),
            "FogLight" => concat!(
                include_str!("screen.wgsl"),
                include_str!("fixed_function.wgsl"),
                include_str!("scene.wgsl"),
                include_str!("scene_maps.wgsl"),
                include_str!("fog_light.wgsl")
            ),
            "Replay" => concat!(
                include_str!("fixed_function.wgsl"),
                include_str!("replay.wgsl")
            ),
            "Scene" => concat!(
                include_str!("fixed_function.wgsl"),
                include_str!("scene.wgsl"),
                include_str!("scene_maps.wgsl")
            ),
            "SceneWithoutMaps" => concat!(
                include_str!("fixed_function.wgsl"),
                include_str!("scene.wgsl"),
                include_str!("scene_without_maps.wgsl")
            ),
            "Particles" => include_str!("particles.wgsl"),
            "SoftFixedFunction" => {
                concat!(
                    include_str!("fixed_function.wgsl"),
                    include_str!("soft.wgsl")
                )
            }
            "SunRays" => include_str!("sun_rays.wgsl"),
            "Surroundings" => include_str!("surroundings.wgsl"),
            "Shadow" => include_str!("shadow.wgsl"),
            "Screen" => include_str!("screen.wgsl"),
            "SmallEffects" => include_str!("small_effects.wgsl"),
            "World" => concat!(include_str!("screen.wgsl"), include_str!("world.wgsl")),
            _ => panic!("Liberty.Graphics has no shader {file}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ShaderCode;
    use wgpu::naga;

    /** Also covers the shaders that only some devices use. */
    #[test]
    fn every_shader_is_valid() {
        for name in [
            "AmbientOcclusion",
            "Bloom",
            "FixedFunction",
            "FogLight",
            "Particles",
            "Replay",
            "Scene",
            "SceneWithoutMaps",
            "Screen",
            "Shadow",
            "SmallEffects",
            "SoftFixedFunction",
            "SunRays",
            "Surroundings",
            "World",
        ] {
            let module = naga::front::wgsl::parse_str(ShaderCode::load(name))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        }
    }
}
