// Finds how bright the world is on average, as an eye gets used to it. The tone curve turns around that brightness.

struct Adaptation {
    // The binary logarithm of the energy of a grey as bright as the world.
    brightness: f32,
};

struct Change {
    // How far to go from the last brightness to the one of this image.
    share: f32,
};

const DISPLAY_GAMMA: f32 = 2.2;
const ROWS: u32 = 16u;
// Every invocation looks at SAMPLES x SAMPLES places, spread over its part of the image.
const SAMPLES: u32 = 4u;
// Blacker than this makes no difference to an eye.
const DARKEST: f32 = 0.0005;
const BRIGHTEST: f32 = 1.0;

@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(0) var world_samples: texture_multisampled_2d<f32>;
@group(0) @binding(1) var<storage, read_write> adaptation: Adaptation;
@group(0) @binding(2) var<uniform> change: Change;

var<workgroup> parts: array<f32, 256>;

fn place(id: vec3<u32>, sample: u32, size: vec2<u32>) -> vec2<u32> {
    let point = id.xy * SAMPLES + vec2<u32>(sample % SAMPLES, sample / SAMPLES);
    return (point * 2u + 1u) * size / (ROWS * SAMPLES * 2u);
}

fn brightness_of(colour: vec4<f32>) -> f32 {
    let energy = pow(max(colour.rgb, vec3<f32>(0.0)), vec3<f32>(DISPLAY_GAMMA));
    return log2(clamp(dot(energy, vec3<f32>(0.2126, 0.7152, 0.0722)), DARKEST, BRIGHTEST));
}

fn adapt() {
    var sum = 0.0;
    for (var part = 0u; part < ROWS * ROWS; part++) {
        sum += parts[part];
    }
    adaptation.brightness = mix(adaptation.brightness, sum / f32(ROWS * ROWS), change.share);
}

@compute @workgroup_size(16, 16)
fn world_main(@builtin(local_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) part: u32) {
    var sum = 0.0;
    for (var sample = 0u; sample < SAMPLES * SAMPLES; sample++) {
        sum += brightness_of(textureLoad(world, place(id, sample, textureDimensions(world)), 0));
    }
    parts[part] = sum / f32(SAMPLES * SAMPLES);
    workgroupBarrier();
    if (part == 0u) {
        adapt();
    }
}

@compute @workgroup_size(16, 16)
fn world_samples_main(@builtin(local_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) part: u32) {
    var sum = 0.0;
    for (var sample = 0u; sample < SAMPLES * SAMPLES; sample++) {
        sum += brightness_of(textureLoad(world_samples, place(id, sample, textureDimensions(world_samples)), 0));
    }
    parts[part] = sum / f32(SAMPLES * SAMPLES);
    workgroupBarrier();
    if (part == 0u) {
        adapt();
    }
}
