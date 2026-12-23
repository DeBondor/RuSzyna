// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/tonemapping.glsl
// ---- the picture as it is shown, and back

const AGX_INSET = mat3x3f(
    0.842479062253094, 0.0423282422610123, 0.0423756549057051,
    0.0784335999999992, 0.878468636469772, 0.0784336,
    0.0792237451477643, 0.0791661274605434, 0.879142973793104);
const AGX_OUTSET = mat3x3f(
    1.19687900512017, -0.0528968517574562, -0.0529716355144438,
    -0.0980208811401368, 1.15190312990417, -0.0980434501171241,
    -0.0990297440797205, -0.0989611768448433, 1.15107367264116);
const AGX_LEAST = -8.47393;
const AGX_MOST = 2.026069;
const AGX_POWER = 1.6;
const AGX_SATURATION = 0.9;

fn agx_contrast(x: vec3f) -> vec3f {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}

// from light to what the screen shows, linear, 0 to 1
fn agx(light: vec3f) -> vec3f {
    var v = log2(max(AGX_INSET * light, vec3f(1e-6)));
    v = (clamp(v, vec3f(AGX_LEAST), vec3f(AGX_MOST)) - AGX_LEAST) / (AGX_MOST - AGX_LEAST);
    v = agx_contrast(v);
    let grey = vec3f(agx_luminance(v));
    v = grey + AGX_SATURATION * (pow(max(v, vec3f(0.0)), vec3f(AGX_POWER)) - grey);
    return max(AGX_OUTSET * v, vec3f(0.0));
}

// the light which is shown as the given colour
fn agx_inverse(shown: vec3f) -> vec3f {
    let v = AGX_INSET * shown;
    var contrast = vec3f(0.0);
    var grey = agx_luminance(v);
    for (var step = 0; step < 4; step++) {
        contrast = pow(max(vec3f(grey) + (v - grey) / AGX_SATURATION, vec3f(0.0)), vec3f(1.0 / AGX_POWER));
        grey = agx_luminance(contrast);
    }
    var low = vec3f(0.0);
    var high = vec3f(1.0);
    for (var step = 0; step < 14; step++) {
        let middle = (low + high) * 0.5;
        let below = agx_contrast(middle) < contrast;
        low = select(low, middle, below);
        high = select(middle, high, below);
    }
    let encoded = (low + high) * 0.5;
    return max(AGX_OUTSET * exp2(encoded * (AGX_MOST - AGX_LEAST) + AGX_LEAST), vec3f(0.0));
}

fn agx_luminance(colour: vec3f) -> f32 {
    return dot(colour, vec3f(0.2126, 0.7152, 0.0722));
}
