// SPDX-License-Identifier: MPL-2.0
//! The group [`EFFECTS`](crate::layouts::EFFECTS) of all programs of the scene: what the effects give to the surfaces, the sky, the
//! wires and everything else.
//!
//! The layout is fixed. An effect fills its places in [`Effect::bind`](super::Effect::bind); in the others are a buffer of zeros and
//! pictures of one texel of zeros. The declarations are in `shaders/effects.wgsl`, and a test compares both.

use crate::gpu::Gpu;
use crate::layouts::{EXACT, SMOOTH, sampler_entry, uniform_entry};
use crate::targets::{COLOUR, DEPTH, TEXTURE};

/// The buffers of the effects, by their binding.
#[allow(dead_code, reason = "each is there for the effect which will fill it")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Uniform {
    Picture = 0,
    SkyVolume = 1,
    Nature = 2,
    Ground = 3,
    Lamps = 4,
    Windscreen = 5,
}

const UNIFORMS: usize = 6;

/// The pictures of the effects, by their binding.
#[allow(dead_code, reason = "each is there for the effect which will fill it")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Slot {
    /// The renderer: depth of the opaque things.
    SceneDepth = 6,
    /// The renderer: the picture before the transparent things.
    SceneCopy = 7,
    /// The renderer: the pyramid of the depth.
    ScenePyramid = 8,
    /// A: what corners keep out.
    Occlusion = 9,
    /// A: what is mirrored.
    Reflections = 10,
    /// C: the air in front of the camera.
    Air = 11,
    /// C: the shade of the clouds.
    CloudShade = 12,
    /// C: the clouds in the sky.
    Clouds = 13,
    /// F: cells of the ground, not filtered, of any format of floats.
    GroundCells = 14,
    /// F: pictures of the ground which can be filtered.
    GroundMaps = 15,
    /// G: where the sky is not seen.
    DarkMaps = 16,
    /// G: depth from the lamps.
    LampShadows = 17,
    /// G: light around in a cab.
    CabMap = 18,
    /// G: water, snow and dirt on the glass.
    GlassMaps = 19,
    /// E: the grounds a track passes into.
    TrackMaps = 20,
}

const FIRST: usize = UNIFORMS;
const PICTURES: usize = 15;
/// Two samplers follow the pictures: one stops at the edges, the other goes round.
const SAMPLERS: [u32; 2] = [21, 22];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Flat,
    Exact,
    Depth,
    Layers,
    ExactLayers,
    DepthLayers,
    Volume,
    Cube,
}

const KINDS: [Kind; PICTURES] = [
    Kind::Depth,
    Kind::Flat,
    Kind::Exact,
    Kind::Flat,
    Kind::Flat,
    Kind::Volume,
    Kind::Flat,
    Kind::Flat,
    Kind::ExactLayers,
    Kind::Layers,
    Kind::Layers,
    Kind::DepthLayers,
    Kind::Cube,
    Kind::Layers,
    Kind::Layers,
];

impl Kind {
    fn entry(self, binding: u32) -> wgpu::BindGroupLayoutEntry {
        use wgpu::TextureViewDimension as D;
        let (sample_type, view_dimension) = match self {
            Kind::Flat => (SMOOTH, D::D2),
            Kind::Exact => (EXACT, D::D2),
            Kind::Depth => (wgpu::TextureSampleType::Depth, D::D2),
            Kind::Layers => (SMOOTH, D::D2Array),
            Kind::ExactLayers => (EXACT, D::D2Array),
            Kind::DepthLayers => (wgpu::TextureSampleType::Depth, D::D2Array),
            Kind::Volume => (SMOOTH, D::D3),
            Kind::Cube => (SMOOTH, D::Cube),
        };
        // the glare of a lamp looks in the vertices for what hides it
        let visibility = if matches!(self, Kind::Depth | Kind::Exact) {
            wgpu::ShaderStages::VERTEX_FRAGMENT
        } else {
            wgpu::ShaderStages::FRAGMENT
        };
        wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension,
                multisampled: false,
            },
            count: None,
        }
    }

    /// One texel of zeros.
    fn nothing(self, gpu: &Gpu) -> wgpu::TextureView {
        let (format, dimension, layers, view) = match self {
            Kind::Flat | Kind::Exact => (COLOUR, wgpu::TextureDimension::D2, 1, None),
            Kind::Depth => (DEPTH, wgpu::TextureDimension::D2, 1, None),
            Kind::Layers | Kind::ExactLayers => (
                COLOUR,
                wgpu::TextureDimension::D2,
                1,
                Some(wgpu::TextureViewDimension::D2Array),
            ),
            Kind::DepthLayers => (
                DEPTH,
                wgpu::TextureDimension::D2,
                1,
                Some(wgpu::TextureViewDimension::D2Array),
            ),
            Kind::Volume => (COLOUR, wgpu::TextureDimension::D3, 1, None),
            Kind::Cube => (
                COLOUR,
                wgpu::TextureDimension::D2,
                6,
                Some(wgpu::TextureViewDimension::Cube),
            ),
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("nothing"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: layers,
            },
            dimension,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            ..TEXTURE
        });
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: view,
            ..wgpu::TextureViewDescriptor::default()
        })
    }
}

/// The entries of the layout.
pub(crate) fn entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let uniforms = (0..UNIFORMS as u32).map(|binding| uniform_entry(binding, false, BYTES));
    let pictures = KINDS
        .iter()
        .zip(FIRST as u32..)
        .map(|(kind, binding)| kind.entry(binding));
    let samplers = SAMPLERS.map(|binding| sampler_entry(binding, wgpu::SamplerBindingType::Filtering));
    uniforms.chain(pictures).chain(samplers).collect()
}

/// Bytes of the buffer of each effect. The structure in the shader may be smaller. Every card takes so many.
const BYTES: usize = 16384;

/// A buffer for [`Slots::uniform`], to be filled with `queue.write_buffer`. It is full of zeros at first. `T` is at most 16 KB large;
/// it goes to the beginning of the buffer.
#[cfg_attr(not(test), allow(dead_code, reason = "no effect has a buffer yet"))]
pub(crate) fn uniform_buffer<T: bytemuck::Pod>(gpu: &Gpu, label: &str) -> wgpu::Buffer {
    const { assert!(size_of::<T>() <= BYTES, "too large for a buffer of an effect") };
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: BYTES as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// What the effects put into the group for a pass. What nobody puts there is nothing.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Slots<'a> {
    uniforms: [Option<&'a wgpu::Buffer>; UNIFORMS],
    pictures: [Option<&'a wgpu::TextureView>; PICTURES],
}

impl<'a> Slots<'a> {
    /// Gives a buffer made with [`uniform_buffer`].
    #[cfg_attr(not(test), allow(dead_code, reason = "no effect has a buffer yet"))]
    pub fn uniform(&mut self, which: Uniform, buffer: &'a wgpu::Buffer) {
        self.uniforms[which as usize] = Some(buffer);
    }

    /// Gives a picture.
    pub fn picture(&mut self, slot: Slot, view: &'a wgpu::TextureView) {
        self.pictures[slot as usize - FIRST] = Some(view);
    }

    /// The buffers alone: for passes in which the pictures are still being made, like the maps of the shadows.
    pub fn without_pictures(self) -> Self {
        Self {
            pictures: [None; PICTURES],
            ..self
        }
    }

    fn is_empty(&self) -> bool {
        self.uniforms.iter().all(Option::is_none) && self.pictures.iter().all(Option::is_none)
    }
}

/// Makes the groups.
#[derive(Debug)]
pub(crate) struct Binder {
    layout: wgpu::BindGroupLayout,
    /// Nothing at all; for cards which take too few textures the group is empty.
    nothing: wgpu::BindGroup,
    /// In the place of what is not there, and the samplers; `None` for cards which take too few textures.
    rest: Option<Rest>,
}

#[derive(Debug)]
struct Rest {
    zeros: wgpu::Buffer,
    pictures: Vec<wgpu::TextureView>,
    samplers: [wgpu::Sampler; 2],
}

impl Binder {
    pub fn new(gpu: &Gpu, layout: &wgpu::BindGroupLayout) -> Self {
        let device = &gpu.device;
        let rest = gpu.takes_effects().then(|| {
            let sampler = |mode| {
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("effects"),
                    address_mode_u: mode,
                    address_mode_v: mode,
                    address_mode_w: mode,
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    ..wgpu::SamplerDescriptor::default()
                })
            };
            Rest {
                zeros: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("nothing"),
                    size: BYTES as u64,
                    usage: wgpu::BufferUsages::UNIFORM,
                    mapped_at_creation: false,
                }),
                pictures: KINDS.iter().map(|kind| kind.nothing(gpu)).collect(),
                samplers: [wgpu::AddressMode::ClampToEdge, wgpu::AddressMode::Repeat].map(sampler),
            }
        });
        Self {
            nothing: make(gpu, layout, rest.as_ref(), &Slots::default()),
            layout: layout.clone(),
            rest,
        }
    }

    /// The group with nothing in it.
    pub fn nothing(&self) -> wgpu::BindGroup {
        self.nothing.clone()
    }

    pub fn group(&self, gpu: &Gpu, slots: &Slots<'_>) -> wgpu::BindGroup {
        if slots.is_empty() || self.rest.is_none() {
            return self.nothing.clone();
        }
        make(gpu, &self.layout, self.rest.as_ref(), slots)
    }
}

fn make(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    rest: Option<&Rest>,
    slots: &Slots<'_>,
) -> wgpu::BindGroup {
    let mut entries = Vec::new();
    if let Some(rest) = rest {
        entries.extend(
            slots
                .uniforms
                .iter()
                .zip(0..)
                .map(|(buffer, binding)| wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.unwrap_or(&rest.zeros).as_entire_binding(),
                }),
        );
        let pictures = slots.pictures.iter().zip(&rest.pictures).zip(FIRST as u32..);
        entries.extend(pictures.map(|((given, nothing), binding)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(given.unwrap_or(nothing)),
        }));
        entries.extend(
            rest.samplers
                .iter()
                .zip(SAMPLERS)
                .map(|(sampler, binding)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::Sampler(sampler),
                }),
        );
    }
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("effects"),
        layout,
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaders::{SURFACE, parsed};
    use naga::{ImageClass, ImageDimension, TypeInner};

    #[test]
    fn the_layout_is_that_of_the_shaders() {
        let module = parsed(&SURFACE, true);
        let mut declared: Vec<(u32, Option<Kind>)> = module
            .global_variables
            .iter()
            .filter_map(|(_, variable)| {
                let binding = variable
                    .binding
                    .filter(|binding| binding.group == crate::layouts::EFFECTS)?;
                let kind = match module.types[variable.ty].inner {
                    TypeInner::Image { dim, arrayed, class } => match (dim, arrayed, class) {
                        (ImageDimension::D2, false, ImageClass::Depth { .. }) => Some(Kind::Depth),
                        (ImageDimension::D2, true, ImageClass::Depth { .. }) => Some(Kind::DepthLayers),
                        (ImageDimension::D2, false, _) => Some(Kind::Flat),
                        (ImageDimension::D2, true, _) => Some(Kind::Layers),
                        (ImageDimension::D3, ..) => Some(Kind::Volume),
                        (ImageDimension::Cube, ..) => Some(Kind::Cube),
                        other => panic!("{other:?}"),
                    },
                    _ => None,
                };
                Some((binding.binding, kind))
            })
            // the effects declare their buffers themselves
            .filter(|(binding, _)| *binding >= FIRST as u32)
            .collect();
        declared.sort_by_key(|(binding, _)| *binding);
        // whether a picture is filtered is not in its type
        let plain = |kind: Kind| match kind {
            Kind::Exact => Kind::Flat,
            Kind::ExactLayers => Kind::Layers,
            other => other,
        };
        let expected: Vec<(u32, Option<Kind>)> = KINDS
            .iter()
            .zip(FIRST as u32..)
            .map(|(kind, binding)| (binding, Some(plain(*kind))))
            .chain(SAMPLERS.map(|binding| (binding, None)))
            .collect();
        assert_eq!(declared, expected);
        assert_eq!(Slot::TrackMaps as usize, FIRST + PICTURES - 1);
        assert_eq!(Uniform::Windscreen as usize, UNIFORMS - 1);
        let bindings: Vec<u32> = entries().iter().map(|entry| entry.binding).collect();
        assert_eq!(bindings, (0..23).collect::<Vec<u32>>());
    }
}
