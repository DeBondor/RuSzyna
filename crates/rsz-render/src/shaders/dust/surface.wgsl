// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/common/mat_normalmap_specgloss.frag
// Dust and snow on the parts of the overhead lines, as shaders/dust/amount.wgsl works them out.

const LINE_PART = 1048576u;
// in the place of a height: no pole is near, and nothing lies on the part
const NO_RAILS = -1e5;

// a part made in code has its height over the rails in the place of its texture, which it has none of; of a model the thing has the
// rails (`rail_bits` in dust/mod.rs), or there are none and its material alone asked for dust
fn dusty(given: Surface, spot: Spot, flags: u32) -> Surface {
    var s = given;
    // the normal of the mesh: the one of the texture changes from pixel to pixel near the camera, as on something thin
    let up = given.flat_normal;
    // before anything is asked of the single pixel, as steps to the next pixels have to be
    let bend = length(fwidth(up)) / max(length(abs(spot.place_dx) + abs(spot.place_dy)), 1e-4);
    if ((spot.features & LINE_PART) == 0u) {
        return s;
    }
    var height = spot.uv.x;
    var scale = select(0.0, 1.0, height >= NO_RAILS);
    if ((spot.features & COLOURED) == 0u) {
        let rail = flags >> 16u;
        height = select(line_dust.params.w, s.place.y - (f32(rail) - 32768.0) * 0.01, rail != 0u);
        scale = select(material.effect_b, 1.0, material.effect_b == 0.0);
    }
    let dust = dust_amount(s.place, s.normal, height, scale);
    let snow = line_snow_amount(s.place, up, height, bend, scale);
    s.albedo = mix(mix(s.albedo, line_dust.colour.rgb, dust), line_dust.snow_colour.rgb, snow);
    let gloss = (1.0 - dust * line_dust.params2.x) * (1.0 - snow * line_dust.snow_params2.x);
    s.roughness = 1.0 - (1.0 - s.roughness) * gloss;
    s.specularity *= 1.0 - snow * line_dust.snow_params2.x;
    s.metal *= (1.0 - dust * line_dust.params2.y) * (1.0 - snow * line_dust.snow_params2.y);
    s.reflectivity *= (1.0 - dust * line_dust.params2.z) * (1.0 - snow * line_dust.snow_params2.z);
    // the snow lies over the small bumps of the texture and has lumps of its own
    let thick = line_snow_height(s.place, snow);
    let step = vec2f(dpdx(thick), dpdy(thick));
    if (snow > 0.0) {
        let base = normalize(mix(s.normal, up, snow));
        let a = cross(spot.place_dy, base);
        let b = cross(base, spot.place_dx);
        let area = dot(spot.place_dx, a);
        let slope = sign(area) * (step.x * a + step.y * b);
        s.normal = select(base, normalize(abs(area) * base - slope), abs(area) > 1e-12);
    }
    return s;
}
