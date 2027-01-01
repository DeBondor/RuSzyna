// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4 (https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK), the frame interpolation of FSR 3.1:
// sdk/include/FidelityFX/gpu/frameinterpolation/ffx_frameinterpolation_common.h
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
// What the steps to the picture between two frames share. It is written for one kind of input: a reversed depth without a far end,
// movement at the size the scene is drawn at, and pictures ready for the screen. "Drawn" is the size of the scene, "shown" of the pictures.

struct Between {
    drawn: vec2f,
    shown: vec2f,
    near: f32,
    // how much farther a corner of the picture is than its middle, at the same depth
    corner: f32,
    // pictures made since the last cut, 0 for the first
    age: f32,
    unused: f32,
}

@group(0) @binding(0) var<uniform> between: Between;

const SMALL = 1e-3;
// An entry of the field of movements: a mark for the vectors which come from a pixel itself, ten bits for how near it is, five for how well
// both pictures agree, and half of the movement in the rest. The greatest entry wins a pixel. Both coordinates have one.
const OWN = 0x80000000u;
const NEARNESS = 1023u;
const LIKENESS = 31u;

struct Entry {
    motion: vec2f,
    nearness: f32,
    likeness: f32,
    valid: bool,
}

fn packed(own: u32, nearness: u32, likeness: u32, motion: vec2f) -> vec2u {
    let rank = own | (nearness << 21u) | (likeness << 16u);
    return vec2u(rank | (pack2x16float(vec2f(motion.x, 0.0)) & 0xffffu), rank | (pack2x16float(vec2f(motion.y, 0.0)) & 0xffffu));
}

fn unpacked(entry: vec2u) -> Entry {
    var nearness = f32((entry.x >> 21u) & NEARNESS) / f32(NEARNESS);
    let valid = nearness > 0.0;
    // the vectors written along the way of a pixel have their order the other way round
    if (valid && (entry.x & OWN) == 0u) {
        nearness = 1.0 - nearness;
    }
    let motion = vec2f(unpack2x16float(entry.x & 0xffffu).x, unpack2x16float(entry.y & 0xffffu).x);
    return Entry(motion, nearness, f32((entry.x >> 16u) & LIKENESS) / f32(LIKENESS), valid);
}

fn view_depth(depth: f32) -> f32 {
    return between.near / (depth + 1.19209290e-07);
}

fn light_of(c: vec3f) -> f32 {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3f(2.4));
    return dot(select(high, low, c <= vec3f(0.04045)), vec3f(0.2126, 0.7152, 0.0722));
}

fn less_by_more(a: f32, b: f32) -> f32 {
    let most = max(a, b);
    return select(0.0, min(a, b) / most, most != 0.0);
}

fn inside(uv: vec2f) -> bool {
    return all(uv > vec2f(0.0)) && all(uv < vec2f(1.0));
}

fn on_screen(pixel: vec2i, size: vec2i) -> bool {
    return all(pixel >= vec2i(0)) && all(pixel < size);
}

fn place_of(pixel: vec2i) -> u32 {
    return u32(pixel.y) * u32(between.drawn.x) + u32(pixel.x);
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
