// SPDX-License-Identifier: MPL-2.0
//! The passes of a frame, as they are recorded.

use crate::batches::{Batch, Way};

use super::*;

/// Wires of a section.
pub(super) struct Wires {
    pub buffer: wgpu::Buffer,
    pub count: u32,
    pub offset: u32,
}

/// What the upscaler gets besides the pictures.
pub(super) struct UpscaleRest {
    pub shown: (u32, u32),
    pub jitter: Vec2,
    pub back: Mat4,
    pub near: f32,
    pub fov: f32,
    pub elapsed: f32,
    pub reset: bool,
}

impl Renderer {
    pub(super) fn draw_sky_map(&self, encoder: &mut wgpu::CommandEncoder, group: &wgpu::BindGroup) {
        let levels = &self.sky.map_levels;
        if let Some(first) = levels.first() {
            crate::upscale::fill(
                encoder,
                &self.pipelines.sky_map,
                group,
                first,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            );
        }
        self.post.soften(&self.gpu, encoder, levels);
    }

    pub(super) fn draw_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        count: usize,
    ) {
        let passes = self.pass_group();
        for (index, layer) in self.shadow_texture.layers.iter().enumerate().take(count) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadows"),
                depth_stencil_attachment: Some(depth_attachment(layer, 1.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_bind_group(0, group, &[]);
            pass.set_bind_group(2, &passes, &[(index * PASS) as u32]);
            if let Some(batches) = self.collector.casters.get(index) {
                self.draw_batches(&mut pass, batches, |way, _| self.pipelines.casting(way));
            }
        }
    }

    pub(super) fn draw_batches<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'_>,
        batches: &[Batch],
        pipeline: impl Fn(Way, bool) -> &'a wgpu::RenderPipeline,
    ) {
        let (mut last_way, mut last_material, mut last_model) = (None, None, None);
        for batch in batches {
            if last_way != Some((batch.way, batch.two_sided)) {
                last_way = Some((batch.way, batch.two_sided));
                pass.set_pipeline(pipeline(batch.way, batch.two_sided));
            }
            if last_material != Some(batch.material) {
                let slot = self.resources.materials.get(batch.material.index());
                let Some(group) = slot.and_then(|slot| slot.group.as_ref()) else {
                    continue;
                };
                last_material = Some(batch.material);
                pass.set_bind_group(1, group, &[]);
            }
            if last_model != Some(batch.model) {
                let buffers = if batch.way == Way::Person {
                    Some((&self.body[0], &self.body[1]))
                } else {
                    let slot = self.resources.models.get(batch.model as usize);
                    slot.and_then(|slot| slot.buffers())
                        .map(|buffers| (&buffers.vertices, &buffers.indices))
                };
                let Some((vertices, indices)) = buffers else {
                    continue;
                };
                last_model = Some(batch.model);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            }
            let indices = batch.first_index..batch.first_index + batch.index_count;
            pass.draw_indexed(indices, 0, batch.first..batch.first + batch.count);
        }
    }

    pub(super) fn draw_scene(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        wires: &[Wires],
        stars: u32,
        drops: u32,
    ) {
        let Some(canvases) = &self.canvases else { return };
        let layers = canvases.many.as_ref().unwrap_or(&canvases.one);
        let mut targets = vec![
            colour_attachment(&layers.colour),
            colour_attachment(&layers.motion),
            colour_attachment(&layers.reactive),
        ];
        if let (Some(normal), Some(albedo)) = (&layers.normal, &layers.albedo) {
            targets.extend([colour_attachment(normal), colour_attachment(albedo)]);
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(depth_attachment(&layers.depth, 0.0)),
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_bind_group(0, group, &[]);
        self.draw_batches(&mut pass, &self.collector.opaque, |way, sides| {
            self.pipelines.of(way, sides)
        });
        pass.set_pipeline(&self.pipelines.sky);
        pass.draw(0..3, 0..1);
        if stars > 0 {
            pass.set_pipeline(&self.pipelines.star);
            pass.set_vertex_buffer(0, self.sky.stars.slice(..));
            pass.draw(0..4, 0..stars);
        }
        if !wires.is_empty() {
            let passes = self.pass_group();
            pass.set_pipeline(&self.pipelines.wire);
            for section in wires {
                pass.set_bind_group(1, &passes, &[section.offset * PASS as u32]);
                pass.set_vertex_buffer(0, section.buffer.slice(..));
                pass.draw(0..4, 0..section.count);
            }
        }
        self.draw_batches(&mut pass, &self.collector.blended, |way, sides| {
            self.pipelines.of(way, sides)
        });
        if !self.collector.glows.is_empty() {
            pass.set_pipeline(&self.pipelines.glow);
            pass.set_vertex_buffer(0, self.buffers.glows.buffer.slice(..));
            pass.draw(0..4, 0..self.collector.glows.len() as u32);
        }
        if drops > 0 {
            pass.set_pipeline(&self.pipelines.drop);
            pass.draw(0..4, 0..drops);
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the end of `render`, on its own for its length"
    )]
    pub(super) fn finish(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        target: &Target<'_>,
        settings: &Settings,
        frame: &Frame<'_>,
        exposure: ExposureRules,
        beams: bool,
        rest: UpscaleRest,
    ) {
        let Some(canvases) = &self.canvases else { return };
        if let Some(many) = &canvases.many {
            self.post.resolve(&self.gpu, encoder, many, &canvases.one);
        }
        let one = &canvases.one;
        if beams {
            let depth = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("depth"),
                layout: &self.layouts.depth,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&one.depth),
                }],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("beams"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &one.colour,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_pipeline(&self.pipelines.beam);
            pass.set_bind_group(0, group, &[]);
            pass.set_bind_group(1, &depth, &[]);
            pass.draw(0..3, 0..1);
        }
        let source = match &canvases.scaled {
            Some(scaled) => {
                let inputs = UpscaleInputs {
                    colour: &one.colour,
                    depth: &one.depth,
                    motion: &one.motion,
                    reactive: &one.reactive,
                    exposure: &self.post.exposure,
                    surfaces: one.normal.as_ref().zip(one.albedo.as_ref()),
                    drawn: canvases.drawn,
                    shown: rest.shown,
                    jitter: rest.jitter,
                    back: rest.back,
                    near: rest.near,
                    fov: rest.fov,
                    elapsed: rest.elapsed,
                    reset: rest.reset,
                };
                self.upscaler.upscale(&self.gpu, encoder, &inputs, scaled);
                scaled
            }
            None => &one.colour,
        };
        self.post.expose(&self.gpu, encoder, source, rest.shown, exposure);
        if settings.bloom {
            self.post.glow(&self.gpu, encoder, source, rest.shown);
        }
        let output = (target.view, target.format);
        self.post
            .tone(&self.gpu, encoder, source, output, settings.bloom, self.number);
        if let Some(overlay) = frame.overlay.filter(|overlay| !overlay.is_empty()) {
            self.painter.draw(
                &self.gpu,
                encoder,
                &self.resources,
                overlay,
                target.view,
                target.format,
                target.size,
                false,
            );
        }
    }
}
