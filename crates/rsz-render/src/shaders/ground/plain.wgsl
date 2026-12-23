// SPDX-License-Identifier: MPL-2.0
// Water and snow on things in the open, by the weather alone: no depth, and the same everywhere but for the noise.

fn plain_cover(given: Surface, spot: Spot) -> Surface {
    var s = given;
    let open = !s.inside && !s.sunless && (spot.features & (WATER | WIPED)) == 0u;
    let wetness = frame.weather.z;
    let snow = frame.weather.w;
    if (open && (wetness > 0.01 || snow > 0.01)) {
        let ground = s.place + frame.anchor.xyz;
        let up = s.normal.y;
        let spread = textureSampleGrad(noise_map, noise_sampler, ground.xz / 16.0, spot.place_dx.xz / 16.0,
                                       spot.place_dy.xz / 16.0);
        var covered = 0.0;
        if (snow > 0.01) {
            let level = 1.0 - snow * 1.25;
            covered = smoothstep(0.25, 0.6, up) * smoothstep(level - 0.15, level + 0.15, spread.r * 0.6 + spread.g * 0.4);
            s.albedo = mix(s.albedo, vec3f(0.80, 0.84, 0.90), covered);
            s.normal = normalize(mix(s.normal, s.flat_normal, covered * 0.7));
            s.roughness = mix(s.roughness, 0.75, covered);
            s.specularity = mix(s.specularity, 0.35, covered);
            s.reflectivity *= 1.0 - covered;
            s.metal *= 1.0 - covered;
            s.highlight = mix(s.highlight, 0.5, covered);
        }
        let wet = wetness * (1.0 - covered) * mix(0.35, 1.0, smoothstep(-0.2, 0.6, up));
        if (wet > 0.001) {
            // the water soaks into what isn't metal and darkens it, and lies in the hollows of level ground
            s.albedo *= mix(1.0, 0.62, wet * (1.0 - s.metal) * 0.8);
            let puddle = smoothstep(0.97, 0.995, s.flat_normal.y) * smoothstep(0.62 - 0.2 * wetness, 0.72, spread.r) * wet;
            s.normal = normalize(mix(s.normal, s.flat_normal, puddle));
            s.roughness = mix(s.roughness, min(s.roughness, mix(0.25, 0.06, puddle)), wet * 0.85);
            s.specularity = mix(s.specularity, max(s.specularity, 0.5), wet);
            s.reflectivity = mix(s.reflectivity, max(s.reflectivity, mix(0.25, 0.9, puddle)), wet * 0.8);
            s.highlight = max(s.highlight, wet * 0.5);
            s.matte_surface = s.matte_surface && wet < 0.05;
        }
    }
    return s;
}
