// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/opengl46/opengl46renderer.cpp, vr/openvr_imp.cpp
//! What the eyes of a headset need besides the scene: the part of a picture the lens never shows stays empty, panels stand in the room, and
//! the picture of an eye is shown in the window too. Nothing of it is made before it is asked for.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec2, Vec4};
use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::layouts::{SMOOTH, picture_entry, sampler_entry};
use crate::pipelines::module;
use crate::renderer::Target;
use crate::shaders;
use crate::targets::{COLOUR, DEPTH, MOTION, REACTIVE, encodes, kept_attachment, picture};
use crate::upscale::smooth;

/// For a picture which is the eye of a headset.
#[derive(Clone, Copy, Debug, Default)]
pub struct EyeInput<'a> {
    /// The corners of triangles over the parts of the picture which are never seen, -1 to 1 with `y` up. Nothing is drawn there.
    pub hidden: &'a [[f32; 2]],
    /// What stands in the room over all of the scene, the first one behind the next.
    pub panels: &'a [Panel<'a>],
}

/// A flat thing in the world which is seen as it is, whatever the light, and through everything: the interface, the ray of a controller.
#[derive(Clone, Copy, Debug)]
pub struct Panel<'a> {
    /// In the world: left and right at the top, left and right at the bottom.
    pub corners: [DVec3; 4],
    /// Its picture, with colours multiplied by how opaque they are, as an [`Overlay`](crate::Overlay) leaves them on nothing.
    /// `None`: plain white.
    pub picture: Option<&'a wgpu::TextureView>,
    /// Linear, multiplied by how opaque it is. The picture is multiplied by it.
    pub colour: Vec4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Corner {
    clip: [f32; 4],
    uv: [f32; 2],
    colour: [f32; 4],
}

/// How the scene is drawn: samples a pixel, and whether it says how little the movement tells.
type Shape = (u32, bool);

/// The pipelines, each made when it is needed first.
#[derive(Debug, Default)]
pub(crate) struct Eyes {
    hidden: Vec<(Shape, wgpu::RenderPipeline)>,
    black: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    panels: Option<Panels>,
}

#[derive(Debug)]
struct Panels {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    /// By the format, and whether what is there shows through.
    pipelines: Vec<((wgpu::TextureFormat, bool), wgpu::RenderPipeline)>,
}

/// The hidden area of one picture, ready to be drawn.
#[derive(Debug)]
pub(crate) struct Hidden {
    corners: wgpu::Buffer,
    count: u32,
    scene: wgpu::RenderPipeline,
    black: wgpu::RenderPipeline,
}

impl Hidden {
    /// Over the pictures and the depth of the scene, before anything else.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.scene);
        pass.set_vertex_buffer(0, self.corners.slice(..));
        pass.draw(0..self.count, 0..1);
    }

    /// Over what is shown: effects of the whole picture may have put something there.
    pub fn blacken(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut pass = over(encoder, "hidden area", target);
        pass.set_pipeline(&self.black);
        pass.set_vertex_buffer(0, self.corners.slice(..));
        pass.draw(0..self.count, 0..1);
    }
}

fn over<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[kept_attachment(target)],
        ..wgpu::RenderPassDescriptor::default()
    })
}

/// What one of the pipelines is made of.
struct Kind<'k> {
    programs: (&'k str, &'k str),
    buffer: wgpu::VertexBufferLayout<'k>,
    targets: &'k [Option<wgpu::ColorTargetState>],
    layouts: &'k [Option<&'k wgpu::BindGroupLayout>],
    samples: u32,
    depth: bool,
    strip: bool,
    encode: bool,
}

impl Kind<'_> {
    fn make(&self, gpu: &Gpu) -> wgpu::RenderPipeline {
        let module = module(gpu, &shaders::EYES);
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(self.programs.1),
                bind_group_layouts: self.layouts,
                immediate_size: 0,
            });
        let constants = [("ENCODE", if self.encode { 1.0 } else { 0.0 })];
        gpu.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(self.programs.1),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(self.programs.0),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(self.buffer.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: if self.strip {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    ..wgpu::PrimitiveState::default()
                },
                depth_stencil: self.depth.then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: self.samples,
                    ..wgpu::MultisampleState::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(self.programs.1),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..wgpu::PipelineCompilationOptions::default()
                    },
                    targets: self.targets,
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

/// Finds something made before, or makes it.
fn found<K: PartialEq, T: Clone>(known: &mut Vec<(K, T)>, key: K, make: impl FnOnce() -> T) -> T {
    if let Some((_, made)) = known.iter().find(|(known, _)| *known == key) {
        return made.clone();
    }
    let made = make();
    known.push((key, made.clone()));
    made
}

const HIDDEN_CORNER: wgpu::VertexBufferLayout<'_> = wgpu::VertexBufferLayout {
    array_stride: 8,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &wgpu::vertex_attr_array![0 => Float32x2],
};
const PANEL_CORNER: wgpu::VertexBufferLayout<'_> = wgpu::VertexBufferLayout {
    array_stride: 40,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Float32x4],
};

impl Eyes {
    /// The hidden area of a picture. `None` if all of it is seen, as it is of everything but the eyes of a headset.
    pub fn hide(
        &mut self,
        gpu: &Gpu,
        corners: &[[f32; 2]],
        shape: Shape,
        format: wgpu::TextureFormat,
    ) -> Option<Hidden> {
        let corners = &corners[..corners.len() - corners.len() % 3];
        if corners.is_empty() {
            return None;
        }
        let scene = found(&mut self.hidden, shape, || {
            let (samples, reacts) = shape;
            Kind {
                programs: ("vs_hidden", "fs_hidden"),
                buffer: HIDDEN_CORNER,
                targets: &[
                    Some(COLOUR.into()),
                    Some(MOTION.into()),
                    reacts.then(|| REACTIVE.into()),
                ],
                layouts: &[],
                samples,
                depth: true,
                strip: false,
                encode: false,
            }
            .make(gpu)
        });
        let black = found(&mut self.black, format, || {
            Kind {
                programs: ("vs_hidden", "fs_black"),
                buffer: HIDDEN_CORNER,
                targets: &[Some(format.into())],
                layouts: &[],
                samples: 1,
                depth: false,
                strip: false,
                encode: false,
            }
            .make(gpu)
        });
        Some(Hidden {
            corners: gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("hidden area"),
                contents: bytemuck::cast_slice(corners),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            count: u32::try_from(corners.len()).unwrap_or(0),
            scene,
            black,
        })
    }

    /// Draws panels over a picture. `clip` leads from the place of the camera to its picture.
    pub fn panels(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        panels: &[Panel<'_>],
        (camera, clip): (DVec3, &Mat4),
        target: &Target<'_>,
    ) {
        if panels.is_empty() {
            return;
        }
        let corners: Vec<_> = panels
            .iter()
            .flat_map(|panel| {
                std::array::from_fn::<_, 4, _>(|number| Corner {
                    clip: (*clip * (panel.corners[number] - camera).as_vec3().extend(1.0)).to_array(),
                    uv: [(number % 2) as f32, (number / 2) as f32],
                    colour: panel.colour.to_array(),
                })
            })
            .collect();
        let pictures: Vec<_> = panels.iter().map(|panel| panel.picture).collect();
        self.stand(gpu, encoder, &corners, &pictures, target, true);
    }

    /// Draws a picture of the size `size` over all of another one. What sticks out at the sides or at the top and the bottom is left away.
    pub fn show(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        (from, size): (&wgpu::TextureView, (u32, u32)),
        target: &Target<'_>,
    ) {
        let seen = covered(size, target.size);
        let corners: [Corner; 4] = std::array::from_fn(|number| {
            let side = Vec2::new((number % 2) as f32, (number / 2) as f32);
            Corner {
                clip: [side.x * 2.0 - 1.0, 1.0 - side.y * 2.0, 0.0, 1.0],
                uv: ((side - 0.5) * seen + 0.5).to_array(),
                colour: [1.0; 4],
            }
        });
        self.stand(gpu, encoder, &corners, &[Some(from)], target, false);
    }

    /// Draws a part of a picture over all of another one: a place there, 0 to 1 from the left upper corner, shows the place
    /// `(place + offset) / scale` of it. Where that is beside the picture nothing is drawn. It lies on the card as all textures of the scene do,
    /// the lowest row first.
    pub fn show_part(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::TextureView,
        (offset, scale): (Vec2, Vec2),
        target: &Target<'_>,
    ) {
        // the places where the picture begins and ends, and of these what is in the target
        let (low, high) = ((-offset).max(Vec2::ZERO), (scale - offset).min(Vec2::ONE));
        if !(scale.min_element() > 0.0 && low.cmplt(high).all()) {
            return;
        }
        let corners: [Corner; 4] = std::array::from_fn(|number| {
            let side = Vec2::new((number % 2) as f32, (number / 2) as f32);
            let place = low + (high - low) * side;
            let shown = (place + offset) / scale;
            Corner {
                clip: [place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, 0.0, 1.0],
                uv: [shown.x, 1.0 - shown.y],
                colour: [1.0; 4],
            }
        });
        self.stand(gpu, encoder, &corners, &[Some(from)], target, false);
    }

    fn stand(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        corners: &[Corner],
        pictures: &[Option<&wgpu::TextureView>],
        target: &Target<'_>,
        through: bool,
    ) {
        let panels = self.panels.get_or_insert_with(|| Panels::new(gpu));
        let pipeline = panels.pipeline(gpu, target.format, through);
        let groups: Vec<_> = pictures
            .iter()
            .map(|picture| panels.group(gpu, picture.unwrap_or(&panels.white)))
            .collect();
        let corners = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("panels"),
            contents: bytemuck::cast_slice(corners),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut pass = over(encoder, "panels", target.view);
        pass.set_pipeline(&pipeline);
        pass.set_vertex_buffer(0, corners.slice(..));
        for (group, first) in groups.iter().zip((0_u32..).step_by(4)) {
            pass.set_bind_group(0, group, &[]);
            pass.draw(first..first + 4, 0..1);
        }
    }
}

impl Panels {
    fn new(gpu: &Gpu) -> Self {
        let white = picture(&gpu.device, "white", (1, 1), COLOUR, 1);
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut clear = kept_attachment(&white);
        if let Some(clear) = &mut clear {
            clear.ops.load = wgpu::LoadOp::Clear(wgpu::Color::WHITE);
        }
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("white"),
            color_attachments: &[clear],
            ..wgpu::RenderPassDescriptor::default()
        }));
        gpu.queue.submit([encoder.finish()]);
        Self {
            layout: gpu
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("panel"),
                    entries: &[
                        picture_entry(0, SMOOTH),
                        sampler_entry(1, wgpu::SamplerBindingType::Filtering),
                    ],
                }),
            sampler: smooth(&gpu.device),
            white,
            pipelines: Vec::new(),
        }
    }

    fn pipeline(&mut self, gpu: &Gpu, format: wgpu::TextureFormat, through: bool) -> wgpu::RenderPipeline {
        let layout = &self.layout;
        found(&mut self.pipelines, (format, through), || {
            Kind {
                programs: ("vs_panel", "fs_panel"),
                buffer: PANEL_CORNER,
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: through.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                layouts: &[Some(layout)],
                samples: 1,
                depth: false,
                strip: true,
                encode: !encodes(format),
            }
            .make(gpu)
        })
    }

    fn group(&self, gpu: &Gpu, picture: &wgpu::TextureView) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("panel"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(picture),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

/// The share of a picture, across and down, which covers another one of these sizes without being stretched.
fn covered(from: (u32, u32), to: (u32, u32)) -> Vec2 {
    let aspect = |(width, height): (u32, u32)| width.max(1) as f32 / height.max(1) as f32;
    let wider = aspect(to) / aspect(from);
    Vec2::new(wider.min(1.0), (1.0 / wider).min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_shows_the_middle_of_an_eye() {
        assert_eq!(covered((2000, 2000), (1000, 500)), Vec2::new(1.0, 0.5));
        assert_eq!(covered((2000, 1000), (500, 500)), Vec2::new(0.5, 1.0));
        assert_eq!(covered((800, 600), (400, 300)), Vec2::ONE);
    }
}
