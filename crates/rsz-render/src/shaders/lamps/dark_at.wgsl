// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/sky_occlusion.glsl
// What the pictures of the dark places tell of a place: for the surfaces and for the air.

// a place this far under the top of what stands over it is under it, wholly so this much farther; the share of the sky near a ceiling is
// that so far below it; half of the height the edge of the sun is soft over
const DARK_START = 0.75;
const DARK_SPAN = 1.0;
const DARK_BELOW_CEILING = 2.5;
const DARK_SUN_SOFTNESS = 0.6;
const DARK_NO_CEILING = 5000.0;

// share of the light of the sky and of the sun which gets into a tunnel or a hall. `origin`, `reach`: the numbers of the pictures
fn dark_at(maps: texture_2d_array<f32>, around: sampler, origin: vec4f, reach: vec4f, place: vec3f, normal: vec3f) -> vec2f {
    if (reach.w <= 0.0) {
        return vec2f(1.0);
    }
    let away = max(abs(place.x), abs(place.z));
    let fade = clamp((away - reach.y) * reach.z, 0.0, 1.0);
    if (fade >= 1.0) {
        return vec2f(1.0);
    }
    let size = origin.w;
    // a wall looks at the ground before it, not at the roof over it
    let point = place + normal * (0.75 / (origin.z * size));
    let spot = (point.xz + origin.xy) * origin.z * size - 0.5;
    let base = floor(spot);
    let f = spot - base;
    // the texels in the order of a gather
    let weights = vec4f((1.0 - f.x) * f.y, f.x * f.y, f.x * (1.0 - f.y), (1.0 - f.x) * (1.0 - f.y));
    let uv = (base + 1.0) / size;
    let tops = textureGather(0, maps, around, uv, 0);
    let height = vec4f(point.y + reach.x);
    let open = textureGather(0, maps, around, uv, 1);
    let depth = clamp((tops - height - DARK_START) / DARK_SPAN, vec4f(0.0), vec4f(1.0));
    if (all(depth <= vec4f(0.0))) {
        return vec2f(mix(dot(open, weights), 1.0, fade), 1.0);
    }
    let ceilings = textureGather(1, maps, around, uv, 0);
    let sunny = textureGather(2, maps, around, uv, 0);
    let deeps = textureGather(3, maps, around, uv, 0);
    let skynear = textureGather(1, maps, around, uv, 1);
    let skydeep = textureGather(2, maps, around, uv, 1);
    // under something only where a ceiling is over the place; without one it is taken as at the top, in the open
    let cover = depth * step(ceilings, vec4f(DARK_NO_CEILING)) * clamp(ceilings - height + 1.0, vec4f(0.0), vec4f(1.0));
    let up = clamp((height - deeps) / max(ceilings - DARK_BELOW_CEILING - deeps, vec4f(1e-3)), vec4f(0.0), vec4f(1.0));
    let sky = mix(open, mix(skydeep, skynear, up), cover);
    let below = smoothstep(vec4f(-DARK_SUN_SOFTNESS), vec4f(DARK_SUN_SOFTNESS), sunny - height);
    let sun = mix(vec4f(1.0), below, cover);
    // A texel which is solid at this height, such as the wall of the hall, tells nothing of a place beside it, as long as another one does. The
    // original takes it for open, which leaves bright dots at the foot of each wall
    var shares = weights * (1.0 - (depth - cover));
    let sum = dot(shares, vec4f(1.0));
    shares = select(weights, shares / max(sum, 1e-4), sum > 0.02);
    return mix(vec2f(dot(sky, shares), dot(sun, shares)), vec2f(1.0), fade);
}
