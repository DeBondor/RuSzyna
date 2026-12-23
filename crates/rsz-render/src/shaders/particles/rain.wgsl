// SPDX-License-Identifier: MPL-2.0
// Rain and snow in the air. Drops live in a box around the camera which goes round at its sides, so they stand still in the world
// when the camera moves. (The C++ simulates them on the processor in rendering/common/precipitation.cpp.)

struct DropShown {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) colour: vec4f,
    @location(2) @interpolate(flat) snow: f32,
}

fn hash1(n: u32) -> vec4f {
    // pcg
    var state = n * 747796405u + 2891336453u;
    var out: vec4f;
    for (var index = 0; index < 4; index++) {
        state = state * 747796405u + 2891336453u;
        let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
        out[index] = f32((word >> 22u) ^ word) / 4294967296.0;
    }
    return out;
}

fn sheltered(place: vec3f) -> bool {
    for (var index = 0u; index < frame.flags.z; index++) {
        let inside = abs((frame.shelters[index] * vec4f(place, 1.0)).xyz);
        if (all(inside < vec3f(1.0))) {
            return true;
        }
    }
    return false;
}

@vertex
fn vs_drop(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> DropShown {
    var out: DropShown;
    out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    let random = hash1(index);
    let more = hash1(index + 1000003u);
    let rain = frame.weather.x;
    let snow = frame.weather.y;
    // rain and snow together are sleet: some of the drops are flakes
    let flake = more.x * (rain + snow) < snow;
    let reach = frame.wind.w;
    // a third of the drops is close, where they are seen best
    var box = vec3f(reach, reach * 0.6, reach) * 2.0;
    if (index % 3u == 0u) {
        box *= 0.3;
    }
    var fall = vec3f(frame.wind.x, -8.5 - 1.5 * more.y, frame.wind.y);
    if (flake) {
        fall = vec3f(frame.wind.x, -1.1 - 0.6 * more.y, frame.wind.y);
    }
    let time = frame.time.x;
    // the anchor and the seconds go round, so the box must fit into them a whole number of times: the sides are made to
    box = 1024.0 / ceil(1024.0 / box);
    var moved = random.xyz * box + fract(fall * time / box) * box;
    if (flake) {
        moved += vec3f(sin(time * (0.7 + more.z) + more.w * 6.3), 0.0, cos(time * (0.6 + more.w) + more.z * 6.3)) * 0.35;
    }
    var place = fract((moved - frame.anchor.xyz) / box) * box - box * 0.5;
    if (sheltered(place)) {
        return out;
    }
    let far = length(place);
    let corner = vec2f(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    // the way of the drop as the eye sees it while the camera moves
    let speed = fall + frame.camera_move.xyz * -1.0 / max(frame.time.y, 1e-3);
    let centre = frame.clip * vec4f(place, 1.0);
    if (centre.w < 0.25) {
        return out;
    }
    let pixel = 2.0 / (frame.size.y * length(vec3f(frame.steady_clip[0].y, frame.steady_clip[1].y, frame.steady_clip[2].y))) * centre.w;
    var alpha = 1.0 - smoothstep(0.6, 1.0, far / max(box.x * 0.5, 1.0));
    let view = -place / max(far, 1e-3);
    var corner_place = place;
    if (flake) {
        let size = 0.006 + 0.007 * more.z;
        let wide = max(size, pixel * 0.75);
        alpha *= clamp(size / wide, 0.15, 1.0);
        let right = normalize(vec3f(frame.view[0].x, frame.view[1].x, frame.view[2].x));
        let up = normalize(vec3f(frame.view[0].y, frame.view[1].y, frame.view[2].y));
        // a flake close to a fast train is a line too
        let streak = speed * 0.004;
        corner_place += right * corner.x * wide + up * corner.y * wide + streak * corner.y;
    } else {
        let length_of = speed * 0.022;
        let thickness = 0.0011;
        let wide = max(thickness, pixel * 0.55);
        alpha *= clamp(thickness / wide, 0.10, 1.0) * 0.75;
        let across = cross(normalize(length_of + vec3f(1e-5, 0.0, 0.0)), view);
        corner_place += length_of * corner.y * 0.5 + across * (inverseSqrt(max(dot(across, across), 1e-4)) * corner.x * wide);
    }
    out.clip = frame.clip * vec4f(corner_place, 1.0);
    out.at = corner;
    // water shows the sky behind it upside down; it is lit by the lamps around too
    let entry = clusters[cluster_of(centre_pixel(centre), centre.w)];
    var light = frame.ambient[0].rgb * frame.shade.y * select(0.55, 0.9, flake)
        + frame.key_colour.rgb * (frame.key_direction.w * frame.shade.x * select(0.05, 0.4, flake));
    let count = min(entry & 255u, 8u);
    for (var number = 0u; number < count; number++) {
        let lamp = lamps[clusters[(entry >> 8u) + number]];
        let way = lamp.place_range.xyz - place;
        let distance2 = dot(way, way);
        let far_lamp = sqrt(max(distance2, 1e-6));
        let edge = clamp(1.0 - pow(far_lamp / lamp.place_range.w, 4.0), 0.0, 1.0);
        var strength = edge * edge;
        if (lamp.direction_kind.w > 0.5) {
            strength *= smoothstep(lamp.cone.x, lamp.cone.y, dot(-way / far_lamp, lamp.direction_kind.xyz));
        }
        let falloff = select(1.0 / max(distance2, 0.2), 1.0 / (1.0 + 0.02 * far_lamp + 0.0007 * distance2),
                             lamp.direction_kind.w > 1.5);
        light += lamp.colour_radius.rgb * (strength * falloff * 0.5);
    }
    out.colour = vec4f(through_air(light, place), alpha);
    out.snow = select(0.0, 1.0, flake);
    return out;
}

fn centre_pixel(clip: vec4f) -> vec2f {
    return clamp((clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5) * frame.size.xy, vec2f(0.0), frame.size.xy - 1.0);
}

struct DropDrawn {
    @location(0) colour: vec4f,
    @location(2) reactive: f32,
}

@fragment
fn fs_drop(in: DropShown) -> DropDrawn {
    var shape = (1.0 - abs(in.at.x)) * smoothstep(1.0, 0.4, abs(in.at.y));
    if (in.snow > 0.5) {
        shape = smoothstep(1.0, 0.3, length(in.at));
    }
    let alpha = in.colour.a * shape;
    return DropDrawn(vec4f(in.colour.rgb, alpha), alpha);
}
