// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the test of shaders/vk14/instance_cull.comp (occluded) in what it does;
// the rest is our own
//! What is hidden behind other things, from the depth of a frame some frames ago.
//!
//! The card makes the depth smaller, and the processor gets it one to three frames later. By then the camera has turned and moved, so
//! what is asked for is looked for in the view of that time, and only what is certain counts:
//! - what was outside that view is seen;
//! - only what stands still hides anything: a train which has just gone by would leave a hole. One which goes straight away from the camera
//!   looks as if it stood, and its end wall of some frames ago is then nearer than the lamps on it are now. So whatever moves is asked for
//!   with all the way it went since, see [`Occluders::age`];
//! - the camera went some way since, so it sees past the edges of near things. The part of the old view which is asked is wider by that
//!   much, and where near things stand before far ones so that a strip between them was never seen, nothing is hidden.
//!
//! So nothing comes into view late when the camera turns or goes, but for strips narrower than [`STRIP`].

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat3, Mat4, Vec2, Vec3};

use super::numbers;
use crate::effects::{Look, Work};
use crate::globe::on_globe;
use crate::gpu::Gpu;
use crate::layouts::{EXACT, picture_entry, uniform_entry};
use crate::pipelines::module;
use crate::shaders::{Base, Program, wgsl};

pub(super) const PROGRAM: Program = Program::new("occluders", Base::None, &[wgsl!("picture/occluders")]);

/// The most squares in a row and in a column.
const SQUARES: u32 = 160;
/// Pixels along the side of a square, at least.
const LEAST_SIDE: u32 = 8;
const BYTES: u64 = (SQUARES * SQUARES) as u64 * size_of::<[f32; 2]>() as u64;
/// Frames on their way from the card at a time.
const READINGS: usize = 4;
/// Older depths tell nothing: what stood still may have gone.
pub(crate) const OLDEST: u64 = 12;
/// The camera went farther than this: it is somewhere else, metres.
const JUMP: f32 = 15.0;
/// Pixels something may move without counting as moving.
const STILL: f32 = 0.4;
/// Pixels of a strip which may come into view a few frames late.
const STRIP: f32 = 2.5;
/// A hidden thing is drawn all the same once in so many frames. So its textures are asked for before they are needed, and are not
/// thrown away, and it is known where it was in the last frame.
const ANYWAY: u64 = 61;
/// In open country next to nothing is hidden, and asking costs more than it saves. After so many frames in which less than one of
/// `WORTH` things was hidden nothing is asked for a while.
const PATIENCE: u32 = 10;
const WORTH: u64 = 20;
/// Frames of that while.
const REST: u64 = 60;

/// The same as `Way` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Way {
    back: Mat4,
    size: [u32; 4],
    jitter: [f32; 4],
}

/// How a depth was seen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    camera: DVec3,
    /// To the frame of the camera.
    turn: Mat3,
    /// Scales of the projection.
    scale: Vec2,
    jitter: Vec2,
    near: f32,
    /// Pixels.
    size: (u32, u32),
    /// Pixels along the side of a square.
    side: u32,
    frame: u64,
}

impl Seen {
    fn of(look: &Look<'_>) -> Self {
        let projection = look.view.projection;
        Self {
            camera: look.camera.position,
            turn: Mat3::from_mat4(look.view.view),
            scale: Vec2::new(projection.x_axis.x, projection.y_axis.y),
            // where straight ahead is matters here, not why
            jitter: look.view.ahead,
            near: look.camera.near,
            size: look.drawn,
            side: look.drawn.0.max(look.drawn.1).div_ceil(SQUARES).max(LEAST_SIDE),
            frame: look.number,
        }
    }

    fn squares(&self) -> (u32, u32) {
        (self.size.0.div_ceil(self.side), self.size.1.div_ceil(self.side))
    }
}

/// The farthest and the nearest depth of squares; the first is the smaller number, and 0 where nothing is hidden.
#[derive(Debug)]
struct Level {
    columns: usize,
    rows: usize,
    squares: Vec<[f32; 2]>,
}

impl Level {
    fn smaller(&self) -> Self {
        let (columns, rows) = (self.columns.div_ceil(2), self.rows.div_ceil(2));
        let mut squares = Vec::with_capacity(columns * rows);
        for pair in self.squares.chunks(self.columns * 2) {
            let (upper, lower) = pair.split_at(self.columns);
            // the last row of an odd number has nothing under it
            let lower = if lower.is_empty() { upper } else { lower };
            squares.extend(upper.chunks(2).zip(lower.chunks(2)).map(|(above, below)| {
                above
                    .iter()
                    .chain(below)
                    .fold([1.0_f32, 0.0_f32], |both, square| {
                        [both[0].min(square[0]), both[1].max(square[1])]
                    })
            }));
        }
        Self {
            columns,
            rows,
            squares,
        }
    }
}

/// A depth which has come back, with its pyramid.
#[derive(Debug)]
struct Depth {
    seen: Seen,
    levels: Vec<Level>,
}

impl Depth {
    fn new(seen: Seen, squares: Vec<[f32; 2]>) -> Option<Self> {
        let (columns, rows) = seen.squares();
        let first = Level {
            columns: columns as usize,
            rows: rows as usize,
            squares,
        };
        if first.squares.len() != first.columns * first.rows || first.squares.is_empty() {
            return None;
        }
        let mut levels = vec![first];
        while let Some(last) = levels.last()
            && last.squares.len() > 1
        {
            levels.push(last.smaller());
        }
        Some(Self { seen, levels })
    }

    /// The farthest and the nearest depth between two pixels, from the level where it takes at most 4 by 4 squares.
    fn between(&self, low: Vec2, high: Vec2) -> [f32; 2] {
        let most = Vec2::new(self.seen.size.0 as f32, self.seen.size.1 as f32) - 1.0;
        let square = |at: Vec2| {
            let at = at.clamp(Vec2::ZERO, most) / self.seen.side as f32;
            (at.x as usize, at.y as usize)
        };
        let (low, high) = (square(low), square(high));
        let long = (high.0 - low.0).max(high.1 - low.1);
        let mut shift = (long / 3).checked_ilog2().unwrap_or(0) as usize;
        while (high.0 >> shift) - (low.0 >> shift) > 3 || (high.1 >> shift) - (low.1 >> shift) > 3 {
            shift += 1;
        }
        let Some(level) = self.levels.get(shift) else {
            return [0.0, 1.0];
        };
        let (left, right) = (low.0 >> shift, (high.0 >> shift).min(level.columns - 1));
        let mut both = [1.0_f32, 0.0_f32];
        for row in level
            .squares
            .chunks_exact(level.columns)
            .take((high.1 >> shift) + 1)
            .skip(low.1 >> shift)
        {
            for square in &row[left..=right] {
                both = [both[0].min(square[0]), both[1].max(square[1])];
            }
        }
        both
    }
}

/// What the camera of now is to the depth.
#[derive(Clone, Copy, Debug)]
struct Shift {
    /// How far it went.
    moved: Vec3,
    /// The same in the frame of the old camera: to the right, up, ahead.
    there: Vec3,
    /// The view of now does not go over the left, right, lower and upper edge of the old one, so what does may be cut off there.
    within: [bool; 4],
}

impl Shift {
    fn new(seen: &Seen, now: &Seen) -> Option<Self> {
        let moved = (now.camera - seen.camera).as_vec3();
        if moved.length() > JUMP {
            return None;
        }
        let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, y)| {
            let slope = (Vec2::new(x, y) - now.jitter) / now.scale;
            seen.turn * (now.turn.transpose() * slope.extend(-1.0))
        });
        let moved_there = seen.turn * moved;
        // the sides of the old view, with what is seen on their positive side
        let sides = [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)].map(|(axis, sign)| {
            // sign * (scale * x / w + jitter) >= -1, with w = -z
            let mut side = Vec3::ZERO;
            side[axis] = sign * seen.scale[axis];
            side.z = -(1.0 + sign * seen.jitter[axis]);
            side
        });
        let within = sides.map(|side| {
            side.dot(moved_there) >= -1e-5
                && corners
                    .iter()
                    .all(|corner| side.dot(*corner) >= -2e-5 * corner.length() * side.length())
        });
        Some(Self {
            moved,
            there: Vec3::new(moved_there.x, moved_there.y, -moved_there.z),
            within,
        })
    }
}

impl Depth {
    /// Whether a ball, given from the camera of now, is behind what stands still.
    fn hides(&self, shift: &Shift, centre: Vec3, radius: f32) -> bool {
        let seen = &self.seen;
        let at = seen.turn * (centre + shift.moved);
        let far = -at.z;
        // near things, and whatever the camera may be in
        let clear = far - radius > (4.0 * seen.near).max(0.5);
        if !clear {
            return false;
        }
        let size = Vec2::new(seen.size.0 as f32, seen.size.1 as f32);
        let slope = at.truncate() / far;
        // up in the view is down in the rows of a picture
        let to_pixels = |slope: Vec2| {
            let place = slope * seen.scale + seen.jitter;
            Vec2::new(place.x * 0.5 + 0.5, 0.5 - place.y * 0.5) * size
        };
        let hidden_by = |farthest: f32| farthest > 0.0 && seen.near / farthest * 1.002 + 0.05 < far - radius;
        // most of what is seen is told by its middle already
        let middle = to_pixels(slope);
        if middle.cmpge(Vec2::ZERO).all() && middle.cmplt(size).all() {
            let level = &self.levels[0];
            let side = seen.side as f32;
            let square = (middle.y / side) as usize * level.columns + (middle.x / side) as usize;
            if !level
                .squares
                .get(square)
                .is_some_and(|square| hidden_by(square[0]))
            {
                return false;
            }
        }
        // no place in the ball has a slope farther from that of its middle
        let half = radius * (1.0 + slope.length_squared()).sqrt() / (far - radius);
        let (low, high) = (slope - half, slope + half);
        let (least, most) = (low * seen.scale + seen.jitter, high * seen.scale + seen.jitter);
        let [left, right, lower, upper] = shift.within;
        if least.x < -1.0 && !left
            || most.x > 1.0 && !right
            || least.y < -1.0 && !lower
            || most.y > 1.0 && !upper
        {
            return false;
        }
        let (first, last) = (
            to_pixels(Vec2::new(low.x, high.y)),
            to_pixels(Vec2::new(high.x, low.y)),
        );
        // past a thing 1 m away the camera sees so many pixels more than it did
        let aside = (shift.there.truncate() - slope * shift.there.z).abs() + shift.there.z.abs() * half;
        let pixels = aside * seen.scale * size * 0.5;

        // the nearer the things are which hide it, the more the camera sees past them
        let mut wider = Vec2::splat(1.5);
        for _ in 0..4 {
            let [farthest, nearest] = self.between(first - wider, last + wider);
            if !hidden_by(farthest) {
                return false;
            }
            let needed = 1.0 + pixels * nearest / seen.near;
            if needed.cmple(wider).all() {
                // between the near and the far of what hides it there may be a strip nobody has seen
                return pixels.max_element() * (nearest - farthest) / seen.near < STRIP
                    && seen.near / nearest > 2.0 * shift.moved.length();
            }
            wider = needed * 1.05;
        }
        false
    }
}

const FREE: u8 = 0;
/// Written by commands which may not have been handed over yet.
const WRITTEN: u8 = 1;
const WAITING: u8 = 2;
const READY: u8 = 3;
const LOST: u8 = 4;

#[derive(Debug)]
struct Reading {
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    seen: Option<Seen>,
}

#[derive(Debug)]
struct Maker {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
    way: wgpu::Buffer,
    squares: wgpu::Buffer,
    readings: Vec<Reading>,
}

impl Maker {
    fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let visibility = wgpu::ShaderStages::COMPUTE;
        let visible = |entry| wgpu::BindGroupLayoutEntry { visibility, ..entry };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("occluders"),
            entries: &[
                visible(uniform_entry(0, false, 0)),
                visible(picture_entry(1, wgpu::TextureSampleType::Depth)),
                visible(picture_entry(2, EXACT)),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("occluders"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("occluders"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            })),
            module: &module(gpu, &PROGRAM),
            entry_point: Some("squares_of_depth"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("occluders"),
                size: BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            layout,
            pipeline,
            way: numbers::<Way>(gpu, "occluders"),
            squares: buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC),
            readings: (0..READINGS)
                .map(|_| Reading {
                    buffer: buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
                    state: Arc::new(AtomicU8::new(FREE)),
                    seen: None,
                })
                .collect(),
        }
    }

    /// The last depth that has come back. `cut`: whatever is on its way is of another place.
    fn collect(&mut self, gpu: &Gpu, cut: bool) -> Option<Depth> {
        let mut on_its_way = false;
        for reading in &mut self.readings {
            if cut {
                reading.seen = None;
            }
            // the frame was handed over, so now it may be asked for
            if reading.state.load(Ordering::Acquire) == WRITTEN {
                reading.state.store(WAITING, Ordering::Release);
                let state = Arc::clone(&reading.state);
                reading
                    .buffer
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        state.store(if result.is_ok() { READY } else { LOST }, Ordering::Release);
                    });
            }
            on_its_way |= reading.state.load(Ordering::Acquire) == WAITING;
        }
        if on_its_way && gpu.device.poll(wgpu::PollType::Poll).is_err() {
            return None;
        }
        let mut newest: Option<Depth> = None;
        for reading in &mut self.readings {
            match reading.state.load(Ordering::Acquire) {
                READY => {
                    if let Some(seen) = reading.seen.take()
                        && newest.as_ref().is_none_or(|depth| depth.seen.frame < seen.frame)
                        && let Ok(mapped) = reading.buffer.slice(..).get_mapped_range()
                    {
                        let (columns, rows) = seen.squares();
                        let count = (columns * rows) as usize;
                        let bytes = mapped.get(..count * size_of::<[f32; 2]>()).unwrap_or_default();
                        let squares = bytemuck::pod_collect_to_vec(bytes);
                        newest = Depth::new(seen, squares).or(newest);
                    }
                    reading.buffer.unmap();
                    reading.state.store(FREE, Ordering::Release);
                }
                LOST => reading.state.store(FREE, Ordering::Release),
                _ => {}
            }
        }
        newest
    }

    fn measure(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        let gpu = look.gpu;
        let Some(reading) = self
            .readings
            .iter_mut()
            .find(|reading| reading.state.load(Ordering::Acquire) == FREE)
        else {
            return;
        };
        let seen = Seen::of(look);
        let (columns, rows) = seen.squares();
        let way = Way {
            back: look.back,
            size: [seen.size.0, seen.size.1, seen.side, columns],
            jitter: [seen.jitter.x, seen.jitter.y, STILL, 0.0],
        };
        gpu.queue.write_buffer(&self.way, 0, bytemuck::bytes_of(&way));
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("occluders"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.way.as_entire_binding(),
                },
                view(1, &work.layers.depth),
                view(2, &work.layers.motion),
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.squares.as_entire_binding(),
                },
            ],
        });
        let mark = work.timers.start(work.encoder, "occluders");
        {
            let mut pass = work.encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("occluders"),
                ..wgpu::ComputePassDescriptor::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(columns.div_ceil(8), rows.div_ceil(8), 1);
        }
        let bytes = u64::from(columns * rows) * size_of::<[f32; 2]>() as u64;
        work.encoder
            .copy_buffer_to_buffer(&self.squares, 0, &reading.buffer, 0, bytes);
        work.timers.stop(work.encoder, mark);
        reading.seen = Some(seen);
        reading.state.store(WRITTEN, Ordering::Release);
    }
}

/// Things which hide other things from the camera.
#[derive(Debug, Default)]
pub(crate) struct Occluders {
    maker: Option<Maker>,
    depth: Option<Depth>,
    shift: Option<Shift>,
    frame: u64,
    /// Things asked for in this frame, and those found to be hidden.
    asked: Cell<u64>,
    hidden: Cell<u64>,
    /// Frames in a row in which it was not worth it.
    idle: u32,
    /// Nothing is asked before this frame.
    rests_until: u64,
    /// The ball which was let through last, for the parts of what is in it.
    let_through: Cell<Option<(Vec3, f32)>>,
    /// That of the view: the depth has things where they lie on the globe.
    curve: f32,
}

impl Occluders {
    pub fn set(&mut self, gpu: &Gpu, on: bool) {
        if !on {
            *self = Self::default();
        } else if self.maker.is_none() {
            self.maker = Some(Maker::new(gpu));
        }
    }

    pub fn is_on(&self) -> bool {
        self.maker.is_some()
    }

    /// Whether it is worth asking, by what the last frame found.
    fn rests(&mut self, frame: u64) -> bool {
        let (asked, hidden) = (self.asked.replace(0), self.hidden.replace(0));
        if self.shift.is_some() && asked > 0 {
            self.idle = if hidden * WORTH < asked { self.idle + 1 } else { 0 };
        }
        if self.idle >= PATIENCE {
            self.idle = 0;
            self.rests_until = frame + REST;
        }
        frame < self.rests_until
    }

    /// Before anything is asked: takes what has come from the card, and finds how the camera went since.
    pub fn look(&mut self, look: &Look<'_>) {
        self.frame = look.number;
        self.curve = look.view.curve;
        if look.cut {
            // another place
            (self.idle, self.rests_until) = (0, 0);
        }
        let rests = self.rests(look.number);
        self.let_through.set(None);
        self.shift = None;
        let Some(maker) = &mut self.maker else { return };
        let newest = maker.collect(look.gpu, look.cut);
        if look.cut || rests {
            self.depth = None;
            return;
        }
        if newest.is_some() {
            self.depth = newest;
        }
        self.shift = self
            .depth
            .as_ref()
            .filter(|depth| depth.seen.frame + OLDEST >= look.number)
            .and_then(|depth| Shift::new(&depth.seen, &Seen::of(look)));
    }

    /// Whether the depth and the movement of this frame are sent for. Of fast frames every second one will do.
    pub fn measures(&self, look: &Look<'_>) -> bool {
        self.maker.is_some() && self.frame >= self.rests_until && !look.spares(0)
    }

    /// After the opaque things: their depth is sent for.
    pub fn measure(&mut self, work: &mut Work<'_, '_>) {
        let measures = self.measures(work.scene.look);
        if let Some(maker) = &mut self.maker
            && measures
        {
            maker.measure(work);
        }
    }

    /// How many frames old the depth is by which things are hidden.
    pub fn age(&self) -> usize {
        let depth = self.depth.as_ref().filter(|_| self.shift.is_some());
        depth.map_or(0, |depth| self.frame.saturating_sub(depth.seen.frame) as usize)
    }

    /// Whether nothing is seen of what is in a ball. The place is from the camera. It is asked for each thing in the view and then for
    /// each part of it, thousands of times in a frame.
    pub fn hides(&self, centre: Vec3, radius: f32) -> bool {
        let (Some(depth), Some(shift)) = (&self.depth, &self.shift) else {
            return false;
        };
        self.asked.set(self.asked.get() + 1);
        let centre = if self.curve > 0.0 {
            on_globe(centre, self.curve)
        } else {
            centre
        };
        if !depth.hides(shift, centre, radius) {
            return false;
        }
        if let Some((around, reach)) = self.let_through.get()
            && around.distance(centre) + radius <= reach
        {
            return false;
        }
        let number = self.hidden.get();
        self.hidden.set(number + 1);
        if (number + self.frame).is_multiple_of(ANYWAY) {
            self.let_through.set(Some((centre, radius * 1.05 + 0.01)));
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, View};

    const NEAR: f32 = 0.1;

    fn seen(camera: DVec3, towards: DVec3) -> Seen {
        let size = (1280, 720);
        let camera = Camera::looking_at(camera, camera + towards);
        let view = View::new(&camera, 1280.0 / 720.0, Vec2::ZERO);
        Seen {
            camera: camera.position,
            turn: Mat3::from_mat4(view.view),
            scale: Vec2::new(view.projection.x_axis.x, view.projection.y_axis.y),
            jitter: Vec2::ZERO,
            near: NEAR,
            size,
            side: 8,
            frame: 1,
        }
    }

    /// A depth in which each square is as far away as `far` says of its middle, -1 to 1 to the right and up.
    fn depth(seen: Seen, far: impl Fn(f32, f32) -> f32) -> Depth {
        let (columns, rows) = seen.squares();
        let squares = (0..rows)
            .flat_map(|row| (0..columns).map(move |column| (column, row)))
            .map(|(column, row)| {
                let x = (column as f32 + 0.5) / columns as f32 * 2.0 - 1.0;
                let y = 1.0 - (row as f32 + 0.5) / rows as f32 * 2.0;
                [NEAR / far(x, y); 2]
            })
            .collect();
        Depth::new(seen, squares).expect("it has squares")
    }

    fn asks(depth: &Depth, now: &Seen, place: DVec3, radius: f32) -> bool {
        let shift = Shift::new(&depth.seen, now).expect("it is near");
        depth.hides(&shift, (place - now.camera).as_vec3(), radius)
    }

    #[test]
    fn what_is_behind_a_wall_is_hidden_and_what_is_beside_it_is_not() {
        let from = DVec3::new(70_000.0, 2.0, -30_000.0);
        let view = seen(from, DVec3::Z);
        // a wall 10 m ahead over the left half; west (+x) is on the left
        let wall = depth(view, |x, _| if x < 0.0 { 10.0 } else { f32::INFINITY });
        let place = |x: f64, z: f64| from + DVec3::new(x, 0.0, z);
        assert!(asks(&wall, &view, place(3.0, 20.0), 1.0));
        assert!(
            !asks(&wall, &view, place(3.0, 10.5), 1.0),
            "it stands out of the wall"
        );
        assert!(!asks(&wall, &view, place(3.0, 5.0), 1.0), "it stands before it");
        assert!(
            !asks(&wall, &view, place(0.5, 20.0), 1.0),
            "it looks out beside it"
        );
        assert!(!asks(&wall, &view, place(-3.0, 20.0), 1.0));
        assert!(!asks(&wall, &view, place(3.0, 2.0), 5.0), "the camera is in it");
        assert!(!asks(&wall, &view, place(3.0, f64::NAN), 1.0));
        // it goes over the edge, but of the same view
        assert!(asks(&wall, &view, place(14.5, 20.0), 1.0));
    }

    #[test]
    fn a_wall_hides_all_that_is_well_behind_it() {
        let view = seen(DVec3::ZERO, DVec3::Z);
        let wall = depth(view, |x, y| {
            let place = Vec2::new(x, y) / view.scale * 10.0;
            if place.abs().max_element() < 4.0 {
                10.0
            } else {
                f32::INFINITY
            }
        });
        for number in 0..100_u32 {
            let (x, y) = (f64::from(number % 10) - 4.5, f64::from(number / 10) - 4.5);
            assert!(asks(&wall, &view, DVec3::new(x, y, 20.0), 0.71), "{x} {y}");
        }
    }

    #[test]
    fn a_turn_shows_what_was_not_in_the_old_view() {
        let from = DVec3::ZERO;
        let old = seen(from, DVec3::Z);
        let wall = depth(old, |_, _| 10.0);
        let now = seen(from, DVec3::new(0.3, 0.0, 1.0));
        assert!(asks(&wall, &now, DVec3::new(2.0, 0.0, 30.0), 1.0));
        // half a turn of the picture farther to the left nothing is known
        assert!(!asks(&wall, &now, DVec3::new(25.0, 0.0, 30.0), 1.0));
        // at the edge which came into view, and at the one which left it
        let edge = f64::from(1.0 / old.scale.x) * 30.0;
        assert!(!asks(&wall, &now, DVec3::new(edge, 0.0, 30.0), 1.0));
        assert!(asks(&wall, &now, DVec3::new(-edge, 0.0, 30.0), 1.0));
    }

    #[test]
    fn a_step_aside_shows_what_was_just_behind_an_edge() {
        let from = DVec3::ZERO;
        let old = seen(from, DVec3::Z);
        // the wall ends in the middle, 10 m away
        let wall = depth(old, |x, _| if x < 0.0 { 10.0 } else { 1000.0 });
        let behind = DVec3::new(2.2, 0.0, 30.0);
        assert!(asks(&wall, &old, behind, 1.0));
        // a metre to the right shows two metres more at 30 m
        assert!(!asks(&wall, &seen(DVec3::X * -1.0, DVec3::Z), behind, 1.0));
        assert!(asks(
            &wall,
            &seen(DVec3::X * 1.0, DVec3::Z),
            DVec3::new(9.0, 0.0, 30.0),
            1.0
        ));
        // straight on, what is ahead moves little
        assert!(asks(
            &wall,
            &seen(DVec3::Z * 0.5, DVec3::Z),
            DVec3::new(4.5, 0.0, 30.0),
            1.0
        ));
    }

    /// Something thin before a wall hides a strip of it, which may be a door.
    #[test]
    fn what_a_mast_hides_of_a_wall_is_not_taken_for_a_wall() {
        let old = seen(DVec3::ZERO, DVec3::Z);
        let mast = depth(old, |x, _| if x.abs() < 0.02 { 3.0 } else { 50.0 });
        let behind = DVec3::new(0.0, 0.0, 100.0);
        assert!(asks(&mast, &old, behind, 2.0));
        assert!(!asks(&mast, &seen(DVec3::X * 0.3, DVec3::Z), behind, 2.0));
        assert!(asks(
            &mast,
            &seen(DVec3::X * 0.3, DVec3::Z),
            DVec3::new(20.0, 0.0, 100.0),
            2.0
        ));
        assert!(Shift::new(&old, &seen(DVec3::X * 100.0, DVec3::Z)).is_none());
    }

    #[test]
    fn a_square_with_something_moving_or_sky_hides_nothing() {
        let view = seen(DVec3::ZERO, DVec3::Z);
        let mut squares = vec![[NEAR / 10.0; 2]; (160 * 90) as usize];
        squares[45 * 160 + 80] = [0.0; 2];
        let holed = Depth::new(view, squares).expect("it has squares");
        assert!(!asks(&holed, &view, DVec3::Z * 30.0, 1.0));
        assert!(asks(&holed, &view, DVec3::new(5.0, 0.0, 30.0), 1.0));
        assert!(Depth::new(view, Vec::new()).is_none());
    }

    #[test]
    fn a_hidden_thing_is_drawn_once_in_a_while_with_its_parts() {
        let view = seen(DVec3::ZERO, DVec3::Z);
        let mut occluders = Occluders {
            depth: Some(depth(view, |_, _| 10.0)),
            shift: Shift::new(&view, &view),
            ..Occluders::default()
        };
        let mut drawn = 0;
        for frame in 0..ANYWAY * 2 {
            occluders.frame = frame;
            occluders.hidden.set(0);
            occluders.let_through.set(None);
            for _ in 0..3 {
                let whole = occluders.hides(Vec3::Z * 30.0, 2.0);
                if !whole {
                    drawn += 1;
                    assert!(!occluders.hides(Vec3::new(0.5, 0.0, 30.0), 1.0), "its part");
                }
            }
            // once let through, the rest at the same place comes along; what is elsewhere does not
            assert!(occluders.hides(Vec3::new(3.0, 0.0, 30.0), 1.0) || frame % ANYWAY > ANYWAY - 5);
        }
        assert!((6..=14).contains(&drawn), "{drawn}");
    }

    #[test]
    fn a_ball_is_asked_for_in_no_more_than_it_covers() {
        // compared with points on the ball
        let view = seen(DVec3::ZERO, DVec3::new(0.2, -0.1, 1.0));
        for number in 0..200_u32 {
            let shares = [0.618, 0.414, 0.732].map(|step: f32| (number as f32 * step).fract() - 0.5);
            let centre = Vec3::new(shares[0] * 12.0, shares[1] * 6.0, 20.0 + shares[2] * 10.0);
            let ball = (centre, 1.0);
            // only the squares the ball covers are near enough to hide it
            let covering = depth(view, |x, y| {
                let slope = Vec2::new(x, y) / view.scale;
                let way = (view.turn.transpose() * slope.extend(-1.0)).normalize();
                let past = (ball.0 - way * way.dot(ball.0)).length();
                if past < 2.6 { 5.0 } else { f32::INFINITY }
            });
            let shift = Shift::new(&view, &view).expect("it is the same");
            let [_, nearest] = covering.between(Vec2::ZERO, Vec2::new(1279.0, 719.0));
            assert!(nearest > 0.0);
            // the corners of the rectangle around a ball are a part of what is asked, and of the squares there some more
            assert!(covering.hides(&shift, centre, 0.75), "{centre}");
        }
    }

    #[test]
    fn where_nothing_is_hidden_it_rests_and_looks_again() {
        let view = seen(DVec3::ZERO, DVec3::Z);
        let mut occluders = Occluders {
            shift: Shift::new(&view, &view),
            ..Occluders::default()
        };
        let mut rested = 0;
        for frame in 0..700 {
            let rests = occluders.rests(frame);
            rested += u32::from(rests);
            // one in a hundred is hidden, later one in ten
            occluders.asked.set(if rests { 0 } else { 100 });
            occluders.hidden.set(if frame < 350 { 1 } else { 10 });
        }
        assert!((280..=360).contains(&rested), "{rested}");
        assert!(!occluders.rests(700), "it is worth it now");
    }

    #[test]
    #[ignore = "it prints times"]
    fn what_a_question_costs() {
        let view = seen(DVec3::ZERO, DVec3::Z);
        let now = seen(DVec3::X * 0.05, DVec3::new(0.02, 0.0, 1.0));
        let start = std::time::Instant::now();
        let wall = depth(view, |_, _| 10.0);
        println!("to make a pyramid: {:?}", start.elapsed());
        let shift = Shift::new(&view, &now).expect("it is near");
        let start = std::time::Instant::now();
        let hidden = (0..1_000_000_u32)
            .filter(|number| {
                let x = (number % 1000) as f32 * 0.01 - 5.0;
                wall.hides(&shift, std::hint::black_box(Vec3::new(x, 0.5, 40.0)), 1.0)
            })
            .count();
        println!("a million questions: {:?}, {hidden} hidden", start.elapsed());
    }
}
