// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/fog_inject.comp; the light of a lamp along a ray is
// summed up after Kulla and Fajardo 2012
// Fog in depth, first step: for each cell of a grid laid over the view how dense the air is and how much light it sends to the camera.
// The haze, the patches of the fog on the ground, low clouds; the light of the sky, less what the shadows of the sun and of the clouds
// hold back, and the lamps. Each cell is looked at in another point every frame and blended with the last frame, found where the cell
// was then. rgb: light in a metre, a: extinction in a metre.

@group(3) @binding(8) var cloud_shade: texture_2d<f32>;
@group(3) @binding(9) var air_last: texture_3d<f32>;
@group(3) @binding(10) var air_out: texture_storage_3d<rgba16float, write>;
@group(3) @binding(11) var dark_maps: texture_2d_array<f32>;
@group(3) @binding(12) var snow_map: texture_2d<f32>;

// how strongly the air glows against the sun, by eye
const AGAINST_SUN = 0.5;

fn slice_depth(slice: f32) -> f32 {
    return (task.air.fog.y + AIR_BIAS) * exp(slice / task.air.fog.z) - AIR_BIAS;
}

// a number of the cell's own for each axis, moved on every frame
fn point_in(cell: vec3u) -> vec3f {
    if (task.share.w >= 1.0) {
        return vec3f(0.5);
    }
    var v = cell * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3u(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return fract(task.share.xyz + vec3f(v >> vec3u(8u)) / 16777216.0);
}

// share of the sun things let through to a place, by one look
fn sun_open(place: vec3f) -> f32 {
    let distance2 = dot(place, place);
    let count = frame.flags.y;
    for (var cascade = 0u; cascade < count; cascade++) {
        if (distance2 > frame.cascade_far[cascade]) {
            continue;
        }
        let spot = (frame.cascades[cascade] * vec4f(place, 1.0)).xyz;
        if (all(spot.xy > vec2f(0.0)) && all(spot.xy < vec2f(1.0)) && spot.z < 1.0) {
            return textureSampleCompareLevel(shadow_maps, shadow_sampler, spot.xy, cascade, max(spot.z - 0.0001, 0.0));
        }
    }
    return 1.0;
}

// share of the sun the clouds let through, against the sun of the frame; as in volume.wgsl
fn clouds_open(place: vec3f) -> f32 {
    if (task.air.camera.z < 0.5) {
        return 1.0;
    }
    let average = task.air.shade.x * task.air.shade.y;
    let sun = frame.key_direction.xyz;
    if (task.air.shade_place.w < 0.5 || sun.y < 0.02) {
        return average;
    }
    let ground = place.xz - sun.xz * ((task.air.camera.x + place.y) / sun.y);
    let uv = (ground - task.air.shade_place.xy) * task.air.shade_place.z + 0.5;
    let edge = abs(uv - 0.5) * 2.0;
    let fade = smoothstep(0.8, 1.0, max(edge.x, edge.y));
    return mix(textureSampleLevel(cloud_shade, clamp_sampler, uv, 0.0).r * task.air.shade.y, average, fade);
}

// share of the light of the fog which comes from the sun, and which shadows take away
fn sun_part(direction: vec3f) -> f32 {
    let sun = luminance(frame.key_colour.rgb) * frame.key_direction.w * frame.shade.x;
    let sky = luminance(frame.ambient[0].rgb) * (AMBIENT_SCALE * frame.shade.y) + 1e-6;
    let fallen = sun * SUN_SCALE * max(frame.key_direction.y, 0.0);
    // drops send the sun on ahead: shafts of light are the clearest against it, also when it is low
    let ahead = sun * SUN_SCALE * 0.25 * lobe(dot(direction, frame.key_direction.xyz), 0.6);
    return max(fallen / (fallen + sky), ahead / (ahead + sky));
}

// light the sun sends through the air towards a camera which looks against it, past what fog_light has: for a unit of extinction. In a
// deep fog nothing of the sun itself is left
fn against_sun(direction: vec3f, height: f32) -> vec3f {
    let sun = frame.key_direction;
    let ahead = max(lobe(dot(direction, sun.xyz), 0.6) - 1.0, 0.0);
    let haze = frame.fog.x * exp(-frame.fog.y * max(height, 0.0)) / frame.fog.y;
    let over = height - frame.fog_more.x;
    let ground = frame.fog.z * (max(-over, 0.0) + exp(-frame.fog.w * max(over, 0.0)) / frame.fog.w);
    let left = exp(-(haze + ground) / max(sun.y, 0.05));
    return frame.key_colour.rgb * (sun.w * frame.shade.x * SUN_SCALE * 0.25 * AGAINST_SUN * ahead * left);
}

fn in_dry_box(place: vec3f) -> bool {
    for (var index = 0u; index < frame.flags.z; index++) {
        if (all(abs((frame.shelters[index] * vec4f(place, 1.0)).xyz) < vec3f(1.0))) {
            return true;
        }
    }
    return false;
}

// extinction of the snow trains threw up, in a metre: the map has it at the ground with the heights of its top and of the rails, which
// are kept times the share of the texel that is covered, so that they do not sink where the cloud ends
fn snow_density(place: vec3f) -> f32 {
    if (task.snow_place.w <= 0.0) {
        return 0.0;
    }
    let uv = (place.xz - task.snow_place.xy) * task.snow_place.w + 0.5;
    let edge = min(uv, 1.0 - uv);
    let inside = min(edge.x, edge.y);
    if (inside <= 0.0) {
        return 0.0;
    }
    let field = textureSampleLevel(snow_map, clamp_sampler, uv, 0.0);
    if (field.r <= 0.0 || field.a <= 0.0) {
        return 0.0;
    }
    if (task.snow_more.z > 0.5 && all(abs((task.snow_clear * vec4f(place, 1.0)).xyz) < vec3f(1.0))) {
        return 0.0;
    }
    let heights = field.gb / field.a;
    // a tile of about 14 m, a whole number of them in a patch of the fog, so that nothing jumps where the place wraps. The cells of
    // this noise keep to a narrower band than those of the original, as in `fog_patch`
    let tiles = max(round(1.0 / (task.air.fog_more.z * 14.0)), 1.0);
    let noise = textureSampleLevel(shape_noise, tile_sampler, (place + task.air.fog_place.xyz) * (task.air.fog_more.z * tiles), 0.0);
    let billows = task.snow_more.y;
    let thick = mix(1.0, clamp((noise.g - 0.3) * 5.1 + 0.52, 0.15, 2.0), billows);
    let top = max(heights.x, 0.5) * mix(1.0, 0.7 + 0.6 * noise.r, billows);
    let above = place.y - (task.snow_place.z + heights.y);
    // even up to a third of its height, then thinner; none under the ground
    let profile = (1.0 - smoothstep(0.35, 1.0, above / top)) * smoothstep(-0.8, -0.2, above);
    return field.r * thick * profile * smoothstep(0.0, task.snow_more.x, inside);
}

fn beam_open(map: i32, place: vec3f) -> f32 {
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

// the light of a lamp at a place without its falling off with the distance; the tip of a cone lies `back` behind the lamp
fn lamp_at(lamp: Lamp, place: vec3f, back: f32) -> f32 {
    let way = place - lamp.place_range.xyz;
    let far = max(length(way), 0.02);
    let edge = clamp(1.0 - pow(far / lamp.place_range.w, 4.0), 0.0, 1.0);
    var strength = edge * edge;
    if (lamp.direction_kind.w > 0.5) {
        let axis = lamp.direction_kind.xyz;
        let along = dot(normalize(way + axis * back), axis);
        if (lamp.direction_kind.w > 1.5) {
            let inside = smoothstep(lamp.cone.x, mix(lamp.cone.x, 1.0, 0.8), along);
            strength *= inside * inside * lamp.cone.w;
        } else {
            strength *= smoothstep(lamp.cone.x, lamp.cone.y, along);
        }
        if (strength > 0.0 && lamp.cone.z >= 0.0) {
            strength *= beam_open(i32(lamp.cone.z), place);
        }
    }
    return strength;
}

// the light of a lamp the air along a part of a ray sends to the camera, on average for each metre
fn lamp_along(lamp: Lamp, start: vec3f, direction: vec3f, span: f32, cell_width: f32, part: f32, extinction: f32) -> f32 {
    let centre = lamp.place_range.xyz;
    let closest = dot(centre - start, direction);
    let nearest = start + direction * closest;
    // next to the lamp its light is spread over the size of a cell, so that it does not jump from cell to cell
    let width = max(cell_width * (length(start) + closest), 1e-3);
    var sum = 0.0;
    if (lamp.direction_kind.w > 1.5) {
        for (var index = 0; index < 2; index++) {
            let place = start + direction * (span * (f32(index) + part) * 0.5);
            let way = place - centre;
            let far = max(length(way), 0.05);
            // the beam is as wide as the lamp at its start, then it spreads
            let spread = 1.0 / (0.25 + 0.05 * far + 0.004 * far * far);
            sum += lamp_at(lamp, place, width) * spread * exp(-far * extinction) * lobe(dot(way / far, -direction), 0.4);
        }
        return sum * 0.5;
    }
    let aside = centre - nearest;
    let radius = lamp.colour_radius.w;
    let reach = sqrt(dot(aside, aside) + width * width + radius * radius);
    let first = atan2(-closest, reach);
    let last = atan2(span - closest, reach);
    for (var index = 0; index < 2; index++) {
        let place = start + direction * (closest + reach * tan(mix(first, last, (f32(index) + part) * 0.5)));
        let way = place - centre;
        let far = max(length(way), 0.02);
        sum += lamp_at(lamp, place, width) * exp(-far * extinction) * lobe(dot(way / far, -direction), 0.4);
    }
    return sum * 0.5 * (last - first) / (reach * max(span, 1e-4));
}

fn shines_indoors(lamp: u32) -> bool {
    return lamp < 4096u && (task.indoors[lamp >> 7u][(lamp >> 5u) & 3u] >> (lamp & 31u) & 1u) == 1u;
}

@compute @workgroup_size(4, 4, 4)
fn inject(@builtin(global_invocation_id) id: vec3u) {
    if (any(id >= task.size.xyz)) {
        return;
    }
    let size = vec3f(task.size.xyz);
    let cell = vec3f(id);
    let middle = (cell.xy + 0.5) / size.xy;
    let middle_ray = ray_of(middle);

    // where the middle of the cell was in the last frame
    var last = vec4f(0.0);
    var found = false;
    let hidden_from = scene_reach(normalize(middle_ray), 1);
    let hidden = hidden_from > 0.0 && slice_depth(cell.z - 2.0) > hidden_from;
    if (task.share.w < 1.0) {
        let clip = task.last * vec4f(middle_ray * slice_depth(cell.z + 0.5), 1.0);
        if (clip.w > 0.0) {
            let slice = log(max((clip.w + AIR_BIAS) / (task.air.fog.y + AIR_BIAS), 1e-6)) * task.air.fog.z;
            let spot = vec3f(clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5, slice / size.z);
            found = all(spot >= vec3f(0.0)) && all(spot <= vec3f(1.0));
            if (found) {
                last = textureSampleLevel(air_last, clamp_sampler, spot, 0.0);
            }
        }
        // nobody sees the cells behind the scene: they keep what they had
        if (hidden && found) {
            textureStore(air_out, id, last);
            return;
        }
    }

    let point = point_in(id);
    let uv = (cell.xy + point.xy) / size.xy;
    let ray = ray_of(uv);
    let stretch = length(ray);
    let direction = ray / stretch;
    let front = slice_depth(cell.z);
    let back = slice_depth(cell.z + 1.0);
    let place = ray * slice_depth(cell.z + point.z);
    let height = frame.anchor.w + place.y;

    let haze = frame.fog.x * exp(-frame.fog.y * max(height, 0.0));
    var ground = frame.fog.z * exp(-frame.fog.w * max(height - frame.fog_more.x, 0.0));
    if (ground > 0.0 && task.air.fog_more.y > 0.0) {
        ground *= fog_patch(place);
    }
    var clouds = 0.0;
    if (task.air.camera.w > 0.5) {
        clouds = clouds_density(place, back - front);
    }
    let snow = snow_density(place);
    let extinction = haze + ground + clouds + snow;
    let start = ray * front;
    let span = (back - front) * stretch;
    // two points, one in each half: a shaft of light does not come and go with the one looked at
    // what stands over the place keeps the light of the sky and of the sun from the air too: in tunnels, under bridges
    let dark = dark_at(dark_maps, tile_sampler, task.dark[0], task.dark[1], place, vec3f(0.0));
    var open = clouds_open(place) * dark.y;
    if (task.air.fog_place.w > 0.5 && frame.key_direction.w > 0.0 && open > 0.0) {
        open *= 0.5 * (sun_open(start + direction * (span * 0.5 * point.z)) + sun_open(start + direction * (span * 0.5 * (point.z + 1.0))));
    }
    let share = sun_part(direction);
    var light = fog_light(direction, (ground + clouds + snow) / max(extinction, 1e-9), extinction) * ((1.0 - share) * dark.x + share * min(open, 3.0)) * extinction;

    light += against_sun(direction, height) * (extinction * min(open, 3.0));
    // dust in halls and cabs is seen only where the sun falls on it
    if (task.air.shade.z > 0.0 && in_dry_box(place)) {
        light += frame.key_colour.rgb * (frame.key_direction.w * frame.shade.x * SUN_SCALE * 0.25 * task.air.shade.z * open
            * lobe(dot(direction, frame.key_direction.xyz), 0.5));
    }

    // the lamps, by the clusters the cell goes through
    if (task.air.fog_more.w > 0.0) {
        var lit = vec3f(0.0);
        let pixel = middle * frame.size.xy;
        let first = i32(floor(log(max(front, 1e-4)) * frame.clusters.z + frame.clusters.w));
        let end = i32(floor(log(max(back, 1e-4)) * frame.clusters.z + frame.clusters.w));
        let low = clamp(first, 0, i32(CLUSTERS.z) - 1);
        let high = clamp(end, low, min(low + 3, i32(CLUSTERS.z) - 1));
        let cell_width = length(ray_of(uv + vec2f(1.0 / size.x, 0.0)) - ray) / stretch;
        for (var slice = low; slice <= high; slice++) {
            let from_depth = select(exp((f32(slice) - frame.clusters.w) / frame.clusters.z), front, slice == low);
            let to_depth = select(exp((f32(slice + 1) - frame.clusters.w) / frame.clusters.z), back, slice == high);
            if (to_depth <= from_depth) {
                continue;
            }
            let part_span = (to_depth - from_depth) * stretch;
            let entry = clusters[cluster_of(pixel, 0.5 * (from_depth + to_depth))];
            for (var index = 0u; index < (entry & 255u); index++) {
                let number = clusters[(entry >> 8u) + index];
                if (shines_indoors(number)) {
                    continue;
                }
                let lamp = lamps[number];
                lit += lamp.colour_radius.rgb * (part_span / span
                    * lamp_along(lamp, ray * from_depth, direction, part_span, cell_width, point.z, haze + ground + snow));
            }
        }
        // the light of lamps is given as what a white wall shows, that is over pi, and the lobe is 1 on average. Drops and flakes send it
        // on too
        let drops = frame.weather.x * 0.0022 + frame.weather.y * 0.003;
        light += lit * (0.25 * task.air.fog_more.w * (extinction + drops));
    }

    var made = vec4f(light, extinction);
    if (found) {
        made = mix(last, made, task.share.w);
    }
    // within the numbers of the volume, for whatever is no number would stay in it
    if (!(dot(made, vec4f(1.0)) < 1e9)) {
        made = vec4f(0.0);
    }
    textureStore(air_out, id, min(made, vec4f(65000.0)));
}
