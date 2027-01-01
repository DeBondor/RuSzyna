// SPDX-License-Identifier: MPL-2.0
//! The pipelines of the scene: which program draws what into which pictures. The effects make theirs with [`make`] too, so that
//! they fit the same passes.

use crate::avatar::body::SkinVertex;
use crate::batches::{Batch, Known, Way};
use crate::effects::Switches;
use crate::gpu::Gpu;
use crate::layouts::Layouts;
use crate::mesh::GpuVertex;
use crate::renderer::painter::Drawer;
use crate::scenery::WireData;
use crate::shaders::{self, Program};
use crate::sky::stars::StarVertex;
use crate::targets::{ALBEDO, COLOUR, DEPTH, MOTION, NORMAL, REACTIVE};

/// What the opaque things write besides the colour, the movement and the reactive mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Surfaces {
    /// Nothing.
    #[default]
    None,
    /// The normals and the roughness.
    Normals,
    /// The albedo too.
    All,
}

/// What the pipelines depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shape {
    pub samples: u32,
    pub surfaces: Surfaces,
    /// The opaque and the transparent things are drawn in two passes, with room for the effects between them.
    pub split: bool,
    /// The depth of the opaque things is drawn before them.
    pub early_depth: bool,
    pub switches: Switches,
}

impl Shape {
    /// The entry of an opaque program for what is written: `name`, `name_normals` or `name_surface`.
    pub fn entry(&self, name: &str) -> String {
        let ending = match self.surfaces {
            Surfaces::None => "",
            Surfaces::Normals => "_normals",
            Surfaces::All => "_surface",
        };
        format!("{name}{ending}")
    }

    /// Whether the reactive mask is drawn. Only what blends frames together reads it, and with several samples a pixel nothing does.
    pub fn reacts(&self) -> bool {
        self.samples <= 1 || self.surfaces > Surfaces::None
    }

    /// The most bytes a sample of the opaque pass may take, as WebGPU counts them: 32 are promised everywhere.
    #[cfg(test)]
    fn bytes(self) -> u32 {
        // colour 8, movement 4, reactive 1 and a gap, normal 8, albedo 8
        match self.surfaces {
            Surfaces::None => 13,
            Surfaces::Normals => 22,
            Surfaces::All => 30,
        }
    }
}

/// The program for the card.
#[allow(
    unsafe_code,
    reason = "wgpu has no other way to leave the counters of the loops out"
)]
pub(crate) fn module(gpu: &Gpu, program: &Program) -> wgpu::ShaderModule {
    let checks = wgpu::ShaderRuntimeChecks {
        // a counter in each loop, against loops without an end, which keeps the driver from unrolling the short ones. The compiler of
        // Apple is better kept from it: unrolled, the larger programs are more than it can write down, and it ends with "Failed to encode."
        force_loop_bounding: cfg!(target_os = "macos"),
        // what is read from files gets no further than the end of a buffer
        ..wgpu::ShaderRuntimeChecks::checked()
    };
    let text = if gpu.rays().is_there() {
        program.text_with_rays()
    } else {
        program.text(gpu.takes_effects())
    };
    let module = wgpu::ShaderModuleDescriptor {
        label: Some(program.name),
        source: wgpu::ShaderSource::Wgsl(text.into()),
    };
    // SAFETY: the programs are our own, no part of them comes from a file of the player, and all of their loops end: a test looks at that.
    unsafe { gpu.device.create_shader_module_trusted(module, checks) }
}

/// What the pipelines of models are made with.
#[derive(Clone, Debug)]
pub(crate) struct Models {
    device: wgpu::Device,
    layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    shape: Shape,
}

/// Whether panes have a program of their own from the start. The compiler of Apple can't write down the one for all kinds of surfaces with the
/// drops on the panes in it, and ends with "Failed to encode."
const APART: bool = cfg!(target_os = "macos");

/// What nothing is drawn of in a frame, so that no program has to have it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Calm {
    /// Neither water nor snow lies on anything.
    pub bare: bool,
    /// There is neither snow nor ice but on lakes.
    pub mild: bool,
    /// No lamp is lit.
    pub unlit: bool,
}

impl Models {
    pub fn shape(&self) -> Shape {
        self.shape
    }

    /// A pipeline of the scene for models drawn in this way. With `known` it draws only what that is true of, in frames which are as calm as
    /// it says. The picture is the same, but the program is shorter, and the card runs more of it at a time.
    pub fn pipeline(&self, way: Way, two_sided: bool, known: Option<(Known, Calm)>) -> wgpu::RenderPipeline {
        let mut switches = self.shape.switches;
        if way != Way::Blended {
            // water is never among the opaque things, and compilers take long over what it brings
            switches = switches.without(Switches::LAKE);
        }
        if APART && known.is_none() {
            switches = switches.without(Switches::GLASS);
        }
        let mut constants: Vec<(&str, f64)> = Vec::new();
        if let Some((known, calm)) = known {
            switches = switches.without(known.needless());
            if calm.bare {
                switches = switches.without(Switches::GROUND);
            }
            constants.extend([("IS_KNOWN", 1.0), ("KNOWN", f64::from(known.0))]);
            for (on, name) in [(calm.bare, "BARE"), (calm.mild, "MILD"), (calm.unlit, "UNLIT")] {
                constants.extend(on.then_some((name, 1.0)));
            }
        }
        self.with(way, two_sided, switches, &constants)
    }

    /// The pipeline for all kinds of panes with what is on them, where the one for all kinds of surfaces comes without that ([`APART`]). It is for
    /// those which are seen through: panes are, and the one for things with holes can't be written down with the drops either.
    fn of_panes(&self, two_sided: bool) -> wgpu::RenderPipeline {
        // what no pane is, and the better water and snow on it, which would be too much again
        let others = [
            Switches::SWAY,
            Switches::TRACK,
            Switches::LINE_DUST,
            Switches::PLANTS,
            Switches::GROUND,
        ]
        .into_iter()
        .fold(Switches::LAKE, |all, switch| all | switch);
        self.with(Way::Blended, two_sided, self.shape.switches.without(others), &[])
    }

    fn with(
        &self,
        way: Way,
        two_sided: bool,
        switches: Switches,
        constants: &[(&str, f64)],
    ) -> wgpu::RenderPipeline {
        let corners = [per_vertex(size_of::<GpuVertex>(), &GpuVertex::ATTRIBUTES)];
        let skin = [per_vertex(size_of::<SkinVertex>(), &SkinVertex::ATTRIBUTES)];
        let names = [self.shape.entry("fs_opaque"), self.shape.entry("fs_holes")];
        let shape = Shape {
            switches,
            ..self.shape
        };
        let plain = Kind {
            vertex: "vs_model",
            fragment: &names[0],
            buffers: &corners,
            cull: !two_sided,
            constants,
            ..Kind::opaque("solid", &self.layout, &self.module)
        };
        let kind = match way {
            Way::Solid => plain,
            Way::Holes => Kind {
                label: "holes",
                fragment: &names[1],
                coverage: true,
                ..plain
            },
            Way::Blended => Kind {
                label: "blended",
                fragment: "fs_blend",
                stage: Stage::Transparent,
                mix: Mix::Over,
                moves: false,
                surfaces: false,
                writes_depth: false,
                ..plain
            },
            Way::Person => Kind {
                label: "person",
                vertex: "vs_person",
                buffers: &skin,
                cull: true,
                ..plain
            },
        };
        make(&self.device, shape, &kind)
    }
}

/// The pipelines of the scene.
#[derive(Clone, Debug)]
pub(crate) struct Pipelines {
    pub shape: Shape,
    pub models: Models,
    solid: [wgpu::RenderPipeline; 2],
    holes: [wgpu::RenderPipeline; 2],
    blended: [wgpu::RenderPipeline; 2],
    /// The blended ones for panes, where they aren't drawn by those above.
    panes: Option<[wgpu::RenderPipeline; 2]>,
    person: wgpu::RenderPipeline,
    pub cast_solid: wgpu::RenderPipeline,
    /// By the places of the corners alone.
    cast_laid: wgpu::RenderPipeline,
    pub cast_holes: wgpu::RenderPipeline,
    pub cast_person: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    pub sky_map: wgpu::RenderPipeline,
    pub star: wgpu::RenderPipeline,
    pub wire: wgpu::RenderPipeline,
    /// Their shadows.
    pub wire_cast: wgpu::RenderPipeline,
    early: Option<Early>,
}

/// The pipelines of the early depth.
#[derive(Clone, Debug)]
struct Early {
    solid: [wgpu::RenderPipeline; 2],
    /// By the places of the corners alone.
    laid: [wgpu::RenderPipeline; 2],
    holes: [wgpu::RenderPipeline; 2],
    person: wgpu::RenderPipeline,
}

/// Which pass of the scene a pipeline is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// That of the opaque things and the sky.
    Opaque,
    /// That of the transparent things: normals and albedo are not among its pictures when it is a pass of its own.
    Transparent,
}

/// How a program adds its colour to what is there.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mix {
    /// It takes its place.
    Replace,
    /// By its opacity.
    Over,
    /// Light on light.
    Add,
}

/// A pipeline of the scene.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Kind<'a> {
    pub label: &'a str,
    /// From [`Layouts::scene`].
    pub layout: &'a wgpu::PipelineLayout,
    /// Of a program with the base `Air` or `Lit`.
    pub module: &'a wgpu::ShaderModule,
    pub vertex: &'a str,
    pub fragment: &'a str,
    pub buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    pub stage: Stage,
    /// Triangles in a strip.
    pub strip: bool,
    /// The back sides are left out.
    pub cull: bool,
    pub mix: Mix,
    /// It writes its movement.
    pub moves: bool,
    /// It writes the reactive mask, the larger of what is there and what it gives.
    pub reacts: bool,
    /// It writes its normals and albedo, if anybody does.
    pub surfaces: bool,
    pub writes_depth: bool,
    /// The opacity is the share of the samples which are covered. The shader has the constant `EDGE_SAMPLES`.
    pub coverage: bool,
    /// Constants of the program besides those of the switches.
    pub constants: &'a [(&'a str, f64)],
}

impl<'a> Kind<'a> {
    /// Something opaque out of triangles, which hides what is behind it.
    pub fn opaque(label: &'a str, layout: &'a wgpu::PipelineLayout, module: &'a wgpu::ShaderModule) -> Self {
        Self {
            label,
            layout,
            module,
            vertex: "",
            fragment: "",
            buffers: &[],
            stage: Stage::Opaque,
            strip: false,
            cull: true,
            mix: Mix::Replace,
            moves: true,
            reacts: true,
            surfaces: true,
            writes_depth: true,
            coverage: false,
            constants: &[],
        }
    }

    /// Something seen through, made of two triangles for each instance.
    pub fn sprite(
        label: &'a str,
        layout: &'a wgpu::PipelineLayout,
        module: &'a wgpu::ShaderModule,
        mix: Mix,
    ) -> Self {
        Self {
            stage: Stage::Transparent,
            strip: true,
            cull: false,
            mix,
            moves: false,
            surfaces: false,
            writes_depth: false,
            ..Self::opaque(label, layout, module)
        }
    }
}

pub(crate) fn per_vertex(
    stride: usize,
    attributes: &[wgpu::VertexAttribute],
) -> Option<wgpu::VertexBufferLayout<'_>> {
    Some(wgpu::VertexBufferLayout {
        array_stride: stride as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes,
    })
}

pub(crate) fn per_instance(
    stride: usize,
    attributes: &[wgpu::VertexAttribute],
) -> Option<wgpu::VertexBufferLayout<'_>> {
    Some(wgpu::VertexBufferLayout {
        array_stride: stride as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes,
    })
}

/// Makes a pipeline for the scene.
pub(crate) fn make(device: &wgpu::Device, shape: Shape, kind: &Kind<'_>) -> wgpu::RenderPipeline {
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
        target(REACTIVE, largest, masked(kind.reacts)).filter(|_| shape.reacts()),
    ];
    if kind.stage == Stage::Opaque || !shape.split {
        if shape.surfaces >= Surfaces::Normals {
            targets.push(target(NORMAL, None, masked(kind.surfaces)));
        }
        if shape.surfaces == Surfaces::All {
            targets.push(target(ALBEDO, None, masked(kind.surfaces)));
        }
    }
    let coverage = kind.coverage && shape.samples > 1;
    let mut constants: Vec<(&str, f64)> = shape.switches.constants();
    constants.extend(kind.constants);
    if coverage {
        constants.push(("EDGE_SAMPLES", 1.0));
    }
    let compilation_options = wgpu::PipelineCompilationOptions {
        constants: &constants,
        ..wgpu::PipelineCompilationOptions::default()
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(kind.label),
        layout: Some(kind.layout),
        vertex: wgpu::VertexState {
            module: kind.module,
            entry_point: Some(kind.vertex),
            compilation_options: compilation_options.clone(),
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
            depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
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
            compilation_options,
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Pipelines {
    pub fn new(gpu: &Gpu, layouts: &Layouts, shape: Shape) -> Self {
        let device = &gpu.device;
        let of_frame = layouts.scene(gpu, "frame", None, false);
        let of_surface = layouts.scene(gpu, "surface", Some(&layouts.material), false);
        let of_cast = layouts.scene(gpu, "cast", Some(&layouts.material), true);
        let of_wire = layouts.scene(gpu, "wire", None, true);

        let surface = module(gpu, &shaders::SURFACE);
        let sky = module(gpu, &shaders::SKY);
        let lines = module(gpu, &shaders::LINES);

        let corners = [per_vertex(size_of::<GpuVertex>(), &GpuVertex::ATTRIBUTES)];
        let of_places = wgpu::vertex_attr_array![0 => Float32x3];
        let places = [per_vertex(size_of::<[f32; 3]>(), &of_places)];
        let skin = [per_vertex(size_of::<SkinVertex>(), &SkinVertex::ATTRIBUTES)];
        let stars_attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
        let stars = [per_instance(size_of::<StarVertex>(), &stars_attributes)];
        let wires = [per_instance(size_of::<WireData>(), &WireData::ATTRIBUTES)];

        let models = Models {
            device: device.clone(),
            layout: of_surface.clone(),
            module: surface.clone(),
            shape,
        };
        let main = |kind: Kind<'_>| {
            let switches = match kind.stage {
                // as for the models
                Stage::Opaque => shape.switches.without(Switches::LAKE),
                Stage::Transparent => shape.switches,
            };
            make(device, Shape { switches, ..shape }, &kind)
        };
        let casts = |vertex, fragment, buffers| {
            deep(
                device,
                &Deep {
                    label: "cast",
                    layout: &of_cast,
                    module: &surface,
                    vertex,
                    fragment,
                    buffers,
                    samples: 1,
                    // models are often open at their back, so both sides cast shadows
                    cull: false,
                    lines: false,
                    shadows: true,
                    switches: shape.switches,
                },
            )
        };
        let early = |vertex, fragment, buffers, cull| {
            deep(
                device,
                &Deep {
                    label: "early depth",
                    layout: &of_surface,
                    module: &surface,
                    vertex,
                    fragment,
                    buffers,
                    samples: shape.samples,
                    cull,
                    lines: false,
                    shadows: false,
                    switches: shape.switches,
                },
            )
        };
        let two_sided = [false, true];
        Self {
            shape,
            solid: two_sided.map(|two| models.pipeline(Way::Solid, two, None)),
            holes: two_sided.map(|two| models.pipeline(Way::Holes, two, None)),
            blended: two_sided.map(|two| models.pipeline(Way::Blended, two, None)),
            panes: (APART && shape.switches.has(Switches::GLASS))
                .then(|| two_sided.map(|two| models.of_panes(two))),
            person: models.pipeline(Way::Person, false, None),
            cast_solid: casts("vs_cast", None, &corners),
            cast_laid: casts("vs_cast_laid", None, &places),
            cast_holes: casts("vs_cast", Some("fs_cast"), &corners),
            cast_person: casts("vs_cast_person", None, &skin),
            early: shape.early_depth.then(|| Early {
                solid: two_sided.map(|two| early("vs_model", None, &corners, !two)),
                laid: two_sided.map(|two| early("vs_laid", None, &places, !two)),
                holes: two_sided.map(|two| early("vs_model", Some("fs_depth_holes"), &corners, !two)),
                person: early("vs_person", None, &skin, true),
            }),
            sky: main(Kind {
                vertex: "vs_sky",
                fragment: "fs_sky",
                cull: false,
                surfaces: false,
                writes_depth: false,
                ..Kind::opaque("sky", &of_frame, &sky)
            }),
            sky_map: whole(
                device,
                &of_frame,
                &sky,
                ("vs_sky", "fs_sky_map"),
                &[Some(COLOUR.into())],
                &shape.switches.constants(),
                false,
            ),
            star: main(Kind {
                vertex: "vs_star",
                fragment: "fs_star",
                buffers: &stars,
                stage: Stage::Opaque,
                reacts: false,
                ..Kind::sprite("star", &of_frame, &sky, Mix::Add)
            }),
            wire: main(Kind {
                vertex: "vs_wire",
                fragment: "fs_wire",
                buffers: &wires,
                moves: true,
                writes_depth: true,
                ..Kind::sprite("wire", &of_wire, &lines, Mix::Over)
            }),
            wire_cast: deep(
                device,
                &Deep {
                    label: "wire cast",
                    layout: &of_wire,
                    module: &lines,
                    vertex: "vs_wire_cast",
                    fragment: None,
                    buffers: &wires,
                    samples: 1,
                    cull: false,
                    lines: true,
                    shadows: true,
                    switches: shape.switches,
                },
            ),
            models,
        }
    }

    /// The pipeline for things of the scene, whatever they are made of.
    pub fn of(&self, batch: &Batch) -> &wgpu::RenderPipeline {
        let side = usize::from(batch.two_sided);
        match batch.way {
            Way::Solid => &self.solid[side],
            Way::Holes => &self.holes[side],
            Way::Blended => match &self.panes {
                Some(panes) if batch.known.is_pane() => &panes[side],
                _ => &self.blended[side],
            },
            Way::Person => &self.person,
        }
    }

    /// The pipeline for their early depth, if it is drawn.
    pub fn early(&self, batch: &Batch) -> Option<Drawer<'_>> {
        let (early, side) = (self.early.as_ref()?, usize::from(batch.two_sided));
        let places = batch.known == Known::LAID;
        let pipeline = match batch.way {
            Way::Solid if places => &early.laid[side],
            Way::Solid | Way::Blended => &early.solid[side],
            Way::Holes => &early.holes[side],
            Way::Person => &early.person,
        };
        Some(Drawer { pipeline, places })
    }

    /// The pipeline for their shadows.
    pub fn casting(&self, batch: &Batch) -> Drawer<'_> {
        let places = batch.known == Known::LAID;
        let pipeline = match batch.way {
            Way::Solid if places => &self.cast_laid,
            Way::Solid | Way::Blended => &self.cast_solid,
            Way::Holes => &self.cast_holes,
            Way::Person => &self.cast_person,
        };
        Drawer { pipeline, places }
    }
}

/// A pipeline which writes the depth alone.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Deep<'a> {
    pub label: &'a str,
    pub layout: &'a wgpu::PipelineLayout,
    pub module: &'a wgpu::ShaderModule,
    pub vertex: &'a str,
    /// It throws pixels away.
    pub fragment: Option<&'a str>,
    pub buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    pub samples: u32,
    pub cull: bool,
    /// Lines of two corners each, not triangles.
    pub lines: bool,
    /// Into a map of the shadows, where the depth is not reversed. Otherwise into the early depth of the scene.
    pub shadows: bool,
    pub switches: Switches,
}

/// Makes a pipeline for the maps of the shadows or for the early depth.
pub(crate) fn deep(device: &wgpu::Device, deep: &Deep<'_>) -> wgpu::RenderPipeline {
    let constants = deep.switches.constants();
    let mut fragment_constants = constants.clone();
    if !deep.shadows && deep.samples > 1 {
        fragment_constants.push(("EDGE_SAMPLES", 1.0));
    }
    let (compare, bias) = if deep.shadows && deep.lines {
        // a card pushes only triangles away
        (wgpu::CompareFunction::LessEqual, wgpu::DepthBiasState::default())
    } else if deep.shadows {
        let bias = wgpu::DepthBiasState {
            constant: 2,
            slope_scale: 1.5,
            clamp: 0.0,
        };
        (wgpu::CompareFunction::LessEqual, bias)
    } else {
        (
            wgpu::CompareFunction::GreaterEqual,
            wgpu::DepthBiasState::default(),
        )
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(deep.label),
        layout: Some(deep.layout),
        vertex: wgpu::VertexState {
            module: deep.module,
            entry_point: Some(deep.vertex),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..wgpu::PipelineCompilationOptions::default()
            },
            buffers: deep.buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if deep.lines {
                wgpu::PrimitiveTopology::LineList
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            cull_mode: deep.cull.then_some(wgpu::Face::Back),
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(compare),
            stencil: wgpu::StencilState::default(),
            bias,
        }),
        multisample: wgpu::MultisampleState {
            count: deep.samples,
            ..wgpu::MultisampleState::default()
        },
        fragment: deep.fragment.map(|fragment| wgpu::FragmentState {
            module: deep.module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &fragment_constants,
                ..wgpu::PipelineCompilationOptions::default()
            },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_takes_no_more_than_every_card_gives() {
        let most = wgpu::Limits::defaults().max_color_attachment_bytes_per_sample;
        for surfaces in [Surfaces::None, Surfaces::Normals, Surfaces::All] {
            let shape = Shape {
                surfaces,
                ..Shape::default()
            };
            assert!(shape.bytes() <= most);
        }
    }
}
