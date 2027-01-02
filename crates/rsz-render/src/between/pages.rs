// SPDX-License-Identifier: MPL-2.0
//! The two pictures a window shows for one drawn frame. They wait here with their interface until the screen takes them.

use crate::gpu::Gpu;
use crate::layouts::{EXACT, picture_entry, uniform_entry};
use crate::pipelines::{module, whole};
use crate::shaders::Program;
use crate::targets::{encodes, picture};
use crate::timers::Timers;
use crate::upscale::{fill, fill_timed};

/// The format of the pictures a picture is made of: as they are for the screen, whatever a window has.
pub(crate) const PLAIN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// The one between the last drawn picture and this one: shown first.
    Made,
    /// The one which was drawn.
    Drawn,
}

/// Where both are drawn to. What is to lie on each of them, like the interface, is drawn onto both.
#[derive(Clone, Debug)]
pub struct Pair {
    /// For the picture between.
    pub made: wgpu::TextureView,
    /// For the frame.
    pub drawn: wgpu::TextureView,
    /// The format of both.
    pub format: wgpu::TextureFormat,
    /// Their size.
    pub size: (u32, u32),
}

#[derive(Debug)]
struct Ways {
    format: wgpu::TextureFormat,
    /// Lays a picture as it is, from [`PLAIN`].
    lay: wgpu::RenderPipeline,
    /// The same with its gaps filled.
    mend: wgpu::RenderPipeline,
    /// From a page to a window of the same format.
    show: wgpu::RenderPipeline,
}

/// Both pages, and what writes them.
#[derive(Debug)]
pub(crate) struct Pages {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    ways: Option<Ways>,
    pair: Option<Pair>,
    /// Bound where a program reads nothing.
    nothing: wgpu::TextureView,
    unread: wgpu::Buffer,
}

impl Pages {
    pub fn new(gpu: &Gpu, program: &Program) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pages"),
            entries: &[
                uniform_entry(0, false, 0),
                picture_entry(1, EXACT),
                picture_entry(2, EXACT),
            ],
        });
        Self {
            pipeline_layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("pages"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            }),
            layout,
            module: module(gpu, program),
            ways: None,
            pair: None,
            nothing: picture(device, "nothing", (1, 1), PLAIN, 1),
            unread: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("unread"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM,
                mapped_at_creation: false,
            }),
        }
    }

    /// The pair for a window of that size and format.
    pub fn of(&mut self, gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> Pair {
        if self.ways.as_ref().is_none_or(|ways| ways.format != format) {
            let way = |fragment, decode: bool| {
                whole(
                    &gpu.device,
                    &self.pipeline_layout,
                    &self.module,
                    ("vs_whole", fragment),
                    &[Some(format.into())],
                    &[("DECODE", f64::from(u8::from(decode)))],
                    false,
                )
            };
            self.ways = Some(Ways {
                format,
                lay: way("fs_lay", encodes(format)),
                mend: way("fs_mend", encodes(format)),
                // what is read from such a page is light already
                show: way("fs_lay", false),
            });
        }
        let fits = |pair: &Pair| pair.size == size && pair.format == format;
        if let Some(pair) = self.pair.as_ref().filter(|pair| fits(pair)) {
            return pair.clone();
        }
        let page = |label| picture(&gpu.device, label, size, format, 1);
        let pair = Pair {
            made: page("made page"),
            drawn: page("drawn page"),
            format,
            size,
        };
        self.pair = Some(pair.clone());
        pair
    }

    /// Whether that is where the frame of the pair is drawn.
    pub fn is_drawn(&self, view: &wgpu::TextureView) -> bool {
        self.pair.as_ref().is_some_and(|pair| pair.drawn == *view)
    }

    pub fn made(&self) -> Option<wgpu::TextureView> {
        Some(self.pair.as_ref()?.made.clone())
    }

    fn group(
        &self,
        gpu: &Gpu,
        uniform: &wgpu::Buffer,
        picture: &wgpu::TextureView,
        levels: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pages"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(picture),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(levels),
                },
            ],
        })
    }

    /// Writes the pages from pictures which are [`PLAIN`]: the drawn one, and the made one with the levels its gaps are filled from, if it
    /// has gaps.
    pub fn lay(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniform: &wgpu::Buffer,
        drawn: &wgpu::TextureView,
        made: Option<(&wgpu::TextureView, Option<&wgpu::TextureView>)>,
        timers: &Timers,
    ) {
        let (Some(pair), Some(ways)) = (&self.pair, &self.ways) else {
            return;
        };
        let black = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let group = self.group(gpu, uniform, drawn, &self.nothing);
        fill_timed(encoder, &ways.lay, &group, &pair.drawn, black, timers.ends());
        if let Some((made, levels)) = made {
            let way = if levels.is_some() { &ways.mend } else { &ways.lay };
            let group = self.group(gpu, uniform, made, levels.unwrap_or(&self.nothing));
            fill_timed(encoder, way, &group, &pair.made, black, timers.ends());
        }
    }

    /// Brings a page onto a window, which has the size and the format the pair was asked for.
    pub fn show(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        page: Page,
        window: &wgpu::TextureView,
    ) {
        let (Some(pair), Some(ways)) = (&self.pair, &self.ways) else {
            return;
        };
        let from = match page {
            Page::Made => &pair.made,
            Page::Drawn => &pair.drawn,
        };
        let group = self.group(gpu, &self.unread, from, &self.nothing);
        let black = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        fill(encoder, &ways.show, &group, window, black);
    }
}
