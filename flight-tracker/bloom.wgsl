// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

// cSpell: ignore smoothstep texel

// The passes of `bloom.rs`. The frame and each level of the bloom cover the top left of their
// textures, by the same part of each.

struct Globals {
    view_projection: mat4x4<f32>,
    eye: vec4<f32>,
    sun: vec4<f32>,
    options: vec4<f32>,
    viewport: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;
@group(0) @binding(3) var scene: texture_2d<f32>;

struct PassOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // The last place in the source that holds a part of the frame.
    @location(1) limit: vec2<f32>,
}

@vertex
fn vs_pass(@builtin(vertex_index) index: u32) -> PassOutput {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    let used = globals.viewport.xy / vec2<f32>(textureDimensions(scene));
    var out: PassOutput;
    out.position = vec4<f32>(corner * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = corner * used;
    out.limit = used - 0.5 / vec2<f32>(textureDimensions(source));
    return out;
}

fn tap(in: PassOutput, x: f32, y: f32) -> vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    let at = clamp(in.uv + vec2<f32>(x, y) * texel, vec2<f32>(0.0), in.limit);
    return textureSampleLevel(source, smooth_sampler, at, 0.0);
}

// The light of four pixels of the frame beyond what the screen can show.
fn bright(in: PassOutput, x: f32, y: f32) -> vec4<f32> {
    let color = tap(in, x, y);
    let light = min(color.rgb * color.a, vec3<f32>(60.0));
    let brightness = max(light.r, max(light.g, light.b));
    let knee = clamp(brightness - 0.75, 0.0, 0.7);
    let kept = max(knee * knee / 1.4, brightness - 1.1);
    let over = light * max(kept, 0.0) / max(brightness, 1e-4);
    // Weighted against single bright pixels, which would flicker as the globe moves.
    let weight = 1.0 / (1.0 + max(over.r, max(over.g, over.b)));
    return vec4<f32>(over * weight, weight);
}

@fragment
fn fs_bright(in: PassOutput) -> @location(0) vec4<f32> {
    let sum = bright(in, -1.0, -1.0) + bright(in, 1.0, -1.0) + bright(in, -1.0, 1.0)
        + bright(in, 1.0, 1.0);
    return vec4<f32>(sum.rgb / sum.a, 1.0);
}

@fragment
fn fs_down(in: PassOutput) -> @location(0) vec4<f32> {
    let near = tap(in, -1.0, -1.0) + tap(in, 1.0, -1.0) + tap(in, -1.0, 1.0) + tap(in, 1.0, 1.0);
    let corners = tap(in, -2.0, -2.0) + tap(in, 2.0, -2.0) + tap(in, -2.0, 2.0) + tap(in, 2.0, 2.0);
    let sides = tap(in, -2.0, 0.0) + tap(in, 2.0, 0.0) + tap(in, 0.0, -2.0) + tap(in, 0.0, 2.0);
    return near * 0.125 + corners * 0.03125 + sides * 0.0625 + tap(in, 0.0, 0.0) * 0.125;
}

@fragment
fn fs_up(in: PassOutput) -> @location(0) vec4<f32> {
    let corners = tap(in, -1.0, -1.0) + tap(in, 1.0, -1.0) + tap(in, -1.0, 1.0) + tap(in, 1.0, 1.0);
    let sides = tap(in, -1.0, 0.0) + tap(in, 1.0, 0.0) + tap(in, 0.0, -1.0) + tap(in, 0.0, 1.0);
    // Each wider glow is fainter than the one inside it.
    return (corners * 0.0625 + sides * 0.125 + tap(in, 0.0, 0.0) * 0.25) * 0.82;
}

// Leaves what isn't bright as it is, so that the qualities look alike there.
fn tone_map(color: vec3<f32>) -> vec3<f32> {
    let knee = 0.6;
    let rolled = knee + (1.0 - knee) * (1.0 - exp(-(color - knee) / (1.0 - knee)));
    return select(rolled, color, color <= vec3<f32>(knee));
}

// The frame with its bloom, with straight alpha.
@fragment
fn fs_combine(in: PassOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let frame = textureLoad(scene, pixel, 0);
    let bloom = tap(in, 0.0, 0.0).rgb * 0.24;
    let light = tone_map(frame.rgb * frame.a + bloom);
    let alpha = max(frame.a, clamp(max(bloom.r, max(bloom.g, bloom.b)), 0.0, 1.0));
    let color = clamp(light / max(alpha, 1e-4), vec3<f32>(0.0), vec3<f32>(1.0));
    // Half a step of the target's sRGB of noise, against bands in the dark of the sky.
    let noise = fract(52.982918 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    let step = (2.2 * pow(color, vec3<f32>(0.55)) + 0.077) / 255.0;
    return vec4<f32>(max(color + noise * step, vec3<f32>(0.0)), alpha);
}
