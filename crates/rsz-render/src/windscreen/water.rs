// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/windscreenwater.cpp, rendering/vulkan14/vulkan14water.cpp
//! The water, the snow, the frost and the dirt on the panes of a cab, as the card works them out.

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Vec2, Vec3};

use crate::effects::{Look, Work};
use crate::gpu::Gpu;
use crate::ids::TextureId;
use crate::lamps::kernel::{Bind, Kernels, computing, storage, uniform, view};
use crate::pipelines::module;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::{DEPTH, TEXTURE, depth_attachment, picture};

use super::panes::{Atlas, MOST_PANES, Pane, Panes};
use super::{Blade, WetCab, WindscreenSettings};

const RULES: &str = wgsl!("windscreen/rules");
pub(super) const WATER: Program = Program::new("water", Base::None, &[RULES, wgsl!("windscreen/water")]);
pub(super) const COVER: Program = Program::new("cover", Base::None, &[RULES, wgsl!("windscreen/cover")]);
pub(super) const DROPS: Program = Program::new("drops", Base::None, &[RULES, wgsl!("windscreen/drops")]);
pub(super) const PATTERN: Program =
    Program::new("pattern", Base::None, &[RULES, wgsl!("windscreen/pattern")]);
pub(super) const BAKE: Program = Program::new("panes", Base::None, &[wgsl!("windscreen/bake")]);

/// How fast rain and snow fall, m/s, and the share of the wind they drift with.
const RAIN_FALL: f32 = 7.0;
const SNOW_FALL: f32 = 1.1;
const WIND_SHARE: f32 = 0.5;
/// The smallest drop of rain which lands as one of its own, mm; the rest is mist.
const LEAST_DROP: f32 = 0.5;
/// Eddies bring rain to glass which is turned away from it too: as much as if it came at it so fast, m/s. The original has them for the snow alone,
/// and with it an upright window of a standing train stays dry in a downpour.
const EDDIES: f32 = 0.6;
/// Water a flake brings, mm3.
const FLAKE_WATER: f32 = 1.4;
/// The most landings tried in a step.
const MOST_LANDINGS: u32 = 2048;
/// The longest step, seconds: a longer frame slows the water down rather than let it jump.
const LONGEST_STEP: f32 = 0.05;
/// After so many seconds without rain nothing moves on the glass of a train that stands; what is there stays in its picture.
const DRY: f32 = 900.0;
/// Side of the picture of the patterns, texels.
pub(super) const PATTERN_SIDE: u32 = 512;
const PICTURES: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// `PaneRules` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct PaneRules {
    corner_size: [f32; 4],
    weight_rise: [f32; 4],
    flow: [f32; 4],
    splash: [f32; 4],
    phases_now: [f32; 4],
    phases_before: [f32; 4],
    blades_now: [[f32; 4]; 4],
    blades_before: [[f32; 4]; 4],
    landings: [u32; 4],
}

/// `GlassRules` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Rules {
    size: [f32; 4],
    step: [f32; 4],
    air: [f32; 4],
    rain: [f32; 4],
    cover: [f32; 4],
    counts: [u32; 4],
    more: [u32; 4],
    panes: [PaneRules; MOST_PANES],
}

/// Bytes of `Drop` in the shader.
const DROP: u64 = 48;
const GRID_CELL: f32 = 0.008;
const CELL_DROPS: u32 = 12;

/// The rain or snow as it comes to a square metre of the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Fall {
    /// 0 to 1.
    heavy: f32,
    snow: bool,
    /// Drops above [`LEAST_DROP`] or flakes in a second.
    count: f32,
    /// 1 / the mean of the diameters above the least one, 1/mm.
    lambda: f32,
    /// m/s.
    speed: f32,
}

impl Fall {
    /// As many drops as the rain gives water, from 1 mm/h to 30 mm/h, in the sizes Marshall and Palmer found.
    fn new(heavy: f32, snow: bool) -> Self {
        let heavy = if heavy.is_finite() { heavy.clamp(0.0, 1.0) } else { 0.0 };
        let rate = 1.0 + 29.0 * heavy.powf(1.5);
        let lambda = 4.1 * rate.powf(-0.21);
        let water = rate / 3600.0 * 1e6;
        let count = if heavy <= 0.0 {
            0.0
        } else if snow {
            water * 0.25 / FLAKE_WATER
        } else {
            // the share of the water in the drops above the least one, and their mean volume
            let (x, d) = (lambda * LEAST_DROP, LEAST_DROP);
            let share = (-x).exp() * (1.0 + x + x * x / 2.0 + x * x * x / 6.0);
            let mean = std::f32::consts::PI / 6.0
                * (d * d * d
                    + 3.0 * d * d / lambda
                    + 6.0 * d / (lambda * lambda)
                    + 6.0 / (lambda * lambda * lambda));
            water * share / mean
        };
        Self {
            heavy,
            snow,
            count,
            lambda,
            speed: if snow { SNOW_FALL } else { RAIN_FALL },
        }
    }
}

/// A blade in the pictures: its ends, metres. Both the same: there is none.
fn blade_on(pane: &Pane, corner: Vec2, blade: &Blade) -> [f32; 4] {
    let flat = |place: Vec3| {
        let from = place - pane.centre;
        Vec2::new(from.dot(pane.right), from.dot(pane.up)) + pane.half
    };
    let away = |place: Vec3| (place - pane.centre).dot(pane.out).abs();
    let (from, to) = (flat(blade.from), flat(blade.to));
    let middle = (from + to) * 0.5;
    let reaches = away(blade.from).max(away(blade.to)) < 0.2 + pane.bent
        && middle.cmpgt(Vec2::splat(-0.5)).all()
        && middle.cmplt(pane.half * 2.0 + 0.5).all()
        && (to - from).length() > 0.02
        && from.is_finite()
        && to.is_finite();
    if reaches {
        let (from, to) = (from + corner, to + corner);
        [from.x, from.y, to.x, to.y]
    } else {
        [0.0; 4]
    }
}

/// How the air, the rain and the weight act along a pane. `up`, `air`: in the frame of the cab.
fn forces(pane: &Pane, up: Vec3, air: Vec3, fall: &Fall) -> ([f32; 4], [f32; 4], [f32; 3]) {
    let flat = |way: Vec3| Vec2::new(way.dot(pane.right), way.dot(pane.up));
    let climb = flat(up);
    let rise = if climb.length() > 0.1 { climb.normalize() } else { Vec2::ZERO };
    let along = flat(air);
    let coming = air - up * fall.speed;
    let facing = -coming.dot(pane.out);
    let glancing = flat(coming);
    let flat_share = glancing.length() / coming.length().max(1e-3);
    let forward = glancing.normalize_or(Vec2::X);
    (
        [-climb.x, -climb.y, rise.x, rise.y],
        [along.x, along.y, -air.dot(pane.out), facing],
        [forward.x, forward.y, flat_share],
    )
}

#[derive(Clone, Copy, Debug)]
struct Motion {
    phases: [f32; 4],
    blades: [[[f32; 4]; 4]; MOST_PANES],
}

#[derive(Debug)]
struct PaneDraw {
    pane: usize,
    mask: TextureId,
    corners: std::ops::Range<u32>,
}

/// The water on the panes of one cab.
#[derive(Debug)]
pub(super) struct Water {
    /// Of the panes and the settings it was made for.
    stamp: u64,
    settings: WindscreenSettings,
    pub atlas: Atlas,
    cells: [u32; 2],
    grid: [u32; 2],
    water: Kernels<8>,
    cover: Kernels<1>,
    water_group: wgpu::BindGroup,
    cover_groups: [wgpu::BindGroup; 2],
    pattern: Option<(Kernels<1>, wgpu::BindGroup)>,
    rules: wgpu::Buffer,
    drops_pipeline: wgpu::RenderPipeline,
    drops_group: wgpu::BindGroup,
    drops_picture: wgpu::TextureView,
    drops_depth: wgpu::TextureView,
    pub maps: wgpu::TextureView,
    #[cfg(test)]
    pub drops: wgpu::Buffer,
    // which pane is where, and the field of the wipers
    corners: wgpu::Buffer,
    corner_count: u32,
    masks: Vec<PaneDraw>,
    /// The generation of each mask as it was laid.
    laid: Vec<Option<u32>>,
    pane_map: wgpu::TextureView,
    wiper_map: wgpu::TextureView,
    lay_panes: wgpu::RenderPipeline,
    lay_field: wgpu::RenderPipeline,
    field_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    // what goes on
    begun: bool,
    time: f32,
    number: u32,
    /// Seconds since rain or snow fell.
    dry: f32,
    waiting: f32,
    landings: [f32; MOST_PANES],
    last: Option<Motion>,
}

impl Water {
    /// Whether it is of these panes and settings.
    pub fn fits(&self, panes: &Panes, settings: &WindscreenSettings) -> bool {
        self.stamp == panes.stamp && self.settings == *settings
    }

    pub fn new(gpu: &Gpu, panes: &Panes, settings: &WindscreenSettings) -> Self {
        let device = &gpu.device;
        let most = [settings.picture, settings.picture.min(2048)];
        let mut atlas = Atlas::new(panes.list(), most, settings.detail);
        atlas.size[1] = atlas.size[1].max(PATTERN_SIDE);
        let [width, height] = atlas.size;
        let cells = [width / 4, height / 4];
        let metres = |texels: u32| texels as f32 / atlas.scale;
        let grid = [width, height].map(|side| (metres(side) / GRID_CELL).ceil().max(1.0) as u32);

        let maps = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 3,
            },
            format: PICTURES,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            ..TEXTURE
        });
        let layer = |index| {
            maps.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: index,
                array_layer_count: Some(1),
                ..wgpu::TextureViewDescriptor::default()
            })
        };
        let whole = maps.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..wgpu::TextureViewDescriptor::default()
        });
        let of_cells = |label, format| picture(device, label, (cells[0], cells[1]), format, 1);
        let pane_map = of_cells("panes", wgpu::TextureFormat::R8Uint);
        let wiper_map = of_cells("field of the wipers", PICTURES);

        let rules = uniform::<Rules>(gpu, "glass");
        let count = u64::from(settings.drops);
        let drops = storage(gpu, "drops", count * DROP);
        let marks = storage(gpu, "states of the drops", (count * 5 + 4) * 4);
        let cells_of_grid = u64::from(grid[0]) * u64::from(grid[1]);
        let grid_buffer = storage(
            gpu,
            "grid of the drops",
            cells_of_grid * u64::from(1 + CELL_DROPS) * 4,
        );
        let trail = storage(
            gpu,
            "wetted paths",
            u64::from(width / 2) * u64::from(height / 2) * 4,
        );
        let covers = ["cover", "cover after"]
            .map(|label| storage(gpu, label, u64::from(cells[0]) * u64::from(cells[1]) * 16));
        let flat = wgpu::TextureViewDimension::D2;
        let water = Kernels::new(
            gpu,
            &WATER,
            &[
                Bind::Uniform,
                Bind::Change,
                Bind::Change,
                Bind::Change,
                Bind::Change,
                Bind::Picture(flat),
                Bind::Numbers(flat),
            ],
            [
                "wipe",
                "spawn",
                "move_drops",
                "clear_grid",
                "fill_grid",
                "merge",
                "gather",
                "settle",
            ],
        );
        let water_group = water.group(
            gpu,
            &[
                rules.as_entire_binding(),
                drops.as_entire_binding(),
                marks.as_entire_binding(),
                grid_buffer.as_entire_binding(),
                trail.as_entire_binding(),
                view(&wiper_map),
                view(&pane_map),
            ],
        );
        let cover = Kernels::new(
            gpu,
            &COVER,
            &[
                Bind::Uniform,
                Bind::Read,
                Bind::Change,
                Bind::Read,
                Bind::Picture(flat),
                Bind::Numbers(flat),
                Bind::Write(PICTURES, flat),
            ],
            ["cover_step"],
        );
        let cover_picture = layer(1);
        let cover_groups = [(0, 1), (1, 0)].map(|(from, to): (usize, usize)| {
            cover.group(
                gpu,
                &[
                    rules.as_entire_binding(),
                    covers[from].as_entire_binding(),
                    covers[to].as_entire_binding(),
                    trail.as_entire_binding(),
                    view(&wiper_map),
                    view(&pane_map),
                    view(&cover_picture),
                ],
            )
        });
        let pattern = Kernels::new(
            gpu,
            &PATTERN,
            &[Bind::Write(PICTURES, flat)],
            ["make_pattern"],
        );
        let pattern_group = pattern.group(gpu, &[view(&layer(2))]);

        let (drops_pipeline, drops_layout) = drops_pipeline(gpu);
        let drops_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("drops"),
            layout: &drops_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: rules.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: drops.as_entire_binding(),
                },
            ],
        });

        let (contents, masks) = laid_out(panes, &atlas);
        let corners = {
            use wgpu::util::DeviceExt;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("panes"),
                contents: if contents.is_empty() {
                    &[0; 20]
                } else {
                    bytemuck::cast_slice(&contents)
                },
                usage: wgpu::BufferUsages::VERTEX,
            })
        };
        let [lay_panes, lay_field] = bake_pipelines(gpu);
        Self {
            stamp: panes.stamp,
            settings: settings.clone(),
            cells,
            grid,
            water,
            cover,
            water_group,
            cover_groups,
            pattern: Some((pattern, pattern_group)),
            rules,
            drops_pipeline,
            drops_group,
            drops_picture: layer(0),
            drops_depth: picture(device, "depth of the drops", (width, height), DEPTH, 1),
            maps: whole,
            #[cfg(test)]
            drops,
            corners,
            corner_count: contents.len() as u32,
            laid: vec![None; masks.len()],
            masks,
            pane_map,
            wiper_map,
            field_layout: lay_field.get_bind_group_layout(0),
            lay_panes,
            lay_field,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("field of the wipers"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            }),
            begun: false,
            time: 0.0,
            number: 0,
            dry: f32::INFINITY,
            waiting: 0.0,
            landings: [0.0; MOST_PANES],
            last: None,
            atlas,
        }
    }

    /// Whether anything is on the glass.
    pub fn covered(&self, cab: &WetCab<'_>) -> bool {
        self.dry < DRY || cab.dirt > 0.0 || cab.frost > 0.0
    }

    /// Lays the panes out in the pictures, and the wipers' field once its picture is there.
    fn lay(&mut self, work: &mut Work<'_, '_>) {
        fn pass<'e>(
            encoder: &'e mut wgpu::CommandEncoder,
            target: &wgpu::TextureView,
        ) -> wgpu::RenderPass<'e> {
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("panes"),
                color_attachments: &[crate::targets::colour_attachment(target)],
                ..wgpu::RenderPassDescriptor::default()
            })
        }
        if !self.begun {
            let mut pass = pass(work.encoder, &self.pane_map);
            pass.set_pipeline(&self.lay_panes);
            pass.set_vertex_buffer(0, self.corners.slice(..));
            pass.draw(0..self.corner_count, 0..1);
        }
        let textures = &work.scene.resources().textures;
        let now: Vec<Option<u32>> = self
            .masks
            .iter()
            .map(|draw| {
                let slot = textures.get(draw.mask)?;
                slot.view().map(|_| slot.generation)
            })
            .collect();
        // a texture that left the card takes nothing with it
        let news = now
            .iter()
            .zip(&self.laid)
            .any(|(now, laid)| now.is_some() && now != laid);
        if self.begun && !news {
            return;
        }
        let gpu = work.scene.gpu();
        let mut pass = pass(work.encoder, &self.wiper_map);
        pass.set_pipeline(&self.lay_field);
        pass.set_vertex_buffer(0, self.corners.slice(..));
        for draw in &self.masks {
            let Some(mask) = textures.get(draw.mask).and_then(|slot| slot.view()) else {
                continue;
            };
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("field of the wipers"),
                layout: &self.field_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(mask),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            pass.set_bind_group(0, &group, &[]);
            pass.draw(draw.corners.clone(), 0..1);
        }
        self.laid = now;
    }

    /// Whether the field of the wipers of a pane is there.
    fn has_field(&self, pane: usize) -> bool {
        self.masks
            .iter()
            .zip(&self.laid)
            .any(|(draw, laid)| draw.pane == pane && laid.is_some())
    }

    /// A step of the water.
    pub fn step(&mut self, work: &mut Work<'_, '_>, cab: &WetCab<'_>, axes: Mat3) {
        let look = work.scene.look;
        let gpu = look.gpu;
        self.lay(work);
        if let Some((pattern, group)) = self.pattern.take() {
            let mut pass = computing(work.encoder, "patterns on glass");
            let across = PATTERN_SIDE.div_ceil(8);
            // it repeats after so many texels, whatever the size of the picture
            pattern.run(&mut pass, 0, &group, [across, across, 1]);
        }
        let weather = &look.frame.weather;
        let sane = |value: f32| if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        let (rain, snow) = (sane(weather.rain), sane(weather.snow));
        let here = 1.0 - sane(cab.shelter);
        let fall = Fall::new(rain.max(snow), snow > rain);
        let falls = fall.heavy * here > 0.0;
        self.dry = if falls { 0.0 } else { self.dry + look.elapsed };
        let motion = self.motion(cab);
        let last = *self.last.get_or_insert(motion);
        let speed = if cab.velocity.is_finite() { cab.velocity.length() } else { 0.0 };
        let still = !falls && speed < 1.0 && last.phases == motion.phases && last.blades == motion.blades;
        self.waiting += look.elapsed;
        // without rain, wipers and wind little happens: every fourth frame is enough for it
        let pause = self.begun && still && (!look.number.is_multiple_of(4) || !self.covered(cab));
        if pause || self.waiting <= 0.0 {
            return;
        }
        let seconds = self.waiting.min(LONGEST_STEP);
        self.waiting = 0.0;
        self.time += seconds;
        self.number += 1;
        self.last = Some(motion);

        let up = axes.transpose() * Vec3::Y;
        let wind = if weather.wind.is_finite() { weather.wind } else { Vec2::ZERO };
        let velocity = if cab.velocity.is_finite() { cab.velocity } else { Vec3::ZERO };
        let air = axes.transpose() * (Vec3::new(wind.x, 0.0, wind.y) * WIND_SHARE - velocity);
        let metre = 1.0 / self.atlas.scale;
        let mut panes = [PaneRules::zeroed(); MOST_PANES];
        let mut landings = 0;
        for (index, pane) in cab.panes.list().iter().enumerate().take(MOST_PANES) {
            let [x, y] = self.atlas.corners[index];
            let corner = Vec2::new(x as f32, y as f32) * metre;
            let size = pane.half * 2.0;
            let (weight_rise, flow, splash) = forces(pane, up, air, &fall);
            let mut count = 0;
            if falls && !fall.snow {
                let coming = fall.count * here / fall.speed * (flow[3].max(0.0) + EDDIES) * size.x * size.y * seconds;
                self.landings[index] += coming;
                count = (self.landings[index].floor() as u32).min(MOST_LANDINGS - landings);
                self.landings[index] = self.landings[index].fract();
            }
            panes[index] = PaneRules {
                corner_size: [corner.x, corner.y, size.x, size.y],
                weight_rise,
                flow,
                splash: [
                    splash[0],
                    splash[1],
                    splash[2],
                    f32::from(u8::from(self.has_field(index))),
                ],
                phases_now: motion.phases,
                phases_before: last.phases,
                blades_now: motion.blades[index],
                blades_before: last.blades[index],
                landings: [landings, count, 0, 0],
            };
            landings += count;
        }
        let [width, height] = self.atlas.size;
        let finite = |value: f32, otherwise: f32| if value.is_finite() { value } else { otherwise };
        let rules = Rules {
            size: [width as f32, height as f32, self.atlas.scale, metre],
            step: [
                seconds,
                self.time,
                fall.heavy,
                f32::from(u8::from(fall.snow)),
            ],
            air: [
                finite(cab.temperature, 10.0).clamp(-60.0, 60.0),
                finite(cab.warmth, 3.0).clamp(0.0, 40.0),
                speed,
                here,
            ],
            rain: [LEAST_DROP, fall.lambda, fall.count, fall.speed],
            cover: [
                sane(cab.dirt),
                sane(cab.frost),
                f32::from(u8::from(!self.begun)),
                0.0,
            ],
            counts: [self.settings.drops, self.grid[0], self.grid[1], landings],
            more: [
                self.number.wrapping_mul(2_654_435_761),
                cab.panes.list().len().min(MOST_PANES) as u32,
                self.cells[0],
                self.cells[1],
            ],
            panes,
        };
        gpu.queue
            .write_buffer(&self.rules, 0, bytemuck::bytes_of(&rules));
        self.begun = true;

        // drops of rain which are left from before it snowed go on too
        let drops = self.settings.drops.div_ceil(64);
        let wipes = last.phases != motion.phases || last.blades != motion.blades;
        {
            let mut pass = computing(work.encoder, "water");
            let mut run = |kernel, groups| self.water.run(&mut pass, kernel, &self.water_group, groups);
            if wipes {
                run(0, [width.div_ceil(16), height.div_ceil(16), 1]);
            }
            run(1, [landings.div_ceil(64), 1, 1]);
            run(2, [drops, 1, 1]);
            run(3, [self.grid[0].div_ceil(64), self.grid[1], 1]);
            for kernel in 4..8 {
                run(kernel, [drops, 1, 1]);
            }
            let cells = [self.cells[0].div_ceil(8), self.cells[1].div_ceil(8), 1];
            let group = &self.cover_groups[self.number as usize % 2];
            self.cover.run(&mut pass, 0, group, cells);
        }
        let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("drops"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.drops_picture,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.5,
                        g: 0.5,
                        b: 0.0,
                        a: 0.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(depth_attachment(&self.drops_depth, 0.0)),
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.drops_pipeline);
        pass.set_bind_group(0, &self.drops_group, &[]);
        pass.draw(0..4, 0..self.settings.drops);
    }

    fn motion(&self, cab: &WetCab<'_>) -> Motion {
        let mut motion = Motion {
            phases: cab.wipers.map(|phase| match phase {
                Some(phase) if phase.is_finite() => phase.clamp(0.0, 1.0),
                _ => -1.0,
            }),
            blades: [[[0.0; 4]; 4]; MOST_PANES],
        };
        for (index, pane) in cab.panes.list().iter().enumerate().take(MOST_PANES) {
            let [x, y] = self.atlas.corners[index];
            let corner = Vec2::new(x as f32, y as f32) / self.atlas.scale;
            for (place, blade) in motion.blades[index].iter_mut().zip(cab.blades) {
                *place = blade_on(pane, corner, blade);
            }
        }
        motion
    }
}

/// A corner of a triangle of a pane: its place in the pictures as a share of them, in the texture, the number of the pane.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct LaidCorner {
    at: [f32; 2],
    uv: [f32; 2],
    pane: u32,
}

fn laid_out(panes: &Panes, atlas: &Atlas) -> (Vec<LaidCorner>, Vec<PaneDraw>) {
    let mut corners = Vec::new();
    let mut masks = Vec::new();
    let size = Vec2::new(atlas.size[0] as f32, atlas.size[1] as f32);
    for (index, (pane, &[x, y])) in panes.list().iter().zip(&atlas.corners).enumerate() {
        let first = corners.len() as u32;
        for triangle in &pane.triangles {
            for (corner, uv) in triangle.corners.iter().zip(triangle.uv) {
                let at = (Vec2::new(x as f32, y as f32) + *corner * atlas.scale) / size;
                corners.push(LaidCorner {
                    at: at.to_array(),
                    uv: uv.to_array(),
                    pane: index as u32,
                });
            }
        }
        if let Some(mask) = pane.mask {
            masks.push(PaneDraw {
                pane: index,
                mask,
                corners: first..corners.len() as u32,
            });
        }
    }
    (corners, masks)
}

fn bake_pipelines(gpu: &Gpu) -> [wgpu::RenderPipeline; 2] {
    let device = &gpu.device;
    let module = module(gpu, &BAKE);
    let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32];
    [
        ("fs_pane", wgpu::TextureFormat::R8Uint),
        ("fs_field", PICTURES),
    ]
    .map(|(entry, format)| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_lay"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[crate::pipelines::per_vertex(
                    size_of::<LaidCorner>(),
                    &attributes,
                )],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        })
    })
}

fn drops_pipeline(gpu: &Gpu) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let device = &gpu.device;
    let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("drops"),
        entries: &[
            buffer(0, wgpu::BufferBindingType::Uniform),
            buffer(1, wgpu::BufferBindingType::Storage { read_only: true }),
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("drops"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = module(gpu, &DROPS);
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("drops"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_drop"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_drop"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(PICTURES.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    (pipeline, layout)
}

/// What the shaders of the scene need to know: `GlassData`, without what the frame decides.
pub(super) fn how_far(look: &Look<'_>) -> f32 {
    // light bends by a fourth of a radian where a drop is steep, and a drop never shows what is too far beside it
    (0.3 / (2.0 * (look.camera.fov * 0.5).tan())).min(0.16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heavy_rain_brings_more_and_larger_drops() {
        let (light, heavy) = (Fall::new(0.1, false), Fall::new(1.0, false));
        assert!(light.count > 50.0 && heavy.count > 5.0 * light.count, "{light:?} {heavy:?}");
        assert!(heavy.lambda < light.lambda, "the mean is larger");
        // the drops bring no more water than falls
        let mean = 3.0 * std::f32::consts::PI / 6.0;
        assert!(heavy.count * mean * 0.1 < 30.0 / 3600.0 * 1e6);
        assert_eq!(Fall::new(0.0, false).count, 0.0);
        assert_eq!(Fall::new(f32::NAN, true).count, 0.0);
        assert!(Fall::new(0.5, true).speed < Fall::new(0.5, false).speed);
    }

    fn windscreen() -> Pane {
        let lean = Vec3::new(0.0, 0.94, -0.34).normalize();
        let corners = [
            Vec3::new(-0.5, 2.0, 5.0),
            Vec3::new(0.5, 2.0, 5.0),
            Vec3::new(0.5, 2.0, 5.0) + lean * 0.8,
            Vec3::new(-0.5, 2.0, 5.0) + lean * 0.8,
        ];
        let triangles = [[0, 1, 2], [0, 2, 3]].map(|which| (which.map(|at| corners[at]), [Vec2::ZERO; 3]));
        Panes::of_mesh(triangles, Vec3::new(0.0, 2.0, 3.0), None).list()[0].clone()
    }

    #[test]
    fn the_air_of_the_speed_meets_the_windscreen() {
        let pane = windscreen();
        let fall = Fall::new(0.5, false);
        let (weight, flow, _) = forces(&pane, Vec3::Y, Vec3::ZERO, &fall);
        assert!(weight[1] < -0.9 && weight[0].abs() < 1e-5, "water runs down: {weight:?}");
        // standing still the glass that leans back catches a little of the rain
        assert!((1.0..4.0).contains(&flow[3]), "{flow:?}");
        // the cab goes ahead with 40 m/s, so the air comes from there
        let (_, flow, splash) = forces(&pane, Vec3::Y, Vec3::NEG_Z * 40.0, &fall);
        assert!(flow[2] > 35.0 && flow[3] > 35.0, "{flow:?}");
        assert!(flow[1] > 10.0, "and up along the glass: {flow:?}");
        assert!(splash[1] > 0.9);
        // glass at the back gets none of it
        let (_, flow, _) = forces(&pane, Vec3::Y, Vec3::Z * 40.0, &fall);
        assert!(flow[3] < 0.0);
    }

    #[test]
    fn a_blade_is_found_on_the_pane_it_touches() {
        let pane = windscreen();
        let corner = Vec2::new(0.1, 0.2);
        let blade = Blade {
            from: Vec3::new(0.0, 2.05, 5.03),
            to: Vec3::new(0.0, 2.6, 4.83),
        };
        let line = blade_on(&pane, corner, &blade);
        let long = Vec2::new(line[2] - line[0], line[3] - line[1]).length();
        assert!((0.5..0.62).contains(&long), "{line:?}");
        assert!((line[0] - 0.6).abs() < 1e-4, "in the middle: {line:?}");
        let elsewhere = Blade {
            from: blade.from + Vec3::Z,
            to: blade.to + Vec3::Z,
        };
        assert_eq!(blade_on(&pane, corner, &elsewhere), [0.0; 4]);
    }
}
