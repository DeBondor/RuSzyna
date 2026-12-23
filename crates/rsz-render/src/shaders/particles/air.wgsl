// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/particle_light.glsl, shaders/vk14/particle_soft.glsl
// What all things in the air have in common: the lamps around, their size on the picture, the air before them.

// Henyey-Greenstein, 1 for every angle when g is 0
fn phase(cosine: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * cosine, 1e-4), 1.5);
}

fn pixel_of(clip: vec4f) -> vec2f {
    return clamp((clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5) * frame.size.xy, vec2f(0.0), frame.size.xy - 1.0);
}

// metres of a pixel at a distance along the view
fn pixel_size(distance: f32) -> f32 {
    let up = vec3f(frame.steady_clip[0].y, frame.steady_clip[1].y, frame.steady_clip[2].y);
    return 2.0 / (frame.size.y * length(up)) * distance;
}

// light of a lamp at a place in the air, without its shadow
fn lamp_in_air(lamp: Lamp, place: vec3f) -> vec3f {
    let way = lamp.place_range.xyz - place;
    let distance2 = dot(way, way);
    let far = sqrt(max(distance2, 1e-6));
    let edge = clamp(1.0 - pow(far / lamp.place_range.w, 4.0), 0.0, 1.0);
    var strength = edge * edge;
    let along = dot(-way / far, lamp.direction_kind.xyz);
    if (lamp.direction_kind.w > 0.5) {
        strength *= smoothstep(lamp.cone.x, lamp.cone.y, along);
    }
    if (lamp.direction_kind.w > 1.5) {
        strength *= (0.35 + 0.65 * smoothstep(lamp.cone.x, 1.0, along)) / (1.0 + 0.02 * far + 0.0007 * distance2);
    } else {
        strength /= max(distance2, 0.2);
    }
    return lamp.colour_radius.rgb * strength;
}

// what the air between the camera and a place lets through and adds, by the formula: the same as `through_air` without the
// pictures of the effects, which can't be read where the corners are worked out
struct Between {
    through: vec3f,
    light: vec3f,
}

fn air_between(place: vec3f) -> Between {
    let far = length(place);
    if (far < 1.0) {
        return Between(vec3f(1.0), vec3f(0.0));
    }
    let direction = place / far;
    let rise = direction.y * far / 8000.0;
    var path = far;
    if (abs(rise) > 1e-3) {
        path = far * (1.0 - exp(-rise)) / rise;
    }
    let clear = exp(-vec3f(5.802e-6, 13.558e-6, 33.1e-6) * path * frame.fog_more.w);
    let fog = plain_fog(direction, far, frame.fog.x);
    return Between(clear * fog.a, horizon_colour(direction) * frame.shade.y * (1.0 - clear) * fog.a + fog.rgb);
}

// in a cab or a hall, where nothing comes in
fn sheltered(place: vec3f) -> bool {
    for (var index = 0u; index < frame.flags.z; index++) {
        let inside = abs((frame.shelters[index] * vec4f(place, 1.0)).xyz);
        if (all(inside < vec3f(1.0))) {
            return true;
        }
    }
    return false;
}

const NOWHERE = vec4f(2.0, 2.0, 2.0, 1.0);

struct Mixed {
    @location(0) colour: vec4f,
    @location(2) reactive: f32,
}
