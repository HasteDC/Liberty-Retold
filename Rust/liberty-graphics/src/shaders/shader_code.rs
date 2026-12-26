pub(crate) struct ShaderCode;

impl ShaderCode {
    pub fn load(file: &str) -> &'static str {
        match file {
            "Adaptation" => include_str!("adaptation.wgsl"),
            "Bloom" => include_str!("bloom.wgsl"),
            "FixedFunction" => include_str!("fixed_function.wgsl"),
            "Scene" => concat!(
                include_str!("fixed_function.wgsl"),
                include_str!("scene.wgsl")
            ),
            "Particles" => include_str!("particles.wgsl"),
            "Screen" => include_str!("screen.wgsl"),
            "World" => concat!(include_str!("screen.wgsl"), include_str!("world.wgsl")),
            _ => panic!("Liberty.Graphics has no shader {file}."),
        }
    }
}
