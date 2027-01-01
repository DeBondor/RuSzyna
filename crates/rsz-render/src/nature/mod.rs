// SPDX-License-Identifier: MPL-2.0
//! What grows and what it grows on: fields of grass and crops, ground of heights with layers of materials, trees which sway, tracks which
//! pass into each other. The `README.md` in this folder tells how to use it.

mod cache;
mod classic;
mod far;
mod kinds;
mod meadow;
mod press;
mod relief;
mod shelf;
mod sowing;
#[cfg(test)]
mod tests;
mod tiles;
mod tracks;
mod wind;

use bytemuck::{Pod, Zeroable};
use glam::Vec4;

pub use classic::{CLASSIC_SIDE, ClassicGrass, ClassicSquare, ClassicTriangle, Clumps, clump_of};
pub use far::{FarGround, FarPart, FarPoint, FarTile, MOST_FAR_PARTS};
pub use kinds::{GrassKind, Plant, Season};
pub use press::Pusher;
pub use tiles::{BadGround, Ground, GroundLayer, GroundTile, MOST_CELLS, MOST_KINDS, MOST_LAYERS, Strip};
pub use tracks::{MOST_PASSINGS, PassingEnd, TrackPassing};
pub use wind::{Sway, is_tree};

use crate::effects::slots::{Slot, Uniform, uniform_buffer};
use crate::effects::{Effect, Look, Needs, Scene, Setup, Slots, Switches, Work};
use crate::frame::Frame;
use crate::gpu::Gpu;
use crate::material::Features;
use crate::resources::Resources;
use crate::settings::{Quality, Settings};
use crate::shaders::Program;
use cache::Cache;
use far::Far;
use kinds::Reach;
use meadow::{Meadow, Weather};
use press::Press;
use relief::{FarGrass, Relief};
use shelf::Shelf;
use sowing::Sorts;
use tracks::TrackData;
use wind::Wind;

/// How much grows, how the ground is drawn, and how trees move.
#[derive(Clone, Debug, PartialEq)]
pub struct NatureSettings {
    /// Blades of grass and stalks of crops are drawn near the camera.
    pub grass: bool,
    /// Up to here the grass is whole, though thinner and made of wider blades the farther away it is, metres.
    pub grass_distance: f32,
    /// And here it ends.
    pub grass_reach: f32,
    /// So many times as many blades of grass are drawn as the kinds say. Of a crop there are never more than it has.
    pub grass_density: f32,
    /// The most blades of grass drawn in a frame, about, and the most stalks of crops. When there would be more they begin to thin out
    /// nearer to the camera. Room for them is kept on the card, 72 bytes for each blade and each stalk.
    pub grass_blades: u32,
    /// The grass near the camera casts shadows.
    pub grass_shadows: bool,
    /// Crops are drawn so many times as far as they say; 0: not at all.
    pub crops: f32,
    /// Trains, wheels and feet bend the grass.
    pub pressing: bool,
    /// The ground of heights shows the grass on it where there are no blades.
    pub far_grass: bool,
    /// The ground of heights is drawn with all its points up to so many times the distance between two of them, and with half as many up to
    /// twice as far, and so on.
    pub terrain_detail: f32,
    /// The ground of heights casts shadows of the sun.
    pub terrain_shadows: bool,
    /// Texels along a side of the materials painted on the ground, a power of two.
    pub layer_side: u32,
    /// Trees sway in the wind.
    pub sway: bool,
    /// A generated tree near by casts the shadow of its second level of detail, not of the first.
    pub tree_shadow_levels: bool,
    /// The levels of detail of generated trees pass into each other: near a bound both are drawn, each with a part of the pixels.
    pub tree_level_fade: bool,
    /// Tracks pass into their neighbours of another ballast.
    pub track_passing: bool,
    /// Plants which are models of the scenery are lighter and darker, and of another green, from place to place.
    pub plant_shade: bool,
}

impl NatureSettings {
    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let high = Self {
            grass: true,
            grass_distance: 60.0,
            grass_reach: 75.0,
            grass_density: 2.0,
            grass_blades: 200_000,
            grass_shadows: false,
            crops: 1.0,
            pressing: true,
            far_grass: true,
            terrain_detail: 120.0,
            terrain_shadows: true,
            layer_side: 1024,
            sway: true,
            tree_shadow_levels: false,
            tree_level_fade: false,
            track_passing: true,
            plant_shade: false,
        };
        match quality {
            Quality::Low => Self {
                grass: false,
                grass_distance: 25.0,
                grass_reach: 35.0,
                grass_density: 0.5,
                grass_blades: 50_000,
                crops: 0.4,
                pressing: false,
                terrain_detail: 60.0,
                terrain_shadows: false,
                layer_side: 512,
                ..high
            },
            Quality::Medium => Self {
                grass_distance: 35.0,
                grass_reach: 45.0,
                grass_density: 1.0,
                grass_blades: 100_000,
                crops: 0.6,
                terrain_detail: 90.0,
                ..high
            },
            Quality::High => high,
            Quality::Ultra => Self {
                grass_distance: 90.0,
                grass_reach: 115.0,
                grass_density: 3.0,
                grass_blades: 500_000,
                grass_shadows: true,
                crops: 1.5,
                terrain_detail: 180.0,
                layer_side: 2048,
                ..high
            },
        }
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(mut self) -> Self {
        let sane = |value: f32, otherwise: f32, low: f32, high: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                otherwise
            }
        };
        self.grass_distance = sane(self.grass_distance, 60.0, 5.0, 500.0);
        self.grass_reach = sane(self.grass_reach, 75.0, 6.0, 600.0);
        self.grass_density = sane(self.grass_density, 1.0, 0.0, 12.0);
        self.grass_blades = self.grass_blades.clamp(1_000, 1_000_000);
        self.crops = sane(self.crops, 1.0, 0.0, 4.0);
        self.terrain_detail = sane(self.terrain_detail, 120.0, 10.0, 2000.0);
        self.layer_side = self.layer_side.clamp(64, 4096).next_power_of_two();
        self
    }
}

impl Default for NatureSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame. With empty lists nothing happens but the swaying of trees.
#[derive(Clone, Copy, Debug, Default)]
pub struct NatureInput<'a> {
    /// The squares of the ground which are there now: all within the distance one sees, and with nothing but grass on them those
    /// within its reach. A square which is no longer in the list leaves the card.
    pub tiles: &'a [GroundTile],
    /// The ground beyond the squares, up to the horizon. A tile which is no longer in the list leaves the card.
    pub far: &'a [FarTile],
    /// The kinds of grass the squares name, 64 at most. When the numbers of the kinds change, the versions of the squares do too.
    pub kinds: &'a [GrassKind],
    /// What goes through the grass and past it.
    pub pushers: &'a [Pusher],
    /// Tracks which pass into their neighbours.
    pub passings: &'a [TrackPassing],
    /// How the grass is. `None`: by the day of [`Frame::sky`].
    pub season: Option<Season>,
}

/// `NatureData` in shaders/nature/surface.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct NatureData {
    wind: Vec4,
    last_wind: Vec4,
    carried: Vec4,
    turns: Vec4,
    last_turns: Vec4,
    tracks: TrackData,
}

/// What the surfaces of models get.
#[derive(Debug)]
struct Shared {
    numbers: wgpu::Buffer,
    /// The materials of the neighbours of tracks.
    tracks: Option<Shelf>,
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Nature {
    wind: Wind,
    cache: Cache,
    relief: Option<Relief>,
    far: Option<Far>,
    meadow: Option<Meadow>,
    press: Option<Press>,
    shared: Option<Shared>,
}

/// Asks for the textures the frame needs, as the collector does for those of models.
pub(crate) fn see(frame: &Frame<'_>, resources: &mut Resources, settings: &NatureSettings) {
    let (input, camera) = (&frame.nature, frame.camera.position);
    let mut nearest = f32::INFINITY;
    for tile in input.tiles {
        let distance = relief::away(tile.corner, tile.size, camera);
        for layer in &tile.ground.layers {
            resources.see_material(layer.material, distance);
        }
        if !tile.ground.kinds.is_empty() {
            nearest = nearest.min(distance);
        }
    }
    if settings.grass && nearest < settings.grass_reach {
        for ground in input.kinds.iter().filter_map(|kind| kind.ground) {
            resources.see_material(ground, nearest);
        }
    }
    far::see(input.far, camera, resources);
    for passing in input.passings {
        for (material, distance) in passing.materials(camera) {
            if distance < 1000.0 {
                resources.see_material(material, distance);
            }
        }
    }
}

impl Effect for Nature {
    fn name(&self) -> &'static str {
        "nature"
    }

    fn needs(&self, _gpu: &Gpu, settings: &Settings) -> Needs {
        let settings = &settings.nature;
        let mut switches = Switches::NONE;
        if settings.sway {
            switches = switches | Switches::SWAY;
        }
        if settings.track_passing {
            switches = switches | Switches::TRACK;
        }
        if settings.plant_shade {
            switches = switches | Switches::PLANTS;
        }
        Needs {
            switches,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        let settings = &setup.settings.nature;
        match &mut self.relief {
            Some(relief) => relief.set(setup),
            None => self.relief = Some(Relief::new(setup)),
        }
        match &mut self.far {
            Some(far) => far.set(setup),
            None => self.far = Some(Far::new(setup)),
        }
        match &mut self.meadow {
            Some(meadow) if settings.grass => meadow.set(setup),
            None if settings.grass => {
                self.meadow = Some(Meadow::new(setup));
                // the groups of the squares hold buffers of the last one
                for tile in self.cache.tiles.values_mut() {
                    tile.grass_group = None;
                }
            }
            _ => self.meadow = None,
        }
        if !(settings.grass && settings.pressing) {
            self.press = None;
        }
        if !(settings.sway || settings.track_passing) || !setup.gpu.takes_effects() {
            self.shared = None;
        } else if self.shared.is_none() {
            self.shared = Some(Shared {
                numbers: uniform_buffer::<NatureData>(setup.gpu, "nature"),
                tracks: None,
            });
        }
    }

    fn on(&self, look: &Look<'_>) -> bool {
        let input = &look.frame.nature;
        !self.cache.tiles.is_empty()
            || !input.tiles.is_empty()
            || !input.far.is_empty()
            || self.far.as_ref().is_some_and(Far::is_there)
            || self.shared.is_some()
                && (look.settings.nature.sway && look.frame.weather.wind != glam::Vec2::ZERO
                    || !input.passings.is_empty())
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        let (gpu, input, settings) = (look.gpu, &look.frame.nature, &look.settings.nature);
        let camera = look.camera.position;
        let weather = &look.frame.weather;
        let carried = weather.gusts.map(|gusts| gusts.carried);
        self.wind
            .step(weather.wind, carried, look.elapsed, look.world_cut);
        self.cache.update(gpu, input.tiles, camera, look.number, look.cut);

        let season = input
            .season
            .unwrap_or_else(|| Season::of(look.frame.sky.moment.year_day() as f32));
        let grass = Reach::of_grass(settings.grass_distance, settings.grass_reach);
        // without blades the ground shows its grass from the camera on
        let grass = if settings.grass {
            grass
        } else {
            Reach {
                fades: -1.0,
                ends: 0.0,
                ..grass
            }
        };
        let reach_of = |kind| Reach::of(kind, grass, if settings.grass { settings.crops } else { 0.0 });
        let mut reaches: Vec<Reach> = input.kinds.iter().map(reach_of).collect();
        if settings.grass {
            let sorts = Sorts {
                kinds: input.kinds,
                reaches: &reaches,
                more: settings.grass_density,
                crops: settings.crops,
            };
            reaches = sowing::within(&self.cache, &sorts, camera, settings.grass_blades);
        }
        if let Some(relief) = &mut self.relief {
            let mark = work.timers.start(work.encoder, "nature: ground");
            let far = FarGrass {
                kinds: input.kinds,
                season,
                reaches: &reaches,
                more: if settings.grass {
                    settings.grass_density
                } else {
                    1.0
                },
                crops: settings.crops,
            };
            relief.prepare(work, &mut self.cache, &far);
            work.timers.stop(work.encoder, mark);
        }
        if let Some(far) = &mut self.far
            && (!input.far.is_empty() || far.is_there())
        {
            far.prepare(work, input.far);
        }
        if let Some(meadow) = &mut self.meadow {
            let grows =
                !input.kinds.is_empty() && self.cache.tiles.values().any(|tile| !tile.patches.is_empty());
            if grows {
                if settings.pressing && (self.press.is_some() || !input.pushers.is_empty()) {
                    let mark = work.timers.start(work.encoder, "nature: press");
                    self.press
                        .get_or_insert_with(|| Press::new(gpu))
                        .step(work, input.pushers);
                    work.timers.stop(work.encoder, mark);
                }
                let mark = work.timers.start(work.encoder, "nature: sow");
                let sorts = Sorts {
                    kinds: input.kinds,
                    reaches: &reaches,
                    more: settings.grass_density,
                    crops: settings.crops,
                };
                let weather = Weather {
                    wind: &self.wind,
                    season,
                    press: self.press.as_ref().filter(|press| press.is_awake()),
                };
                meadow.sow(work, &mut self.cache, &sorts, &weather);
                work.timers.stop(work.encoder, mark);
            } else {
                meadow.rest();
            }
        }
        if let Some(shared) = &mut self.shared {
            let [(wind, turns), (last_wind, last_turns)] = self.wind.of_trees();
            let passings = if settings.track_passing {
                input.passings
            } else {
                &[]
            };
            if !passings.is_empty() && shared.tracks.is_none() {
                shared.tracks = Some(tracks::shelf(gpu, settings.layer_side.min(1024)));
            }
            let tracks = tracks::numbers(passings, camera, |material| {
                let place = shared
                    .tracks
                    .as_mut()
                    .map_or(0, |shelf| shelf.place(gpu, material));
                let desc = work.scene.resources().materials.get(material.index());
                let physical = desc.filter(|slot| slot.desc.features.has(Features::PBR));
                tracks::Neighbour {
                    layer: place * 2,
                    roughness: physical.map(|slot| slot.desc.special.x),
                }
            });
            if let Some(shelf) = &mut shared.tracks {
                shelf.update(gpu, work.encoder, work.scene.resources(), look.cut);
            }
            let calm = Vec4::new(1.0, 0.0, 0.0, 0.0);
            let data = NatureData {
                wind: if settings.sway { wind } else { calm },
                last_wind: if settings.sway { last_wind } else { calm },
                carried: self.wind.carried(),
                turns,
                last_turns,
                tracks,
            };
            gpu.queue
                .write_buffer(&shared.numbers, 0, bytemuck::bytes_of(&data));
        }
    }

    fn cast(&self, scene: &Scene<'_>, view: usize, pass: &mut wgpu::RenderPass<'_>) {
        // only into the maps of the sun, which are the first
        if view >= scene.data.flags[1] as usize {
            return;
        }
        let settings = &scene.look.settings.nature;
        if let Some(relief) = self.relief.as_ref().filter(|_| settings.terrain_shadows) {
            relief.cast(scene, view, &self.cache, pass);
        }
        if let Some(meadow) = self.meadow.as_ref().filter(|_| settings.grass_shadows) {
            meadow.cast(scene, view, pass);
        }
    }

    fn depth(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(relief) = &self.relief {
            relief.depth(scene, &self.cache, pass);
        }
        if let Some(far) = &self.far {
            far.depth(scene, pass);
        }
        if let Some(meadow) = &self.meadow {
            meadow.depth(pass);
        }
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(shared) = &self.shared {
            slots.uniform(Uniform::Nature, &shared.numbers);
            if let Some(view) = shared.tracks.as_ref().and_then(|shelf| shelf.views.first()) {
                slots.picture(Slot::TrackMaps, view);
            }
        }
    }

    fn opaque(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        // the blades hide much of the ground under them
        if let Some(meadow) = &self.meadow {
            meadow.opaque(pass);
        }
        if let Some(relief) = &self.relief {
            relief.opaque(scene, &self.cache, pass);
        }
        if let Some(far) = &self.far {
            far.opaque(scene, pass);
        }
    }
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[
    relief::LAND,
    far::FAR,
    meadow::SOW,
    meadow::BLADES,
    press::PRESS,
    shelf::COPY,
];
