// SPDX-License-Identifier: MPL-2.0
// Rectangles with round corners, letters and a picture, one quad each.

struct Globals {
    size: vec2f,
    encode: f32,
    unused: f32,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var letters: texture_2d<f32>;
@group(0) @binding(2) var picture: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;

struct Quad {
    @location(0) rect: vec4f,
    @location(1) uv: vec4f,
    @location(2) colour: vec4f,
    @location(3) window: vec4f,
    @location(4) shape: vec4f,
}

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) pixel: vec2f,
    @location(1) uv: vec2f,
    @location(2) @interpolate(flat) colour: vec4f,
    @location(3) @interpolate(flat) window: vec4f,
    @location(4) @interpolate(flat) shape: vec4f,
    @location(5) @interpolate(flat) rect: vec4f,
}

@vertex
fn vertex(quad: Quad, @builtin(vertex_index) index: u32) -> Varying {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    // room for the smooth edge and for a shadow; letters lie on whole pixels
    let grow = select(1.0 + quad.shape.w, 0.0, quad.shape.x == 1.0);
    let low = quad.rect.xy - grow;
    let high = quad.rect.zw + grow;
    let pixel = mix(low, high, corner);
    let size = max(quad.rect.zw - quad.rect.xy, vec2f(1e-3));
    var out: Varying;
    out.position = vec4f(pixel / globals.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    out.pixel = pixel;
    out.uv = mix(quad.uv.xy, quad.uv.zw, (pixel - quad.rect.xy) / size);
    out.colour = quad.colour;
    out.window = quad.window;
    out.shape = quad.shape;
    out.rect = quad.rect;
    return out;
}

fn to_linear(colour: vec3f) -> vec3f {
    return select(pow((colour + 0.055) / 1.055, vec3f(2.4)), colour / 12.92, colour <= vec3f(0.04045));
}

fn to_srgb(colour: vec3f) -> vec3f {
    return select(1.055 * pow(colour, vec3f(1.0 / 2.4)) - 0.055, colour * 12.92, colour <= vec3f(0.0031308));
}

// the distance to the edge of a rectangle with round corners, negative inside
fn edge(pixel: vec2f, rect: vec4f, radius: f32) -> f32 {
    let half = (rect.zw - rect.xy) * 0.5;
    let round = min(radius, min(half.x, half.y));
    let away = abs(pixel - (rect.xy + rect.zw) * 0.5) - half + round;
    return length(max(away, vec2f(0.0))) + min(max(away.x, away.y), 0.0) - round;
}

@fragment
fn fragment(in: Varying) -> @location(0) vec4f {
    // both are looked up before anything is left out: a lookup in a branch has no neighbours to choose a level by
    let letter = textureSampleLevel(letters, linear_sampler, in.uv, 0.0).r;
    let image = textureSampleLevel(picture, linear_sampler, in.uv, 0.0);
    if any(in.pixel < in.window.xy) || any(in.pixel >= in.window.zw) {
        discard;
    }
    var colour = vec4f(to_linear(in.colour.rgb), in.colour.a);
    if in.shape.x == 1.0 {
        // thin letters look too thin when they are blended in linear light
        colour.a *= pow(letter, 0.8);
    } else {
        let distance = edge(in.pixel, in.rect, in.shape.y);
        if in.shape.w > 0.0 {
            let share = clamp(0.5 - distance / (2.0 * in.shape.w), 0.0, 1.0);
            colour.a *= share * share;
        } else {
            colour.a *= clamp(0.5 - distance, 0.0, 1.0);
            if in.shape.z > 0.0 {
                colour.a *= clamp(distance + in.shape.z + 0.5, 0.0, 1.0);
            }
        }
        if in.shape.x == 2.0 {
            colour = vec4f(colour.rgb * image.rgb, colour.a * image.a);
        }
    }
    var rgb = colour.rgb;
    if globals.encode > 0.5 {
        rgb = to_srgb(rgb);
    }
    return vec4f(rgb * colour.a, colour.a);
}
