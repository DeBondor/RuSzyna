// SPDX-License-Identifier: MPL-2.0
// The beams of headlights seen in the fog and the rain: light scattered once towards the camera, added up along the ray of each
// pixel inside of the cone.

@group(3) @binding(0) var depth_map: texture_depth_2d;

struct BeamWhole {
    @builtin(position) clip: vec4f,
}

@vertex
fn vs_beam(@builtin(vertex_index) index: u32) -> BeamWhole {
    return BeamWhole(vec4f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0));
}

const STEPS = 12;

@fragment
fn fs_beam(in: BeamWhole) -> @location(0) vec4f {
    let depth = textureLoad(depth_map, vec2i(in.clip.xy), 0);
    let at = (in.clip.xy * frame.size.zw * 2.0 - 1.0) * vec2f(1.0, -1.0);
    let spot = frame.unclip * vec4f(at, 1.0, 1.0);
    let ray = normalize(spot.xyz / spot.w);
    let forward = vec3f(frame.steady_clip[0].w, frame.steady_clip[1].w, frame.steady_clip[2].w);
    var end = 300.0;
    if (depth > 0.0) {
        end = min(end, frame.misc.x / depth / max(dot(forward, ray), 1e-3));
    }
    // light the air sends aside in a metre; drops in the air add to the fog
    let haze = frame.fog.x * 0.3 + frame.fog.z * 0.6 + frame.weather.x * 0.0022 + frame.weather.y * 0.003;
    var light = vec3f(0.0);
    let count = u32(frame.clouds.w);
    let shift = fract(sieve(in.clip.xy) + frame.time.z * 0.61803);
    for (var index = 0u; index < count; index++) {
        let lamp = lamps[index];
        let axis = lamp.direction_kind.xyz;
        let c2 = lamp.cone.x * lamp.cone.x;
        let o = -lamp.place_range.xyz;
        // where the ray goes into the cone and out of it
        let dv = dot(ray, axis);
        let ov = dot(o, axis);
        let a = dv * dv - c2;
        let b = dv * ov - dot(ray, o) * c2;
        let c = ov * ov - dot(o, o) * c2;
        var from_ = 0.0;
        var to = min(end, 250.0);
        let within = c > 0.0 && ov > 0.0;
        let disc = b * b - a * c;
        if (disc <= 0.0) {
            if (!within) {
                continue;
            }
        } else {
            let root = sqrt(disc);
            var t0 = (-b - root) / a;
            var t1 = (-b + root) / a;
            if (t0 > t1) {
                let t = t0;
                t0 = t1;
                t1 = t;
            }
            let front0 = ov + t0 * dv > 0.0;
            let front1 = ov + t1 * dv > 0.0;
            if (a < 0.0) {
                // through both sides
                if (!front0 || !front1) {
                    continue;
                }
                from_ = max(from_, t0);
                to = min(to, t1);
            } else if (within) {
                // out of it once, if ever
                if (t0 > 0.0 && front0) { to = min(to, t0); }
                else if (t1 > 0.0 && front1) { to = min(to, t1); }
            } else {
                if (front1 && t1 > 0.0) { from_ = max(from_, t1); }
                else if (front0 && t0 > 0.0) { from_ = max(from_, t0); }
                else { continue; }
            }
        }
        if (to <= from_) {
            continue;
        }
        let step = (to - from_) / f32(STEPS);
        var sum = 0.0;
        for (var number = 0; number < STEPS; number++) {
            let place = ray * (from_ + (f32(number) + shift) * step);
            let way = place - lamp.place_range.xyz;
            let far = max(length(way), 0.05);
            let along = dot(way / far, axis);
            let inside = smoothstep(lamp.cone.x, mix(lamp.cone.x, 1.0, 0.8), along);
            // the beam is as wide as the lamp at its start, then it spreads
            let spread = 1.0 / (0.25 + 0.05 * far + 0.004 * far * far);
            let air = exp(-far * (frame.fog.x + frame.fog.z) - length(place) * (frame.fog.x + frame.fog.z));
            var passes = 1.0;
            if (lamp.cone.z >= 0.0) {
                passes = lamp_passes_at(i32(lamp.cone.z), place);
            }
            sum += inside * inside * spread * air * passes * step;
        }
        // drops send most of the light on in its way, so a beam towards the camera is the brightest
        let phase = 0.35 + 1.6 * pow(max(dot(axis, -ray), 0.0), 8.0);
        light += lamp.colour_radius.rgb * (lamp.cone.w * sum * haze * phase);
    }
    return vec4f(light, 0.0);
}

fn lamp_passes_at(map: i32, place: vec3f) -> f32 {
    let clip = frame.lamp_maps[map] * vec4f(place, 1.0);
    if (clip.w <= 0.05) {
        return 1.0;
    }
    let spot = clip.xyz / clip.w;
    if (any(spot.xy < vec2f(0.0)) || any(spot.xy > vec2f(1.0)) || spot.z > 1.0) {
        return 1.0;
    }
    return textureSampleCompareLevel(shadow_maps, shadow_sampler, spot.xy, map + i32(frame.flags.w), spot.z);
}
