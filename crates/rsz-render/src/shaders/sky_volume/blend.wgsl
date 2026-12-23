// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/clouds_temporal.comp
// The clouds of the last frames blended into those of this one. Each finds itself where it was, by its distance, the wind and the
// move of the camera, and is held to the range of what is around it now, so that nothing leaves trails. Of a block of pixels only
// one was made in this frame; the others hold what they were given in their turn, and take a smaller share of their neighbours.

@group(3) @binding(8) var clouds_new: texture_2d<f32>;
@group(3) @binding(9) var far_new: texture_2d<f32>;
@group(3) @binding(10) var clouds_last: texture_2d<f32>;
@group(3) @binding(11) var clouds_out: texture_storage_2d<rgba16float, write>;

// share a pixel made in another frame takes of its neighbours, of the share of a pixel made in this one
const BESIDE = 0.65;

@compute @workgroup_size(8, 8)
fn blend(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= task.size.xy)) {
        return;
    }
    let texel = vec2i(id.xy);
    let size = vec2i(task.size.xy);
    var now = textureLoad(clouds_new, texel, 0);
    let hidden = now.a < 0.0;
    if (hidden) {
        now = vec4f(0.0, 0.0, 0.0, 1.0);
    }
    if (task.share.w >= 1.0) {
        textureStore(clouds_out, texel, now);
        return;
    }
    let stride = i32(max(task.part.x, 1u));
    let past = (texel + stride - vec2i(task.part.yz)) % stride;
    let fresh = all(past == vec2i(0));
    let base = texel - past;
    var low = vec4f(1e30);
    var high = vec4f(-1e30);
    var nearest = vec4f(0.0, 0.0, 0.0, 1.0);
    var nearest_far = 1e30;
    var beside = vec4f(0.0);
    var beside_count = 0.0;
    var ranged = false;
    if (!hidden) {
        for (var y = -1; y <= select(2, 1, past.y == 0); y++) {
            for (var x = -1; x <= select(2, 1, past.x == 0); x++) {
                let place = base + vec2i(x, y) * stride;
                if (any(place < vec2i(0)) || any(place >= size)) {
                    continue;
                }
                let other = textureLoad(clouds_new, place, 0);
                if (other.a < 0.0) {
                    continue;
                }
                low = min(low, other);
                high = max(high, other);
                ranged = true;
                let away = vec2f(place - texel);
                if (dot(away, away) < nearest_far) {
                    nearest_far = dot(away, away);
                    nearest = other;
                }
                if (x >= 0 && y >= 0 && x <= min(past.x, 1) && y <= min(past.y, 1)) {
                    beside += other;
                    beside_count += 1.0;
                }
            }
        }
        if (!fresh) {
            now = select(nearest, beside / max(beside_count, 1.0), beside_count > 0.0);
        }
    }
    let uv = (vec2f(texel) + 0.5) / vec2f(size);
    let direction = normalize(ray_of(uv));
    let clip = task.last * vec4f(direction * textureLoad(far_new, texel, 0).r, 1.0);
    var share = select(task.share.w * select(BESIDE, 1.0, fresh), 0.0, hidden);
    var before = now;
    let uv_before = clip.xy / max(clip.w, 1e-4) * vec2f(0.5, -0.5) + 0.5;
    if (clip.w > 0.0 && all(uv_before >= vec2f(0.0)) && all(uv_before <= vec2f(1.0))) {
        before = textureSampleLevel(clouds_last, clamp_sampler, uv_before, 0.0);
        if (ranged) {
            before = clamp(before, low, high);
        }
    } else {
        share = 1.0;
    }
    textureStore(clouds_out, texel, mix(before, now, share));
}
