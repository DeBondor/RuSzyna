// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/mat_rain_windscreen.frag in what it shows
// The glass of a cab with drops that follow the rain, and nothing more.

// drops on the glass of a cab: each lives in a cell for a while, grows and falls. rg: tilt, b: how much of a drop is here
fn drops(uv: vec2f, grid: f32) -> vec3f {
    var result = vec3f(0.0);
    let rain = clamp(frame.weather.x, 0.0, 1.0);
    if (rain <= 0.0) {
        return result;
    }
    for (var layer = 0u; layer < 2u; layer++) {
        let p = uv * grid * (1.0 + f32(layer) * 1.3) + f32(layer) * 17.3;
        let cell = floor(p);
        let random = hash2(cell);
        let life = frame.time.x * (0.10 + 0.15 * random.x) + random.y * 7.0;
        let more = hash2(cell + floor(life) * 3.7);
        if (more.x > rain * 0.85) {
            continue;
        }
        let age = fract(life);
        let radius = (0.18 + 0.24 * more.y) * smoothstep(0.0, 0.08, age) * (1.0 - smoothstep(0.85, 1.0, age));
        let centre = 0.3 + 0.4 * hash2(cell + 9.1 + floor(life)) - vec2f(0.0, 0.15 * smoothstep(0.7, 1.0, age));
        let offset = (fract(p) - centre) / max(radius, 1e-3);
        let r2 = dot(offset, offset);
        if (r2 < 1.0) {
            result = vec3f(offset, smoothstep(1.0, 0.8, r2));
        }
    }
    return result;
}

// how alike the texture lies along both of its axes on the surface: 1 is as long as wide. Nearer to 0 it is drawn out, as on the seal round
// a pane, where drops would be long bars
fn evenness(spot: Spot) -> f32 {
    let place = vec3f(dot(spot.place_dx, spot.place_dx), dot(spot.place_dx, spot.place_dy), dot(spot.place_dy, spot.place_dy));
    let on = vec3f(dot(spot.uv_dx, spot.uv_dx), dot(spot.uv_dx, spot.uv_dy), dot(spot.uv_dy, spot.uv_dy));
    let both = on.x * place.z - 2.0 * on.y * place.y + on.z * place.x;
    let areas = (on.x * on.z - on.y * on.y) * (place.x * place.z - place.y * place.y);
    return 4.0 * max(areas, 0.0) / max(both * both, 1e-30);
}

// the glass with what is on it and its opacity; `alpha` is that of its texture
fn plain_glass(given: Surface, spot: Spot, alpha: f32) -> Covered {
    var s = given;
    var cover = alpha;
    s.varnish = true;
    s.reflectivity = max(s.reflectivity, 0.5);
    var drop = drops(spot.uv, max(material.special.x, 4.0));
    if (drop.z > 0.0) {
        // whole up to some seven times as long as wide, none from fourteen times on
        drop *= smoothstep(0.02, 0.08, evenness(spot));
        let tilt = length(drop.xy);
        s.normal = normalize(s.normal + (spot.tangent * drop.x + spot.across * drop.y) * 0.8);
        // a bright rim round a clear middle, which shows the sky upside down
        let rim = smoothstep(0.45, 0.95, tilt);
        cover = max(cover, drop.z * mix(0.22, 0.75, rim));
        s.albedo = mix(s.albedo, vec3f(0.35), drop.z);
    }
    return Covered(s, max(cover, 0.12 * clamp(frame.weather.x, 0.0, 1.0)));
}
