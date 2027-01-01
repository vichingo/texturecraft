// Objects beside the mesh in the 3D view, such as VR controllers: their own image, lit from the eye.

// The start of the globals of mesh.wgsl
struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    eye: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> placement: mat4x4<f32>;
@group(1) @binding(1) var image: texture_2d<f32>;
@group(1) @binding(2) var image_sampler: sampler;

// How light a side is that faces away from the eye
const EDGE_LIGHT: f32 = 0.3;

struct PropOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

@vertex
fn vs_prop(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) uv: vec2<f32>) -> PropOut {
    let placed = placement * vec4<f32>(position, 1.0);
    var out: PropOut;
    out.clip = globals.view_proj * placed;
    out.position = placed.xyz;
    out.normal = (placement * vec4<f32>(normal, 0.0)).xyz;
    out.uv = uv;
    return out;
}

@fragment
fn fs_prop(in: PropOut) -> @location(0) vec4<f32> {
    let facing = saturate(dot(normalize(in.normal), normalize(globals.eye.xyz - in.position)));
    let color = textureSample(image, image_sampler, in.uv).rgb;
    return vec4<f32>(color * mix(EDGE_LIGHT, 1.0, facing), 1.0);
}
