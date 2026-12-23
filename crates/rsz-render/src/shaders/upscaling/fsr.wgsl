// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4 (https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK), the upscaler of FSR 3.1:
// sdk/include/FidelityFX/gpu/fsr3upscaler/ffx_fsr3upscaler_common.h, ffx_fsr3upscaler_sample.h
//
// Copyright (C) 2024 Advanced Micro Devices, Inc.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files(the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and /or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions :
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.
//
// What the steps of FSR share. It is written for one kind of input: light without an upper end, a reversed depth without a far end,
// movement at the size of the picture drawn, and an exposure from outside. "Drawn" is the size of the scene, "shown" of the output.

struct Upscale {
    drawn: vec2f,
    shown: vec2f,
    // how far the picture was moved, now and in the last frame, in pixels of the picture drawn
    jitter: vec2f,
    last_jitter: vec2f,
    last_drawn: vec2f,
    near: f32,
    // frames since the history began, 0 in the first
    age: f32,
    // offsets until they come again
    phases: f32,
}

@group(0) @binding(0) var<uniform> upscale: Upscale;

const SMALL = 6.10e-05;
const LARGE = 65504.0;
const TINY = 1.175494351e-38;
// a texel with less than this share in a bilinear lookup is left out
const LEAST_SHARE = SMALL * 10.0;

fn view_depth(depth: f32) -> f32 {
    return upscale.near / (depth + 1.19209290e-07);
}

fn speed_4k(motion: vec2f) -> f32 {
    return length(motion * vec2f(3840.0, 2160.0));
}

// a movement too small to tell where a pixel went
fn sure_motion(motion: vec2f, far: f32) -> vec2f {
    let least = mix(0.25, 0.75, saturate(min(far, LARGE) / 100.0));
    return select(vec2f(0.0), motion, speed_4k(motion) > least);
}

fn luma_of(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

fn less_by_more(a: f32, b: f32, for_zero: f32) -> f32 {
    let most = max(a, b);
    if (most == 0.0) {
        return for_zero;
    }
    return min(a, b) / most;
}

fn inside(uv: vec2f) -> bool {
    return all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0));
}

fn on_screen(pixel: vec2i, size: vec2f) -> bool {
    return all(pixel >= vec2i(0)) && all(pixel < vec2i(size));
}

fn within(pixel: vec2i, size: vec2f) -> vec2i {
    return clamp(pixel, vec2i(0), vec2i(size) - 1);
}

// the four texels around a place and their shares
struct Four {
    first: vec2i,
    shares: vec4f,
}

fn four_around(uv: vec2f, size: vec2f) -> Four {
    let spot = uv * size - 0.5;
    let first = floor(spot);
    let f = spot - first;
    return Four(vec2i(first), vec4f((1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y));
}

fn step_of(index: i32) -> vec2i {
    return vec2i(index & 1, index >> 1u);
}

fn finite(c: vec3f) -> vec3f {
    // a number which isn't one fails the comparison
    return select(vec3f(0.0), min(c, vec3f(LARGE)), c >= vec3f(0.0));
}
