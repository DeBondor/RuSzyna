// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/water_surface.glsl, shaders/vk14/mat_water.frag, and
// `snow_foliage_from` of shaders/vk14/light_common.glsl. The foam, the bent bottom, the ice and the rings are our own.
// Lakes and rivers with a depth, and snow on leaves: what needs the textures of a material.

// metres one sees into the clearest and the murkiest water
const LAKE_CLEAR = 12.0;
const LAKE_MURKY = 0.5;

// from `lake` to `lake_light`: what the water lets through from the bottom, how much of the surface is there at the bank, the way the
// bottom is bent by, in texels, and the ice on it
var<private> lake_through: vec3f;
var<private> lake_shore: f32;
var<private> lake_bend: vec2f;
var<private> lake_solid: f32;

// a texel of the normal map as a slope
fn lake_slope(uv: vec2f, dx: vec2f, dy: vec2f) -> vec2f {
    let xy = textureSampleGrad(normal_map, other_sampler, uv, dx, dy).rg * 2.0 - 1.0;
    return xy / max(sqrt(1.0 - clamp(dot(xy, xy), 0.0, 1.0)), 0.2);
}

// three layers at different scales which go different ways, the second turned by 60 degrees so that they never line up
fn lake_waves(spot: Spot) -> vec2f {
    let speed = material.special.y * frame.time.x;
    let far = mix(1.0, 0.4, smoothstep(40.0, 600.0, spot.far));
    let strength = clamp(material.special.x / 0.05, 0.0, 4.0) * far;
    let turned = mat2x2f(0.5, 0.866025, -0.866025, 0.5);
    let uv = spot.uv;
    let a = lake_slope(uv + fract(vec2f(1.0, 0.35) * speed), spot.uv_dx, spot.uv_dy);
    let b = lake_slope(turned * (uv * 2.37) + fract(vec2f(-0.45, 1.0) * speed * 1.31), turned * spot.uv_dx * 2.37,
                       turned * spot.uv_dy * 2.37);
    let c = lake_slope(uv * 0.23 + fract(vec2f(0.2, -0.6) * speed * 0.5), spot.uv_dx * 0.23, spot.uv_dy * 0.23);
    return (a + transpose(turned) * b * 0.7 + c * 0.6) * (strength * 0.6);
}

// waves of the wind out of the noise, for water without a normal map and to break the pattern of those with one: slope along x and z
fn wind_waves(p: vec2f, spot: Spot) -> vec2f {
    var slope = vec2f(0.0);
    let far = 1.0 - smoothstep(60.0, 400.0, spot.far);
    let time = frame.time.x;
    for (var layer = 0; layer < 2; layer++) {
        let side = select(8.0, 32.0, layer == 1);
        let way = select(vec2f(0.8, 0.6), vec2f(-0.35, 0.94), layer == 1);
        let q = p + way * (time * select(0.35, 0.8, layer == 1));
        let step = side / 256.0;
        let here = ground_noise(q, side, spot).g;
        let east = ground_noise(q + vec2f(step, 0.0), side, spot).g;
        let north = ground_noise(q + vec2f(0.0, step), side, spot).g;
        slope += vec2f(east - here, north - here) * 1.6;
    }
    return slope * far;
}

// the water between the surface and the bottom in metres: along the view, and straight down
fn lake_depth(pixel: vec2f, spot: Spot, down: f32) -> vec2f {
    let size = vec2i(textureDimensions(scene_depth));
    if (size.x <= 1) {
        return vec2f(1e4);
    }
    let behind = textureLoad(scene_depth, clamp(vec2i(pixel), vec2i(0), size - 1), 0);
    if (behind <= 0.0) {
        return vec2f(1e4);
    }
    let ray = max(frame.misc.x / behind - spot.depth, 0.0) * spot.far / max(spot.depth, 1e-3);
    return vec2f(ray, ray * down);
}

// cracks in ice, 0 to 1: long ones which meet at corners, and hair cracks between some of them
fn ice_cracks(p: vec2f, spot: Spot) -> f32 {
    let pixel = length(spot.place_dx.xz) + length(spot.place_dy.xz);
    let noise = ground_noise(p, 8.0, spot);
    let bent = p + (noise.rg - 0.5) * 1.2;
    let long = 1.0 - smoothstep(0.01, 0.035 + pixel, ice_border(bent, 128.0));
    let hair = (1.0 - smoothstep(0.002, 0.012 + pixel, ice_border(bent + 3.0, 512.0))) * smoothstep(0.45, 0.65, noise.g);
    return max(long, hair * 0.7) * (1.0 - smoothstep(0.03, 0.25, pixel));
}

// the surface of the water and its opacity, before it is lit; `alpha` is that of its texture
fn lake(given: Surface, spot: Spot, alpha: f32) -> Covered {
    if ((ground.flags.x & GROUND_LAKES) == 0u) {
        return Covered(given, plain_water_alpha(given, alpha));
    }
    var s = given;
    let view = normalize(-s.place);
    let stable = s.place + frame.anchor.xyz;
    let pixel = length(spot.place_dx) + length(spot.place_dy);
    let level = smoothstep(0.9, 0.99, abs(s.flat_normal.y));
    let down = max(abs(dot(view, s.flat_normal)), 0.02);
    let depth = lake_depth(spot.pixel, spot, down);

    // the waves
    var slope = vec2f(0.0);
    if ((spot.features & NORMAL) != 0u) {
        slope = lake_waves(spot) * ground.lakes.y;
    }
    var waves = spot.tangent * slope.x + spot.across * slope.y;
    let blown = wind_waves(stable.xz, spot) * ground.lakes.y * select(1.0, 0.35, (spot.features & NORMAL) != 0u);
    waves -= vec3f(blown.x, 0.0, blown.y) * level;
    let near = 1.0 - smoothstep(0.02, 0.07, pixel);
    if (frame.weather.x > 0.0 && near > 0.0) {
        let rings = rain_rings(stable.xz, frame.weather.x) * (0.3 * near * level);
        waves -= vec3f(rings.x, 0.0, rings.y);
    }
    // they get lower where the water is shallow
    waves *= mix(0.35, 1.0, smoothstep(0.0, 0.6, depth.y));

    // the colour of the material with half of the pattern of its texture
    let texel = textureSampleGrad(diffuse_map, diffuse_sampler, spot.uv, spot.uv_dx, spot.uv_dy).rgb;
    let average = textureSampleLevel(diffuse_map, diffuse_sampler, spot.uv, 16.0).rgb;
    let detail = clamp(texel / max(average, vec3f(1e-3)), vec3f(0.0), vec3f(3.0));
    let colour = clamp(s.albedo / max(texel, vec3f(1e-3)), vec3f(0.0), vec3f(1.0)) * mix(vec3f(1.0), detail, 0.5);

    // what is seen of the bottom: less the deeper it lies, and more and more in the colour of the water
    let murky = clamp(select(alpha, material.effect_a - 1.0, material.effect_a >= 1.0), 0.0, 1.0);
    let sight = mix(LAKE_CLEAR, LAKE_MURKY, murky);
    let tint = colour / max(max(colour.r, max(colour.g, colour.b)), 1e-4);
    lake_through = exp(-(3.0 / sight) * (1.0 - 0.75 * tint) * min(depth.x, 1000.0));
    lake_shore = smoothstep(0.0, 0.1 + 0.002 * spot.far, depth.y);
    lake_solid = 0.0;
    s.albedo = colour * (1.0 - lake_through);

    s.normal = normalize(s.flat_normal + waves);
    s.roughness = clamp(sqrt(sqrt(2.0 / (abs(material.glossiness) + 2.0))) * 0.5, 0.06, 1.0);
    s.specularity = 0.25;
    if ((spot.features & GLOSS) != 0u) {
        // its texture says more of it, but it is never smoother than that
        s.roughness = max(given.roughness, s.roughness);
        s.specularity = given.specularity;
    }
    s.metal = 0.0;
    s.varnish = false;
    s.matte_surface = false;
    s.reflectivity = clamp(material.reflection, 0.0, 1.0);
    s.highlight = clamp(s.highlight, 0.0, 1.0);

    // foam where the waves run out on the bank: a line which comes and goes, and flakes behind it
    if (ground.lakes.z > 0.0 && level > 0.0 && depth.y < 1.5) {
        let wide = ground_noise(stable.xz + frame.time.x * 0.08, 16.0, spot);
        let fine = ground_noise(stable.zx - frame.time.x * 0.05, 4.0, spot);
        let swell = 0.5 + 0.5 * sin(frame.time.x * 0.9 + wide.r * 14.0);
        let reach = ground.lakes.z * (0.06 + 0.16 * swell);
        let line = 1.0 - smoothstep(reach * 0.35, reach, depth.y);
        let flakes = (1.0 - smoothstep(0.0, ground.lakes.z * 0.7, depth.y)) * smoothstep(0.62, 0.8, wide.b) * 0.7;
        let foam = clamp(max(line, flakes) * smoothstep(0.25, 0.6, fine.b * 0.6 + fine.g * 0.4), 0.0, 1.0)
            * min(ground.lakes.z * 1.5, 0.85) * level;
        s.albedo = mix(s.albedo, vec3f(0.78, 0.80, 0.80), foam);
        s.roughness = mix(s.roughness, 0.7, foam);
        s.reflectivity *= 1.0 - foam;
        s.normal = normalize(mix(s.normal, s.flat_normal, foam * 0.6));
        lake_through *= 1.0 - foam;
    }

    // ice comes from the bank and leaves the middle for the last
    let ice = ground.lakes.x;
    if (ice > 0.0) {
        let wide = ground_noise(stable.xz, 64.0, spot);
        let late = clamp(depth.y / 4.0, 0.0, 1.0) * 0.6 + wide.r * 0.4;
        let frozen = smoothstep(late - 0.04, late + 0.04, ice * 1.1 - 0.05) * level;
        if (frozen > 0.0) {
            let cracks = ice_cracks(stable.xz, spot);
            let cloudy = 0.35 + 0.4 * wide.g;
            var frost = s;
            frost.normal = normalize(s.flat_normal + vec3f(wide.b - 0.5, 0.0, wide.g - 0.5) * 0.04);
            frost.albedo = mix(vec3f(0.16, 0.22, 0.25), vec3f(0.55, 0.62, 0.66), clamp(cloudy + cracks * 0.6, 0.0, 1.0));
            frost.roughness = 0.12 + 0.2 * cloudy;
            // the wind sweeps the snow off it here and there
            ice_for_snow = frozen * (1.0 - smoothstep(0.55, 0.75, wide.r) * ground.drift.z);
            s.albedo = mix(s.albedo, frost.albedo, frozen);
            s.normal = normalize(mix(s.normal, frost.normal, frozen));
            s.roughness = mix(s.roughness, frost.roughness, frozen);
            s.reflectivity = mix(s.reflectivity, frost.reflectivity, frozen);
            s.specularity = mix(s.specularity, frost.specularity, frozen);
            lake_through *= 1.0 - frozen;
            lake_solid = frozen;
        }
    }

    // the bottom is bent the more the deeper it lies, up to a metre
    let bent = (frame.view * vec4f(waves, 0.0)).xy * vec2f(1.0, -1.0);
    lake_bend = bent * (min(depth.y, 1.0) * 0.12 * frame.size.y / max(spot.depth, 1.0));
    return Covered(s, 1.0);
}

// the colour and the opacity after it is lit
fn lake_light(colour: vec4f, s: Surface, spot: Spot) -> vec4f {
    if ((ground.flags.x & GROUND_LAKES) == 0u) {
        return colour;
    }
    let view = normalize(-s.place);
    let facing = max(dot(s.normal, view), 1e-4);
    let kept = 1.0 - clamp(reflectance(vec3f(0.08 * s.specularity), s.roughness, facing).x, 0.0, 1.0);
    let through = luminance(lake_through);
    let alpha = max(1.0 - through * kept, 0.01);
    var sent = colour.rgb;
    let size = vec2i(textureDimensions(scene_copy));
    if (ground.lakes.w > 0.5 && size.x > 1 && through > 0.004) {
        // the picture behind is blended in evenly by the opacity, so this adds only what the bent and coloured one differs by
        let here = vec2i(spot.pixel);
        var there = clamp(vec2i(round(spot.pixel - 0.5 + lake_bend)), vec2i(0), size - 1);
        let down = max(abs(dot(view, s.flat_normal)), 0.02);
        if (lake_depth(vec2f(there), spot, down).x <= 0.0) {
            // something before the water
            there = here;
        }
        let straight = textureLoad(scene_copy, clamp(here, vec2i(0), size - 1), 0).rgb;
        let bent = textureLoad(scene_copy, there, 0).rgb;
        sent += (bent * lake_through - straight * through) * kept;
    }
    let shore = mix(lake_shore, max(lake_shore, 0.9), lake_solid);
    return vec4f(clamp(sent / alpha, vec3f(0.0), vec3f(32000.0)), clamp(alpha * shore, 0.0, 1.0));
}

// Snow on leaves drawn on planes. Their normals lie level on planes which stand upright, so it can't be laid on them by the slope: it
// lies on the upper edges of the clumps, where the texture is clear a little higher, and in flakes over the rest. `ground_cover`
// draws it
fn snowy_leaves(given: Surface, spot: Spot) -> Surface {
    if (MILD || (ground.flags.x & GROUND_COVER) == 0u || ground.snow.x <= 0.0005 || given.inside
        || (spot.features & (WATER | WIPED)) != 0u) {
        return given;
    }
    let dx = spot.place_dx;
    let dy = spot.place_dy;
    let across = cross(dx, dy);
    if (dot(across, across) < 1e-16) {
        return given;
    }
    let n = normalize(across);
    // up as it lies in the plane, in steps of a pixel to the right and down
    let up = vec3f(0.0, 1.0, 0.0) - n * n.y;
    let a = dot(dx, dx);
    let b = dot(dx, dy);
    let c = dot(dy, dy);
    let det = a * c - b * b;
    if (det < 1e-16 || dot(up, up) < 0.04) {
        return given;
    }
    let steps = vec2f(c * dot(dx, up) - b * dot(dy, up), a * dot(dy, up) - b * dot(dx, up)) / det;
    // 12 cm up. A texture with no holes around is that of a wall or a sign
    let uv_up = (steps.x * spot.uv_dx + steps.y * spot.uv_dy) * 0.12;
    let uv_side = vec2f(-uv_up.y, uv_up.x);
    let edge = max(material.opaque_from, 0.5);
    let above = textureSampleGrad(diffuse_map, diffuse_sampler, spot.uv + uv_up, spot.uv_dx, spot.uv_dy).a;
    let below = textureSampleGrad(diffuse_map, diffuse_sampler, spot.uv - uv_up, spot.uv_dx, spot.uv_dy).a;
    let left = textureSampleGrad(diffuse_map, diffuse_sampler, spot.uv + uv_side, spot.uv_dx, spot.uv_dy).a;
    let right = textureSampleGrad(diffuse_map, diffuse_sampler, spot.uv - uv_side, spot.uv_dx, spot.uv_dy).a;
    if (min(min(above, below), min(left, right)) >= edge) {
        return given;
    }
    let stable = given.place + frame.anchor.xyz;
    let cap = 1.0 - smoothstep(edge - 0.15, edge + 0.15, above);
    let flakes = smoothstep(0.55, 0.75, ground_noise(stable.xz + stable.y * 0.8, 4.0, spot).b);
    let fallen = smoothstep(0.0, 0.04, ground.snow.x) * (1.0 - ground.snow.z * 0.6);
    let cover = clamp(cap * 0.85 + flakes * 0.55, 0.0, 1.0) * fallen;
    snow_on_leaf = cover;
    return given;
}
