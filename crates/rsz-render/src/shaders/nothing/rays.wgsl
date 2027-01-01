// SPDX-License-Identifier: MPL-2.0
// In the place of rays/surface.wgsl for devices made without ray queries (`GpuOptions::rays`): the same functions, which give nothing.

fn ray_roughest() -> f32 {
    return -1.0;
}

fn ray_reflection(place: vec3f, flat_normal: vec3f, direction: vec3f, roughness: f32) -> vec4f {
    return vec4f(0.0);
}
