// SPDX-License-Identifier: MPL-2.0
// Rectangles with round corners, letters, pictures, lines, triangles and soft grounds, one quad each.

struct Globals {
    size: vec2f,
    encode: f32,
    unused: f32,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var letters: texture_2d<f32>;
@group(0) @binding(2) var picture: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var train: texture_2d<f32>;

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
    // the third corner of a triangle, or how far from its sides a soft ground begins
    @location(6) @interpolate(flat) third: vec4f,
}

@vertex
fn vertex(quad: Quad, @builtin(vertex_index) index: u32) -> Varying {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    // room for the smooth edge and for a shadow; letters lie on whole pixels
    let grow = select(1.0 + quad.shape.w, 0.0, quad.shape.x == 1.0);
    var low = quad.rect.xy - grow;
    var high = quad.rect.zw + grow;
    if quad.shape.x == 3.0 || quad.shape.x == 4.0 {
        // a line or a triangle, whose corners lie any way
        low = min(quad.rect.xy, quad.rect.zw);
        high = max(quad.rect.xy, quad.rect.zw);
        var reach = 1.0;
        if quad.shape.x == 3.0 {
            reach += quad.shape.y;
        } else {
            low = min(low, quad.uv.xy);
            high = max(high, quad.uv.xy);
        }
        low -= reach;
        high += reach;
    }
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
    out.third = quad.uv;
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

// the distance to a line between two points
fn segment(pixel: vec2f, a: vec2f, b: vec2f) -> f32 {
    let along = b - a;
    let share = clamp(dot(pixel - a, along) / max(dot(along, along), 1e-6), 0.0, 1.0);
    return length(pixel - a - along * share);
}

// how much of a pixel is inside of an edge of a triangle; one which isn't smooth reaches a little over its neighbour
fn within(pixel: vec2f, a: vec2f, b: vec2f, turn: f32, is_smooth: bool) -> f32 {
    let along = b - a;
    let across = vec2f(-along.y, along.x) / max(length(along), 1e-6) * turn;
    return clamp(dot(pixel - a, across) + select(1.0, 0.5, is_smooth), 0.0, 1.0);
}

// a value between two steps of the screen, so that a soft ground shows no bands
fn grain(pixel: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(floor(pixel), vec2f(0.06711056, 0.00583715)))) - 0.5;
}

@fragment
fn fragment(in: Varying) -> @location(0) vec4f {
    // all are looked up before anything is left out: a lookup in a branch has no neighbours to choose a level by
    let letter = textureSampleLevel(letters, linear_sampler, in.uv, 0.0).r;
    let photo = textureSampleLevel(picture, linear_sampler, in.uv, 0.0);
    let side = textureSample(train, linear_sampler, in.uv);
    let image = select(photo, side, in.shape.z > 0.5);
    if any(in.pixel < in.window.xy) || any(in.pixel >= in.window.zw) {
        discard;
    }
    var colour = vec4f(to_linear(in.colour.rgb), in.colour.a);
    if in.shape.x == 1.0 {
        // thin letters look too thin when they are blended in linear light
        colour.a *= pow(letter, 0.8);
    } else if in.shape.x == 3.0 {
        colour.a *= clamp(0.5 + in.shape.y - segment(in.pixel, in.rect.xy, in.rect.zw), 0.0, 1.0);
    } else if in.shape.x == 4.0 {
        let a = in.rect.xy;
        let b = in.rect.zw;
        let c = in.third.xy;
        let one = b - a;
        let other = c - a;
        let turn = select(-1.0, 1.0, one.x * other.y - one.y * other.x > 0.0);
        let edges = u32(in.shape.y);
        colour.a *= within(in.pixel, a, b, turn, (edges & 1u) != 0u)
            * within(in.pixel, b, c, turn, (edges & 2u) != 0u)
            * within(in.pixel, c, a, turn, (edges & 4u) != 0u);
    } else if in.shape.x == 5.0 {
        let inside = vec4f(in.pixel - in.rect.xy, in.rect.zw - in.pixel);
        // to the left, the top, the right and the bottom
        let share = clamp(inside / max(in.third, vec4f(0.5)), vec4f(0.0), vec4f(1.0));
        // how far out it is, so that the corners are round and nothing of it looks like a box
        let away = 1.0 - min(share.xy, share.zw);
        let soft = 1.0 - min(length(away), 1.0);
        colour.a *= soft * soft * soft * (soft * (soft * 6.0 - 15.0) + 10.0);
        colour.a = clamp(colour.a + grain(in.pixel) / 170.0 * step(0.002, colour.a), 0.0, 1.0);
        if globals.encode < 0.5 {
            // blended in linear light a dark ground would hardly be seen over snow
            colour.a = 1.0 - pow(1.0 - colour.a, 2.2);
        }
    } else {
        let distance = edge(in.pixel, in.rect, in.shape.y);
        if in.shape.w > 0.0 {
            let share = clamp(0.5 - distance / (2.0 * in.shape.w), 0.0, 1.0);
            colour.a *= share * share;
        } else {
            colour.a *= clamp(0.5 - distance, 0.0, 1.0);
            if in.shape.z > 0.0 && in.shape.x == 0.0 {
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
