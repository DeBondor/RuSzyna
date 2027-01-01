// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/fog_integrate.comp; the light of a cell is summed up over
// its length after Hillaire 2015
// Fog in depth, second step: the cells added up along the view, from the camera to the far side of each slice. The light of a cell is
// taken with that of its neighbours in the picture, which evens out what is left of the point it was looked at in. Past the last slice is
// one more: all of the fog without the low clouds, for the sky, whose picture has the clouds already.

@group(3) @binding(8) var air_cells: texture_3d<f32>;
@group(3) @binding(9) var air_out: texture_storage_3d<rgba16float, write>;

fn slice_depth(slice: f32) -> f32 {
    return (task.air.fog.y + AIR_BIAS) * exp(slice / task.air.fog.z) - AIR_BIAS;
}

// share of the light behind it a cell of this length takes, and gives of its own
fn taken(extinction: f32, span: f32) -> f32 {
    let depth = extinction * span;
    if (depth < 0.001) {
        return depth * (1.0 - 0.5 * depth);
    }
    return 1.0 - exp(-depth);
}

@compute @workgroup_size(8, 8)
fn integrate(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= task.size.xy)) {
        return;
    }
    let size = vec2f(task.size.xy);
    let uv = (vec2f(id.xy) + 0.5) / size;
    let texel = 1.0 / size;
    let slices = task.size.z;
    let ray = ray_of(uv);
    let stretch = length(ray);
    let cloudy = task.air.camera.w > 0.5;
    // with snow of trains in the air all of what is below the clouds belongs to the fog, else the sky behind it would show through
    var clouds_from = -1e9;
    if (cloudy && task.snow_place.w > 0.0) {
        clouds_from = 1e9;
        for (var index = 0u; index < u32(task.air.camera.y); index++) {
            clouds_from = min(clouds_from, bounds_of(task.air.layers[index]).x);
        }
    }
    var light = vec3f(0.0);
    var through = 1.0;
    var clear_light = vec3f(0.0);
    var clear_through = 1.0;
    // the air between the camera and the first slice is that of the first slice
    var front = 0.0;
    for (var slice = 0u; slice < slices; slice++) {
        let back = slice_depth(f32(slice + 1u));
        let span = (back - front) * stretch;
        front = back;
        let extinction = textureLoad(air_cells, vec3u(id.xy, slice), 0).a;
        let w = (f32(slice) + 0.5) / f32(slices);
        let soft = 0.25 * (textureSampleLevel(air_cells, clamp_sampler, vec3f(uv + vec2f(-0.5, -0.5) * texel, w), 0.0)
            + textureSampleLevel(air_cells, clamp_sampler, vec3f(uv + vec2f(0.5, -0.5) * texel, w), 0.0)
            + textureSampleLevel(air_cells, clamp_sampler, vec3f(uv + vec2f(-0.5, 0.5) * texel, w), 0.0)
            + textureSampleLevel(air_cells, clamp_sampler, vec3f(uv + vec2f(0.5, 0.5) * texel, w), 0.0));
        // the light for its share of the way, not for a metre: thin air next to thick fog must not send the light of the fog
        let source = soft.rgb / max(soft.a, 1e-9);
        light += source * (through * taken(extinction, span));
        through *= exp(-extinction * span);
        textureStore(air_out, vec3u(id.xy, slice), vec4f(light, through));
        if (cloudy) {
            // the haze and the fog on the ground alone, with the light of the cell by their share
            let place = ray * slice_depth(f32(slice) + 0.5);
            let height = frame.anchor.w + place.y;
            var ground = frame.fog.z * exp(-frame.fog.w * max(height - frame.fog_more.x, 0.0));
            if (ground > 0.0 && task.air.fog_more.y > 0.0) {
                ground *= fog_patch(place);
            }
            var clear = min(frame.fog.x * exp(-frame.fog.y * max(height, 0.0)) + ground, extinction);
            if (cloud_height(place) < clouds_from) {
                clear = extinction;
            }
            clear_light += source * (clear_through * taken(clear, span));
            clear_through *= exp(-clear * span);
        }
    }
    if (!cloudy) {
        clear_light = light;
        clear_through = through;
    }
    textureStore(air_out, vec3u(id.xy, slices), vec4f(clear_light, clear_through));
}
