// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/mat_rain_windscreen.frag, shaders/vk14/mat_snow_windscreen.frag,
// shaders/vk14/rain_windscreen_haze.glsl in what they show; the pictures of drops, snow and frost are our own
// The glass of a cab with water that runs, wipers, snow, frost and dirt, from inside and from outside.

struct PanePlace {
    // its middle in the frame of the cab, how far it bends away from its plane
    centre_bent: vec4f,
    // to the right as seen from outside, half of its width
    right_half: vec4f,
    up_half: vec4f,
    // away from the cab
    out: vec4f,
    // lower left corner in the pictures, texels
    corner: vec4f,
}

struct GlassData {
    // to the frame of the cab, by rows
    rows: array<vec4f, 3>,
    // size of the pictures in texels, texels of a metre, panes
    size: vec4f,
    // breath on the inside, 1: something is on the glass, how far one looks through a drop, side of the pattern in texels
    more: vec4f,
    panes: array<PanePlace, 16>,
}

@group(1) @binding(5) var<uniform> glass_data: GlassData;

// what is seen behind the glass, `shift` pixels beside the pixel, blurred by a level
fn behind_glass(pixel: vec2f, shift: vec2f, level: f32, front: f32) -> vec3f {
    let size = frame.size.xy;
    var at = clamp(pixel + shift, vec2f(0.5), size - 0.5);
    // the cab itself is not seen through the glass
    if (textureLoad(scene_depth, vec2i(at), 0) > front) {
        at = pixel;
    }
    return max(textureSampleLevel(scene_copy, edge_sampler, at * frame.size.zw, max(level, frame.lens.z)).rgb, vec3f(0.0));
}

// the same for mist: some lookups around, so that lights get soft and round
fn through_mist(pixel: vec2f, amount: f32, front: f32) -> vec3f {
    let radius = 0.014 * frame.size.y * amount;
    let level = clamp(log2(max(radius * 0.35, 1.0)), 0.0, 5.0);
    let turn = 6.2831853 * sieve(pixel);
    var sum = vec3f(0.0);
    for (var index = 0; index < 6; index++) {
        let r = sqrt((f32(index) + 0.5) / 6.0) * radius;
        let angle = f32(index) * 2.3999632 + turn;
        sum += min(behind_glass(pixel, r * vec2f(cos(angle), sin(angle)), level, front), vec3f(200.0));
    }
    return sum / 6.0;
}

struct OnGlass {
    found: bool,
    uv: vec2f,
    place: vec2f,
    right: vec3f,
    up: vec3f,
    out: vec3f,
}

fn on_pane(place: vec3f, normal: vec3f) -> OnGlass {
    var result = OnGlass(false, vec2f(0.0), vec2f(0.0), vec3f(0.0), vec3f(0.0), vec3f(0.0));
    let q = vec4f(place, 1.0);
    let at = vec3f(dot(glass_data.rows[0], q), dot(glass_data.rows[1], q), dot(glass_data.rows[2], q));
    let n = vec3f(dot(glass_data.rows[0].xyz, normal), dot(glass_data.rows[1].xyz, normal), dot(glass_data.rows[2].xyz, normal));
    var nearest = 1e9;
    var best = 0u;
    let count = min(u32(glass_data.size.w), 16u);
    for (var index = 0u; index < count; index++) {
        let away_from = at - glass_data.panes[index].centre_bent.xyz;
        let out = glass_data.panes[index].out.xyz;
        let off = abs(dot(away_from, out));
        let x = dot(away_from, glass_data.panes[index].right_half.xyz);
        let y = dot(away_from, glass_data.panes[index].up_half.xyz);
        // The glass of the body stands a little before that of the cab and is often larger. Over the edge of a pane it is like its edge
        if (off < glass_data.panes[index].centre_bent.w + 0.35 && off < nearest && abs(dot(n, out)) > 0.5
            && abs(x) <= glass_data.panes[index].right_half.w + 0.15 && abs(y) <= glass_data.panes[index].up_half.w + 0.15) {
            nearest = off;
            best = index;
            result.found = true;
        }
    }
    if (!result.found) {
        return result;
    }
    let away_from = at - glass_data.panes[best].centre_bent.xyz;
    let right = glass_data.panes[best].right_half;
    let up = glass_data.panes[best].up_half;
    result.place = clamp(vec2f(dot(away_from, right.xyz) + right.w, dot(away_from, up.xyz) + up.w), vec2f(0.0),
                         2.0 * vec2f(right.w, up.w));
    result.uv = (glass_data.panes[best].corner.xy + result.place * glass_data.size.z) / glass_data.size.xy;
    // back to the world: the rows are the axes of the cab
    let back = mat3x3f(glass_data.rows[0].xyz, glass_data.rows[1].xyz, glass_data.rows[2].xyz);
    result.right = back * right.xyz;
    result.up = back * up.xyz;
    result.out = back * glass_data.panes[best].out.xyz;
    return result;
}

// light that comes through snow or ice from the side the weather is on
fn light_through(place: vec3f, out: vec3f) -> vec3f {
    let facing = max(dot(out, frame.key_direction.xyz), 0.0);
    var sun = 0.0;
    if (facing > 0.0 && frame.key_direction.w > 0.0) {
        sun = facing * frame.key_direction.w * SUN_SCALE * frame.shade.x * sun_passes(place, out) * cloud_shadow(place);
    }
    return sky_light(out) * (AMBIENT_SCALE * frame.shade.y) + frame.key_colour.rgb * sun;
}

// one layer over what is there: colour given by light on it, light of its own, opacity
struct Layers {
    albedo: vec3f,
    emission: vec3f,
    alpha: f32,
}

fn laid_over(under: Layers, albedo: vec3f, emission: vec3f, alpha: f32) -> Layers {
    // premultiplied inside
    return Layers(albedo * alpha + under.albedo * (1.0 - alpha), emission * alpha + under.emission * (1.0 - alpha),
                  alpha + under.alpha * (1.0 - alpha));
}

fn both(under: Layers, over: Layers) -> Layers {
    let left = 1.0 - over.alpha;
    return Layers(over.albedo + under.albedo * left, over.emission + under.emission * left, over.alpha + under.alpha * left);
}

// the glass with what is on it and its opacity, in the place of `plain_glass`
fn glass(given: Surface, spot: Spot, alpha: f32) -> Covered {
    if (glass_data.size.w <= 0.0) {
        return plain_glass(given, spot, alpha);
    }
    let on = on_pane(given.place, given.flat_normal);
    if (!on.found) {
        return plain_glass(given, spot, alpha);
    }
    var s = given;
    s.varnish = true;
    s.reflectivity = max(s.reflectivity, 0.5);
    if (glass_data.more.y <= 0.0 && glass_data.more.x <= 0.0) {
        let whole = max(alpha, 0.125);
        s.albedo *= alpha / whole;
        s.reflectivity = clamp(given.reflectivity, 0.5, 1.0) / whole;
        s.highlight /= whole;
        return Covered(s, whole);
    }
    let size = glass_data.size.xy;
    let water = textureSampleLevel(glass_maps, edge_sampler, on.uv, 0, 0.0);
    let cover = textureSampleLevel(glass_maps, edge_sampler, on.uv * 0.25, 1, 0.0);
    // from far away single drops can't be told apart: they turn into mist
    let footprint = max(length(spot.place_dx), length(spot.place_dy)) * glass_data.size.z;
    let near = 1.0 - smoothstep(2.5, 7.0, footprint);
    let pixel = spot.pixel;
    // the glass, a little nearer: depth is reversed
    let front = frame.misc.x / max(spot.depth + 0.02, 1e-3);

    // the patterns are 0.25 m wide; a second turned one over it hides that they repeat
    let side = glass_data.more.w;
    let snow_uv = fract(on.place * 4.0) * (side - 1.0) + 0.5;
    let pattern = textureSampleLevel(glass_maps, edge_sampler, snow_uv / size, 2, 0.0);
    let turned = mat2x2f(0.8, 0.6, -0.6, 0.8) * on.place * 2.7;
    let other = textureSampleLevel(glass_maps, edge_sampler, (fract(turned) * (side - 1.0) + 0.5) / size, 2, 0.0);

    let breath = glass_data.more.x * smoothstep(0.9, 0.2, other.a + 0.25 * glass_data.more.x - 0.2);
    var mist = max(cover.r, breath);
    let drop = smoothstep(0.2, 0.7, water.b) * near;
    mist = max(mist, water.b * (1.0 - near) * 0.6);

    let lights = light_through(s.place, on.out);
    var layers = Layers(vec3f(0.0), vec3f(0.0), 0.0);
    // dirt: a film, thicker in streaks
    let streaks = 0.65 + 0.7 * (other.r * 0.6 + pattern.a * 0.4);
    let dirt = clamp(cover.a * streaks * 0.42, 0.0, 0.7);
    if (dirt > 0.002) {
        layers = laid_over(layers, vec3f(0.12, 0.10, 0.075), vec3f(0.16, 0.13, 0.095) * lights * 0.35, dirt);
    }
    // mist blurs what is behind it and takes a little of its light
    let haze = clamp(mist * 1.25, 0.0, 1.0) * (1.0 - drop);
    if (haze > 0.01) {
        layers = laid_over(layers, vec3f(0.0), through_mist(pixel, max(mist, 0.25), front) * 0.94 + lights * 0.012, haze);
    }
    var tilt = vec2f(0.0);
    if (drop > 0.002) {
        // a drop is a lens: it shows what is on the other side of it, upside down
        tilt = (water.rg * 2.0 - 1.0) * drop;
        let bend = on.right * tilt.x + on.up * tilt.y;
        let seen = (frame.view * vec4f(bend, 0.0)).xy * vec2f(1.0, -1.0);
        let shift = -seen * glass_data.more.z * frame.size.y;
        let picture = behind_glass(pixel, shift, 1.6, front);
        // less gets through where the surface is steep
        let steep = dot(tilt, tilt);
        layers = laid_over(layers, vec3f(0.0), picture * (0.96 - 0.4 * smoothstep(0.35, 0.9, steep)) + lights * 0.02 * steep, drop);
    }
    // frost: feathers of ice which scatter what comes through
    // seen from far away the patterns are too fine for the picture, and only their shares count
    let feathers = smoothstep(0.95 - cover.b * 0.9, 1.35 - cover.b * 0.65, mix(pattern.a, other.a, 0.35)) * step(0.01, cover.b);
    let frost = mix(cover.b * 0.8, feathers, near);
    if (frost > 0.002) {
        layers = laid_over(layers, vec3f(0.5), lights * vec3f(0.27, 0.285, 0.31) + through_mist(pixel, 1.0, front) * 0.42, frost * 0.95);
    }
    // snow: lumps which come one after the other
    // A flake lands in one cell of the cover. What is around counts too, or the snow would lie in squares
    let around = 6.0 * 0.25 / size;
    // The glass is closed by 3 mm
    let level = 1.28 * (0.28 * cover.g
        + 0.18 * (textureSampleLevel(glass_maps, edge_sampler, on.uv * 0.25 + around * vec2f(1.0, 0.4), 1, 0.0).g
            + textureSampleLevel(glass_maps, edge_sampler, on.uv * 0.25 + around * vec2f(-0.4, 1.0), 1, 0.0).g
            + textureSampleLevel(glass_maps, edge_sampler, on.uv * 0.25 + around * vec2f(-1.0, -0.4), 1, 0.0).g
            + textureSampleLevel(glass_maps, edge_sampler, on.uv * 0.25 + around * vec2f(0.4, -1.0), 1, 0.0).g));
    let first = min(pattern.r, other.r + 0.12);
    let snow = mix(smoothstep(0.0, 0.8, level), smoothstep(first - 0.03, first + 0.05, level) * step(0.004, level), near);
    if (snow > 0.002) {
        let picked = select(other.gb, pattern.gb, pattern.r <= other.r + 0.12) * 2.0 - 1.0;
        tilt = mix(tilt, picked * 0.5 * near, snow);
        // thin snow lets a third of the light through, thick snow almost none
        let through = mix(0.42, 0.16, smoothstep(0.3, 1.0, cover.g));
        layers = laid_over(layers, vec3f(0.8, 0.82, 0.85), vec3f(0.92, 0.96, 1.0) * lights * through, snow * mix(0.82, 0.985, cover.g));
    }

    // from outside the weather is on the side which is looked at. From inside it is behind the glass, whose upper edge is often nearly black
    let outside = dot(s.flat_normal, on.out) > 0.0;
    let pane = Layers(given.albedo * alpha, vec3f(0.0), alpha);
    if (outside) {
        layers = both(pane, layers);
    } else {
        layers = both(layers, pane);
    }
    let bent_normal = on.right * tilt.x + on.up * tilt.y;
    s.normal = normalize(s.normal + bent_normal);
    // What clear glass mirrors is added to what is seen through it. The picture is mixed by the opacity, so it is made that much stronger
    let whole = max(layers.alpha, 0.125);
    s.albedo = layers.albedo / whole;
    let share = select(1.0, 0.25, outside);
    s.emission += mix(layers.emission, layers.emission * share, snow) / whole;
    let rough = max(snow, max(frost * 0.7, dirt * 0.6));
    s.roughness = mix(s.roughness, 0.9, rough);
    s.varnish = rough < 0.5;
    s.reflectivity = clamp(given.reflectivity, 0.5, 1.0) * (1.0 - rough) / whole;
    s.highlight *= (1.0 - 0.8 * rough) / whole;
    return Covered(s, whole);
}
