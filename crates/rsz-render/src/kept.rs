// SPDX-License-Identifier: MPL-2.0
//! What is kept of the scene for the effects to read: the depth of the opaque things, its pyramid now and in the last frame, and
//! the picture before the transparent things. Each is made only when an effect needs it.

use crate::effects::Needs;
use crate::gpu::Gpu;
use crate::layouts::{EXACT, picture_entry};
use crate::pipelines::module;
use crate::post::Post;
use crate::shaders;
use crate::targets::{COLOUR, DEPTH, TEXTURE};

/// Red: the farthest depth of a square of pixels, green: the nearest.
pub(crate) const PYRAMID: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Float;

/// A picture with its smaller levels.
#[derive(Debug)]
pub(crate) struct Levels {
    /// All levels.
    pub whole: wgpu::TextureView,
    /// Each on its own, the largest first.
    pub each: Vec<wgpu::TextureView>,
}

impl Levels {
    /// With all smaller levels down to a pixel, or with the first one alone.
    pub fn new(
        gpu: &Gpu,
        label: &str,
        (width, height): (u32, u32),
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
        smaller: bool,
    ) -> Self {
        let size = wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        };
        let count = if smaller {
            size.max_mips(wgpu::TextureDimension::D2)
        } else {
            1
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: count,
            format,
            usage: usage | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            ..TEXTURE
        });
        Self {
            whole: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            each: (0..count)
                .map(|level| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: level,
                        mip_level_count: Some(1),
                        ..wgpu::TextureViewDescriptor::default()
                    })
                })
                .collect(),
        }
    }
}

/// The programs which make the pyramid.
#[derive(Debug)]
struct PyramidMaker {
    first: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    next: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
}

impl PyramidMaker {
    fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let module = module(gpu, &shaders::PYRAMID);
        let make = |name, binding, sample_type| {
            let visibility = wgpu::ShaderStages::COMPUTE;
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("pyramid"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        visibility,
                        ..picture_entry(binding, sample_type)
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: PYRAMID,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("pyramid"),
                layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("pyramid"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                })),
                module: &module,
                entry_point: Some(name),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            });
            (layout, pipeline)
        };
        Self {
            first: make("first", 0, wgpu::TextureSampleType::Depth),
            next: make("next", 1, EXACT),
        }
    }

    fn make(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, depth: &wgpu::TextureView, to: &Levels) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("pyramid"),
            ..wgpu::ComputePassDescriptor::default()
        });
        let mut from = depth;
        for (index, level) in to.each.iter().enumerate() {
            let ((layout, pipeline), binding) = if index == 0 {
                (&self.first, 0)
            } else {
                (&self.next, 1)
            };
            let entry = |binding, view| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            };
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pyramid"),
                layout,
                entries: &[entry(binding, from), entry(2, level)],
            });
            let side = |length: u32| (length >> index).max(1).div_ceil(8);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(
                side(to.whole.texture().width()),
                side(to.whole.texture().height()),
                1,
            );
            from = level;
        }
    }
}

/// The pictures kept.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    size: (u32, u32),
    depth: Option<wgpu::TextureView>,
    /// The depth is lent by whoever draws it, and none of ours.
    lent: bool,
    copy: Option<Levels>,
    /// The copy holds a picture: that of the last frame until it is made anew.
    copied: bool,
    /// It is of this frame already.
    of_this_frame: bool,
    /// It was made in the last frame, and not before that.
    of_last_frame: bool,
    maker: Option<PyramidMaker>,
    pyramids: Option<[Levels; 2]>,
    /// Which of the two was made last, and how many hold something.
    last: usize,
    made: u32,
}

impl Kept {
    /// Makes room for what is needed and throws away what is not. `lends`: nobody draws over the depth once it is there, so it comes with
    /// [`Kept::take_depth`] and needs no room.
    pub fn size(&mut self, gpu: &Gpu, size: (u32, u32), needs: &Needs, lends: bool) {
        if self.lent != lends {
            (self.lent, self.depth) = (lends, None);
        }
        if self.size != size {
            *self = Self {
                size,
                lent: lends,
                maker: self.maker.take(),
                ..Self::default()
            };
        }
        if !needs.depth {
            self.depth = None;
        } else if self.depth.is_none() && !self.lent {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC;
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth of the opaque things"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                format: DEPTH,
                usage,
                ..TEXTURE
            });
            self.depth = Some(texture.create_view(&wgpu::TextureViewDescriptor::default()));
        }
        let wanted = needs.copies();
        let has_levels = self.copy.as_ref().is_some_and(|copy| copy.each.len() > 1);
        if !wanted || self.copy.is_some() && has_levels != needs.copy_levels {
            self.copy = None;
            self.copied = false;
        }
        if wanted && self.copy.is_none() {
            let usage = wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT;
            let label = "before the transparent things";
            self.copy = Some(Levels::new(gpu, label, size, COLOUR, usage, needs.copy_levels));
        }
        if !needs.pyramid {
            self.pyramids = None;
            self.maker = None;
            self.made = 0;
        } else if self.pyramids.is_none() {
            let half = (size.0 / 2, size.1 / 2);
            let usage = wgpu::TextureUsages::STORAGE_BINDING;
            self.pyramids =
                Some([0, 1].map(|_| Levels::new(gpu, "pyramid of the depth", half, PYRAMID, usage, true)));
            self.made = 0;
            self.maker.get_or_insert_with(|| PyramidMaker::new(gpu));
        }
    }

    /// The last frame has nothing to do with this one.
    pub fn forget(&mut self) {
        self.copied = false;
        self.made = 0;
    }

    /// Keeps the depth as it is now.
    pub fn take_depth(&mut self, encoder: &mut wgpu::CommandEncoder, from: &wgpu::TextureView) {
        if self.lent {
            self.depth = Some(from.clone());
        } else if let Some(to) = &self.depth {
            copy(encoder, from, to);
        }
    }

    /// Keeps the picture as it is now.
    pub fn take_copy(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        post: &Post,
        from: &wgpu::TextureView,
    ) {
        if let Some(to) = &self.copy {
            copy(encoder, from, &to.whole);
            post.smaller(gpu, encoder, &to.each);
            (self.copied, self.of_this_frame) = (true, true);
        }
    }

    /// A frame begins, and the copy is of the one before.
    pub fn begin(&mut self) {
        self.of_last_frame = std::mem::take(&mut self.of_this_frame);
    }

    /// Whether the copy was made anew in the last frame.
    pub fn is_of_last_frame(&self) -> bool {
        self.of_last_frame
    }

    /// Whether the copy is of this frame. Until it is made it is that of the last one.
    pub fn is_of_this_frame(&self) -> bool {
        self.of_this_frame
    }

    /// Keeps only the smaller levels, from the picture as it is now.
    pub fn take_levels(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        post: &Post,
        from: &wgpu::TextureView,
    ) {
        if let Some(copy) = &self.copy {
            let smaller = copy.each.iter().skip(1);
            let levels: Vec<_> = std::iter::once(from).chain(smaller).cloned().collect();
            post.smaller(gpu, encoder, &levels);
            (self.copied, self.of_this_frame) = (true, true);
        }
    }

    /// Makes the pyramid of this frame. That of the last one stays.
    pub fn make_pyramid(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, depth: &wgpu::TextureView) {
        if let (Some(pyramids), Some(maker)) = (&self.pyramids, &self.maker) {
            self.last = 1 - self.last;
            self.made = (self.made + 1).min(2);
            maker.make(gpu, encoder, depth, &pyramids[self.last]);
        }
    }

    pub fn depth(&self) -> Option<&wgpu::TextureView> {
        self.depth.as_ref()
    }

    pub fn copy(&self) -> Option<&Levels> {
        self.copy.as_ref().filter(|_| self.copied)
    }

    /// The pyramid made last and the one before it.
    pub fn pyramids(&self) -> [Option<&Levels>; 2] {
        let Some(pyramids) = &self.pyramids else {
            return [None; 2];
        };
        [
            (self.made > 0).then_some(&pyramids[self.last]),
            (self.made > 1).then_some(&pyramids[1 - self.last]),
        ]
    }
}

/// Copies the first level of a texture whole.
fn copy(encoder: &mut wgpu::CommandEncoder, from: &wgpu::TextureView, to: &wgpu::TextureView) {
    let (width, height) = (from.texture().width(), from.texture().height());
    let part = [
        0,
        0,
        width.min(to.texture().width()),
        height.min(to.texture().height()),
    ];
    copy_part(encoder, from, to, part);
}

/// Copies a part of the first level of a texture to the same place in another: its left upper corner and its size.
pub(crate) fn copy_part(
    encoder: &mut wgpu::CommandEncoder,
    from: &wgpu::TextureView,
    to: &wgpu::TextureView,
    [x, y, width, height]: [u32; 4],
) {
    let origin = wgpu::Origin3d { x, y, z: 0 };
    let from = wgpu::TexelCopyTextureInfo {
        origin,
        ..from.texture().as_image_copy()
    };
    let to = wgpu::TexelCopyTextureInfo {
        origin,
        ..to.texture().as_image_copy()
    };
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    encoder.copy_texture_to_texture(from, to, size);
}
