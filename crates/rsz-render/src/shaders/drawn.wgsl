// SPDX-License-Identifier: MPL-2.0
// What the opaque things of the scene write into its pictures. A program has an entry for each kind of `Surfaces` (pipelines.rs):
// `fs_x`, `fs_x_normals`, `fs_x_surface`.

struct Drawn {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
}

struct DrawnNormals {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
    // normal, roughness
    @location(3) normal: vec4f,
}

struct DrawnSurface {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
    // normal, roughness
    @location(3) normal: vec4f,
    @location(4) albedo: vec4f,
}

struct Shaded {
    colour: vec4f,
    normal: vec3f,
    roughness: f32,
    albedo: vec3f,
}

// `last`: x, y and w of the clip space of the last picture
fn drawn(shaded: Shaded, place: vec3f, last: vec3f, reactive: f32) -> Drawn {
    return Drawn(vec4f(min(shaded.colour.rgb, vec3f(60000.0)), shaded.colour.a),
                 movement(frame.steady_clip * vec4f(place, 1.0), last), reactive);
}

fn with_normals(plain: Drawn, shaded: Shaded) -> DrawnNormals {
    return DrawnNormals(plain.colour, plain.motion, plain.reactive, vec4f(shaded.normal * 0.5 + 0.5, shaded.roughness));
}

fn with_surface(plain: Drawn, shaded: Shaded) -> DrawnSurface {
    return DrawnSurface(plain.colour, plain.motion, plain.reactive, vec4f(shaded.normal * 0.5 + 0.5, shaded.roughness),
                        vec4f(shaded.albedo, 1.0));
}
