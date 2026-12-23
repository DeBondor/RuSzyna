// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/mat_water.frag
// Water as a surface with waves, without a depth.

// how far the waves shift the texture
fn plain_waves(uv: vec2f) -> vec2f {
    let move_on = fract(frame.time.x * 0.02 * material.special.y);
    let first = textureSample(extra_map, other_sampler, uv + vec2f(move_on, 0.0)).rg * 0.1;
    return (textureSample(extra_map, other_sampler, uv + first + vec2f(0.0, move_on)).rg * 2.0 - 1.0)
        * 0.02 * material.special.x;
}

fn plain_water(given: Surface) -> Surface {
    var s = given;
    s.specularity = 0.25;
    s.varnish = false;
    s.roughness = 0.08;
    return s;
}

// clear from above, a mirror from the side
fn plain_water_alpha(s: Surface, alpha: f32) -> f32 {
    let facing = pow(max(dot(s.flat_normal, normalize(-s.place)), 0.0), 0.2);
    return clamp(1.0 - facing + alpha, 0.0, 1.0);
}
