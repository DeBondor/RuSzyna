// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/mat_normalmap_specgloss.frag
// Dust and snow on the parts of the overhead lines, as shaders/dust/amount.wgsl works them out.

const LINE_PART = 1048576u;
// in the place of a height: no pole is near, and nothing lies on the part
const NO_RAILS = -1e5;

// the height of a part of a line over its rails comes in the place of its texture, which it has none of
fn dusty(given: Surface, spot: Spot) -> Surface {
    var s = given;
    // before anything is asked of the single pixel, as steps to the next pixels have to be
    let bend = length(fwidth(given.normal)) / max(length(abs(spot.place_dx) + abs(spot.place_dy)), 1e-4);
    if ((spot.features & LINE_PART) == 0u) {
        return s;
    }
    let height = spot.uv.x;
    if (height < NO_RAILS) {
        return s;
    }
    let dust = dust_amount(s.place, s.normal, height);
    let snow = line_snow_amount(s.place, s.normal, height, bend);
    s.albedo = mix(mix(s.albedo, line_dust.colour.rgb, dust), line_dust.snow_colour.rgb, snow);
    let gloss = (1.0 - dust * line_dust.params2.x) * (1.0 - snow * line_dust.snow_params2.x);
    s.roughness = 1.0 - (1.0 - s.roughness) * gloss;
    s.specularity *= 1.0 - snow * line_dust.snow_params2.x;
    s.metal *= (1.0 - dust * line_dust.params2.y) * (1.0 - snow * line_dust.snow_params2.y);
    s.reflectivity *= (1.0 - dust * line_dust.params2.z) * (1.0 - snow * line_dust.snow_params2.z);
    return s;
}
