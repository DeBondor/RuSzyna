// SPDX-License-Identifier: MPL-2.0
//! The formats of the pictures a frame is made of, and the pictures themselves.

use crate::pipelines::Surfaces;

/// Linear light before the tone mapping.
pub const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Depth, 1 at the near plane and 0 at infinity.
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Movement since the last frame: from where a point is to where it was, in shares of the picture, without the jitter.
pub const MOTION: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// How much a pixel shows things whose movement isn't known.
pub const REACTIVE: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// Normal (0 to 1 for -1 to 1) and roughness, when asked for.
pub const NORMAL: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Albedo, when asked for.
pub const ALBEDO: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// What most textures have in common.
pub(crate) const TEXTURE: wgpu::TextureDescriptor<'static> = wgpu::TextureDescriptor {
    label: None,
    size: wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format: COLOUR,
    usage: wgpu::TextureUsages::empty(),
    view_formats: &[],
    texture_binding_view_dimension: None,
};

/// A picture of one level that is drawn into and read from.
pub(crate) fn picture(
    device: &wgpu::Device,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::TextureView {
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    let copied = if samples == 1 {
        wgpu::TextureUsages::COPY_SRC
    } else {
        wgpu::TextureUsages::empty()
    };
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            format,
            sample_count: samples,
            usage: usage | copied,
            ..TEXTURE
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// The pictures of a size and a number of samples.
#[derive(Debug)]
pub(crate) struct Layers {
    pub colour: wgpu::TextureView,
    pub motion: wgpu::TextureView,
    /// Without [`Shape::reacts`](crate::pipelines::Shape::reacts) only the picture with one sample has it, and it stays empty.
    pub reactive: Option<wgpu::TextureView>,
    pub depth: wgpu::TextureView,
    pub normal: Option<wgpu::TextureView>,
    pub albedo: Option<wgpu::TextureView>,
}

impl Layers {
    pub fn new(
        device: &wgpu::Device,
        size: (u32, u32),
        samples: u32,
        surfaces: Surfaces,
        reacts: bool,
    ) -> Self {
        let make = |label, format| picture(device, label, size, format, samples);
        Self {
            colour: make("colour", COLOUR),
            motion: make("motion", MOTION),
            reactive: reacts.then(|| make("reactive", REACTIVE)),
            depth: make("depth", DEPTH),
            normal: (surfaces >= Surfaces::Normals).then(|| make("normal", NORMAL)),
            albedo: (surfaces == Surfaces::All).then(|| make("albedo", ALBEDO)),
        }
    }
}

/// Whether what is written to the format is linear and the card encodes it for the screen.
pub(crate) fn encodes(format: wgpu::TextureFormat) -> bool {
    format.add_srgb_suffix() == format && format.remove_srgb_suffix() != format
}

/// A picture which is cleared before it is drawn into.
pub(crate) fn colour_attachment(view: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        },
    })
}

/// A picture which is drawn on as it is.
pub(crate) fn kept_attachment(view: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
        },
    })
}

/// A depth which goes on as it is.
pub(crate) fn kept_depth(view: &wgpu::TextureView) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    }
}

/// A depth which is cleared to `far`.
pub(crate) fn depth_attachment(
    view: &wgpu::TextureView,
    far: f32,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(far),
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    }
}

/// The maps of the shadows.
#[derive(Debug)]
pub(crate) struct ShadowTexture {
    pub all: wgpu::TextureView,
    pub layers: Vec<wgpu::TextureView>,
    pub size: u32,
}

/// Maps of the shadows, `size` texels wide.
pub(crate) fn shadow_texture(device: &wgpu::Device, size: u32, layers: u32) -> ShadowTexture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadows"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers,
        },
        format: DEPTH,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        ..TEXTURE
    });
    let layer = |index| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_array_layer: index,
            array_layer_count: Some(1),
            ..wgpu::TextureViewDescriptor::default()
        })
    };
    ShadowTexture {
        all: texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..wgpu::TextureViewDescriptor::default()
        }),
        layers: (0..layers).map(layer).collect(),
        size,
    }
}
