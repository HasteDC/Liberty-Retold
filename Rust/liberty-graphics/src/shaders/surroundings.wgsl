// Makes the picture of a sky smaller, and sums up its light for every way a surface can face, as nine spherical
// harmonics.

override SIZE: u32;

const DISPLAY_GAMMA: f32 = 2.2;
// A sky darker than this has no colour of its own.
const DARKEST: f32 = 1e-5;

@group(0) @binding(0) var sky: texture_2d_array<f32>;
@group(0) @binding(1) var smaller: texture_storage_2d_array<rgba16float, write>;
// Relative to the average of the sky, and ready to be multiplied by the powers of a direction, as in scene.wgsl. The alpha of the
// first one is 1 if there is a sky.
@group(0) @binding(1) var<storage, read_write> light: array<vec4<f32>, 9>;

// The way a pixel of a face of a cube map lies, in the order the faces have.
fn direction_of(face: u32, place: vec2<f32>) -> vec3<f32> {
    switch face {
        case 0u: { return vec3<f32>(1.0, -place.y, -place.x); }
        case 1u: { return vec3<f32>(-1.0, -place.y, place.x); }
        case 2u: { return vec3<f32>(place.x, 1.0, place.y); }
        case 3u: { return vec3<f32>(place.x, -1.0, -place.y); }
        case 4u: { return vec3<f32>(place.x, -place.y, 1.0); }
        default: { return vec3<f32>(-place.x, -place.y, -1.0); }
    }
}

fn energy_at(pixel: vec2<u32>, face: u32) -> vec3<f32> {
    return pow(max(textureLoad(sky, pixel, face, 0).rgb, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
}

@compute @workgroup_size(4, 4, 6)
fn shrink_main(@builtin(global_invocation_id) id: vec3<u32>) {
    var sum = vec3<f32>(0.0);
    for (var corner = 0u; corner < 4u; corner++) {
        sum += energy_at(id.xy * 2u + vec2<u32>(corner & 1u, corner >> 1u), id.z);
    }
    textureStore(smaller, id.xy, id.z, vec4<f32>(pow(sum * 0.25, vec3<f32>(1.0 / DISPLAY_GAMMA)), 1.0));
}

@compute @workgroup_size(1)
fn surroundings_main() {
    // What each harmonic adds to the light on a surface: the square of its factor, times what is left of it when the
    // light of half the sky is summed up by how steeply it falls in.
    var factors = array<f32, 9>(0.0795775, 0.1591549, 0.1591549, 0.1591549, 0.2984155, 0.2984155, 0.0248680, 0.2984155, 0.0746039);
    var sums: array<vec3<f32>, 9>;
    for (var face = 0u; face < 6u; face++) {
        for (var y = 0u; y < SIZE; y++) {
            for (var x = 0u; x < SIZE; x++) {
                let place = (vec2<f32>(f32(x), f32(y)) + 0.5) / f32(SIZE) * 2.0 - 1.0;
                let reach = 1.0 + dot(place, place);
                let seen = 4.0 / (f32(SIZE * SIZE) * reach * sqrt(reach));
                let energy = energy_at(vec2<u32>(x, y), face) * seen;
                let way = normalize(direction_of(face, place));
                sums[0] += energy;
                sums[1] += energy * way.y;
                sums[2] += energy * way.z;
                sums[3] += energy * way.x;
                sums[4] += energy * way.x * way.y;
                sums[5] += energy * way.y * way.z;
                sums[6] += energy * (3.0 * way.z * way.z - 1.0);
                sums[7] += energy * way.x * way.z;
                sums[8] += energy * (way.x * way.x - way.y * way.y);
            }
        }
    }
    let average = dot(sums[0] * factors[0], vec3<f32>(0.2126, 0.7152, 0.0722));
    let known = average > DARKEST;
    for (var index = 0u; index < 9u; index++) {
        let even = select(vec3<f32>(0.0), vec3<f32>(1.0), index == 0u);
        light[index] = vec4<f32>(select(even, sums[index] * factors[index] / max(average, DARKEST), known), select(0.0, 1.0, known));
    }
}
