// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4 (https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK):
// sdk/src/components/frameinterpolation/ffx_frameinterpolation.cpp. Copyright (C) 2024 Advanced Micro Devices, Inc.; the licence is in
// src/shaders/between/between.wgsl.
//! A picture between two drawn ones, made of both: the frame interpolation of AMD's FSR 3.1, written anew for `wgpu` in WGSL.
//!
//! It is a port and not AMD's library. What differs is told in the README of this folder.

#[cfg(target_os = "macos")]
mod metalfx;
mod pages;

use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use wgpu::BindingResource as R;
use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::{COLOUR, TEXTURE, picture};
use crate::timers::Timers;
use crate::upscale::smooth;
use crate::upscaling::compute::{Bound, Squares};

pub(crate) use pages::{PLAIN, Pages};
pub use pages::{Page, Pair};

const WIDEN: Program = Program::new(
    "between widen",
    Base::None,
    &[wgsl!("between/between"), wgsl!("between/widen")],
);
const SPREAD: Program = Program::new(
    "between spread",
    Base::None,
    &[wgsl!("between/between"), wgsl!("between/spread")],
);
const COARSER: Program = Program::new(
    "between coarser",
    Base::None,
    &[wgsl!("between/between"), wgsl!("between/coarser")],
);
const SEEN: Program = Program::new(
    "between seen",
    Base::None,
    &[
        wgsl!("between/between"),
        wgsl!("between/field"),
        wgsl!("between/seen"),
    ],
);
const MAKE: Program = Program::new(
    "between make",
    Base::None,
    &[
        wgsl!("between/between"),
        wgsl!("between/field"),
        wgsl!("between/make"),
    ],
);
const LAY: Program = Program::new(
    "between lay",
    Base::None,
    &[wgsl!("between/between"), wgsl!("between/lay")],
);

/// The programs, for the tests of all.
pub(crate) const PROGRAMS: &[Program] = &[WIDEN, SPREAD, COARSER, SEEN, MAKE, LAY];

/// The most levels that are read to fill a gap, in the field of the movements and in the picture.
const LEVELS: u32 = 11;

/// As the shaders have it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Numbers {
    drawn: Vec2,
    shown: Vec2,
    near: f32,
    corner: f32,
    age: f32,
    unused: f32,
}

/// A picture with all of its levels.
#[derive(Debug)]
struct Levels {
    size: (u32, u32),
    whole: wgpu::TextureView,
    each: Vec<wgpu::TextureView>,
}

fn half((width, height): (u32, u32)) -> (u32, u32) {
    ((width / 2).max(1), (height / 2).max(1))
}

impl Levels {
    /// Those below a picture of that size.
    fn below(gpu: &Gpu, label: &str, size: (u32, u32)) -> Self {
        let size = half(size);
        let count = (size.0.max(size.1).ilog2() + 1).min(LEVELS);
        let texture = written(gpu, label, size, COLOUR, count);
        let each = (0..count)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                })
            })
            .collect();
        Self {
            size,
            whole: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            each,
        }
    }
}

fn written(
    gpu: &Gpu,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    levels: u32,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels,
        format,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        ..TEXTURE
    })
}

/// What only goes with the size the scene is drawn at.
#[derive(Debug)]
struct Drawn {
    size: (u32, u32),
    moves: wgpu::TextureView,
    nearest_depth: wgpu::TextureView,
    depth_before: wgpu::Buffer,
    depth_between: wgpu::Buffer,
    field: wgpu::Buffer,
    field_levels: Levels,
    seen: wgpu::TextureView,
}

impl Drawn {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        let whole = |label, format| {
            written(gpu, label, size, format, 1).create_view(&wgpu::TextureViewDescriptor::default())
        };
        let numbers = |label, each: u64| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: u64::from(size.0) * u64::from(size.1) * 4 * each,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            size,
            moves: whole("between moves", COLOUR),
            nearest_depth: whole("between nearest depth", wgpu::TextureFormat::R32Float),
            depth_before: numbers("between depth before", 1),
            depth_between: numbers("between depth", 1),
            field: numbers("between field", 2),
            field_levels: Levels::below(gpu, "between field levels", size),
            seen: whole("between seen", PLAIN),
        }
    }
}

/// What goes with the size of the pictures.
#[derive(Debug)]
struct Shown {
    size: (u32, u32),
    /// The last two drawn pictures without an interface, as they are for the screen.
    clean: [wgpu::TextureView; 2],
    made: wgpu::TextureView,
    levels: Levels,
}

impl Shown {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        Self {
            size,
            clean: ["clean", "other clean"].map(|label| picture(&gpu.device, label, size, PLAIN, 1)),
            made: written(gpu, "between made", size, PLAIN, 1)
                .create_view(&wgpu::TextureViewDescriptor::default()),
            levels: Levels::below(gpu, "between levels", size),
        }
    }
}

/// What is known of the frame a picture is made for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment<'a> {
    pub drawn: (u32, u32),
    pub shown: (u32, u32),
    pub depth: &'a wgpu::TextureView,
    pub motion: &'a wgpu::TextureView,
    pub near: f32,
    /// The tangents of the halves of the field of view.
    pub half: Vec2,
    /// It has nothing to do with the last one.
    pub cut: bool,
    /// How far the picture was moved for this frame, in pixels of the drawn size, `y` down.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "MetalFX alone asks"))]
    pub jitter: Vec2,
    /// Seconds since the last one.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "MetalFX alone asks"))]
    pub elapsed: f32,
    pub timers: &'a Timers,
}

/// Makes the pictures between.
#[derive(Debug)]
pub(crate) struct Between {
    widen: Squares,
    spread: Squares,
    first_moves: Squares,
    next_moves: Squares,
    first_colours: Squares,
    next_colours: Squares,
    seen: Squares,
    make: Squares,
    pages: Pages,
    sampler: wgpu::Sampler,
    drawn: Option<Drawn>,
    shown: Option<Shown>,
    /// Which of the clean pictures was drawn last, and how many were made since the last cut.
    last: Option<(usize, u32)>,
    /// What does most of the work of the programs on a Mac where the settings want it.
    #[cfg(target_os = "macos")]
    metalfx: Option<metalfx::MetalFx>,
}

impl Between {
    /// Whether the programs run on this card. Every card promises enough, but some old drivers give less.
    pub fn fits(gpu: &Gpu) -> bool {
        let limits = gpu.device.limits();
        limits.max_storage_textures_per_shader_stage >= 2
            && limits.max_storage_buffers_per_shader_stage >= 3
            && limits.max_compute_workgroup_size_x >= 8
            && limits.max_compute_invocations_per_workgroup >= 64
    }

    pub fn new(gpu: &Gpu) -> Self {
        use Bound::{Depth, Exact, Numbers, Sampler, Smooth, Uniform, Written};
        let (reads, writes) = (Numbers { writes: false }, Numbers { writes: true });
        let coarser = |entry, field: bool| {
            let bound: &[Bound] = if field {
                &[Uniform, Exact, Written(COLOUR), reads]
            } else {
                &[Uniform, Exact, Written(COLOUR)]
            };
            Squares::new(gpu, &COARSER, entry, bound)
        };
        Self {
            widen: Squares::new(
                gpu,
                &WIDEN,
                "widen",
                &[
                    Uniform,
                    Depth,
                    Exact,
                    Written(COLOUR),
                    Written(wgpu::TextureFormat::R32Float),
                    writes,
                ],
            ),
            spread: Squares::new(
                gpu,
                &SPREAD,
                "spread",
                &[Uniform, Smooth, Smooth, Sampler, Exact, Exact, writes, writes],
            ),
            first_moves: coarser("first_moves", true),
            next_moves: coarser("next_moves", false),
            first_colours: coarser("first_colours", false),
            next_colours: coarser("next_colours", false),
            seen: Squares::new(
                gpu,
                &SEEN,
                "look",
                &[Uniform, reads, Exact, reads, reads, Exact, Written(PLAIN)],
            ),
            make: Squares::new(
                gpu,
                &MAKE,
                "make",
                &[
                    Uniform,
                    reads,
                    Exact,
                    Smooth,
                    Smooth,
                    Sampler,
                    Smooth,
                    Written(PLAIN),
                ],
            ),
            pages: Pages::new(gpu, &LAY),
            sampler: smooth(&gpu.device),
            drawn: None,
            shown: None,
            last: None,
            #[cfg(target_os = "macos")]
            metalfx: None,
        }
    }

    /// Whether Apple's MetalFX makes the pictures, where it is there.
    pub fn by_metalfx(&mut self, _gpu: &Gpu, _wanted: bool) {
        #[cfg(target_os = "macos")]
        if !_wanted {
            self.metalfx = None;
        } else if self.metalfx.is_none() {
            self.metalfx = metalfx::MetalFx::new(_gpu);
        }
    }

    /// What the library of the system does for the next [`Between::take`]: a list of commands which has to go to the card before that, and
    /// after the picture was drawn.
    pub fn apart(&mut self, _gpu: &Gpu, _moment: &Moment<'_>, _wanted: bool) -> Option<wgpu::CommandEncoder> {
        #[cfg(target_os = "macos")]
        if let Some(metalfx) = &mut self.metalfx {
            if !_wanted {
                metalfx.leave_out();
                return None;
            }
            let shown = self.shown.as_ref().filter(|shown| shown.size == _moment.shown)?;
            let last = self.last.filter(|_| !_moment.cut);
            let new = self.last.map_or(0, |(side, _)| 1 - side);
            let before = last.map_or(new, |(side, _)| side);
            let pictures = [before, new].map(|side| &shown.clean[side]);
            return metalfx.make(_gpu, _moment, pictures, last.is_some());
        }
        None
    }

    /// What the library of the system has made, if it has. The programs do it otherwise.
    fn made_apart(&self) -> Option<&wgpu::TextureView> {
        #[cfg(target_os = "macos")]
        return self.metalfx.as_ref()?.made();
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// The pair of pictures for a window.
    pub fn pages(&mut self) -> &mut Pages {
        &mut self.pages
    }

    /// The next picture has nothing to do with the last one.
    pub fn forget(&mut self) {
        self.last = None;
    }

    /// The picture the next frame is to be drawn into, [`PLAIN`] and without an interface.
    pub fn next(&mut self, gpu: &Gpu, size: (u32, u32)) -> wgpu::TextureView {
        if self.shown.as_ref().is_none_or(|shown| shown.size != size) {
            self.shown = None;
            self.forget();
        }
        let side = self.last.map_or(0, |(side, _)| 1 - side);
        let shown = self.shown.get_or_insert_with(|| Shown::new(gpu, size));
        shown.clean[side].clone()
    }

    /// Takes what was drawn into [`Between::next`] and makes the picture before it, if `wanted` and if there is one to go on from. Returns
    /// whether there is one. The pages of the pair have both then, without an interface.
    pub fn take(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        moment: &Moment<'_>,
        wanted: bool,
    ) -> bool {
        let Some(shown) = self.shown.as_ref().filter(|shown| shown.size == moment.shown) else {
            return false;
        };
        let side = self.last.map_or(0, |(side, _)| 1 - side);
        let made = self.last.filter(|_| wanted && !moment.cut);
        self.last = Some((side, made.map_or(0, |(_, age)| age.saturating_add(1))));
        let clean = &shown.clean[side];
        let Some((last_side, age)) = made else {
            let uniform = self.uniform(gpu, moment, 0);
            self.pages.lay(gpu, encoder, &uniform, clean, None, moment.timers);
            return false;
        };
        let uniform = self.uniform(gpu, moment, age);
        if let Some(made) = self.made_apart() {
            self.pages
                .lay(gpu, encoder, &uniform, clean, Some((made, None)), moment.timers);
            return true;
        }
        if self.drawn.as_ref().is_none_or(|drawn| drawn.size != moment.drawn) {
            self.drawn = Some(Drawn::new(gpu, moment.drawn));
        }
        let Some(drawn) = &self.drawn else { return false };
        for buffer in [&drawn.depth_before, &drawn.depth_between, &drawn.field] {
            encoder.clear_buffer(buffer, 0, None);
        }
        let mut whole_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("between"),
            timestamp_writes: None,
        });
        let pass = &mut whole_pass;
        let (numbers, smooth) = (uniform.as_entire_binding(), R::Sampler(&self.sampler));
        let view = R::TextureView;
        let (old, new) = (view(&shown.clean[last_side]), view(clean));
        let field = || drawn.field.as_entire_binding();
        self.widen.run(
            gpu,
            pass,
            drawn.size,
            &[
                numbers.clone(),
                view(moment.depth),
                view(moment.motion),
                view(&drawn.moves),
                view(&drawn.nearest_depth),
                drawn.depth_before.as_entire_binding(),
            ],
        );
        self.spread.run(
            gpu,
            pass,
            drawn.size,
            &[
                numbers.clone(),
                old.clone(),
                new.clone(),
                smooth.clone(),
                view(&drawn.moves),
                view(&drawn.nearest_depth),
                drawn.depth_between.as_entire_binding(),
                field(),
            ],
        );
        let levels = &drawn.field_levels;
        self.first_moves.run(
            gpu,
            pass,
            levels.size,
            // the picture isn't read, but something has to be there
            &[
                numbers.clone(),
                view(&drawn.moves),
                view(&levels.each[0]),
                field(),
            ],
        );
        coarsen(gpu, pass, &self.next_moves, &numbers, levels);
        self.seen.run(
            gpu,
            pass,
            drawn.size,
            &[
                numbers.clone(),
                field(),
                view(&levels.whole),
                drawn.depth_between.as_entire_binding(),
                drawn.depth_before.as_entire_binding(),
                view(&drawn.nearest_depth),
                view(&drawn.seen),
            ],
        );
        self.make.run(
            gpu,
            pass,
            shown.size,
            &[
                numbers.clone(),
                field(),
                view(&levels.whole),
                old,
                new,
                smooth,
                view(&drawn.seen),
                view(&shown.made),
            ],
        );
        let levels = &shown.levels;
        self.first_colours.run(
            gpu,
            pass,
            levels.size,
            &[numbers.clone(), view(&shown.made), view(&levels.each[0])],
        );
        coarsen(gpu, pass, &self.next_colours, &numbers, levels);
        drop(whole_pass);
        self.pages.lay(
            gpu,
            encoder,
            &uniform,
            clean,
            Some((&shown.made, Some(&levels.whole))),
            moment.timers,
        );
        true
    }

    fn uniform(&self, gpu: &Gpu, moment: &Moment<'_>, age: u32) -> wgpu::Buffer {
        let size = |(width, height): (u32, u32)| Vec2::new(width as f32, height as f32);
        let numbers = Numbers {
            drawn: size(moment.drawn),
            shown: size(moment.shown),
            near: moment.near,
            corner: (1.0 + moment.half.length_squared()).sqrt(),
            age: age as f32,
            unused: 0.0,
        };
        gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("between"),
            contents: bytemuck::bytes_of(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        })
    }
}

/// Makes each level after the first one from the one before.
fn coarsen(gpu: &Gpu, pass: &mut wgpu::ComputePass<'_>, program: &Squares, numbers: &R<'_>, levels: &Levels) {
    let mut size = levels.size;
    for pair in levels.each.windows(2) {
        size = half(size);
        program.run(
            gpu,
            pass,
            size,
            &[
                numbers.clone(),
                R::TextureView(&pair[0]),
                R::TextureView(&pair[1]),
            ],
        );
    }
}
