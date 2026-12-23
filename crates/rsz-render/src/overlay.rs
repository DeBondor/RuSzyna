// SPDX-License-Identifier: MPL-2.0
//! Flat things over the picture: text, rectangles, lines, pictures. Enough for the interface of the game and for what scripts draw on
//! the screens of cabs. Places are in pixels from the top left corner.

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec4};
use wgpu::util::DeviceExt;

use crate::font::Font;
use crate::gpu::Gpu;
use crate::ids::TextureId;
use crate::resources::Resources;
use crate::shaders;

/// A rectangle, `y` down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// Its left top corner.
    pub min: Vec2,
    /// Its right bottom corner.
    pub max: Vec2,
}

impl Rect {
    /// A rectangle by its corner and size.
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            min: Vec2::new(x, y),
            max: Vec2::new(x + width, y + height),
        }
    }

    /// Its size.
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// Its middle.
    pub fn centre(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Whether a point is in it.
    pub fn contains(&self, point: Vec2) -> bool {
        point.cmpge(self.min).all() && point.cmplt(self.max).all()
    }

    /// The same with its sides moved in.
    pub fn shrunk(&self, by: f32) -> Self {
        Self {
            min: self.min + by,
            max: self.max - by,
        }
    }

    fn common(&self, other: &Self) -> Self {
        Self {
            min: self.min.max(other.min),
            max: self.max.min(other.max),
        }
    }
}

/// How a row of text lies to its point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// It begins there.
    #[default]
    Left,
    /// Its middle is there.
    Centre,
    /// It ends there.
    Right,
}

/// A quad as the shader takes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct Quad {
    rect: [f32; 4],
    uv: [f32; 4],
    colour: [f32; 4],
    clip: [f32; 4],
    turn: [f32; 4],
    shape: [f32; 4],
}

const KIND_PLAIN: f32 = 0.0;
const KIND_LETTER: f32 = 1.0;
const KIND_PICTURE: f32 = 2.0;
/// Lines of text are so far from each other, in heights of a capital.
const LINE: f32 = 1.75;
const EVERYWHERE: Rect = Rect {
    min: Vec2::splat(-1e9),
    max: Vec2::splat(1e9),
};

/// A list of things to draw, the later over the earlier. Colours are sRGB with opacity, 0 to 1.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    quads: Vec<Quad>,
    /// Where a picture is needed: the first quad it holds from.
    pictures: Vec<(usize, TextureId)>,
    windows: Vec<Rect>,
    /// What is under it: `None` leaves the canvas as it was.
    background: Option<Vec4>,
}

fn linear(colour: Vec4) -> [f32; 4] {
    let colour = colour.clamp(Vec4::ZERO, Vec4::ONE);
    let one = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [one(colour.x), one(colour.y), one(colour.z), colour.w]
}

impl Overlay {
    /// An empty one.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes everything away and keeps the memory.
    pub fn clear(&mut self) {
        self.quads.clear();
        self.pictures.clear();
        self.windows.clear();
        self.background = None;
    }

    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.quads.is_empty() && self.background.is_none()
    }

    /// Fills a canvas with a colour first. Over the picture of the game it does nothing.
    pub fn background(&mut self, colour: Vec4) -> &mut Self {
        self.background = Some(colour);
        self
    }

    /// What follows is only drawn inside of `window`, and inside of the windows given before it, until [`Overlay::pop_window`].
    pub fn push_window(&mut self, window: Rect) -> &mut Self {
        let window = window.common(self.windows.last().unwrap_or(&EVERYWHERE));
        self.windows.push(window);
        self
    }

    /// Ends the last window.
    pub fn pop_window(&mut self) -> &mut Self {
        self.windows.pop();
        self
    }

    fn quad(&mut self, rect: Rect, colour: Vec4, shape: [f32; 4]) -> &mut Quad {
        let window = self.windows.last().unwrap_or(&EVERYWHERE);
        let index = self.quads.len();
        self.quads.push(Quad {
            rect: [rect.min.x, rect.min.y, rect.max.x, rect.max.y],
            uv: [0.0, 1.0, 1.0, 0.0],
            colour: linear(colour),
            clip: [window.min.x, window.min.y, window.max.x, window.max.y],
            turn: [0.0, 0.0, 1.0, 0.0],
            shape,
        });
        &mut self.quads[index]
    }

    /// A filled rectangle with corners rounded by `radius`.
    pub fn rect(&mut self, rect: Rect, radius: f32, colour: Vec4) -> &mut Self {
        self.quad(rect, colour, [KIND_PLAIN, radius.max(0.0), 0.0, 0.0]);
        self
    }

    /// The outline of a rectangle, `thickness` wide, inside of it.
    pub fn outline(&mut self, rect: Rect, radius: f32, thickness: f32, colour: Vec4) -> &mut Self {
        self.quad(
            rect,
            colour,
            [KIND_PLAIN, radius.max(0.0), thickness.max(0.01), 0.0],
        );
        self
    }

    /// A disc.
    pub fn disc(&mut self, centre: Vec2, radius: f32, colour: Vec4) -> &mut Self {
        self.rect(
            Rect {
                min: centre - radius,
                max: centre + radius,
            },
            radius,
            colour,
        )
    }

    /// A straight line with round ends.
    pub fn line(&mut self, from: Vec2, to: Vec2, thickness: f32, colour: Vec4) -> &mut Self {
        let half = Vec2::new(from.distance(to) * 0.5 + thickness * 0.5, thickness * 0.5);
        let middle = (from + to) * 0.5;
        let way = (to - from).normalize_or(Vec2::X);
        let rect = Rect {
            min: middle - half,
            max: middle + half,
        };
        self.quad(rect, colour, [KIND_PLAIN, thickness * 0.5, 0.0, 0.0])
            .turn = [middle.x, middle.y, way.x, way.y];
        self
    }

    /// Lines from point to point.
    pub fn lines(&mut self, points: &[Vec2], thickness: f32, colour: Vec4) -> &mut Self {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], thickness, colour);
        }
        self
    }

    /// A picture stretched over a rectangle, multiplied by `colour`.
    pub fn picture(&mut self, rect: Rect, texture: TextureId, colour: Vec4) -> &mut Self {
        self.turned_picture(rect, texture, colour, 0.0, rect.centre())
    }

    /// A picture turned clockwise around a point: the hand of a gauge.
    pub fn turned_picture(
        &mut self,
        rect: Rect,
        texture: TextureId,
        colour: Vec4,
        angle: f32,
        around: Vec2,
    ) -> &mut Self {
        if self.pictures.last().is_none_or(|&(_, last)| last != texture) {
            self.pictures.push((self.quads.len(), texture));
        }
        let (sin, cos) = angle.sin_cos();
        self.quad(rect, colour, [KIND_PICTURE, 0.0, 0.0, 0.0]).turn = [around.x, around.y, cos, sin];
        self
    }

    /// Text with capitals `size` pixels high. `at` is the left end of the foot of its first line; the lines are divided by `\n`.
    pub fn text(&mut self, at: Vec2, size: f32, colour: Vec4, text: &str) -> &mut Self {
        self.aligned_text(at, size, colour, Align::Left, text)
    }

    /// Text whose lines begin, end or have their middle at `at`.
    pub fn aligned_text(&mut self, at: Vec2, size: f32, colour: Vec4, align: Align, text: &str) -> &mut Self {
        let font = Font::get();
        for (number, line) in text.split('\n').enumerate() {
            let width = line_width(line, size);
            let start = match align {
                Align::Left => 0.0,
                Align::Centre => -width * 0.5,
                Align::Right => -width,
            };
            let mut pen = at + Vec2::new(start, number as f32 * size * LINE);
            for letter in line.chars() {
                if let Some(glyph) = font.glyph(letter) {
                    let corner = |x: usize| pen + Vec2::new(glyph.quad[x], glyph.quad[x + 1]) * size;
                    let rect = Rect {
                        min: corner(0),
                        max: corner(2),
                    };
                    self.quad(rect, colour, [KIND_LETTER, 0.0, 0.0, Font::steps(size)])
                        .uv = glyph.uv;
                }
                pen.x += font.advance(letter) * size;
            }
        }
        self
    }

    /// Width and height the text takes with capitals `size` high, from the top of its first line to the foot of the last.
    pub fn text_size(size: f32, text: &str) -> Vec2 {
        let width = text
            .split('\n')
            .map(|line| line_width(line, size))
            .fold(0.0, f32::max);
        let more = text.split('\n').count().saturating_sub(1) as f32;
        Vec2::new(width, size * (1.0 + more * LINE))
    }
}

fn line_width(line: &str, size: f32) -> f32 {
    let font = Font::get();
    // the last letter has no gap after it
    let sum: f32 = line.chars().map(|letter| font.advance(letter)).sum();
    (sum - 2.0 / 7.0).max(0.0) * size
}

/// Draws overlays.
#[derive(Debug)]
pub(crate) struct OverlayPainter {
    pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    module: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    frame_layout: wgpu::BindGroupLayout,
    picture_layout: wgpu::BindGroupLayout,
    letters: wgpu::TextureView,
    sampler: wgpu::Sampler,
    none: wgpu::BindGroup,
}

impl OverlayPainter {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("picture"),
            entries: &[texture(0)],
        });
        let font = Font::get();
        let letters = device
            .create_texture_with_data(
                &gpu.queue,
                &wgpu::TextureDescriptor {
                    label: Some("letters"),
                    size: wgpu::Extent3d {
                        width: font.size.0,
                        height: font.size.1,
                        depth_or_array_layers: 1,
                    },
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    ..crate::targets::TEXTURE
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &font.texels,
            )
            .create_view(&wgpu::TextureViewDescriptor::default());
        let none = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("no picture"),
            layout: &picture_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&letters),
            }],
        });
        Self {
            pipelines: Vec::new(),
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("overlay"),
                source: wgpu::ShaderSource::Wgsl(shaders::OVERLAY.into()),
            }),
            layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("overlay"),
                bind_group_layouts: &[Some(&frame_layout), Some(&picture_layout)],
                immediate_size: 0,
            }),
            frame_layout,
            picture_layout,
            letters,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("overlay"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            }),
            none,
        }
    }

    fn pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        if let Some((_, pipeline)) = self.pipelines.iter().find(|(made, _)| *made == format) {
            return pipeline.clone();
        }
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let encode = if crate::targets::encodes(format) { 0.0 } else { 1.0 };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some("vs_quad"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Quad>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.module,
                entry_point: Some("fs_quad"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[("ENCODE", encode)],
                    ..wgpu::PipelineCompilationOptions::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, ..over },
                        alpha: over,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.push((format, pipeline.clone()));
        pipeline
    }

    /// Draws into `target`. A canvas has its bottom row first (`upside_down`), and its background is drawn.
    #[allow(
        clippy::too_many_arguments,
        reason = "all of them are needed and none belong together"
    )]
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        resources: &Resources,
        overlay: &Overlay,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        upside_down: bool,
    ) {
        let device = &gpu.device;
        let pipeline = self.pipeline(device, format);
        let flip = if upside_down { -1.0 } else { 1.0 };
        let scale = [2.0 / size.0 as f32, 2.0 / size.1 as f32, 1.0, flip];
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("overlay"),
            contents: bytemuck::bytes_of(&scale),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay"),
            layout: &self.frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.letters),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let pictures: Vec<_> = overlay
            .pictures
            .iter()
            .map(|&(first, texture)| {
                let view = resources.textures.get(texture).and_then(|slot| slot.view());
                let group = view.map(|view| {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("picture"),
                        layout: &self.picture_layout,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(view),
                        }],
                    })
                });
                (first, group)
            })
            .collect();
        let quads = (!overlay.quads.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("overlay"),
                contents: bytemuck::cast_slice(&overlay.quads),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let load = match overlay.background.filter(|_| upside_down) {
            Some(colour) => {
                let [r, g, b, a] = linear(colour).map(f64::from);
                wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a })
            }
            None => wgpu::LoadOp::Load,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..wgpu::RenderPassDescriptor::default()
        });
        let Some(quads) = quads else { return };
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_vertex_buffer(0, quads.slice(..));
        let mut first = 0;
        let mut now: Option<&wgpu::BindGroup> = Some(&self.none);
        let count = overlay.quads.len();
        for (next, picture) in pictures
            .iter()
            .map(|(next, group)| (*next, group.as_ref()))
            .chain([(count, None)])
        {
            // what needs a picture which isn't there is left out, with the text that follows it kept: it is drawn with another one
            if next > first {
                pass.set_bind_group(1, now.unwrap_or(&self.none), &[]);
                match now {
                    Some(_) => pass.draw(0..4, first as u32..next as u32),
                    None => {
                        for index in
                            (first..next).filter(|&index| overlay.quads[index].shape[0] < KIND_PICTURE)
                        {
                            pass.draw(0..4, index as u32..index as u32 + 1);
                        }
                    }
                }
            }
            (first, now) = (next, picture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_has_a_size_and_an_end() {
        let one = Overlay::text_size(14.0, "Ania");
        let two = Overlay::text_size(14.0, "Ania\nma kota");
        assert!(one.x > 20.0 && one.x < 60.0, "{one}");
        assert!(two.x > one.x && two.y > 2.0 * one.y);
        assert_eq!(Overlay::text_size(14.0, ""), Vec2::new(0.0, 14.0));
        let mut overlay = Overlay::new();
        overlay.aligned_text(Vec2::new(100.0, 50.0), 14.0, Vec4::ONE, Align::Right, "a b");
        assert_eq!(overlay.quads.len(), 2, "a space has no quad");
        assert!(overlay.quads.iter().all(|quad| quad.rect[0] < 100.0));
    }

    #[test]
    fn windows_lie_in_each_other() {
        let mut overlay = Overlay::new();
        overlay
            .push_window(Rect::new(0.0, 0.0, 100.0, 100.0))
            .push_window(Rect::new(50.0, 50.0, 100.0, 100.0));
        overlay.rect(Rect::new(0.0, 0.0, 10.0, 10.0), 0.0, Vec4::ONE);
        assert_eq!(overlay.quads[0].clip, [50.0, 50.0, 100.0, 100.0]);
        overlay
            .pop_window()
            .pop_window()
            .rect(Rect::new(0.0, 0.0, 10.0, 10.0), 0.0, Vec4::ONE);
        assert!(overlay.quads[1].clip[0] < -1e6);
    }

    #[test]
    fn pictures_are_changed_only_when_needed() {
        let mut overlay = Overlay::new();
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        overlay
            .picture(rect, TextureId(1), Vec4::ONE)
            .rect(rect, 0.0, Vec4::ONE)
            .picture(rect, TextureId(1), Vec4::ONE);
        overlay.picture(rect, TextureId(2), Vec4::ONE);
        assert_eq!(overlay.pictures, vec![(0, TextureId(1)), (3, TextureId(2))]);
    }
}
