// egui mesh and clear pipelines targeting rust-glass's gamma-encoded scene texture.

struct Locals {
    screen_size: vec2f,
    _pad: vec2f,
};

@group(0) @binding(0) var<uniform> locals: Locals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) tex_coord: vec2f,
    @location(1) color: vec4f,
};

fn unpack_color(color: u32) -> vec4f {
    return vec4f(
        f32(color & 255u),
        f32((color >> 8u) & 255u),
        f32((color >> 16u) & 255u),
        f32((color >> 24u) & 255u),
    ) / 255.0;
}

@vertex
fn vs_main(
    @location(0) a_pos: vec2f,
    @location(1) a_tex_coord: vec2f,
    @location(2) a_color: u32,
) -> VertexOutput {
    var out: VertexOutput;
    out.tex_coord = a_tex_coord;
    out.color = unpack_color(a_color);
    let q = a_pos / locals.screen_size * 2.0 - 1.0;
    out.position = vec4f(q.x, -q.y, 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let tex_color = textureSample(tex, samp, in.tex_coord);
    return in.color * tex_color;
}

@vertex
fn vs_clear(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let c = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(c * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_clear() -> @location(0) vec4f {
    return vec4f(0.0);
}
