// Puts the finished map on the screen, faded and crept a few pixels.

struct Uniforms {
    // How far the sheet has crept, as a share of the picture.
    offset: vec2<f32>,
    fade: f32,
    zoom: f32,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var smoothly: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// One triangle that covers the whole screen.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> Corner {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var corner: Corner;
    corner.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    corner.uv = uv;
    return corner;
}

@fragment
fn fs(corner: Corner) -> @location(0) vec4<f32> {
    let uv = (corner.uv - 0.5) / u.zoom + 0.5 + u.offset;
    return vec4<f32>(textureSample(picture, smoothly, uv).rgb * u.fade, 1.0);
}
