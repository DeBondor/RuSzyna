// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14raytracing.cpp
//! The structures of the triangles of each part of a model, through which the rays go, and what is known of the triangles.
//!
//! A part of a model has one for all things of its kind, made when the first of them is met. What follows bones has one of its own, which is
//! made again while it moves: wgpu can't change a structure yet.

use glam::Mat4;
use rustc_hash::FxHashMap;
use wgpu::util::DeviceExt;

use super::CORNERS;
use super::reach::Mirrored;
use crate::geometry::{Place, Room};
use crate::gpu::Gpu;
use crate::lamps::kernel::{Bind, Kernels, computing, storage};
use crate::material::Features;
use crate::memory::Full;
use crate::resources::Resources;

/// Structures made in a frame, and their triangles (`builds_per_frame`, `triangles_per_frame`). The rest waits for the next frames.
const BUILDS: usize = 96;
const TRIANGLES: u32 = 2_000_000;
/// Of what bends so many follow in a frame, the one which waited longest first, and only this near, metres (`updatesPerFrame`, `updateRange`).
const UPDATES: usize = 64;
const UPDATE_RANGE: f32 = 100.0;
/// What wasn't met for so many frames goes (`bottom_lifetime`).
const LIFETIME: u64 = 1800;
/// When the card is full nothing is made for so many frames.
const RESTS: u64 = 60;
/// Bytes of what is known of a triangle: `known` in corners.wgsl.
const KNOWN: u64 = 36;
/// About so many bytes a triangle takes in a structure. The card alone knows, and wgpu doesn't pass it on; a test compares it with what
/// the driver has given away.
pub(super) const STRUCTURE: u64 = 120;
/// Triangles a workgroup of corners.wgsl goes through.
const GROUP: u32 = 64;
/// Triangles there is room for at first.
const FIRST: u32 = 1 << 16;

/// As `Job` in corners.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Job {
    back: [[f32; 4]; 3],
    first_index: u32,
    first_corner: u32,
    triangles: u32,
    first_known: u32,
    first_place: u32,
    bones: u32,
    first_weight: u32,
    coloured: u32,
}

/// A structure.
#[derive(Debug)]
pub(super) struct Structure {
    pub blas: wgpu::Blas,
    /// Its first triangle in [`Structures::known`].
    pub first: u32,
    triangles: u32,
    /// [`ModelSlot::sent`](crate::resources::ModelSlot::sent) of its triangles.
    sent: u32,
    seen: u64,
    /// The frame it was made in last.
    made: u64,
}

/// What a structure is made of.
struct Build {
    blas: wgpu::Blas,
    size: wgpu::BlasTriangleGeometrySizeDescriptor,
    /// The page of the model and the first corner and index there; without one it is in the buffer of what bends.
    page: Option<u32>,
    first_corner: u32,
    first_index: u32,
}

/// What is made in a frame.
#[derive(Default)]
pub(super) struct Plan {
    builds: Vec<Build>,
    jobs: Vec<(u32, Job)>,
    triangles: u32,
    bent: u32,
}

impl Plan {
    fn has_room(&self, triangles: u32) -> bool {
        self.builds.is_empty() || self.builds.len() < BUILDS && self.triangles + triangles <= TRIANGLES
    }
}

/// All of them.
#[derive(Debug)]
pub(super) struct Structures {
    /// By the model and the part.
    still: FxHashMap<(u32, u32), Structure>,
    /// By the thing and the part.
    bent: FxHashMap<(u64, u32), Structure>,
    /// What is known of the triangles.
    pub known: wgpu::Buffer,
    room: Room,
    /// `known` is another buffer since it was asked last.
    moved: bool,
    triangles: u64,
    kernels: Kernels<1>,
    rests_until: u64,
    /// A part with more triangles isn't mirrored: the card takes no structure of it, or can't go through it at once.
    most: u32,
}

/// The part of a model a thing shows, with the place of the model.
fn part_of(resources: &Resources, thing: &Mirrored) -> Option<(Place, u32, u32, u32)> {
    let slot = resources.models.get(thing.model as usize)?;
    let part = slot.model.parts.get(thing.part as usize)?;
    Some((slot.place()?, part.first_index, part.index_count / 3, slot.sent))
}

fn from_rows(rows: &[[f32; 4]; 3]) -> Mat4 {
    Mat4::from_cols_array_2d(&[rows[0], rows[1], rows[2], [0.0, 0.0, 0.0, 1.0]]).transpose()
}

impl Structures {
    pub fn new(gpu: &Gpu) -> Self {
        let (read, change) = (Bind::Read, Bind::Change);
        let limits = gpu.device.limits();
        Self {
            still: FxHashMap::default(),
            bent: FxHashMap::default(),
            known: storage(gpu, "known of triangles", u64::from(FIRST) * KNOWN),
            room: Room::new(FIRST),
            moved: true,
            triangles: 0,
            kernels: Kernels::new(
                gpu,
                &CORNERS,
                &[Bind::Uniform, read, read, read, read, change, change],
                ["cs_corners"],
            ),
            rests_until: 0,
            most: limits
                .max_blas_primitive_count
                .min(limits.max_compute_workgroups_per_dimension.saturating_mul(GROUP)),
        }
    }

    /// Bytes on the card.
    pub fn bytes(&self) -> u64 {
        self.known.size() + self.triangles * STRUCTURE
    }

    /// Whether what is known of the triangles lies in another buffer now.
    pub fn take_moved(&mut self) -> bool {
        std::mem::take(&mut self.moved)
    }

    /// Triangles which are in structures.
    #[cfg(test)]
    pub fn triangles(&self) -> u64 {
        self.triangles
    }

    /// The structure of a thing, if there is one.
    pub fn of(&self, thing: &Mirrored) -> Option<&Structure> {
        if thing.bones > 0 {
            self.bent.get(&(thing.id, thing.part))
        } else {
            self.still.get(&(thing.model, thing.part))
        }
    }

    /// Looks which structures the things need and makes what is missing ready to be built.
    pub fn plan(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        resources: &Resources,
        things: &[Mirrored],
        frame: u64,
    ) -> Plan {
        let mut plan = Plan::default();
        let rests = frame < self.rests_until;
        let mut bends: Vec<(u64, usize)> = Vec::new();
        for (index, thing) in things.iter().enumerate() {
            let Some((place, first_index, triangles, sent)) = part_of(resources, thing) else {
                continue;
            };
            if thing.bones > 0 {
                let there = self.bent.get_mut(&(thing.id, thing.part));
                let there = there.filter(|there| there.sent == sent && there.triangles == triangles);
                let (made, near) = match there {
                    Some(there) => {
                        there.seen = frame;
                        let away = thing.now.map(|row| row[3] * row[3]).iter().sum::<f32>();
                        (there.made, away < UPDATE_RANGE * UPDATE_RANGE)
                    }
                    None => (0, true),
                };
                if near {
                    bends.push((made, index));
                }
                continue;
            }
            let key = (thing.model, thing.part);
            if let Some(there) = self.still.get_mut(&key).filter(|there| there.sent == sent) {
                there.seen = frame;
                continue;
            }
            if let Some(old) = self.still.remove(&key) {
                self.give(&old);
            }
            if rests || !(1..=self.most).contains(&triangles) || !plan.has_room(triangles) {
                continue;
            }
            let size = wgpu::BlasTriangleGeometrySizeDescriptor {
                vertex_format: wgpu::VertexFormat::Float32x3,
                vertex_count: place.corners(),
                index_format: Some(wgpu::IndexFormat::Uint32),
                index_count: Some(triangles * 3),
                flags: wgpu::AccelerationStructureGeometryFlags::empty(),
            };
            let Ok(made) = self.make(gpu, encoder, size.clone(), triangles, sent, frame, false) else {
                self.rests_until = frame + RESTS;
                continue;
            };
            let job = Job {
                first_index: place.first_index + first_index,
                first_corner: place.first_corner,
                triangles,
                first_known: made.first,
                coloured: u32::from(is_coloured(resources, thing)),
                ..Job::default()
            };
            plan.triangles += triangles;
            plan.jobs.push((place.page, job));
            plan.builds.push(Build {
                blas: made.blas.clone(),
                size,
                page: Some(place.page),
                first_corner: place.first_corner,
                first_index: job.first_index,
            });
            self.still.insert(key, made);
        }
        bends.sort_unstable();
        for &(_, index) in bends.iter().take(UPDATES) {
            if !rests {
                self.plan_bent(gpu, encoder, resources, &things[index], frame, &mut plan);
            }
        }
        plan
    }

    /// The same for what follows bones.
    fn plan_bent(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        resources: &Resources,
        thing: &Mirrored,
        frame: u64,
        plan: &mut Plan,
    ) {
        let (Some((place, first_index, triangles, sent)), Some(first_weight)) =
            (part_of(resources, thing), resources.weights.first(thing.model))
        else {
            return;
        };
        let back = from_rows(&thing.now).inverse();
        if !(1..=self.most).contains(&triangles) || !plan.has_room(triangles) || !back.is_finite() {
            return;
        }
        let key = (thing.id, thing.part);
        let size = wgpu::BlasTriangleGeometrySizeDescriptor {
            vertex_format: wgpu::VertexFormat::Float32x3,
            vertex_count: triangles * 3,
            index_format: None,
            index_count: None,
            flags: wgpu::AccelerationStructureGeometryFlags::empty(),
        };
        let fits = |there: &Structure| there.sent == sent && there.triangles == triangles;
        if !self.bent.get(&key).is_some_and(fits) {
            if let Some(old) = self.bent.remove(&key) {
                self.give(&old);
            }
            let Ok(made) = self.make(gpu, encoder, size.clone(), triangles, sent, frame, true) else {
                self.rests_until = frame + RESTS;
                return;
            };
            self.bent.insert(key, made);
        }
        let Some(there) = self.bent.get_mut(&key) else {
            return;
        };
        there.made = frame;
        let rows = back.transpose();
        plan.jobs.push((
            place.page,
            Job {
                back: [rows.x_axis, rows.y_axis, rows.z_axis].map(|row| row.to_array()),
                first_index: place.first_index + first_index,
                first_corner: place.first_corner,
                triangles,
                first_known: there.first,
                first_place: plan.bent,
                bones: thing.bones,
                first_weight,
                coloured: u32::from(is_coloured(resources, thing)),
            },
        ));
        plan.builds.push(Build {
            blas: there.blas.clone(),
            size,
            page: None,
            first_corner: plan.bent * 3,
            first_index: 0,
        });
        plan.triangles += triangles;
        plan.bent += triangles;
    }

    /// Builds what was planned, and with it `all`: the things in their places.
    pub fn build(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        resources: &Resources,
        bones: &[[f32; 4]],
        plan: &Plan,
        all: &wgpu::Tlas,
    ) {
        if plan.builds.is_empty() {
            encoder.build_acceleration_structures([], [all]);
            return;
        }
        let places = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bent for rays"),
            size: u64::from(plan.bent.max(1)) * 36,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::BLAS_INPUT,
            mapped_at_creation: false,
        });
        let slot = size_of::<Job>().next_multiple_of(256);
        let mut bytes = vec![0_u8; slot * plan.jobs.len()];
        for (slot, (_, job)) in bytes.chunks_mut(slot).zip(&plan.jobs) {
            slot[..size_of::<Job>()].copy_from_slice(bytemuck::bytes_of(job));
        }
        let filled = |label, contents, usage| {
            gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let jobs = filled("jobs for rays", &bytes, wgpu::BufferUsages::UNIFORM);
        // what doesn't bend has no use for them, but something has to be there
        let none = [[0.0_f32; 4]];
        let bones = if plan.bent > 0 && !bones.is_empty() {
            bones
        } else {
            &none
        };
        let bones = filled(
            "bones for rays",
            bytemuck::cast_slice(bones),
            wgpu::BufferUsages::STORAGE,
        );
        {
            let mut pass = computing(encoder, "corners for rays");
            for (number, (page, job)) in plan.jobs.iter().enumerate() {
                let Some(page) = resources.geometry.page(*page) else {
                    continue;
                };
                let group = self.kernels.group(
                    gpu,
                    &[
                        wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &jobs,
                            offset: (number * slot) as u64,
                            size: wgpu::BufferSize::new(size_of::<Job>() as u64),
                        }),
                        page.vertices.as_entire_binding(),
                        page.indices.as_entire_binding(),
                        resources.weights.buffer().as_entire_binding(),
                        bones.as_entire_binding(),
                        self.known.as_entire_binding(),
                        places.as_entire_binding(),
                    ],
                );
                self.kernels
                    .run(&mut pass, 0, &group, [job.triangles.div_ceil(GROUP), 1, 1]);
            }
        }
        let entries: Vec<_> = plan
            .builds
            .iter()
            .filter_map(|build| {
                let (vertex_buffer, indices) = match build.page {
                    Some(number) => {
                        let page = resources.geometry.page(number)?;
                        (&page.places, Some((&page.indices, build.first_index)))
                    }
                    None => (&places, None),
                };
                Some(wgpu::BlasBuildEntry {
                    blas: &build.blas,
                    geometry: wgpu::BlasGeometries::TriangleGeometries(vec![wgpu::BlasTriangleGeometry {
                        size: &build.size,
                        vertex_buffer,
                        first_vertex: build.first_corner,
                        vertex_stride: size_of::<[f32; 3]>() as u64,
                        index_buffer: indices.map(|(buffer, _)| buffer),
                        first_index: indices.map(|(_, first)| first),
                        transform_buffer: None,
                        transform_buffer_offset: None,
                    }]),
                })
            })
            .collect();
        encoder.build_acceleration_structures(&entries, [all]);
    }

    /// Lets go of what wasn't met for long.
    pub fn sweep(&mut self, frame: u64) {
        let old = |structure: &Structure| structure.seen + LIFETIME < frame;
        let (room, triangles) = (&mut self.room, &mut self.triangles);
        let mut keep = |structure: &Structure| {
            let goes = old(structure);
            if goes {
                room.give(structure.first, structure.triangles);
                *triangles -= u64::from(structure.triangles);
            }
            !goes
        };
        self.still.retain(|_, structure| keep(structure));
        self.bent.retain(|_, structure| keep(structure));
    }

    fn give(&mut self, old: &Structure) {
        self.room.give(old.first, old.triangles);
        self.triangles -= u64::from(old.triangles);
    }

    #[allow(clippy::too_many_arguments, reason = "called in two places")]
    fn make(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        size: wgpu::BlasTriangleGeometrySizeDescriptor,
        triangles: u32,
        sent: u32,
        frame: u64,
        bends: bool,
    ) -> Result<Structure, Full> {
        let first = self.place_for(gpu, encoder, triangles)?;
        let made = gpu.roomy(|device| {
            device.create_blas(
                &wgpu::CreateBlasDescriptor {
                    label: Some("part for rays"),
                    flags: if bends {
                        wgpu::AccelerationStructureFlags::PREFER_FAST_BUILD
                    } else {
                        wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE
                    },
                    update_mode: wgpu::AccelerationStructureUpdateMode::Build,
                },
                wgpu::BlasGeometrySizeDescriptors::Triangles {
                    descriptors: vec![size],
                },
            )
        });
        match made {
            Ok(blas) => {
                self.triangles += u64::from(triangles);
                Ok(Structure {
                    blas,
                    first,
                    triangles,
                    sent,
                    seen: frame,
                    made: frame,
                })
            }
            Err(full) => {
                self.room.give(first, triangles);
                Err(full)
            }
        }
    }

    /// A place for what is known of so many triangles. When there is none all of it moves to a buffer twice as large.
    fn place_for(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        triangles: u32,
    ) -> Result<u32, Full> {
        if let Some(place) = self.room.find(triangles) {
            return Ok(self.room.take(place, triangles));
        }
        let limits = gpu.device.limits();
        let most = limits.max_buffer_size.min(limits.max_storage_buffer_binding_size) / KNOWN;
        let old = self.room.size();
        let size = u64::from(old) + u64::from(old.max(triangles));
        if size > most {
            return Err(Full);
        }
        let larger = gpu.roomy(|_| storage(gpu, "known of triangles", size * KNOWN))?;
        encoder.copy_buffer_to_buffer(&self.known, 0, &larger, 0, self.known.size());
        self.known = larger;
        self.moved = true;
        self.room.grow(size as u32 - old);
        let place = self.room.find(triangles).ok_or(Full)?;
        Ok(self.room.take(place, triangles))
    }
}

/// Whether the corners of a thing have a colour in the place of a texture.
fn is_coloured(resources: &Resources, thing: &Mirrored) -> bool {
    let material = resources.materials.get(thing.material.index());
    material.is_some_and(|material| material.desc.features.has(Features::CORNER_COLOURS))
}
