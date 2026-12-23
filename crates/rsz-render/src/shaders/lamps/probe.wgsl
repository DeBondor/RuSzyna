// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/cabprobe.glsl, shaders/vk14/cabprobe.frag,
// shaders/vk14/cabprobe.vert
// What a cab shows towards its middle: the light of its lamps and of the sun it gives back, and that of the sky, each on its own, for the first
// goes from wall to wall once more. The sun is asked for in the maps of its shadows, where the original looks for the windows in the last
// picture.

struct ProbeShown {
    @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) colour: vec3f,
    @location(4) @interpolate(flat) emission: f32,
}

struct ProbeDrawn {
    // the light of the lamps and the sun, 1 where there is something
    @location(0) lit: vec4f,
    // that of the sky
    @location(1) dim: vec4f,
}

@vertex
fn vs_probe(corner: Corner, @builtin(instance_index) index: u32) -> ProbeShown {
    let instance = instances[order[index]];
    let at = corner_of(corner, instance);
    let place = move_point(instance.now, at.position);
    return ProbeShown(pass_view.clip * vec4f(place, 1.0), place, turn_normal(instance.now, at.normal), corner.uv,
                      instance.colour.rgb, instance.emission);
}

fn probe_lamp(lamp: Lamp, place: vec3f, normal: vec3f) -> f32 {
    let way = lamp.place_range.xyz - place;
    let distance2 = dot(way, way);
    let far = sqrt(max(distance2, 1e-8));
    let light = way / far;
    let edge = clamp(1.0 - pow(far / lamp.place_range.w, 4.0), 0.0, 1.0);
    var strength = edge * edge * max(dot(normal, light), 0.0);
    if (lamp.direction_kind.w > 0.5) {
        strength *= smoothstep(lamp.cone.x, lamp.cone.y, dot(-light, lamp.direction_kind.xyz));
    }
    let radius = lamp.colour_radius.w;
    if (radius < 0.0) {
        return strength / max(distance2 + radius * radius, 1e-6);
    }
    return strength / max(distance2, max(radius * radius, 0.01));
}

@fragment
fn fs_probe(in: ProbeShown) -> ProbeDrawn {
    let texel = textureSample(diffuse_map, diffuse_sampler, in.uv);
    let at = cab_place(in.place);
    // coaches and what else is inside of something, but not of this cab
    if (texel.a < material.opaque_from || any(abs(at) > lamps_data.cab_half.xyz + 0.5)) {
        discard;
    }
    var albedo = in.colour;
    if ((material.features & COLOURED) == 0u) {
        albedo *= texel.rgb;
    }
    // walls are seen from both sides
    var normal = normalize(in.normal + vec3f(0.0, 1e-9, 0.0));
    if (dot(normal, in.place - probe_middle()) > 0.0) {
        normal = -normal;
    }
    var light = vec3f(in.emission);
    let count = min(u32(lamps_data.cab_more.z), 16u);
    for (var index = 0u; index < count; index++) {
        let number = lamps_data.cab_lamps[index >> 2u][index & 3u];
        let lamp = lamps[number];
        let strength = probe_lamp(lamp, in.place, normal);
        if (strength > 1e-5) {
            light += lamp.colour_radius.rgb * (strength * lamp_shade(number, in.place, normal));
        }
    }
    let open = frame.shade.yx * darkness(in.place, vec3f(0.0));
    let facing = pow(max(dot(normal, frame.key_direction.xyz), 0.0), 1.25);
    if (frame.key_direction.w > 0.0 && facing > 0.0) {
        light += frame.key_colour.rgb * (SUN_SCALE * open.y * frame.key_direction.w * facing * cloud_shadow(in.place)
            * sun_passes(in.place, normal));
    }
    return ProbeDrawn(vec4f(min(albedo * light, vec3f(60000.0)), 1.0),
                      vec4f(albedo * frame.ambient[0].rgb * (AMBIENT_SCALE * open.x), 1.0));
}

fn probe_middle() -> vec3f {
    // the origin of the frame of the cab, from the camera
    let away = vec3f(lamps_data.cab_rows[0].w, lamps_data.cab_rows[1].w, lamps_data.cab_rows[2].w);
    return -(lamps_data.cab_rows[0].xyz * away.x + lamps_data.cab_rows[1].xyz * away.y + lamps_data.cab_rows[2].xyz * away.z);
}
