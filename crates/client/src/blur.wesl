// C3 separable Gaussian over the light buffer (post.rs), one direction per pass.

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct BlurParams {
    dir: vec4<f32>,  // xy step, z sigma (texels), w tap radius
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var src: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> params: BlurParams;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    let p = vec2<i32>(floor(in.position.xy));
    let step = vec2<i32>(params.dir.xy);
    let r = i32(params.dir.w);
    let k = -0.5 / (params.dir.z * params.dir.z);
    var sum = vec3(0.0);
    var wsum = 0.0;
    for (var i = -r; i <= r; i++) {
        let q = clamp(p + step * i, vec2(0), size - vec2(1));
        let w = exp(f32(i * i) * k);
        sum += textureLoad(src, q, 0).rgb * w;
        wsum += w;
    }
    return vec4(sum / wsum, 1.0);
}
