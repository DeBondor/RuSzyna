// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_fsr3upscaler_luma_instability.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in fsr.wgsl.
// Pixels whose light goes up and down with the offsets of the frames: their history is right though this frame differs from it.

@group(0) @binding(1) var known: texture_2d<f32>;
@group(0) @binding(2) var trust: texture_2d<f32>;
// the brightness of the last four frames
@group(0) @binding(3) var lumas_before: texture_2d<f32>;
@group(0) @binding(4) var exposure_map: texture_2d<f32>;
@group(0) @binding(5) var smooth_sampler: sampler;
@group(0) @binding(6) var lumas: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var flickers: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn flicker(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    if (!on_screen(pixel, upscale.drawn)) {
        return;
    }
    let exposure = textureLoad(exposure_map, vec2i(0), 0).r;
    let uv = (vec2f(pixel) + 0.5) / upscale.drawn;
    let moved = uv + upscale.jitter / upscale.drawn;
    let motion = textureLoad(known, pixel, 0).rg;
    // the brightness is kept at places without an offset, and still the original adds the last one. Leaving it out, as the crate
    // sp-fidelity does (SDK-P42 of its CONFORMANCE.md), made no picture better here and text a little worse
    let before = uv + upscale.last_jitter / upscale.last_drawn + motion;
    var history = vec4f(0.0);
    var strength = 0.0;
    let here = textureSampleLevel(trust, smooth_sampler, moved, 0.0);
    if (inside(before) && here.a > 0.9 && upscale.age > 0.5) {
        let now = textureSampleLevel(known, smooth_sampler, moved, 0.0).a * exposure;
        let last = textureSampleLevel(lumas_before, smooth_sampler, before, 0.0) * exposure;
        let likeness = less_by_more(now, last.x, 1.0);
        if (likeness < 1.0) {
            // an older frame was nearer to this one than the last frame was, on the same side
            for (var age = 1; age < 4; age++) {
                if (sign(now - last.x) == sign(now - last[age]) && less_by_more(now, last[age], 0.0) > likeness) {
                    strength = 1.0;
                }
            }
        }
        history = vec4f(now, last.xyz) / exposure;
        if (history.w == 0.0) {
            strength = 0.0;
        }
        strength *= (1.0 - saturate(speed_4k(motion) / 20.0)) * (1.0 - here.g) * (1.0 - here.r) * (1.0 - here.b);
    }
    textureStore(lumas, pixel, history);
    textureStore(flickers, pixel, vec4f(strength, 0.0, 0.0, 1.0));
}
