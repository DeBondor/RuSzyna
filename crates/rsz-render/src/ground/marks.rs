// SPDX-License-Identifier: MPL-2.0
//! Marks in the snow: of soles, tyres, wheels and ploughs. New ones are drawn from above into a box around the camera which repeats,
//! and all of them fill while snow is brought. The last ones are remembered here too, so that they are there again when the
//! camera comes back.

use std::collections::VecDeque;

use glam::{DVec2, DVec3, Vec2, Vec4};

use crate::buffers::Growing;
use crate::effects::{Setup, Work};
use crate::gpu::Gpu;
use crate::layouts::uniform_entry;
use crate::pipelines::{module, per_instance};
use crate::shaders::{Base, Program, wgsl};
use crate::targets::TEXTURE;

use super::{GroundSettings, Snow};

pub(super) const MARKS: Program = Program::new("marks", Base::None, &[wgsl!("ground/marks")]);

/// A stroke of something which presses the snow down or pushes it away. Give what moves one from where it was in the last frame
/// to where it is; the strokes join. Steps of a few centimetres and more are enough.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// Where it begins, in the world: the middle of the heel, of the tyre, of the plough. The height is that of the ground.
    pub from: DVec3,
    /// Where it ends: the middle of the ball of the foot.
    pub to: DVec3,
    /// Half of its width, metres.
    pub half_width: f32,
    /// What made it.
    pub kind: MarkKind,
}

/// What leaves a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// The sole of the left foot. It presses the snow to a third.
    LeftFoot,
    /// The sole of the right foot.
    RightFoot,
    /// A tyre: it presses the snow to an eighth and pushes some of it aside.
    Tyre,
    /// A wheel of a railway vehicle, whose flange cuts through to the bed.
    Wheel,
    /// A plough: it clears the way and leaves banks at both sides.
    Plough,
}

impl MarkKind {
    fn number(self) -> f32 {
        match self {
            Self::LeftFoot => 0.0,
            Self::RightFoot => 1.0,
            Self::Tyre => 2.0,
            Self::Wheel => 3.0,
            Self::Plough => 4.0,
        }
    }

    /// What it leaves of a depth of snow, and how high it pushes it up beside, metres.
    fn leaves(self, depth: f32) -> (f32, f32) {
        match self {
            // even deep snow holds a foot at some depth
            Self::LeftFoot | Self::RightFoot => ((depth * 0.35).max(depth - 0.35), (depth * 0.08).min(0.02)),
            Self::Tyre => ((depth * 0.12).max(depth - 0.4), (depth * 0.25).min(0.05)),
            Self::Wheel => (0.0, 0.0),
            Self::Plough => ((depth * 0.05).min(0.015), (depth * 0.8).min(0.6)),
        }
    }
}

/// A mark as it is remembered.
#[derive(Clone, Copy, Debug)]
struct Kept {
    mark: Mark,
    left: f32,
    pushed: f32,
    deep: f32,
    /// Snow brought until it was made.
    brought: f64,
}

/// `Stroke` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Stroke {
    from_to: [f32; 4],
    shape: [f32; 4],
    shift: [f32; 2],
    deep: f32,
}

/// `Patch` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Patch {
    low_high: [f32; 4],
    value: [f32; 2],
}

const STROKE: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x2, 3 => Float32];
const PATCH: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2];
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// In the place of a height where there is no mark, metres.
const NONE: f32 = 10.0;
/// Snow is brought to the marks in steps of this, metres.
const FILL: f64 = 0.001;
/// The box follows the camera in steps of so many texels.
const STEP: f64 = 32.0;
/// Shallower snow holds no marks, metres.
const LEAST: f32 = 0.004;
/// The most marks taken from the application in a frame.
const MOST: usize = 8192;

#[derive(Debug)]
struct Made {
    side: u32,
    texel: f32,
    view: wgpu::TextureView,
    array: wgpu::TextureView,
    rules: wgpu::Buffer,
    group: wgpu::BindGroup,
    clear: wgpu::RenderPipeline,
    fill: wgpu::RenderPipeline,
    stamp: wgpu::RenderPipeline,
    strokes: Growing,
    patches: Growing,
}

/// The marks around the camera.
#[derive(Debug, Default)]
pub(super) struct Marks {
    made: Option<Made>,
    kept: VecDeque<Kept>,
    most: usize,
    /// Middle of the box, in the world.
    middle: Option<DVec2>,
    /// Snow brought to the picture so far.
    brought: f64,
}

/// A rectangle in the world along `x` and `z`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    low: DVec2,
    high: DVec2,
}

/// What of the box around `now` was not in that around `old`.
fn strips(old: DVec2, now: DVec2, side: f64) -> Vec<Area> {
    let half = DVec2::splat(side * 0.5);
    let moved = now - old;
    if moved.abs().max_element() >= side {
        return vec![Area {
            low: now - half,
            high: now + half,
        }];
    }
    let mut strips = Vec::new();
    if moved.x != 0.0 {
        let (low, high) = if moved.x > 0.0 {
            (old.x + half.x, now.x + half.x)
        } else {
            (now.x - half.x, old.x - half.x)
        };
        strips.push(Area {
            low: DVec2::new(low, now.y - half.y),
            high: DVec2::new(high, now.y + half.y),
        });
    }
    if moved.y != 0.0 {
        let (low, high) = if moved.y > 0.0 {
            (old.y + half.y, now.y + half.y)
        } else {
            (now.y - half.y, old.y - half.y)
        };
        strips.push(Area {
            low: DVec2::new(now.x - half.x, low),
            high: DVec2::new(now.x + half.x, high),
        });
    }
    strips
}

impl Area {
    /// Its pieces in the box which repeats, from 0 to `side`.
    fn wrapped(&self, side: f64) -> Vec<Vec4> {
        let pieces = |low: f64, high: f64| -> Vec<(f64, f64)> {
            if high - low >= side {
                return vec![(0.0, side)];
            }
            let (first, long) = (low.rem_euclid(side), high - low);
            if first + long <= side {
                vec![(first, first + long)]
            } else {
                vec![(first, side), (0.0, first + long - side)]
            }
        };
        let (along_x, along_z) = (
            pieces(self.low.x, self.high.x),
            pieces(self.low.y, self.high.y),
        );
        along_x
            .iter()
            .flat_map(|x| {
                along_z
                    .iter()
                    .map(|z| Vec4::new(x.0 as f32, z.0 as f32, x.1 as f32, z.1 as f32))
            })
            .collect()
    }
}

fn flat(place: DVec3) -> DVec2 {
    DVec2::new(place.x, place.z)
}

impl Kept {
    fn margin(&self) -> f64 {
        f64::from(self.mark.half_width) + 1.5
    }

    fn touches(&self, area: &Area) -> bool {
        let (from, to) = (flat(self.mark.from), flat(self.mark.to));
        let margin = DVec2::splat(self.margin());
        let (low, high) = (from.min(to) - margin, from.max(to) + margin);
        low.cmplt(area.high).all() && high.cmpgt(area.low).all()
    }

    /// As it is drawn, once for each edge of the box it lies over; nothing once snow has filled it.
    fn strokes(&self, middle: DVec2, side: f64, brought: f64, out: &mut Vec<Stroke>) {
        let fallen = (brought - self.brought).max(0.0) as f32;
        let left = self.left + fallen;
        if left >= self.deep {
            return;
        }
        let (from, to) = (
            (flat(self.mark.from) - middle).as_vec2(),
            (flat(self.mark.to) - middle).as_vec2(),
        );
        let corner = middle.rem_euclid(DVec2::splat(side));
        let margin = Vec2::splat(self.margin() as f32);
        let (low, high) = (from.min(to) - margin, from.max(to) + margin);
        for x in -1..=1 {
            for z in -1..=1 {
                let shift = (corner + DVec2::new(f64::from(x), f64::from(z)) * side).as_vec2();
                let seen = (low + shift).cmplt(Vec2::splat(side as f32)).all()
                    && (high + shift).cmpgt(Vec2::ZERO).all();
                if seen {
                    out.push(Stroke {
                        from_to: [from.x, from.y, to.x, to.y],
                        shape: [
                            self.mark.half_width,
                            self.mark.kind.number(),
                            left,
                            (self.pushed - fallen * 0.5).max(0.0),
                        ],
                        shift: shift.to_array(),
                        deep: self.deep,
                    });
                }
            }
        }
    }
}

impl Marks {
    pub fn set(&mut self, setup: &Setup<'_>, settings: &GroundSettings) {
        let wanted = settings.cover && settings.marks_size > 0 && setup.gpu.takes_effects();
        if !wanted {
            *self = Self::default();
            return;
        }
        self.most = settings.marks_kept;
        let same = |made: &Made| made.side == settings.marks_size && made.texel == settings.marks_texel;
        if !self.made.as_ref().is_some_and(same) {
            self.made = Some(Made::new(setup.gpu, settings.marks_size, settings.marks_texel));
            // the remembered ones are drawn again
            self.middle = None;
        }
    }

    /// The picture for the shaders, once anything was drawn into it.
    pub fn picture(&self) -> Option<&wgpu::TextureView> {
        self.middle?;
        self.made.as_ref().map(|made| &made.array)
    }

    /// What the shaders need to find a place in the picture: `marks` of `GroundData`.
    pub fn numbers(&self, camera: DVec3) -> Vec4 {
        let (Some(made), Some(_)) = (&self.made, self.middle) else {
            return Vec4::ZERO;
        };
        if self.kept.is_empty() {
            return Vec4::ZERO;
        }
        let side = made.size();
        let reach = side * 0.5 - f64::from(made.texel) * (STEP + 2.0);
        Vec4::new(
            camera.x.rem_euclid(side) as f32,
            camera.z.rem_euclid(side) as f32,
            side as f32,
            reach as f32,
        )
    }

    /// Forgets all marks.
    pub fn clear(&mut self) {
        self.kept.clear();
        self.middle = None;
    }

    /// Takes the new marks and draws what has to be drawn. `snow` is what lies in the open.
    pub fn work(&mut self, work: &mut Work<'_, '_>, snow: &Snow, new: &[Mark]) {
        let Some(made) = &mut self.made else { return };
        if snow.depth < LEAST {
            // it has melted, and the marks with it
            self.kept.clear();
            self.middle = None;
            return;
        }
        // another scenery, or one begun anew
        if snow.brought < self.brought - 0.01 || snow.brought > self.brought + 5.0 {
            for kept in &mut self.kept {
                kept.brought = snow.brought;
            }
            self.brought = snow.brought;
            self.middle = None;
        }
        let first_new = self.kept.len();
        let sound = |mark: &&Mark| {
            mark.from.is_finite()
                && mark.to.is_finite()
                && mark.half_width.is_finite()
                && mark.from.distance(mark.to) < 50.0
        };
        for mark in new.iter().filter(sound).take(MOST) {
            let (left, pushed) = mark.kind.leaves(snow.depth);
            self.kept.push_back(Kept {
                mark: Mark {
                    half_width: mark.half_width.clamp(0.005, 5.0),
                    ..*mark
                },
                left,
                pushed,
                // the snow may lie deeper there than in the open, up to where a wall still gets to the top
                deep: (snow.depth * 2.0).min(snow.depth + 0.5),
                brought: snow.brought,
            });
        }
        let dropped = self.kept.len().saturating_sub(self.most);
        self.kept.drain(..dropped);
        let first_new = first_new.saturating_sub(dropped);
        if self.kept.is_empty() {
            return;
        }

        let side = made.size();
        let camera = flat(work.scene.look.camera.position);
        let step = f64::from(made.texel) * STEP;
        let middle = (camera / step).round() * step;
        let empty = |area: Vec4| Patch {
            low_high: area.to_array(),
            value: [NONE, 0.0],
        };
        let mut clears: Vec<Patch> = Vec::new();
        let mut fills: Vec<Patch> = Vec::new();
        let mut strokes = Vec::new();
        let news = |strokes: &mut Vec<Stroke>, kept: &VecDeque<Kept>, brought| {
            for kept in kept.iter().skip(first_new) {
                kept.strokes(middle, side, brought, strokes);
            }
        };
        match self.middle {
            None => {
                self.brought = snow.brought;
                clears.push(empty(Vec4::new(0.0, 0.0, side as f32, side as f32)));
                for kept in &self.kept {
                    kept.strokes(middle, side, self.brought, &mut strokes);
                }
            }
            Some(old) => {
                let fallen = snow.brought - self.brought;
                if fallen >= FILL {
                    self.brought = snow.brought;
                    fills.push(Patch {
                        low_high: [0.0, 0.0, side as f32, side as f32],
                        value: [fallen as f32, fallen as f32 * 0.5],
                    });
                }
                let strips = strips(old, middle, side);
                clears.extend(strips.iter().flat_map(|strip| strip.wrapped(side)).map(empty));
                if !strips.is_empty() {
                    let old = self.kept.iter().take(first_new);
                    for kept in old.filter(|kept| strips.iter().any(|strip| kept.touches(strip))) {
                        kept.strokes(middle, side, self.brought, &mut strokes);
                    }
                }
                news(&mut strokes, &self.kept, self.brought);
            }
        }
        self.middle = Some(middle);
        if clears.is_empty() && fills.is_empty() && strokes.is_empty() {
            return;
        }
        made.draw(work, &clears, &fills, &strokes);
    }

    #[cfg(test)]
    pub fn remembered(&self) -> usize {
        self.kept.len()
    }
}

impl Made {
    fn new(gpu: &Gpu, side: u32, texel: f32) -> Self {
        let device = &gpu.device;
        let whole = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("marks"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            ..TEXTURE
        });
        let rules = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("marks"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let size = side as f32 * texel;
        gpu.queue
            .write_buffer(&rules, 0, bytemuck::bytes_of(&[size, size * 0.5, texel, 0.0]));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("marks"),
            entries: &[uniform_entry(0, false, 16)],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("marks"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: rules.as_entire_binding(),
            }],
        });
        let of_pipeline = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("marks"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = module(gpu, &MARKS);
        let pipeline = |(vertex, fragment), buffer, operation: Option<wgpu::BlendOperation>| {
            let both = |operation| wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("marks"),
                layout: Some(&of_pipeline),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[buffer],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..wgpu::PrimitiveState::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: operation.map(|operation| wgpu::BlendState {
                            color: both(operation),
                            alpha: both(operation),
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let patch = || per_instance(size_of::<Patch>(), &PATCH);
        let of_patch = ("vs_patch", "fs_patch");
        Self {
            side,
            texel,
            view: whole.create_view(&wgpu::TextureViewDescriptor::default()),
            array: whole.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..wgpu::TextureViewDescriptor::default()
            }),
            clear: pipeline(of_patch, patch(), None),
            fill: pipeline(of_patch, patch(), Some(wgpu::BlendOperation::Add)),
            stamp: pipeline(
                ("vs_mark", "fs_mark"),
                per_instance(size_of::<Stroke>(), &STROKE),
                Some(wgpu::BlendOperation::Min),
            ),
            strokes: Growing::new(gpu, "strokes", wgpu::BufferUsages::VERTEX),
            patches: Growing::new(gpu, "patches", wgpu::BufferUsages::VERTEX),
            rules,
            group,
        }
    }

    fn size(&self) -> f64 {
        f64::from(self.texel) * f64::from(self.side)
    }

    fn draw(&mut self, work: &mut Work<'_, '_>, clears: &[Patch], fills: &[Patch], strokes: &[Stroke]) {
        let gpu = work.scene.gpu();
        // first all the snow which fell since, then what comes into the box is emptied, then the marks: they are up to date
        let patches: Vec<Patch> = fills.iter().chain(clears).copied().collect();
        self.patches.write(gpu, &patches);
        self.strokes.write(gpu, strokes);
        let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("marks"),
            color_attachments: &[crate::targets::kept_attachment(&self.view)],
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.patches.buffer.slice(..));
        let (filled, all) = (fills.len() as u32, patches.len() as u32);
        if filled > 0 {
            pass.set_pipeline(&self.fill);
            pass.draw(0..4, 0..filled);
        }
        if all > filled {
            pass.set_pipeline(&self.clear);
            pass.draw(0..4, filled..all);
        }
        if !strokes.is_empty() {
            pass.set_pipeline(&self.stamp);
            pass.set_vertex_buffer(0, self.strokes.buffer.slice(..));
            pass.draw(0..4, 0..strokes.len() as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(strips: &[Area]) -> f64 {
        strips
            .iter()
            .map(|strip| (strip.high - strip.low).element_product())
            .sum()
    }

    #[test]
    fn what_comes_into_the_box_is_what_the_camera_went() {
        let side = 80.0;
        let old = DVec2::new(1000.0, -500.0);
        assert!(strips(old, old, side).is_empty());
        let ahead = strips(old, old + DVec2::new(4.0, 0.0), side);
        assert_eq!(ahead.len(), 1);
        assert_eq!(area(&ahead), 320.0);
        assert_eq!(ahead[0].low, DVec2::new(1040.0, -540.0));
        // aslant: both strips, whose corner is counted twice
        assert_eq!(
            area(&strips(old, old + DVec2::new(-4.0, 2.0), side)),
            320.0 + 160.0
        );
        assert_eq!(
            area(&strips(old, old + DVec2::splat(500.0), side)),
            side * side
        );
    }

    #[test]
    fn a_strip_over_the_edge_of_the_box_is_cut() {
        let strip = Area {
            low: DVec2::new(78.0, 10.0),
            high: DVec2::new(83.0, 20.0),
        };
        let pieces = strip.wrapped(80.0);
        assert_eq!(
            pieces,
            [
                Vec4::new(78.0, 10.0, 80.0, 20.0),
                Vec4::new(0.0, 10.0, 3.0, 20.0)
            ]
        );
        let below_zero = Area {
            low: DVec2::splat(-90.0),
            high: DVec2::splat(-85.0),
        };
        assert_eq!(below_zero.wrapped(80.0), [Vec4::new(70.0, 70.0, 75.0, 75.0)]);
    }

    fn step(at: DVec3) -> Kept {
        Kept {
            mark: Mark {
                from: at,
                to: at + DVec3::Z * 0.2,
                half_width: 0.05,
                kind: MarkKind::LeftFoot,
            },
            left: 0.03,
            pushed: 0.01,
            deep: 0.1,
            brought: 2.0,
        }
    }

    #[test]
    fn a_mark_is_drawn_where_it_belongs_in_the_box_and_fills_with_snow() {
        let (middle, side) = (DVec2::new(1000.0, 1000.0), 80.0);
        let mut strokes = Vec::new();
        step(DVec3::new(1010.0, 5.0, 1003.0)).strokes(middle, side, 2.0, &mut strokes);
        assert_eq!(strokes.len(), 1);
        let place = strokes[0].from_to[0] + strokes[0].shift[0];
        assert!((f64::from(place) - 1010.0_f64.rem_euclid(side)).abs() < 1e-3, "{place}");

        // over the edge, which is at 1040 (a whole number of sides): on both ends of the box
        strokes.clear();
        step(DVec3::new(1039.8, 5.0, 1003.0)).strokes(DVec2::new(1030.0, 1000.0), side, 2.0, &mut strokes);
        assert_eq!(strokes.len(), 2);

        strokes.clear();
        step(DVec3::new(1010.0, 5.0, 1003.0)).strokes(middle, side, 2.02, &mut strokes);
        assert!((strokes[0].shape[2] - 0.05).abs() < 1e-6, "2 cm fell into it");
        strokes.clear();
        step(DVec3::new(1010.0, 5.0, 1003.0)).strokes(middle, side, 2.08, &mut strokes);
        assert!(strokes.is_empty(), "it is full");
    }

    #[test]
    fn each_thing_leaves_less_snow_than_there_was() {
        use MarkKind as K;
        for depth in [0.01, 0.1, 0.5, 2.0] {
            for kind in [K::LeftFoot, K::RightFoot, K::Tyre, K::Wheel, K::Plough] {
                let (left, pushed) = kind.leaves(depth);
                assert!(
                    (0.0..depth).contains(&left) && pushed >= 0.0,
                    "{kind:?} in {depth}: {left} {pushed}"
                );
            }
            assert!(K::Plough.leaves(depth).0 < K::Tyre.leaves(depth).0);
            assert!(K::Tyre.leaves(depth).0 < K::LeftFoot.leaves(depth).0);
        }
    }
}
