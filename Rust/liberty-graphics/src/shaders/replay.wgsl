
// Draws what was drawn for the camera of the player from elsewhere. Compiled after fixed_function.wgsl.

@group(2) @binding(0) var<uniform> clip_from_view: mat4x4<f32>;

@vertex
fn replay_vertex_main(input: VertexInput) -> PixelInput {
    var output = transformed_vertex(input, true);
    let position = transforms.world.world_view * vec4<f32>(input.position.xyz, 1.0);
    output.position = clip_from_view * vec4<f32>(position.xyz, 1.0);
    return output;
}
