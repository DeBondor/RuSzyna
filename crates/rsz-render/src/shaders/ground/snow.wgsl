// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/snow_surface.vert, shaders/vk14/snow_surface.frag
// The surface of the snow around the camera: a grid with a corner in the middle of each cell of the map. Where the snow gets thin it
// gives way in patches to the ground, which has the same snow painted on. The bottoms of the marks are found by a search along the view.

// set for the early depth of a picture with several samples; what is cut off here goes by whole pixels
override EDGE_SAMPLES: bool = false;

@group(3) @binding(0) var drift_cells: texture_2d_array<f32>;

struct Block {
    // the first cell along x and z, cells from corner to corner
    @location(0) block: vec4u,
}

struct Sheet {
    @invariant @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    @location(1) normal: vec3f,
    // depth, exposure, 1 where there is enough of it, 1 where the ground is known
    @location(2) snow: vec4f,
    @location(3) last: vec3f,
    @location(4) tracked: f32,
}

// squares along a block
const SQUARES = 16u;

fn sheet_height(texel: vec2i, otherwise: f32) -> f32 {
    let side = i32(ground.map.x) - 1;
    let height = textureLoad(drift_cells, clamp(texel, vec2i(0), vec2i(side)), 0, 0).x;
    return select(height, otherwise, height < NO_GROUND || abs(height - otherwise) > 2.0);
}

@vertex
fn vs_sheet(@builtin(vertex_index) index: u32, part: Block) -> Sheet {
    let step = i32(part.block.z);
    let corner = vec2i(i32(index % (SQUARES + 1u)), i32(index / (SQUARES + 1u)));
    let side = i32(ground.map.x) - 1;
    let texel = min(vec2i(part.block.xy) + corner * step, vec2i(side));
    let cell = textureLoad(drift_cells, texel, 0, 0);
    let way = textureLoad(drift_cells, texel, 1, 0);
    let flat_place = (vec2f(texel) + 0.5) * ground.map.y - ground.origin.xz;
    let away = max(abs(flat_place.x), abs(flat_place.y));
    // towards the end of the map the snow sinks into the ground
    let edge = 1.0 - smoothstep(ground.map.z - ground.map.w, ground.map.z, away);
    let known = cell.x > NO_GROUND;
    let height = select(ground.origin.y - 50.0, cell.x - cell.y + cell.y * edge, known);
    let place = vec3f(flat_place.x, height - ground.origin.y, flat_place.y);

    let span = 2.0 * ground.map.y * f32(step);
    let east = sheet_height(texel + vec2i(step, 0), cell.x) - sheet_height(texel - vec2i(step, 0), cell.x);
    let north = sheet_height(texel + vec2i(0, step), cell.x) - sheet_height(texel - vec2i(0, step), cell.x);
    // thin snow is left to the ground, the farther the more, so that the two don't fight for the depth
    let least = 0.04 + length(flat_place) * 0.0006;

    var out: Sheet;
    let there = on_globe(place);
    out.clip = frame.clip * vec4f(there, 1.0);
    out.place = there;
    out.normal = vec3f(-east / span, 1.0, -north / span);
    out.snow = vec4f(cell.y, cell.w, select(0.0, 1.0, known && cell.y * edge > least), select(0.0, 1.0, known));
    out.last = (frame.last_clip * vec4f(on_globe(place + frame.camera_move.xyz), 1.0)).xyw;
    out.tracked = select(0.0, 1.0, way.x < NO_CEILING);
    return out;
}

// whether a pixel of the sheet is there. The sheet does not hang from a roof to the ground beside the house: a triangle over a step
// of the scenery, which is as steep as no snow, is left out
fn sheet_there(in: Sheet, dx: vec3f, dy: vec3f, spot: Spot, stable: vec3f) -> bool {
    let across = cross(dy, dx);
    let steep = abs(across.y) < 0.6 * length(across);
    let edge = ground_noise(stable.xz, 16.0, spot).b;
    return in.snow.w > 0.999 && !steep && in.snow.z >= 0.35 + 0.3 * edge && in.snow.x >= 0.05 + 0.08 * edge;
}

fn sheet_spot(in: Sheet, dx: vec3f, dy: vec3f) -> Spot {
    let w = dot(vec3f(frame.steady_clip[0].w, frame.steady_clip[1].w, frame.steady_clip[2].w), in.place);
    return Spot(in.clip.xy, length(in.place), w, in.place.xz, dx.xz, dy.xz, dx, dy, vec3f(1.0, 0.0, 0.0), vec3f(0.0, 0.0, -1.0), 0u);
}

// how far under the surface the bottom is at a place, and what lies over it
fn sunk(place: vec2f, depth: f32) -> f32 {
    return depth - marked_depth(depth, snow_marks(place));
}

fn sheet(in: Sheet) -> Shaded {
    let dx = dpdx(in.place);
    let dy = dpdy(in.place);
    let spot = sheet_spot(in, dx, dy);
    let anchor = frame.anchor.xyz;
    if (!sheet_there(in, dx, dy, spot, in.place + anchor)) {
        discard;
    }
    let depth = in.snow.x;
    let view = in.place / max(spot.far, 1e-4);
    var place = in.place;
    var down = 0.0;
    let marked = ground.marks.w > 0.0 && max(abs(place.x), abs(place.z)) < ground.marks.w;
    if (marked) {
        down = sunk(place.xz, depth);
        let steps = i32(ground.marks_more.y);
        if (steps > 0 && spot.far < 25.0 && view.y < -0.04) {
            // into the snow until the bottom is met, at most half a metre deep
            let deepest = min(depth, 0.5);
            let stride = deepest / f32(steps);
            var before = 0.0;
            var gap = -down;
            for (var index = 1; index <= steps; index++) {
                let level = stride * f32(index);
                let there = place.xz + view.xz * (level / -view.y);
                let floor_there = sunk(there, depth);
                let now = level - floor_there;
                if (now >= 0.0) {
                    let part = clamp(-gap / max(now - gap, 1e-5), 0.0, 1.0);
                    before += stride * part;
                    break;
                }
                before = level;
                gap = now;
            }
            // where nothing is sunk the first step ends at the surface
            if (down > 0.0 || before > stride * 0.02) {
                let hit = place + view * (before / -view.y);
                let fade = 1.0 - smoothstep(18.0, 25.0, spot.far);
                place = mix(place, hit, fade);
                down = max(sunk(place.xz, depth), 0.0);
            }
        }
        // cleared to the ground, which is drawn already
        if (depth - down < 0.012) {
            discard;
        }
    }
    let stable = place + anchor;
    let pixel = length(dx) + length(dy);

    var s: Surface;
    s.place = place;
    s.normal = normalize(in.normal);
    if (marked) {
        let step = max(ground.marks_more.x, pixel * 0.5);
        let east = sunk(place.xz + vec2f(step, 0.0), depth) - sunk(place.xz - vec2f(step, 0.0), depth);
        let north = sunk(place.xz + vec2f(0.0, step), depth) - sunk(place.xz - vec2f(0.0, step), depth);
        let slope = clamp(vec2f(east, north) / (2.0 * step), vec2f(-2.0), vec2f(2.0));
        s.normal = normalize(s.normal + vec3f(slope.x, 0.0, slope.y));
    }
    s.flat_normal = s.normal;
    s.albedo = vec3f(0.8);
    s.roughness = 0.6;
    s.occlusion = 1.0;
    s.highlight = 1.0;
    s = snow_look(s, 1.0, in.snow.y, in.tracked, pixel, stable, spot);
    if (down > 0.0) {
        // pressed snow is a little darker, and less light gets into a hole
        let hole = smoothstep(0.0, 0.12, down);
        s.albedo *= 1.0 - 0.12 * hole;
        s.occlusion = 1.0 - 0.35 * hole;
        // the sun doesn't shine into holes: with its part of the normal gone it adds nothing
        let sun = frame.key_direction.xyz;
        if (sun.y > 0.02 && frame.key_direction.w > 0.0 && spot.far < 25.0) {
            var hidden = 0.0;
            for (var index = 1; index <= 6; index++) {
                let up = down * f32(index) / 6.0;
                let there = place.xz + sun.xz * (min(up / sun.y, 1.0));
                hidden = max(hidden, (down - up) - sunk(there, depth));
            }
            let shaded = smoothstep(0.004, 0.02, hidden) * (1.0 - smoothstep(18.0, 25.0, spot.far));
            s.normal = normalize(s.normal - sun * (max(dot(s.normal, sun), 0.0) * shaded));
        }
    }
    if (ground.water.z > 0.01 || ground.water.x > 0.3) {
        // rain and glaze on old snow
        let shine = clamp(max(ground.water.z, ground.water.x - 0.3), 0.0, 1.0);
        s.roughness = mix(s.roughness, 0.25, shine * 0.7);
        s.reflectivity = mix(s.reflectivity, 0.25, shine * 0.6);
    }
    if (WITH_OCCLUSION) {
        s.occlusion *= scene_occlusion(s, spot);
    }
    s.roughness = steady_roughness(dpdx(s.normal), dpdy(s.normal), s.roughness);
    let colour = shade(s, in.clip.xy, spot.depth);
    return Shaded(vec4f(through_air(colour, in.place), 1.0), s.normal, s.roughness, s.albedo);
}

fn drawn_sheet(in: Sheet, shaded: Shaded) -> Drawn {
    return drawn(shaded, in.place, in.last, 0.0);
}

@fragment
fn fs_sheet(in: Sheet) -> Drawn {
    return drawn_sheet(in, sheet(in));
}

@fragment
fn fs_sheet_normals(in: Sheet) -> DrawnNormals {
    let shaded = sheet(in);
    return with_normals(drawn_sheet(in, shaded), shaded);
}

@fragment
fn fs_sheet_surface(in: Sheet) -> DrawnSurface {
    let shaded = sheet(in);
    return with_surface(drawn_sheet(in, shaded), shaded);
}

@fragment
fn fs_sheet_depth(in: Sheet) {
    let dx = dpdx(in.place);
    let dy = dpdy(in.place);
    if (!sheet_there(in, dx, dy, sheet_spot(in, dx, dy), in.place + frame.anchor.xyz)) {
        discard;
    }
    // the marks are left to the picture, which looks for their bottom and lets the ground through where it is bare
    let steps = i32(ground.marks_more.y);
    if (ground.marks.w > 0.0 && max(abs(in.place.x), abs(in.place.z)) < ground.marks.w) {
        let down = max(-normalize(in.place).y, 0.04);
        let along = normalize(in.place).xz * (min(in.snow.x, 0.5) / down);
        for (var index = 0; index <= steps; index++) {
            if (sunk(in.place.xz + along * (f32(index) / f32(max(steps, 1))), in.snow.x) > 0.0) {
                discard;
            }
        }
    }
}
