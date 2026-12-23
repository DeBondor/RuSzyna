// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_fsr1.h, robust contrast adaptive sharpening. Copyright (C) 2024 Advanced Micro Devices, Inc.;
// the licence is in fsr.wgsl.
// Neighbouring pixels are set off from each other as far as it goes without leaving the range of what is around, and noise less
// than edges. The original takes colours up to 1, so the light is squeezed into that range before and released after.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var exposure_map: texture_2d<f32>;
// how strongly: 1 most, 0.25 least
@group(0) @binding(2) var<uniform> strength: vec4f;

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

fn light(pixel: vec2i, exposure: f32) -> vec3f {
    let last = vec2i(textureDimensions(source)) - 1;
    let c = textureLoad(source, clamp(pixel, vec2i(0), last), 0).rgb * exposure;
    return c / (1.0 + max(c.r, max(c.g, c.b)));
}

fn luma2(c: vec3f) -> f32 {
    return c.g + 0.5 * (c.r + c.b);
}

@fragment
fn fs_sharpen(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(clip.xy);
    let exposure = max(textureLoad(exposure_map, vec2i(0), 0).r, 1e-6);
    //   b
    // d e f
    //   h
    let b = light(pixel + vec2i(0, -1), exposure);
    let d = light(pixel + vec2i(-1, 0), exposure);
    let e = light(pixel, exposure);
    let f = light(pixel + vec2i(1, 0), exposure);
    let h = light(pixel + vec2i(0, 1), exposure);
    let ring = vec4f(luma2(b), luma2(d), luma2(f), luma2(h));
    let own = luma2(e);
    let highest = max(max(max(ring.x, ring.y), max(ring.z, ring.w)), own);
    let lowest = min(min(min(ring.x, ring.y), min(ring.z, ring.w)), own);
    let noise = saturate(abs(dot(ring, vec4f(0.25)) - own) / max(highest - lowest, 1e-6));
    let least = min(min(b, d), min(f, h));
    let most = max(max(b, d), max(f, h));
    // the lobe at which one of the channels would leave the range
    let low = least / max(4.0 * most, vec3f(1e-6));
    let high = (1.0 - most) / min(4.0 * least - 4.0, vec3f(-1e-6));
    let lobes = max(-low, high);
    let lobe = max(-0.1875, min(max(lobes.r, max(lobes.g, lobes.b)), 0.0)) * strength.x * (1.0 - 0.5 * noise);
    let sharp = clamp((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), vec3f(0.0), vec3f(0.99998));
    let released = sharp / (1.0 - max(sharp.r, max(sharp.g, sharp.b)));
    return vec4f(released / exposure, 1.0);
}
