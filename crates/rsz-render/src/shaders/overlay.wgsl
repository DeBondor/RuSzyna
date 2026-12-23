// SPDX-License-Identifier: MPL-2.0
// Rectangles, pictures, lines and letters over the picture.

override ENCODE: bool = false;

struct Canvas {
    // 2 over the width and the height; brightness; -1 when the bottom row comes first
    scale: vec4f,
}

@group(0) @binding(0) var<uniform> canvas: Canvas;
@group(0) @binding(1) var letters: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;
@group(1) @binding(0) var picture: texture_2d<f32>;

struct Quad {
    // left, top, right, bottom in pixels
    @location(0) rect: vec4f,
    @location(1) uv: vec4f,
    // linear, not multiplied by its opacity
    @location(2) colour: vec4f,
    // what is outside of it isn't drawn
    @location(3) clip: vec4f,
    // middle x and y the quad is turned around, cosine and sine
    @location(4) turn: vec4f,
    // kind, radius of the corners, thickness of the outline or 0, steps of the field of the letters in a pixel
    @location(5) shape: vec4f,
}

struct Shown {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    // from the middle of the quad, before it is turned
    @location(1) at: vec2f,
    @location(2) @interpolate(flat) half_size: vec2f,
    @location(3) @interpolate(flat) colour: vec4f,
    @location(4) @interpolate(flat) window: vec4f,
    @location(5) @interpolate(flat) shape: vec4f,
    @location(6) place: vec2f,
}

@vertex
fn vs_quad(quad: Quad, @builtin(vertex_index) index: u32) -> Shown {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    // a pixel more on each side, for soft edges
    let grow = select(1.0, 0.0, quad.shape.x > 0.5);
    let middle = (quad.rect.xy + quad.rect.zw) * 0.5;
    let half_size = (quad.rect.zw - quad.rect.xy) * 0.5;
    let at = (corner * 2.0 - 1.0) * (half_size + grow);
    let from_centre = middle + at - quad.turn.xy;
    let place = quad.turn.xy + vec2f(from_centre.x * quad.turn.z - from_centre.y * quad.turn.w,
                                     from_centre.x * quad.turn.w + from_centre.y * quad.turn.z);
    var out: Shown;
    out.place = place;
    out.clip = vec4f(place.x * canvas.scale.x - 1.0, (1.0 - place.y * canvas.scale.y) * canvas.scale.w, 0.0, 1.0);
    out.uv = mix(quad.uv.xy, quad.uv.zw, corner);
    out.at = at;
    out.half_size = half_size;
    out.colour = quad.colour;
    out.window = quad.clip;
    out.shape = quad.shape;
    return out;
}

@fragment
fn fs_quad(in: Shown) -> @location(0) vec4f {
    let letter = textureSampleLevel(letters, smooth_sampler, in.uv, 0.0).r;
    let image = textureSample(picture, smooth_sampler, in.uv);
    if (any(in.place < in.window.xy) || any(in.place >= in.window.zw)) {
        discard;
    }
    var colour = in.colour;
    if (in.shape.x > 1.5) {
        colour *= image;
    } else if (in.shape.x > 0.5) {
        // the letters are kept as the distance to their edge, so they are sharp at any size
        colour.a *= clamp((letter - 0.5) * in.shape.w + 0.5, 0.0, 1.0);
    } else {
        let radius = min(in.shape.y, min(in.half_size.x, in.half_size.y));
        let corner = abs(in.at) - in.half_size + radius;
        var distance = length(max(corner, vec2f(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
        if (in.shape.z > 0.0) {
            distance = abs(distance + in.shape.z * 0.5) - in.shape.z * 0.5;
        }
        colour.a *= clamp(0.5 - distance, 0.0, 1.0);
    }
    var rgb = colour.rgb * canvas.scale.z;
    if (ENCODE) {
        rgb = select(1.055 * pow(max(rgb, vec3f(0.0031308)), vec3f(1.0 / 2.4)) - 0.055, rgb * 12.92, rgb <= vec3f(0.0031308));
    }
    return vec4f(rgb, colour.a);
}
