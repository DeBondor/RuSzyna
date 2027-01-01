// SPDX-License-Identifier: MPL-2.0
//! The animals beside the line: the machine which leads the scenery decides about them, the others are told.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::Couplings;
use rsz_wildlife::{
    Around, Change, Falling, Ground, Herds, Instance, Keeper, KeeperState, Land, Season, Settings,
    Sky as Heaven, Snapshot, TrackWay, is_platform_model, is_water_material, platform_is_near,
};
use serde::{Deserialize, Serialize};

use super::desks::Desks;
use super::railway::Railway;
use super::sky::Sky;
use crate::load::{Content, ModelPlace};
use crate::people::Folk;
use crate::rules::Rules;

/// Animals are looked after once in so many frames: a tenth of a second is quick enough to be frightened in.
const EVERY: u64 = 5;
/// How far from a point the triangles of the ground are looked at \[m\].
const LOOK: f64 = 0.05;
/// How far lights dazzle an animal \[m\].
const FULL_LIGHTS: f64 = 300.0;
const DIMMED_LIGHTS: f64 = 150.0;

/// The animals at the line.
pub struct Wildlife {
    /// Of the machine which decides.
    keeper: Option<Keeper>,
    /// Of the others.
    herds: Herds,
    horns: BTreeSet<VehicleId>,
    frame: u64,
    changes: Vec<Change>,
}

/// The animals as they are saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum WildlifeState {
    /// As everybody in a session knows them.
    Shown(Snapshot),
    /// As the machine which decides about them does, with the chances still to be drawn, and the horns which sounded since they listened
    /// last.
    Kept(Box<KeeperState>, BTreeSet<VehicleId>, u64),
}

struct Fields<'a> {
    content: &'a Content,
    platforms: &'a [(DVec3, f64)],
}

impl Content {
    /// Where the platforms of the scenery stand, and how far each goes from there.
    pub(crate) fn platforms(&self) -> &[(DVec3, f64)] {
        self.platforms.get_or_init(|| {
            self.with_models(|models| {
                let platforms: Vec<(&ModelPlace, &str)> = models
                    .iter()
                    .filter_map(|model| Some((model, model.path.as_deref()?)))
                    .filter(|(_, path)| is_platform_model(path))
                    .collect();
                // a platform of 400 m stands by its middle, and few models make all of them
                let mut paths: Vec<&str> = platforms.iter().map(|(_, path)| *path).collect();
                paths.sort_unstable();
                paths.dedup();
                let radii: BTreeMap<&str, f32> = paths
                    .into_par_iter()
                    .map(|path| (path, self.footing.radius_of(path).unwrap_or(0.0)))
                    .collect();
                let reach = |(model, path): (&ModelPlace, &str)| {
                    let transform = &model.transform;
                    let axes = [transform.x_axis, transform.y_axis, transform.z_axis];
                    let scale = axes
                        .map(|axis| axis.truncate().length())
                        .into_iter()
                        .fold(0.0, f64::max);
                    (model.position(), f64::from(radii[path]) * scale)
                };
                platforms.into_iter().map(reach).collect()
            })
        })
    }
}

impl Land for Fields<'_> {
    fn ground(&self, point: DVec3, ceiling: f64) -> Option<Ground> {
        let at = DVec2::new(point.x, point.z);
        let reach = DVec2::splat(LOOK);
        let mut best: Option<(f64, Option<u32>)> = None;
        let store = &self.content.ground;
        store.near(at - reach, at + reach, |surface, triangle| {
            if let Some(height) = height_in(&triangle, at)
                && height <= ceiling
                && best.is_none_or(|(known, _)| height > known)
            {
                best = Some((height, surface));
            }
        });
        let (height, surface) = best?;
        let material = surface
            .and_then(|surface| store.surfaces.get(surface as usize))
            .and_then(|surface| surface.material.as_deref());
        Some(Ground {
            height,
            water: material.is_some_and(is_water_material),
        })
    }

    fn platform(&self, point: DVec3) -> bool {
        self.platforms
            .iter()
            .any(|(platform, reach)| platform_is_near(point, *platform, *reach))
    }
}

/// The height of a triangle over a point seen from above, if the point is within it.
fn height_in(triangle: &[DVec3; 3], at: DVec2) -> Option<f64> {
    let [a, b, c] = triangle.map(|corner| DVec2::new(corner.x, corner.z));
    let area = (b - a).perp_dot(c - a);
    if area.abs() < 1e-9 {
        return None;
    }
    let second = (at - a).perp_dot(c - a) / area;
    let third = (b - a).perp_dot(at - a) / area;
    let first = 1.0 - second - third;
    let is_within = [first, second, third].iter().all(|share| *share >= -1e-9);
    is_within.then(|| first * triangle[0].y + second * triangle[1].y + third * triangle[2].y)
}

fn heaven(sky: &Sky) -> Heaven {
    let world = sky.world();
    let falling = world.falling();
    Heaven {
        season: match world.clock().season() {
            rsz_weather::Season::Winter => Season::Winter,
            rsz_weather::Season::Spring => Season::Spring,
            rsz_weather::Season::Summer => Season::Summer,
            rsz_weather::Season::Autumn => Season::Autumn,
        },
        falling: if world.falling_intensity() <= 0.0 {
            Falling::Nothing
        } else if falling.is_snow() {
            Falling::Snow
        } else {
            Falling::Rain
        },
        sun: world.view().sun.height.into(),
        light: world.light().level.into(),
        overcast: world.overcast().into(),
        temperature: world.temperature().into(),
    }
}

/// A train as the animals notice it, but for the line ahead of it.
struct Noticed {
    id: VehicleId,
    position: DVec3,
    couplers: Vec<DVec3>,
    forward: DVec3,
    speed: f64,
    horn: bool,
    lights: f64,
    leads: bool,
    ahead: bool,
}

impl Wildlife {
    pub(crate) fn new(seed: u64, rules: &Rules) -> Self {
        let settings = Settings {
            on: rules.animals,
            // nobody else has to be told in time
            lead: if rules.vehicles.networked {
                Settings::default().lead
            } else {
                0.0
            },
            ..Settings::default()
        };
        Self {
            keeper: Some(Keeper::new(seed, settings)),
            herds: Herds::new(),
            horns: BTreeSet::new(),
            frame: 0,
            changes: Vec::new(),
        }
    }

    /// Whether there are to be any from now on. Without them those which are there go at once. Only for who decides about them.
    pub(crate) fn allow(&mut self, on: bool) {
        let Some(keeper) = &mut self.keeper else { return };
        if keeper.settings().on == on {
            return;
        }
        keeper.set_settings(Settings {
            on,
            ..*keeper.settings()
        });
        if !on {
            keeper.clear();
            self.changes.extend(keeper.take_changes());
        }
    }

    /// Another machine decides from now on.
    #[cfg(feature = "net")]
    pub(crate) fn follow_another(&mut self) {
        self.keeper = None;
    }

    /// The horn of a vehicle sounds.
    pub(crate) fn hear(&mut self, vehicle: VehicleId) {
        self.horns.insert(vehicle);
    }

    #[expect(clippy::too_many_arguments, reason = "all of the world the animals notice")]
    pub(crate) fn step(
        &mut self,
        now: f64,
        dt: f64,
        rail: &Railway,
        folk: &Folk,
        desks: &Desks,
        sky: &Sky,
        content: &Content,
    ) {
        self.frame += 1;
        let Some(keeper) = self.keeper.as_mut().filter(|keeper| keeper.settings().on) else {
            return;
        };
        if !self.frame.is_multiple_of(EVERY) || keeper.herds().count() == 0 && desks.iter().next().is_none() {
            // without anybody who drives none are put on the line, and without any nobody has to flee
            return;
        }
        let noticed = notice(rail, desks, &self.horns);
        self.horns.clear();
        let ways: Vec<Option<TrackWay<'_>>> = noticed
            .iter()
            .map(|train| {
                let axles = rail.vehicles.vehicle(train.id)?.axles();
                let axle = &axles[usize::from(!train.ahead)];
                Some(TrackWay::new(&rail.network, axle, train.ahead))
            })
            .collect();
        let trains: Vec<rsz_wildlife::Train<'_>> = noticed
            .iter()
            .zip(&ways)
            .filter_map(|(train, way)| {
                Some(rsz_wildlife::Train {
                    couplers: &train.couplers,
                    horn: train.horn,
                    lights: train.lights,
                    leads: train.leads,
                    ..rsz_wildlife::Train::new(
                        train.id.0,
                        train.position,
                        train.forward,
                        train.speed,
                        way.as_ref()?,
                    )
                })
            })
            .collect();
        let walkers = folk.places();
        keeper.update(
            now,
            dt * EVERY as f64,
            &Around {
                trains: &trains,
                walkers: &walkers,
                land: &Fields {
                    content,
                    platforms: content.platforms(),
                },
                sky: &heaven(sky),
            },
        );
        self.changes.extend(keeper.take_changes());
    }

    /// What changed of the animals since this was asked last, for the other machines.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Takes a change another machine tells.
    pub fn apply(&mut self, change: &Change) -> bool {
        self.keeper.is_none() && self.herds.apply(change)
    }

    /// The animals there are.
    pub fn herds(&self) -> &Herds {
        self.keeper.as_ref().map_or(&self.herds, Keeper::herds)
    }

    /// Adds the animals as they are at a time to what is to be drawn.
    pub fn show(&self, now: f64, into: &mut Vec<Instance>) {
        self.herds().show(now, into);
    }

    /// All of them, for a saved drive, or as one who joins is told of them.
    pub(crate) fn save(&self, whole: bool) -> WildlifeState {
        match &self.keeper {
            Some(keeper) if whole => {
                WildlifeState::Kept(Box::new(keeper.save()), self.horns.clone(), self.frame)
            }
            _ => WildlifeState::Shown(self.herds().save()),
        }
    }

    pub(crate) fn restore(&mut self, seed: u64, state: &WildlifeState) {
        match (&mut self.keeper, state) {
            (Some(keeper), WildlifeState::Kept(kept, horns, frame)) => {
                *keeper = Keeper::from_state(kept);
                self.horns.clone_from(horns);
                self.frame = *frame;
            }
            (Some(keeper), WildlifeState::Shown(animals)) => {
                *keeper = Keeper::restored(seed, *keeper.settings(), animals);
            }
            (None, WildlifeState::Kept(kept, ..)) => {
                self.herds.restore(kept.animals());
            }
            (None, WildlifeState::Shown(animals)) => {
                self.herds.restore(animals);
            }
        }
    }
}

/// The trains which move or are driven, as the animals notice them.
fn notice(rail: &Railway, desks: &Desks, horns: &BTreeSet<VehicleId>) -> Vec<Noticed> {
    let mut noticed = Vec::new();
    for vehicle in rail.vehicles.vehicles() {
        let id = vehicle.id();
        let Some(body) = rail.vehicles.fleet().vehicle(id) else {
            continue;
        };
        let state = &body.state;
        let is_led = desks.get(id).is_some();
        let leads_train = is_led || vehicle.state.crew.as_ref().is_some_and(|crew| crew.primary);
        if !vehicle.is_rail() || !leads_train || vehicle.track().is_none() {
            continue;
        }
        let velocity = state.body.velocity;
        let ahead = if velocity.abs() > 0.1 {
            velocity > 0.0
        } else {
            state.cab.occupied >= 0
        };
        let sign = if ahead { 1.0 } else { -1.0 };
        let train = rail.vehicles.train(id, End::Front, Couplings::COUPLER);
        let couplers = train
            .iter()
            .filter_map(|(id, _)| rail.vehicles.vehicle(*id))
            .flat_map(|vehicle| End::BOTH.map(|end| vehicle.end(end)))
            .collect();
        let brightness = rail.vehicles.headlight_brightness(id);
        noticed.push(Noticed {
            id,
            position: vehicle.state.frame.position,
            couplers,
            forward: vehicle.state.frame.level_front() * sign,
            speed: velocity.abs(),
            horn: horns.contains(&id) || !state.cab.horns.is_none(),
            lights: if brightness <= 0.0 {
                0.0
            } else if brightness < 0.75 {
                DIMMED_LIGHTS
            } else {
                FULL_LIGHTS
            },
            leads: is_led,
            ahead,
        });
    }
    noticed
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rsz_vfs::{Layer, LayerSource, Vfs};

    use super::*;
    use crate::load::{Watch, Wish};

    #[test]
    fn a_long_platform_keeps_the_animals_off_all_of_it() {
        let folder = tempfile::tempdir().expect("a folder for a test");
        let write = |path: &str, text: &str| {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().expect("it is in a folder")).expect("a folder");
            std::fs::write(path, text).expect("a file");
        };
        // it stands by its middle; the second one is twice as large
        let platform = "parent: none type: mesh name: slab anim: false ambient: 255 255 255 diffuse: 255 255 255 \
            specular: 0 0 0 selfillum: false wire: false wiresize: 1 opacity: 100 map: none maxdistance: -1 \
            mindistance: 0 transform: 1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 numverts: 3 0 \
            0 200 1 0 0  2 200 1 0 0  0 -200 1 0 0\n";
        write("models/peronowe/peron400.t3d", platform);
        write(
            "scenery/perony.scn",
            "node -1 0 tor track normal 1000 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 0 0  0 0 0  0 0 0  0 0 1000 0  0 endtrack\n\
             node -1 0 a model 5 0 500 0 peronowe/peron400.t3d none endmodel\n\
             node -1 0 b model 5 0 5000 0 peronowe/peron400.t3d none scale 2 2 2 endmodel\n",
        );
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("it was just written");
        let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
        let wish = Wish {
            scenery: "perony.scn".into(),
            ..Wish::default()
        };
        let content = Content::load(files, &wish, &Watch::new()).expect("it can be read");
        let fields = Fields {
            content: &content,
            platforms: content.platforms(),
        };
        // 100 m from the end of the platform, which reaches 200 m from its place
        let beside = |z: f64| fields.platform(DVec3::new(5.0, 0.0, z));
        assert!(beside(790.0) && !beside(810.0), "{:?}", content.platforms());
        assert!(beside(5490.0) && !beside(5510.0), "{:?}", content.platforms());
    }

    #[test]
    fn the_height_of_a_slope() {
        let triangle = [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 5.0, 0.0),
            DVec3::new(0.0, 0.0, 10.0),
        ];
        let height = height_in(&triangle, DVec2::new(4.0, 2.0)).expect("it is within");
        assert!((height - 2.0).abs() < 1e-12);
        assert_eq!(height_in(&triangle, DVec2::new(8.0, 8.0)), None);
    }
}
