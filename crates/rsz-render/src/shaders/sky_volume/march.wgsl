// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/clouds_march.comp
// The clouds along the rays of the camera, and of a map around it for reflections. rgb: the light of the clouds with the haze in
// front of them, a: what they let through; below 0 where the scene hides them and nothing was worked out.

@group(3) @binding(8) var clouds_out: texture_storage_2d<rgba16float, write>;
@group(3) @binding(9) var far_out: texture_storage_2d<r32float, write>;

// the light of the clouds against that of surfaces, by eye: the sunny side of a real cumulus is several times brighter than the sky
const SUNLIGHT = 4.5;
const SKYLIGHT = 0.78;
// share of the light the ground under the clouds gives back
const LAND_ALBEDO = 0.2;
// how fast the light of the sky fades into a cloud, by the optical depth of what was not looked at
const DEEP_FADE = 0.05;
// the part of a cloud above a point which is looked at for that light, how fast it fades there, and what is left in the darkest places
const SKY_REACH = 400.0;
const SKY_FADE = 0.25;
const SKY_FLOOR = 0.15;
// how dense a cloud has to be to send the sun back at full
const POWDER = 6.0;
// orders of scattering the sunlight is followed through: the higher ones reach deep into a thick cloud
const ORDERS = 6u;
// how much longer each step towards the sun is than the one before: 1 + this / steps^2
const GROWTH = 24.0;
// the haze which is in the colours of the sky already
const SKY_HAZE = 0.0001;

// the light the sky sends down on a face which looks up (1), and up on one which looks down (-1)
fn from_sky(up: f32) -> vec3f {
    return sky_light(vec3f(0.0, up, 0.0)) * SKYLIGHT;
}

// the light of the sun which gets to a place through its cloud, scattered many times (octaves after Wrenninge)
fn from_sun(index: u32, place: vec3f, steps: u32, powder: f32, detail: bool, wide: f32, phases: ptr<function, array<f32, ORDERS>>) -> f32 {
    let sun = frame.key_direction.xyz;
    let layer = task.air.layers[index];
    let reach = min(layer.heights.y - layer.heights.x, 1500.0);
    let growth = 1.0 + GROWTH / f32(steps * steps);
    var step = reach * (growth - 1.0) / (pow(growth, f32(steps)) - 1.0);
    var gone = 0.0;
    var depth = 0.0;
    for (var number = 0u; number < steps; number++) {
        let spot = place + sun * (gone + 0.5 * step);
        gone += step;
        // the nearest one with the detail: small billows shade each other
        depth += layer_density(index, spot, cloud_height(spot), detail && number == 0u, wide) * step;
        step *= growth;
    }
    var light = 0.0;
    var weight = 1.0;
    for (var order = 0u; order < ORDERS; order++) {
        light += weight * exp(-depth * weight) * (*phases)[order] * select(1.0, powder, order == 0u);
        weight *= 0.5;
    }
    return light;
}

// the height a cloud of a layer reaches at a place
fn local_top(layer: CloudLayer, place: vec3f) -> f32 {
    let cover = cover_of(layer, place.xz);
    let bottom = layer.heights.x + cover.shift.x;
    return bottom + mix(1.0 - layer.profile.z, 1.0, cover.depth) * max(layer.heights.y + cover.shift.y - bottom, 1.0);
}

fn cloud_phase(cosine: f32, scale: f32) -> f32 {
    return mix(lobe(cosine, 0.8 * scale), lobe(cosine, -0.25 * scale), 0.3);
}

struct Marched {
    light: vec4f,
    far: f32,
}

// `shift`: where between two samples the ray begins; `spread`: metres a pixel is wide for each metre of the distance
fn march(direction: vec3f, shift: f32, scene: f32, spread: f32) -> Marched {
    let most = u32(task.quality.x);
    let light_steps = u32(task.quality.y);
    let farthest = task.quality.z;
    let detail = task.quality.w > 0.5;
    let sky_steps = select(1u, 2u, light_steps >= 4u);
    let cosine = dot(direction, frame.key_direction.xyz);
    var phases: array<f32, ORDERS>;
    var scale = 1.0;
    for (var order = 0u; order < ORDERS; order++) {
        phases[order] = cloud_phase(cosine, scale);
        scale *= 0.5;
    }
    let sun_up = frame.key_direction.w;
    let whole_sun = frame.key_colour.rgb * (task.air.shade.y * sun_up);
    let sunlight = whole_sun * SUNLIGHT;
    let above = from_sky(1.0);
    // the ground lights the bases, and the sun lights the ground through the gaps
    let below = (whole_sun * (max(frame.key_direction.y, 0.0) * task.air.shade.x) + above) * LAND_ALBEDO;
    let away_from_sun = clamp(1.0 - cosine, 0.0, 1.0);

    // the parts of the ray in the layers, the nearest first
    let layers = u32(task.air.camera.y);
    var parts: array<vec2f, 4>;
    var order_of: array<u32, 4>;
    var count = 0u;
    for (var index = 0u; index < layers; index++) {
        if (task.air.layers[index].more.x > 0.5) {
            continue;
        }
        let bounds = bounds_of(task.air.layers[index]);
        var part = ray_between(direction.y, bounds.x, bounds.y);
        part.y = min(part.y, farthest);
        if (part.y <= part.x) {
            continue;
        }
        var at = count;
        count++;
        while (at > 0u) {
            if (parts[at - 1u].x <= part.x) {
                break;
            }
            parts[at] = parts[at - 1u];
            order_of[at] = order_of[at - 1u];
            at--;
        }
        parts[at] = part;
        order_of[at] = index;
    }

    var light = vec3f(0.0);
    var through = 1.0;
    var far_sum = 0.0;
    var weights = 0.0;
    var hidden = scene > 0.0;
    for (var number = 0u; number < count; number++) {
        if (through <= 0.01) {
            break;
        }
        let index = order_of[number];
        let part = parts[number];
        if (scene > 0.0 && scene < part.x) {
            break;
        }
        hidden = false;
        let layer = task.air.layers[index];
        let span = part.y - part.x;
        let thickness = layer.heights.y - layer.heights.x;
        // few steps upright through a layer would leave stripes at the edges of the clouds overhead
        let steps = clamp(u32(f32(most) * span / (thickness * 4.0)), max(most / 2u, 8u), most);
        let step = span / f32(steps);
        let top = bounds_of(layer).y;
        let column = layer.shape.y * layer.shape.x;
        for (var s = 0u; s < steps; s++) {
            let t = part.x + (f32(s) + shift) * step;
            let place = direction * t;
            let height = cloud_height(place);
            let wide = t * spread;
            let density = layer_density(index, place, height, detail, wide);
            if (density <= 0.0) {
                continue;
            }
            var sun = 0.0;
            if (sun_up > 0.0) {
                // thin edges are dark with the sun behind the camera, and glow against it
                let powder = mix(1.0, 1.0 - exp(-density / max(layer.shape.y, 1e-6) * POWDER), away_from_sun);
                sun = from_sun(index, place, light_steps, powder, detail, wide, &phases);
            }
            // the light of the sky comes through the cloud above, that of the ground through the cloud below
            let reach = clamp(top - height, 0.0, SKY_REACH);
            let covered = clamp(local_top(layer, place) - height, 0.0, reach);
            var above_depth = 0.0;
            for (var sample = 0u; sample < sky_steps; sample++) {
                let up = covered * (f32(sample) + 0.5) / f32(sky_steps);
                above_depth += layer_density(index, place + vec3f(0.0, up, 0.0), height + up, false, wide);
            }
            above_depth *= covered / f32(sky_steps);
            let open = exp(-SKY_FADE * above_depth - DEEP_FADE * column * max(top - height - reach, 0.0));
            let under = column * max(height - layer.heights.x, 0.0);
            let here = sunlight * sun + above * mix(SKY_FLOOR, 1.0, open) + below * exp(-DEEP_FADE * under);
            let passes = exp(-density * step);
            let weight = through * (1.0 - passes);
            light += here * weight;
            far_sum += t * weight;
            weights += weight;
            through *= passes;
            if (through < 0.01) {
                break;
            }
        }
    }

    // the thin sheets, high above the others
    for (var index = 0u; index < layers; index++) {
        let layer = task.air.layers[index];
        if (layer.more.x < 0.5 || through <= 0.01) {
            continue;
        }
        let crossing = ray_at_height(direction.y, 0.5 * (layer.heights.x + layer.heights.y));
        let t = crossing.first;
        if (crossing.count == 0 || t > farthest * 2.0 || (scene > 0.0 && scene < t)) {
            continue;
        }
        hidden = false;
        let slope = max(abs(direction.y + (1.0 - direction.y * direction.y) * t / EARTH_RADIUS), 0.03);
        let passes = exp(-sheet_depth(index, direction * t) / slope);
        // ice sends the light on ahead
        let here = sunlight * lobe(cosine, 0.6) * 0.8 + above;
        let weight = through * (1.0 - passes);
        light += here * weight;
        far_sum += t * weight;
        weights += weight;
        through *= passes;
    }

    var out = Marched(vec4f(light, through), farthest);
    if (weights > 1e-5) {
        out.far = far_sum / weights;
        // the haze of the sky lies before the clouds too; the rest of the fog goes over sky and clouds alike
        let haze = min(frame.fog.x, SKY_HAZE);
        let clear = exp(-fog_depth(direction.y, out.far, haze, 0.0).x);
        let air = fog_light(direction, 0.0, haze) / max(frame.shade.y, 1e-3);
        out.light = vec4f(light * clear + air * ((1.0 - clear) * (1.0 - through)), through);
    }
    // no light is stored that is no number
    if (!(dot(out.light, vec4f(1.0)) < 1e6)) {
        out.light = vec4f(0.0, 0.0, 0.0, 1.0);
    }
    if (hidden) {
        out.light = vec4f(0.0, 0.0, 0.0, -1.0);
    }
    return out;
}

@compute @workgroup_size(8, 8)
fn march_view(@builtin(global_invocation_id) id: vec3u) {
    let stride = max(task.part.x, 1u);
    let texel = id.xy * stride + task.part.yz;
    if (any(texel >= task.size.xy)) {
        return;
    }
    let size = vec2f(task.size.xy);
    let uv = (vec2f(texel) + 0.5) / size;
    let ray = ray_of(uv);
    let stretch = length(ray);
    let spread = length(ray_of(uv + vec2f(0.0, 1.0 / size.y)) - ray) / stretch;
    let direction = ray / stretch;
    // each pixel gets its samples evenly over the frames it is made in, and the pixels of a block share the gaps between them
    let turns = stride * stride;
    let shift = fract(sieve(vec2f(id.xy)) + f32(task.size.w / turns) * 0.618034 + f32(task.size.w % turns) / f32(turns));
    let scene = scene_reach(direction, 1) * stretch;
    let marched = march(direction, shift, scene, spread);
    textureStore(clouds_out, texel, marched.light);
    textureStore(far_out, texel, vec4f(marched.far, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(8, 8)
fn march_around(@builtin(global_invocation_id) id: vec3u) {
    let texel = id.xy + vec2u(0u, task.part.y);
    if (any(texel >= task.size.xy)) {
        return;
    }
    let size = vec2f(task.size.xy);
    let direction = cloud_map_direction((vec2f(texel) + 0.5) / size);
    let marched = march(direction, 0.5, 0.0, 2.0 * PI / size.x);
    textureStore(clouds_out, texel, marched.light);
}
