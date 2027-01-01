// SPDX-License-Identifier: MPL-2.0
//! What is seen in a frame, what casts shadows into which map, and the buffers all of it goes to the card in.

use glam::DVec3;

use crate::buffers::Growing;
use crate::collect::{Collector, Eye};
use crate::effects::{Effects, Look};
use crate::frame::{Frame, WireCasts};
use crate::globe::on_globe;
use crate::gpu::Gpu;
use crate::laps::Laps;
use crate::lights::{self, Clusters, LampData};
use crate::resources::Resources;
use crate::scenery::{Scenery, WireData};
use crate::settings::Settings;
use crate::shadows::{self, Casts, Drawn, ShadowMap};
use crate::sky::light::SkyLight;
use crate::uniforms::FrameData;

use super::painter::PASS;
use super::passes::Wires;
use super::views::SharedMaps;

/// The maps of the shadows in the order of their numbers: of the sun, of lamps, and what the effects ask for.
#[derive(Debug, Default)]
pub(super) struct Maps {
    pub all: Vec<ShadowMap>,
    pub of_sun: usize,
    pub of_lamps: usize,
    /// Those of another picture, when this one draws none: of the sun and of lamps.
    of_others: Option<[Vec<ShadowMap>; 2]>,
}

impl Maps {
    /// Those the renderer draws itself.
    pub fn own(&self) -> usize {
        self.of_sun + self.of_lamps
    }

    pub fn sun(&self) -> &[ShadowMap] {
        match &self.of_others {
            Some([sun, _]) => sun,
            None => &self.all[..self.of_sun],
        }
    }

    pub fn lamps(&self) -> &[ShadowMap] {
        match &self.of_others {
            Some([_, lamps]) => lamps,
            None => &self.all[self.of_sun..self.own()],
        }
    }
}

/// The most maps in a frame: a thing remembers in 64 bits which ones it casts shadows into.
const MOST: usize = 64;

/// Whose maps of the shadows a picture reads.
pub(super) enum ShadowsOf<'a> {
    /// Its own, which are kept for the other pictures. `around`: they lie all around the camera.
    /// `again`: it is not the first picture of the frame.
    Own {
        keep: &'a mut SharedMaps,
        around: bool,
        again: bool,
        /// Maps which are there from the last frame: none if they have another size now.
        room: usize,
    },
    /// Those of the first picture of the frame.
    Others(&'a SharedMaps),
}

/// The lamps of the application and the maps of the shadows of a frame.
pub(super) fn maps(
    look: &Look<'_>,
    light: &SkyLight,
    sun_share: f32,
    effects: &mut Effects,
    shadows_of: ShadowsOf<'_>,
) -> (Maps, Vec<LampData>) {
    let settings = look.settings;
    let mut maps = Maps::default();
    // the arcs at the pantographs shine too
    let arcs = effects.particles.lamps(look.frame);
    let all_lamps = look.frame.lamps.iter().chain(&arcs);
    let (shared, around, again, room) = match shadows_of {
        ShadowsOf::Own {
            keep,
            around,
            again,
            room,
        } => (keep, around, again, room),
        ShadowsOf::Others(shared) => {
            let (sun, of_lamps) = shared.seen_from(look.camera.position);
            maps.of_others = Some([sun, of_lamps]);
            let mut lamps: Vec<LampData> = Vec::new();
            for (number, lamp) in all_lamps.enumerate() {
                if let Some(mut data) = LampData::of(lamp, &look.camera) {
                    if let Some((_, map)) = shared.of_lamp.iter().find(|(other, _)| *other == number) {
                        data.cone[2] = *map as f32;
                    }
                    lamps.push(data);
                }
            }
            for effect in effects.each_mut() {
                effect.again(look, &lamps);
            }
            return (maps, lamps);
        }
    };
    let (last, then) = (shared.seen_from(look.camera.position).0, shared.drawn);
    let now = Drawn {
        number: look.number,
        sun: light.key_direction,
        ahead: (look.camera.rotation * DVec3::NEG_Z).as_vec3(),
    };
    *shared = SharedMaps {
        camera: look.camera.position,
        drawn: now,
        ..SharedMaps::default()
    };
    if light.key_colour.max_element() * sun_share > 0.004 {
        let aspect = look.camera.aspect_in(look.drawn);
        maps.all = shadows::cascades(&look.camera, aspect, light.key_direction, settings, around);
    }
    maps.of_sun = maps.all.len();
    let mut lamps: Vec<LampData> = Vec::new();
    let mut casting: Vec<(f32, usize, usize)> = Vec::new();
    let frustum = look.view.frustum();
    for (number, lamp) in all_lamps.enumerate() {
        if let Some(data) = LampData::of(lamp, &look.camera) {
            let shows = |data: &LampData| shadows::of_lamp_show(data, &frustum, light.luminance);
            if lamp.shadows && data.is_cone() && shows(&data) && !effects.lamps.shades(look, &data) {
                casting.push((data.weight(), lamps.len(), number));
            }
            lamps.push(data);
        }
    }
    casting.sort_by(|a, b| b.0.total_cmp(&a.0));
    for &(_, index, number) in casting.iter().take(settings.lamp_shadows as usize) {
        let lamp = &mut lamps[index];
        let map = shadows::of_lamp(
            lamp.place(),
            lamp.direction(),
            lamp.cone[0],
            lamp.range().min(300.0),
            settings.shadow_size,
        );
        if let Some(map) = map {
            lamp.cone[2] = maps.of_lamps as f32;
            shared.of_lamp.push((number, maps.of_lamps));
            maps.of_lamps += 1;
            maps.all.push(map);
        }
    }
    if !look.cut && !again && !around && maps.own() <= room {
        shadows::keep_far(&mut maps.all[..maps.of_sun], &last, (now, then), look);
    }
    (shared.sun, shared.lamps) = (maps.sun().to_vec(), maps.lamps().to_vec());
    for effect in effects.each_mut() {
        if again {
            effect.again(look, &lamps);
        } else {
            effect.views(look, &lamps, &mut maps.all);
        }
    }
    // the last bit is that of what is mirrored
    let mirrors = effects.rays.reach(look).is_some();
    maps.all.truncate(MOST - usize::from(mirrors));
    (maps, lamps)
}

/// Puts what is seen and what casts shadows into the lists of the collector.
#[allow(clippy::too_many_arguments, reason = "called in one place")]
pub(super) fn collect(
    collector: &mut Collector,
    resources: &mut Resources,
    scenery: &Scenery,
    frame: &Frame<'_>,
    eye: &Eye<'_>,
    mut lamps: Vec<LampData>,
    settings: &Settings,
    curve: f32,
    first: bool,
    laps: &mut Laps,
) {
    collector.begin(eye.shadows.len(), first);
    for section in scenery.sections() {
        let centre = (section.origin - eye.camera.position).as_vec3();
        let radius = section.ball();
        let distance = (centre.length() - radius).max(0.0);
        let near = distance * eye.nearness;
        let lit = distance < eye.lamp_distance;
        let seen = lit
            || eye.frustum.sees(centre, radius)
            || eye
                .shadows
                .iter()
                .any(|map| map.casts != Casts::Nothing && map.volume.sees(centre, radius))
            || eye.rays.is_some_and(|rays| rays.holds(centre, radius));
        if near * near <= section.farthest && seen {
            for instance in &section.instances {
                collector.add_still(eye, resources, instance, !section.changing);
            }
        }
    }
    laps.lap("scenery");
    for instance in frame.instances {
        collector.add(eye, resources, instance);
    }
    laps.lap("things");
    let (number, plain) = (resources.frame(), resources.plain);
    resources.see_material(plain, 0.0);
    crate::nature::see(frame, resources, &settings.nature);
    for avatar in frame.avatars {
        collector.person(eye, number, plain, avatar);
    }
    collector.end(resources);
    laps.lap("sorting");
    lamps.append(&mut collector.lamps);
    lights::choose(&mut lamps, settings.lamps);
    if curve > 0.0 {
        // what they light is drawn where it lies on the globe
        for lamp in &mut lamps {
            let place = on_globe(lamp.place(), curve).to_array();
            lamp.place_range[..3].copy_from_slice(&place);
        }
    }
    collector.lamps = lamps;
}

/// The buffers of the groups `FRAME` and `VIEW`.
#[derive(Debug)]
pub(super) struct Buffers {
    pub frame: Growing,
    pub instances: Growing,
    pub order: Growing,
    pub lamps: Growing,
    pub clusters: Growing,
    pub bones: Growing,
    passes: Growing,
    wires: Growing,
}

impl Buffers {
    pub fn new(gpu: &Gpu) -> Self {
        let growing = |label, usage| Growing::new(gpu, label, usage);
        let storage = wgpu::BufferUsages::STORAGE;
        Self {
            frame: growing("frame", wgpu::BufferUsages::UNIFORM),
            instances: growing("instances", storage),
            order: growing("order", storage),
            lamps: growing("lamps", storage),
            clusters: growing("clusters", storage),
            bones: growing("bones", storage),
            passes: growing("passes", wgpu::BufferUsages::UNIFORM),
            wires: growing("wires", wgpu::BufferUsages::VERTEX),
        }
    }

    /// Writes the buffers. Returns the wires to draw.
    pub fn send(
        &mut self,
        look: &Look<'_>,
        data: &FrameData,
        maps: &[ShadowMap],
        scenery: &Scenery,
        collector: &Collector,
        clusters: &Clusters,
    ) -> Vec<Wires> {
        let gpu = look.gpu;
        let mut passes: Vec<[u8; PASS]> = Vec::new();
        let mut pass = |bytes: &[u8]| {
            let mut slot = [0; PASS];
            slot[..bytes.len()].copy_from_slice(bytes);
            passes.push(slot);
            (passes.len() - 1) as u32
        };
        for map in maps {
            pass(bytemuck::bytes_of(&map.clip));
        }
        let position = look.camera.position;
        let frustum = look.view.frustum();
        let mut wires = Vec::new();
        for section in scenery.sections() {
            let centre = (section.origin - position).as_vec3();
            if let Some(buffer) = &section.wires
                && frustum.sees(centre, section.ball())
            {
                let place = pass(bytemuck::bytes_of(&centre.extend(0.0)));
                wires.push(Wires {
                    buffer: buffer.clone(),
                    count: section.wire_count,
                    casts: false,
                    place,
                    away: (centre.length() - section.ball(), centre.length() + section.ball()),
                });
            }
        }
        let moving: Vec<_> = look
            .frame
            .wires
            .iter()
            .filter_map(|wire| WireData::new(wire, position))
            .collect();
        if !moving.is_empty() {
            self.wires.write(gpu, &moving);
            let place = pass(bytemuck::bytes_of(&[0.0_f32; 4]));
            wires.push(Wires {
                buffer: self.wires.buffer.clone(),
                count: moving.len() as u32,
                casts: look.settings.wire_shadows
                    && look
                        .frame
                        .wires
                        .iter()
                        .any(|wire| wire.casts != WireCasts::Nothing),
                place,
                away: (0.0, f32::INFINITY),
            });
        }
        self.frame.write(gpu, std::slice::from_ref(data));
        self.instances.write(gpu, &collector.records);
        self.order.write(gpu, &collector.order);
        self.lamps.write(gpu, &collector.lamps);
        self.clusters.write(gpu, &clusters.data);
        self.bones.write(gpu, &collector.bones);
        self.passes.write(gpu, &passes);
        wires
    }

    /// The group `VIEW`.
    pub fn pass_group(&self, gpu: &Gpu, layout: &wgpu::BindGroupLayout) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pass"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &self.passes.buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(64),
                }),
            }],
        })
    }
}
