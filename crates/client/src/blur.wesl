// C3 separable Gaussian over the light buffer (post.rs), one direction per pass.
// Uses precomputed symmetric bilinear tap pairs (7 fetches for r=6, zero exp()).

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct BlurParams {
    dir: vec4<f32>,              // xy step (texels), z center weight, w pair count
    taps: array<vec4<f32>, 6>,   // x offset (texels), y combined weight
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var src: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> params: BlurParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var src_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let inv_size = vec2(1.0) / vec2<f32>(textureDimensions(src));
    let uv = in.position.xy * inv_size;
    let step_uv = params.dir.xy * inv_size;
    let count = i32(params.dir.w);
    var sum = textureSampleLevel(src, src_sampler, uv, 0.0).rgb * params.dir.z;
    for (var i = 0; i < count; i++) {
        let tap = params.taps[i];
        let d = step_uv * tap.x;
        sum += (textureSampleLevel(src, src_sampler, uv + d, 0.0).rgb
            + textureSampleLevel(src, src_sampler, uv - d, 0.0).rgb) * tap.y;
    }
    return vec4(sum, 1.0);
}
