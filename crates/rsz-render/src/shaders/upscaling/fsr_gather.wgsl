// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_fsr3upscaler_accumulate.h, ffx_fsr3upscaler_reproject.h, ffx_fsr3upscaler_upsample.h,
// ffx_fsr3upscaler_sample.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the licence is in fsr.wgsl.
// The history at its new places, brought into the range of what is seen now unless it is known to be right, and the samples of this
// frame added to it.

@group(0) @binding(1) var colour_map: texture_2d<f32>;
@group(0) @binding(2) var known: texture_2d<f32>;
@group(0) @binding(3) var trust: texture_2d<f32>;
@group(0) @binding(4) var gathered: texture_2d<f32>;
@group(0) @binding(5) var flickers: texture_2d<f32>;
// of the first level the third number: the distance
@group(0) @binding(6) var changes: texture_2d<f32>;
// light, and how much longer a thin thing is kept
@group(0) @binding(7) var history_map: texture_2d<f32>;
@group(0) @binding(8) var exposure_map: texture_2d<f32>;
@group(0) @binding(9) var smooth_sampler: sampler;
@group(0) @binding(10) var result: texture_storage_2d<rgba16float, write>;

const PI = 3.14159265359;
const KEPT_FROM = 1.0;
const KEPT_MOST = 2.0;
// the mean weight of a sample in a frame
const MEAN_WEIGHT = 0.74 / 16.0;

fn ycocg(c: vec3f) -> vec3f {
    return vec3f(0.25 * c.r + 0.5 * c.g + 0.25 * c.b, 0.5 * c.r - 0.5 * c.b, -0.25 * c.r + 0.5 * c.g - 0.25 * c.b);
}

fn rgb(c: vec3f) -> vec3f {
    return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

fn squeeze(c: vec3f) -> vec3f {
    return c / (max(max(0.0, c.r), max(c.g, c.b)) + 1.0);
}

fn release(c: vec3f) -> vec3f {
    return c / max(SMALL, 1.0 - max(c.r, max(c.g, c.b)));
}

// weights of a Lanczos filter of two lobes for the texels before, at, after and two after a place
fn lanczos(f: f32) -> vec4f {
    let x = max(abs(vec4f(1.0 + f, f, 1.0 - f, 2.0 - f)), vec4f(1e-4)) * PI;
    let half = x * 0.5;
    let weights = sin(x) / x * sin(half) / half;
    return weights / dot(weights, vec4f(1.0));
}

// about the same for the square of a distance up to 2
fn lanczos_near(distance2: f32) -> f32 {
    let x2 = min(distance2, 4.0);
    let a = 0.4 * x2 - 1.0;
    let b = 0.25 * x2 - 1.0;
    return (25.0 / 16.0 * a * a - (25.0 / 16.0 - 1.0)) * (b * b);
}

fn history_at(uv: vec2f) -> vec4f {
    // the edge of the picture is its outermost texel: the original leaves that one out
    let spot = clamp(uv * upscale.shown - 0.5, vec2f(0.0), upscale.shown - 1.0);
    let first = floor(spot);
    let across = lanczos(spot.x - first.x);
    let down = lanczos(spot.y - first.y);
    var sum = vec4f(0.0);
    var least = vec4f(LARGE);
    var most = vec4f(0.0);
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let texel = textureLoad(history_map, within(vec2i(first) + vec2i(x, y), upscale.shown), 0);
            sum += texel * (across[x + 1] * down[y + 1]);
            if (x >= 0 && x <= 1 && y >= 0 && y <= 1) {
                least = min(least, texel);
                most = max(most, texel);
            }
        }
    }
    return clamp(sum, least, most);
}

// a thin thing found in the picture drawn whose place falls into this very pixel
fn new_thin(pixel: vec2f) -> f32 {
    let ratio = upscale.drawn / upscale.shown;
    let from_ = vec2i(ceil(pixel * ratio - 0.5 + upscale.jitter));
    if (!on_screen(from_, upscale.drawn)) {
        return 0.0;
    }
    let back = floor((vec2f(from_) + 0.5 - upscale.jitter) / ratio);
    if (any(back != pixel)) {
        return 0.0;
    }
    return textureLoad(gathered, from_, 0).g;
}

@compute @workgroup_size(8, 8)
fn gather(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    if (!on_screen(pixel, upscale.shown)) {
        return;
    }
    let exposure = max(textureLoad(exposure_map, vec2i(0), 0).r, 1e-6);
    let uv = (vec2f(pixel) + 0.5) / upscale.shown;
    let moved = uv + upscale.jitter / upscale.drawn;
    let motion = textureLoad(known, within(vec2i(uv * upscale.drawn), upscale.drawn), 0).rg;
    let speed = speed_4k(motion);
    let before = uv + motion;
    let has_history = inside(before) && upscale.age > 0.5;
    let trusted = textureSampleLevel(trust, smooth_sampler, moved, 0.0);
    let reacts = trusted.r;
    let was_hidden = trusted.g;
    let changed = trusted.b;
    let count = trusted.a * select(0.0, 1.0, round(trusted.a * 100.0) > 1.0);
    let flickering = textureSampleLevel(flickers, smooth_sampler, uv, 0.0).r;
    let far = textureSampleLevel(changes, smooth_sampler, moved, 0.0).b;

    // the history
    var history = vec3f(0.0);
    var kept = 0.0;
    if (has_history) {
        let found = history_at(before);
        history = ycocg(found.rgb * exposure);
        kept = found.a;
    }

    // thin things
    let fading = max(changed, max(reacts, was_hidden));
    kept = max(0.0, kept - fading * KEPT_MOST);
    let keeps = saturate(kept - KEPT_FROM);
    kept = min(kept + new_thin(vec2f(pixel)) * (1.0 - reacts), KEPT_MOST);
    kept = max(0.0, kept - 0.1 / upscale.phases * (1.0 - fading));
    kept *= select(0.0, 1.0, inside(uv - motion));

    // the less the weight of the history, the faster it moves
    var weight = min(count, mix(count, 0.15, saturate(speed / 0.5)));

    // the samples of this frame around the place, through a filter of two lobes; the frames together make up its slices
    let ratio = upscale.drawn / upscale.shown;
    let spot = (vec2f(pixel) + 0.5) * ratio;
    let nearest = floor(spot);
    let nearest_away = nearest + 0.5 - upscale.jitter - spot;
    let first = select(vec2i(-1), vec2i(-2), nearest_away > vec2f(0.0));
    let turned = nearest_away > vec2f(0.0);
    let fresh = count == 0.0;
    let widest = min(1.99, 1.0 / ratio.x);
    let narrowest = max(1.0, (1.0 + widest) * 0.3);
    let narrow = mix(narrowest, widest, min(min(1.0 - was_hidden * 0.5, 1.0 - changed), saturate(weight * 5.0)));
    var now = vec3f(0.0);
    var now_weight = 0.0;
    var least = vec3f(0.0);
    var most = vec3f(0.0);
    var mean = vec3f(0.0);
    var square = vec3f(0.0);
    var shares = 0.0;
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            // the row and the column farthest away come fourth and are left out
            let step = first + select(vec2i(x, y), 3 - vec2i(x, y), turned);
            let place = vec2i(nearest) + step;
            var sample = ycocg(finite(textureLoad(colour_map, within(place, upscale.drawn), 0).rgb) * exposure);
            if (fresh) {
                sample = ycocg(squeeze(rgb(sample)));
            }
            let away = nearest_away + vec2f(step);
            let distance2 = dot(away, away);
            let there = select(0.0, 1.0, on_screen(place, upscale.drawn));
            let sample_weight = lanczos_near(distance2 * narrow * narrow) * there;
            now += sample * sample_weight;
            now_weight += sample_weight;
            let share = exp(-2.3 * distance2) * there;
            mean += sample * share;
            square += sample * sample * share;
            shares += share;
            if (x == 0 && y == 0) {
                least = sample;
                most = sample;
            } else {
                least = min(least, sample);
                most = max(most, sample);
            }
        }
    }
    shares = select(1.0, shares, shares > TINY);
    mean /= shares;
    let deviation = sqrt(abs(square / shares - mean * mean));
    if (fresh) {
        now = ycocg(release(rgb(mean)));
        now_weight = 1.0;
        weight = 0.0;
    } else if (now_weight > SMALL) {
        now = clamp(now / now_weight, least, most);
        now_weight *= MEAN_WEIGHT;
    } else {
        now_weight = 0.0;
    }

    // the history within the range of the samples around, unless it is known to be right
    let strict = max(max(saturate(speed / 20.0), saturate(0.75 - far / 20.0)), max(1.0 - count, max(sqrt(reacts), changed)));
    let range = deviation * vec3f(1.7, 1.0, 1.0) * mix(3.0, 1.0, strict);
    let away = (history - mean) / max(range, vec3f(1.193e-7));
    if (length(away) > 1.0) {
        let clipped = normalize(away) * range + mean;
        history = mix(clipped, history, saturate(max(flickering, keeps) * count * (1.0 - was_hidden)));
    }

    // both together, squeezed, so that bright samples do not outweigh the others
    weight *= select(0.0, 1.0, weight > SMALL);
    weight = max(SMALL, weight + now_weight);
    let share = saturate(now_weight / weight);
    let mixed = mix(ycocg(squeeze(max(rgb(history), vec3f(0.0)))), ycocg(squeeze(rgb(now))), share);
    let light = max(release(rgb(mixed)) / exposure, vec3f(0.0));
    textureStore(result, pixel, vec4f(min(light, vec3f(LARGE)), kept));
}
