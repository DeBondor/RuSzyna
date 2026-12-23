// SPDX-License-Identifier: MPL-2.0
//! The pipelines of the scene: which program draws what into which pictures.

use crate::avatar::body::SkinVertex;
use crate::collect::Way;
use crate::gpu::Gpu;
use crate::lights::GlowData;
use crate::mesh::GpuVertex;
use crate::scenery::WireData;
use crate::shaders;
use crate::sky::stars::StarVertex;
use crate::targets::{ALBEDO, COLOUR, DEPTH, MOTION, NORMAL, REACTIVE};

/// What the pipelines depend on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    pub samples: u32,
    /// Normals and albedo are written.
    pub surfaces: bool,
}

/// The layouts all of them share.
#[derive(Debug)]
pub(crate) struct Layouts {
    pub frame: wgpu::BindGroupLayout,
    /// A buffer read from a moving offset: the view of a shadow map, the place of a section.
    pub pass: wgpu::BindGroupLayout,
    pub depth: wgpu::BindGroupLayout,
}

pub(crate) fn module(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

pub(crate) fn picture_entry(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) const SMOOTH: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: true };
pub(crate) const EXACT: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: false };

pub(crate) fn sampler_entry(binding: u32, ty: wgpu::SamplerBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(ty),
        count: None,
    }
}

pub(crate) fn uniform_entry(binding: u32, moving: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: moving,
            min_binding_size: None,
        },
        count: None,
    }
}

impl Layouts {
    pub fn new(device: &wgpu::Device) -> Self {
        let storage = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let array = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            ..picture_entry(binding, sample_type)
        };
        let (vertex, both) = (wgpu::ShaderStages::VERTEX, wgpu::ShaderStages::VERTEX_FRAGMENT);
        let filtering = wgpu::SamplerBindingType::Filtering;
        let layout = |label, entries: &[_]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        Self {
            frame: layout(
                "frame",
                &[
                    uniform_entry(0, false),
                    storage(1, vertex),
                    storage(2, both),
                    storage(3, both),
                    array(4, wgpu::TextureSampleType::Depth),
                    sampler_entry(5, wgpu::SamplerBindingType::Comparison),
                    picture_entry(6, SMOOTH),
                    sampler_entry(7, filtering),
                    storage(8, vertex),
                    picture_entry(9, EXACT),
                    picture_entry(10, SMOOTH),
                    sampler_entry(11, filtering),
                    array(12, SMOOTH),
                    storage(13, vertex),
                ],
            ),
            pass: layout("pass", &[uniform_entry(0, true)]),
            depth: layout("depth", &[picture_entry(0, wgpu::TextureSampleType::Depth)]),
        }
    }
}

/// The pipelines of the scene.
#[derive(Debug)]
pub(crate) struct Pipelines {
    pub shape: Shape,
    solid: [wgpu::RenderPipeline; 2],
    holes: [wgpu::RenderPipeline; 2],
    blended: [wgpu::RenderPipeline; 2],
    person: wgpu::RenderPipeline,
    pub cast_solid: wgpu::RenderPipeline,
    pub cast_holes: wgpu::RenderPipeline,
    pub cast_person: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    pub sky_map: wgpu::RenderPipeline,
    pub star: wgpu::RenderPipeline,
    pub wire: wgpu::RenderPipeline,
    pub glow: wgpu::RenderPipeline,
    pub drop: wgpu::RenderPipeline,
    pub beam: wgpu::RenderPipeline,
}

/// How a program adds its colour to what is there.
#[derive(Clone, Copy)]
enum Mix {
    Replace,
    Over,
    Add,
}

/// How a pipeline of the main pass differs from the others.
struct Kind<'a> {
    label: &'a str,
    layout: &'a wgpu::PipelineLayout,
    module: &'a wgpu::ShaderModule,
    vertex: &'a str,
    fragment: &'a str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    strip: bool,
    cull: bool,
    mix: Mix,
    /// It writes its movement.
    moves: bool,
    /// It writes the reactive mask, the larger of what is there and what it gives.
    reacts: bool,
    /// It writes its normals and albedo, if anybody does.
    surfaces: bool,
    depth: wgpu::CompareFunction,
    writes_depth: bool,
    coverage: bool,
}

fn per_vertex(stride: usize, attributes: &[wgpu::VertexAttribute]) -> Option<wgpu::VertexBufferLayout<'_>> {
    Some(wgpu::VertexBufferLayout {
        array_stride: stride as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes,
    })
}

fn per_instance(stride: usize, attributes: &[wgpu::VertexAttribute]) -> Option<wgpu::VertexBufferLayout<'_>> {
    Some(wgpu::VertexBufferLayout {
        array_stride: stride as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes,
    })
}

fn make(device: &wgpu::Device, shape: Shape, kind: &Kind<'_>) -> wgpu::RenderPipeline {
    let blend = |src_factor, dst_factor, operation| wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    use wgpu::{BlendFactor as F, BlendOperation as O};
    let keep = blend(F::Zero, F::One, O::Add);
    let mixing = match kind.mix {
        Mix::Replace => None,
        Mix::Over => Some(wgpu::BlendState {
            color: blend(F::SrcAlpha, F::OneMinusSrcAlpha, O::Add),
            alpha: keep,
        }),
        Mix::Add => Some(wgpu::BlendState {
            color: blend(F::One, F::One, O::Add),
            alpha: keep,
        }),
    };
    let masked = |on: bool| {
        if on {
            wgpu::ColorWrites::ALL
        } else {
            wgpu::ColorWrites::empty()
        }
    };
    let target = |format, blend, write_mask| {
        Some(wgpu::ColorTargetState {
            format,
            blend,
            write_mask,
        })
    };
    let largest = matches!(kind.mix, Mix::Over).then(|| {
        let max = blend(F::One, F::One, O::Max);
        wgpu::BlendState {
            color: max,
            alpha: max,
        }
    });
    let mut targets = vec![
        target(COLOUR, mixing, wgpu::ColorWrites::ALL),
        target(MOTION, None, masked(kind.moves)),
        target(REACTIVE, largest, masked(kind.reacts)),
    ];
    if shape.surfaces {
        targets.push(target(NORMAL, None, masked(kind.surfaces)));
        targets.push(target(ALBEDO, None, masked(kind.surfaces)));
    }
    let coverage = kind.coverage && shape.samples > 1;
    let constants: &[(&str, f64)] = if coverage { &[("EDGE_SAMPLES", 1.0)] } else { &[] };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(kind.label),
        layout: Some(kind.layout),
        vertex: wgpu::VertexState {
            module: kind.module,
            entry_point: Some(kind.vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: kind.buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if kind.strip {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            cull_mode: kind.cull.then_some(wgpu::Face::Back),
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(kind.writes_depth),
            depth_compare: Some(kind.depth),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: shape.samples,
            alpha_to_coverage_enabled: coverage,
            ..wgpu::MultisampleState::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: kind.module,
            entry_point: Some(kind.fragment),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..wgpu::PipelineCompilationOptions::default()
            },
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Pipelines {
    pub fn new(gpu: &Gpu, layouts: &Layouts, material: &wgpu::BindGroupLayout, shape: Shape) -> Self {
        let device = &gpu.device;
        let layout = |label, groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let of_frame = layout("frame", &[Some(&layouts.frame)]);
        let of_surface = layout("surface", &[Some(&layouts.frame), Some(material)]);
        let of_cast = layout(
            "cast",
            &[Some(&layouts.frame), Some(material), Some(&layouts.pass)],
        );
        let of_wire = layout("wire", &[Some(&layouts.frame), Some(&layouts.pass)]);
        let of_beam = layout("beam", &[Some(&layouts.frame), Some(&layouts.depth)]);

        let surface = module(device, "surface", shaders::SURFACE);
        let sky = module(device, "sky", shaders::SKY);
        let lines = module(device, "lines", shaders::LINES);
        let rain = module(device, "rain", shaders::RAIN);
        let beam = module(device, "beam", shaders::BEAM);

        let corners = [per_vertex(size_of::<GpuVertex>(), &GpuVertex::ATTRIBUTES)];
        let skin = [per_vertex(size_of::<SkinVertex>(), &SkinVertex::ATTRIBUTES)];
        let stars_attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
        let stars = [per_instance(size_of::<StarVertex>(), &stars_attributes)];
        let wires = [per_instance(size_of::<WireData>(), &WireData::ATTRIBUTES)];
        let glows = [per_instance(size_of::<GlowData>(), &GlowData::ATTRIBUTES)];

        let names = if shape.surfaces {
            ["fs_opaque_surface", "fs_holes_surface"]
        } else {
            ["fs_opaque", "fs_holes"]
        };
        let plain = Kind {
            label: "solid",
            layout: &of_surface,
            module: &surface,
            vertex: "vs_model",
            fragment: names[0],
            buffers: &corners,
            strip: false,
            cull: true,
            mix: Mix::Replace,
            moves: true,
            reacts: true,
            surfaces: true,
            depth: wgpu::CompareFunction::GreaterEqual,
            writes_depth: true,
            coverage: false,
        };
        let over = Kind {
            strip: true,
            cull: false,
            surfaces: false,
            layout: &of_frame,
            ..plain
        };
        let main = |kind: Kind<'_>| make(device, shape, &kind);
        let holes = |cull| Kind {
            label: "holes",
            fragment: names[1],
            coverage: true,
            cull,
            ..plain
        };
        let blended = |cull| Kind {
            label: "blended",
            fragment: "fs_blend",
            mix: Mix::Over,
            moves: false,
            surfaces: false,
            writes_depth: false,
            cull,
            ..plain
        };
        Self {
            shape,
            holes: [main(holes(true)), main(holes(false))],
            blended: [main(blended(true)), main(blended(false))],
            person: main(Kind {
                label: "person",
                vertex: "vs_person",
                buffers: &skin,
                ..plain
            }),
            cast_solid: cast(device, &of_cast, &surface, "vs_cast", None, &corners),
            cast_holes: cast(device, &of_cast, &surface, "vs_cast", Some("fs_cast"), &corners),
            cast_person: cast(device, &of_cast, &surface, "vs_cast_person", None, &skin),
            sky: main(Kind {
                label: "sky",
                module: &sky,
                vertex: "vs_sky",
                fragment: "fs_sky",
                buffers: &[],
                strip: false,
                writes_depth: false,
                ..over
            }),
            sky_map: sky_map(device, &of_frame, &sky),
            star: main(Kind {
                label: "star",
                module: &sky,
                vertex: "vs_star",
                fragment: "fs_star",
                buffers: &stars,
                mix: Mix::Add,
                moves: false,
                reacts: false,
                writes_depth: false,
                ..over
            }),
            wire: main(Kind {
                label: "wire",
                module: &lines,
                layout: &of_wire,
                vertex: "vs_wire",
                fragment: "fs_wire",
                buffers: &wires,
                mix: Mix::Over,
                ..over
            }),
            glow: main(Kind {
                label: "glow",
                module: &lines,
                vertex: "vs_glow",
                fragment: "fs_glow",
                buffers: &glows,
                mix: Mix::Add,
                moves: false,
                reacts: false,
                writes_depth: false,
                ..over
            }),
            drop: main(Kind {
                label: "drop",
                module: &rain,
                vertex: "vs_drop",
                fragment: "fs_drop",
                buffers: &[],
                mix: Mix::Over,
                moves: false,
                writes_depth: false,
                ..over
            }),
            beam: beams(device, &of_beam, &beam),
            solid: [main(Kind { ..plain }), main(Kind { cull: false, ..plain })],
        }
    }

    /// The pipeline for things of the scene.
    pub fn of(&self, way: Way, two_sided: bool) -> &wgpu::RenderPipeline {
        let side = usize::from(two_sided);
        match way {
            Way::Solid => &self.solid[side],
            Way::Holes => &self.holes[side],
            Way::Blended => &self.blended[side],
            Way::Person => &self.person,
        }
    }

    /// The pipeline for their shadows.
    pub fn casting(&self, way: Way) -> &wgpu::RenderPipeline {
        match way {
            Way::Solid | Way::Blended => &self.cast_solid,
            Way::Holes => &self.cast_holes,
            Way::Person => &self.cast_person,
        }
    }
}

fn cast(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    vertex: &str,
    fragment: Option<&str>,
    buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cast"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers,
        },
        // models are often open at their back, so both sides cast shadows
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 1.5,
                clamp: 0.0,
            },
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: fragment.map(|fragment| wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// A pipeline which fills a whole picture.
pub(crate) fn whole(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    (vertex, fragment): (&str, &str),
    targets: &[Option<wgpu::ColorTargetState>],
    constants: &[(&str, f64)],
    depth: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: depth.then(|| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..wgpu::PipelineCompilationOptions::default()
            },
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn sky_map(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    whole(
        device,
        layout,
        module,
        ("vs_sky", "fs_sky_map"),
        &[Some(COLOUR.into())],
        &[],
        false,
    )
}

/// Adds to the colour that is there.
pub(crate) const ADDED: wgpu::ColorTargetState = wgpu::ColorTargetState {
    format: COLOUR,
    blend: Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }),
    write_mask: wgpu::ColorWrites::ALL,
};

fn beams(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    whole(
        device,
        layout,
        module,
        ("vs_beam", "fs_beam"),
        &[Some(ADDED)],
        &[],
        false,
    )
}
