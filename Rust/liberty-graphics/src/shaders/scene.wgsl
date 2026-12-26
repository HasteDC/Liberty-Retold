
// Lights the world for every pixel. Compiled after fixed_function.wgsl, whose vertices and texture stages it uses:
// the light takes the place of the colours that file works out at every vertex.

struct SceneVertex {
    @builtin(position) @invariant position: vec4<f32>,
    @location(0) diffuse: vec4<f32>,
    @location(1) specular: vec4<f32>,
    @location(2) texture0: vec4<f32>,
    @location(3) texture1: vec4<f32>,
    @location(4) texture2: vec4<f32>,
    @location(5) texture3: vec4<f32>,
    @location(6) texture4: vec4<f32>,
    @location(7) texture5: vec4<f32>,
    @location(8) texture6: vec4<f32>,
    @location(9) texture7: vec4<f32>,
    @location(10) fog: vec2<f32>,
    @location(11) view_position: vec3<f32>,
    @location(12) normal: vec4<f32>,
};

struct Surface {
    // Seen from the camera.
    @location(11) view_position: vec3<f32>,
    // The direction, and the length the normal had at the vertices: a scaled object is lit by both.
    @location(12) normal: vec4<f32>,
};

struct Light {
    ambient: vec3<f32>,
    diffuse: vec3<f32>,
    specular: vec3<f32>,
};

@vertex
fn scene_vertex_main(input: VertexInput) -> SceneVertex {
    let vertex = transformed_vertex(input, false);
    let position = (transforms.world.world_view * vec4<f32>(input.position.xyz, 1.0)).xyz;
    let normal_matrix = mat3x3<f32>(transforms.world.normal[0].xyz, transforms.world.normal[1].xyz, transforms.world.normal[2].xyz);
    let normal = normal_matrix * input.normal;
    let size = length(normal);
    let direction = select(vec3<f32>(0.0), normal / size, size > 0.0);
    let normalized = (lighting.lighting_flags & LIGHTING_NORMALIZE_NORMALS) != 0u;
    return SceneVertex(
        vertex.position, vertex.diffuse, vertex.specular,
        vertex.texture0, vertex.texture1, vertex.texture2, vertex.texture3,
        vertex.texture4, vertex.texture5, vertex.texture6, vertex.texture7,
        vertex.fog, position, vec4<f32>(direction, select(size, 1.0, normalized)));
}

// The part of a light that reaches a point, given the direction and the distance to the light.
fn light_reaching(light: LightData, to_light: vec3<f32>, distance: f32) -> f32 {
    let divisor = light.attenuation.x + light.attenuation.y * distance + light.attenuation.z * distance * distance;
    let attenuation = select(1.0, 1.0 / divisor, divisor > 0.0);
    if (u32(light.position.w) != LIGHT_SPOT) {
        return attenuation;
    }
    let rho = dot(-light.direction.xyz, to_light);
    if (rho <= light.spot.y) {
        return 0.0;
    }
    if (rho <= light.spot.x) {
        return attenuation * pow((rho - light.spot.y) / (light.spot.x - light.spot.y), light.attenuation.w);
    }
    return attenuation;
}

fn light_at(position: vec3<f32>, normal: vec3<f32>) -> Light {
    let eye = select(vec3<f32>(0.0, 0.0, -1.0), -normalize(position), (lighting.lighting_flags & LIGHTING_LOCAL_VIEWER) != 0u);
    var sum = Light(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    for (var index = 0u; index < lighting.light_count; index++) {
        let light = lighting.lights[index];
        var to_light = -light.direction.xyz;
        var reaching = 1.0;
        if (u32(light.position.w) != LIGHT_DIRECTIONAL) {
            let offset = light.position.xyz - position;
            let distance = length(offset);
            if (distance > light.direction.w) {
                continue;
            }
            to_light = select(vec3<f32>(0.0), offset / distance, distance > 0.0);
            reaching = light_reaching(light, to_light, distance);
        }
        sum.ambient += light.ambient.rgb * reaching;
        let lambert = dot(normal, to_light);
        if (lambert > 0.0) {
            sum.diffuse += light.diffuse.rgb * lambert * reaching;
            let highlight = dot(normal, normalize(to_light + eye));
            if ((lighting.lighting_flags & LIGHTING_SPECULAR) != 0u && highlight > 0.0) {
                sum.specular += light.specular.rgb * pow(highlight, lighting.material_power) * reaching;
            }
        }
    }
    return sum;
}

@fragment
fn scene_pixel_main(input: PixelInput, surface: Surface) -> @location(0) vec4<f32> {
    let size = length(surface.normal.xyz);
    let normal = select(vec3<f32>(0.0), surface.normal.xyz / size, size > 0.0) * surface.normal.w;
    let light = light_at(surface.view_position, normal);

    let sources = lighting.material_sources;
    let fvf = draw.vertex_format;
    let diffuse = material_color(sources & 3u, lighting.material_diffuse, input.diffuse, input.specular, fvf);
    let ambient = material_color((sources >> 2u) & 3u, lighting.material_ambient, input.diffuse, input.specular, fvf);
    let specular = material_color((sources >> 4u) & 3u, lighting.material_specular, input.diffuse, input.specular, fvf);
    let emissive = material_color((sources >> 6u) & 3u, lighting.material_emissive, input.diffuse, input.specular, fvf);

    var lit = input;
    lit.diffuse = saturate4(vec4<f32>(
        emissive.rgb + ambient.rgb * (lighting.global_ambient.rgb + light.ambient) + diffuse.rgb * light.diffuse,
        diffuse.a));
    lit.specular = saturate4(vec4<f32>(specular.rgb * light.specular, specular.a));
    return textured_pixel(lit);
}
