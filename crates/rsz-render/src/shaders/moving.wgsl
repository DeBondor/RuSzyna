// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/mat_vat.vert
// Corners which move along a path kept in textures: animals, and people on platforms. The first and the last row of the texture
// of the places hold a header, the rows between them hold a texel for each corner and picture of the movement.

const VERTEX_ANIMATION = 8192u;

struct Movement {
    valid: bool,
    flipped: bool,
    // the pictures follow each other without gaps at the ends of rows
    dense: bool,
    size: vec2i,
    lower: vec3f,
    extent: vec3f,
    corners: i32,
    pictures: i32,
    rows: i32,
    rate: f32,
    clips: i32,
}

struct Moved {
    position: vec3f,
    last: vec3f,
    normal: vec3f,
    // the way the texture runs
    tangent: vec3f,
}

// a corner which follows bones, where it is around the camera already: `instance.now` changes nothing then. Before the matrices is a
// vector with their number; those of the last picture follow those of this one
fn bent(corner: Corner, instance: Instance) -> Moved {
    // the number of a corner counts from the first one of its page, which is taken off the place of the weights already, in 30 bits
    let first = (((instance.flags >> 2u) + corner.number) & 0x3fffffffu) * 3u;
    let pair = vec2u(bone_weights[first], bone_weights[first + 1u]);
    let joints = vec4u(pair.x & 0xffffu, pair.x >> 16u, pair.y & 0xffffu, pair.y >> 16u);
    let shares = unpack4x8unorm(bone_weights[first + 2u]);
    let start = instance.bones;
    let past = start + u32(bones[start - 1u].x) * 3u;
    var now = array<vec4f, 3>(vec4f(0.0), vec4f(0.0), vec4f(0.0));
    var last = now;
    for (var index = 0u; index < 4u; index++) {
        let share = shares[index];
        if (share <= 0.0) {
            continue;
        }
        let bone = joints[index] * 3u;
        for (var row = 0u; row < 3u; row++) {
            now[row] += bones[start + bone + row] * share;
            last[row] += bones[past + bone + row] * share;
        }
    }
    return Moved(move_point(now, corner.position), move_point(last, corner.position), turn_normal(now, corner.normal.xyz),
                 turn(now, corner.tangent.xyz));
}

fn high_bytes(texel: vec2i) -> vec4i {
    return vec4i(round(textureLoad(normal_map, texel, 0) * 255.0));
}

fn header() -> Movement {
    var m: Movement;
    let size = textureDimensions(normal_map);
    m.size = vec2i(size);
    let mark = high_bytes(vec2i(0, 0));
    // while the textures arrive they have different sizes
    m.valid = all(mark.xyz == vec3i(86, 65, 84)) && (mark.w == 1 || mark.w == 2) && size.x > 6u
        && all(size == textureDimensions(gloss_map)) && all(size == textureDimensions(detail_map));
    if (!m.valid) {
        return m;
    }
    m.flipped = mark.w == 2;
    let p1 = high_bytes(vec2i(1, 0));
    let p2 = high_bytes(vec2i(2, 0));
    let p3 = high_bytes(vec2i(3, 0));
    let p4 = high_bytes(vec2i(4, 0));
    let p5 = high_bytes(vec2i(5, 0));
    let p6 = high_bytes(vec2i(6, 0));
    m.lower = (vec3f(vec3i(p1.x, p1.z, p2.x) * 256 + vec3i(p1.y, p1.w, p2.y)) - 32768.0) * 0.001;
    m.extent = vec3f(vec3i(p2.z, p3.x, p3.z) * 256 + vec3i(p2.w, p3.y, p3.w)) * 0.001;
    m.corners = p4.x * 256 + p4.y;
    m.pictures = max(p4.z * 256 + p4.w, 1);
    m.rows = max(p5.x * 256 + p5.y, 1);
    m.rate = f32(p5.z * 256 + p5.w) * 0.01;
    m.clips = clamp(p6.x * 256 + p6.y, 1, m.pictures);
    m.dense = (p6.z & 1) != 0;
    return m;
}

fn texel_of(m: Movement, corner: i32, picture: i32) -> vec2i {
    let index = select(picture * m.rows * m.size.x, picture * m.corners, m.dense) + corner;
    let row = 1 + index / m.size.x;
    return vec2i(index % m.size.x, select(row, m.size.y - 1 - row, m.flipped));
}

fn place_at(m: Movement, texel: vec2i) -> vec3f {
    let high = round(textureLoad(normal_map, texel, 0).rgb * 255.0);
    let low = round(textureLoad(gloss_map, texel, 0).rgb * 255.0);
    return m.lower + m.extent * ((high * 256.0 + low) / 65535.0);
}

// two pictures of the movement and the share of the second
struct Moment {
    a: i32,
    b: i32,
    share: f32,
}

fn moment(m: Movement, clip: i32, length: i32, phase: f32, time: f32) -> Moment {
    let whole = f32(length);
    let at = time * m.rate * max(material.special.x, 0.0) + phase * whole;
    let picture = at - whole * floor(at / whole);
    let first = i32(floor(picture)) % length;
    return Moment(clip * length + first, clip * length + (first + 1) % length, fract(picture));
}

// where a corner is now and was in the last picture. The corner keeps its number in the length of `normal.w`
fn moved(corner: Corner, instance: Instance) -> Moved {
    var out = Moved(corner.position, corner.position, corner.normal.xyz, corner.tangent.xyz);
    if ((features_of() & VERTEX_ANIMATION) == 0u) {
        return out;
    }
    let m = header();
    let number = i32(round(abs(corner.normal.w) * 32767.0)) - 1;
    if (!m.valid || number < 0 || number >= m.corners) {
        return out;
    }
    // 1: each has a moment of its own, by its place; 0: all by the clock; below 0 the application picks the clip and the moment with
    // the turn of the model, in tenths of a degree
    let own = clamp(material.special.y, 0.0, 1.0);
    var phase = own * f32((instance.flags >> 2u) & 0x7fffu) / 32768.0;
    var pick = own * f32(instance.flags >> 17u) / 32768.0;
    if (material.special.y < -0.5) {
        let turned = degrees(atan2(instance.now[2].x, instance.now[0].x));
        let spin = fract(-turned * 10.0) * f32(m.clips);
        let slot = floor(spin);
        pick = (slot + 0.5) / f32(m.clips);
        phase = clamp((spin - slot - 0.25) * 2.0, 0.0, 1.0);
    }
    let length = max(m.pictures / m.clips, 1);
    let clip = min(i32(pick * f32(m.clips)), m.clips - 1);
    let now = moment(m, clip, length, phase, frame.time.x);
    let a = texel_of(m, number, now.a);
    let b = texel_of(m, number, now.b);
    out.position = mix(place_at(m, a), place_at(m, b), now.share);
    let normal = mix(textureLoad(detail_map, a, 0).rgb, textureLoad(detail_map, b, 0).rgb, now.share) * 2.0 - 1.0;
    if (dot(normal, normal) > 1e-6) {
        out.normal = normalize(normal);
    }
    let before = moment(m, clip, length, phase, frame.time.x - frame.time.y);
    out.last = mix(place_at(m, texel_of(m, number, before.a)), place_at(m, texel_of(m, number, before.b)), before.share);
    return out;
}
