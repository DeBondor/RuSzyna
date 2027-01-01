// SPDX-License-Identifier: MPL-2.0
//! What the programs of the scene get for a frame: its numbers, its pictures and the group they are bound in.

use super::*;

impl Renderer {
    /// What the shaders know about the frame, but for the shares of the light which gets under a roof.
    pub(super) fn numbers(
        &mut self,
        look: &Look<'_>,
        light: &SkyLight,
        clear: &crate::sky::atmosphere::ClearSky,
        bodies: &Bodies,
        maps: &Maps,
    ) -> FrameData {
        let (frame, settings) = (look.frame, look.settings);
        let wind = if frame.weather.wind.is_finite() {
            frame.weather.wind.clamp_length_max(40.0)
        } else {
            Vec2::ZERO
        };
        self.cloud_drift -= DVec3::new(f64::from(wind.x) * 1.5 + 4.0, 0.0, f64::from(wind.y) * 1.5 + 2.0)
            * f64::from(look.elapsed);

        let mut data: FrameData = bytemuck::Zeroable::zeroed();
        data.look(&look.view, &look.last_clip, look.moved, look.drawn);
        data.weather(frame, look.camera.position, self.cloud_drift, 18.0);
        data.sky(light, clear, bodies, frame.sky.overcast);
        data.shadows(maps.sun(), maps.lamps(), settings.shadow_size);
        let (width, height) = (look.drawn.0 as f32, look.drawn.1 as f32);
        let bias = if self.effects.upscaling.jitter_length(look.drawn, look.shown) > 0 {
            (width / look.shown.0 as f32).log2()
        } else {
            0.0
        };
        data.time = Vec4::new(
            frame.time.rem_euclid(4096.0) as f32,
            look.went,
            (look.number % 4096) as f32,
            bias,
        );
        data.shade.z = 1.0;
        data.shade.w = if settings.bloom { BLOOM_SHARE } else { 0.0 };
        data.clouds.w = crate::sky_volume::beams(settings, &data, &self.collector.lamps) as f32;
        let (slice_scale, slice_offset) = lights::slices();
        let [columns, rows, _] = lights::CLUSTERS;
        data.clusters = Vec4::new(
            columns as f32 / width,
            rows as f32 / height,
            slice_scale,
            slice_offset,
        );
        // frames which are blended look at other places of the ways each time
        let phase = if self.effects.upscaling.jitter_length(look.drawn, look.shown) > 0 {
            (look.number % 64) as f32 * 0.618_034 % 1.0
        } else {
            0.0
        };
        data.contact = crate::contact::numbers(look.gpu, &settings.contact, phase);
        data.screen_white = self.effects.picture.colours_back();
        data.misc.x = look.camera.near;
        // the finest level of the copy of the picture drops and reflections may read
        data.lens.z = f32::from(u8::from(!look.settings.sharp_copies));
        data.misc.w = MAP_LEVELS as f32;
        for (on, flag) in [
            (settings.reflections, uniforms::FLAG_REFLECTIONS),
            (settings.parallax, uniforms::FLAG_PARALLAX),
            (settings.clouds, uniforms::FLAG_CLOUDS),
            (settings.auto_exposure, uniforms::FLAG_AUTO_EXPOSURE),
            (settings.soft_shadows, uniforms::FLAG_SOFT_SHADOWS),
        ] {
            data.flags[0] |= if on { flag } else { 0 };
        }
        data
    }

    pub(super) fn size_canvases(&mut self, drawn: (u32, u32), shown: (u32, u32)) {
        let shape = self.pipelines.shape;
        let scaled = self.effects.upscaling.works(drawn, shown);
        let fits = |canvases: &Canvases| canvases.fit(drawn, shown, shape, scaled);
        if !self.canvases.as_ref().is_some_and(fits) {
            // the old ones go first
            self.canvases = None;
            self.canvases = Some(Canvases::new(&self.gpu, drawn, shown, shape, scaled));
        }
        // with several samples the early depth goes into a picture of its own with one, which is drawn anew only when all pictures are put
        // together at the end
        let needs = &self.needs;
        let anew = !needs.split() || needs.all_moves || scaled || shape.surfaces > Surfaces::None;
        let lends = needs.early_depth && shape.samples > 1 && !anew;
        self.kept.size(&self.gpu, drawn, needs, lends);
    }

    pub(super) fn size_shadows(&mut self, layers: u32, size: u32) {
        let now = &self.shadow_texture;
        if layers > 0 && (now.size != size || (now.layers.len() as u32) < layers) {
            // the old maps go first: they are the largest things of the renderer
            self.shadow_texture = shadow_texture(&self.gpu.device, 16, 1);
            self.shadow_texture = shadow_texture(&self.gpu.device, size, layers);
        }
    }

    pub(super) fn frame_group(
        &self,
        shadows: &wgpu::TextureView,
        sky_map: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        fn buffer(binding: u32, growing: &Growing) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: growing.buffer.as_entire_binding(),
            }
        }
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let sampler = |binding, sampler| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Sampler(sampler),
        };
        self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &self.layouts.frame,
            entries: &[
                buffer(0, &self.buffers.frame),
                buffer(1, &self.buffers.instances),
                buffer(2, &self.buffers.lamps),
                buffer(3, &self.buffers.clusters),
                view(4, shadows),
                sampler(5, &self.shadow_sampler),
                view(6, sky_map),
                sampler(7, &self.sky.sampler),
                buffer(8, &self.buffers.bones),
                view(9, &self.post.exposure),
                view(10, &self.sky.noise),
                sampler(11, &self.sky.noise_sampler),
                view(12, &self.sky.table_view),
                buffer(13, &self.buffers.order),
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: self.resources.weights.buffer().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: self.resources.sways.buffer().as_entire_binding(),
                },
                view(16, &self.light_pictures.view),
            ],
        })
    }
}
