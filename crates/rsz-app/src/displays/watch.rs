// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/train.cpp (GetTrainState) in what the scripts are told of the driver and the world, vehicle/dynamic/destinations.cpp (DestinationSet) in which sign a vehicle has
//! The side of the simulation: what the scripts of the screens and signs are told, gathered beside the simulation, which isn't changed.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_cab::{Cab, CabKit, CabParts, CabSettings, Crew, ScreenFacts};
use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{InstanceId, PlayerId, VehicleId};
use rsz_model::{TEXTURE_EXTENSIONS, search_paths};
use rsz_physics::VehicleCommand;
use rsz_pyhost::Values;
use rsz_pyhost::signs::SignOwner;
use rsz_pyhost::state::{Driver, Journey, World as Outside};
use rsz_scenery::Name;
use rsz_script::screen::signs::destination_texture;
use rsz_sim::Simulation;
use rsz_sim::objects::States;
use rsz_vehicle::world::WorldVehicle;
use rsz_vehicle_def::cab::CabPlace;
use rsz_vehicle_def::fiz::EngineKind;
use rsz_vfs::Vfs;

use crate::world::scene::Scene;

/// The state of a cab is told anew after so many frames of the simulation.
const TOLD_EVERY: u64 = 5;
/// The signs are looked at, and the cab the player stands near is looked for, after so many.
const LOOKED_EVERY: u64 = 25;
/// How high the eyes of the player are, metres.
const EYES: f64 = 1.6;
/// The screens of a cab nobody sits in are lit for a player this near to it, metres.
const NEAR: f64 = 9.0;
/// A cab which is looked into is set up anew after so many looks: its train may have changed.
const RENEWED_EVERY: u64 = 50;

/// What the screens and signs are told: plain data, a part of the [`Scene`].
#[derive(Clone, Debug, Default)]
pub struct DisplayScene {
    /// The cab whose screens are drawn: that of the player, or the one they stand near.
    pub cab: Option<CabDisplay>,
    /// The signs with the destination of all vehicles which have one.
    pub signs: Arc<BTreeMap<VehicleId, SignScene>>,
    /// The timetables, by the names of the vehicles their drivers are in, in lower case.
    pub journeys: Arc<BTreeMap<String, Arc<Journey>>>,
    /// The textures events gave to models of the scenery, by the places of the skins: mostly the boards of stations.
    pub skins: Arc<BTreeMap<InstanceId, GivenSkins>>,
}

/// The skins an event gave a model; nothing for those which are as before.
pub type GivenSkins = [Option<Arc<str>>; 4];

/// A cab with its screens.
#[derive(Clone, Debug)]
pub struct CabDisplay {
    /// Its vehicle.
    pub vehicle: VehicleId,
    /// Which of its cabs.
    pub place: CabPlace,
    /// The player sits at its desk, so its screens may give commands.
    pub is_own: bool,
    /// There is voltage for the screens.
    pub has_power: bool,
    /// What the scripts are told. Another `Arc` once it is told anew.
    pub values: Arc<Values>,
}

/// The sign with the destination of a vehicle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignScene {
    /// The texture of the destination: a file from the folder of the game without its ending, or `make:` for one drawn by a script.
    pub texture: Option<Arc<str>>,
    /// The texture while it is off.
    pub blank: Option<Arc<str>>,
    /// The frames between two pictures its script asks for.
    pub frames: i32,
    /// Its submodel in the model of the vehicle.
    pub submodel: u32,
    /// It shows the destination now.
    pub shows: bool,
    /// It shines. Nothing for a board without a light.
    pub lit: Option<bool>,
}

/// What the texture of a sign was found for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SignKey {
    station: String,
    train: String,
    driven_from: String,
    driver_train: Option<String>,
}

/// A cab looked into, with nobody at its desk.
struct Glance {
    vehicle: VehicleId,
    place: CabPlace,
    cab: Cab,
    looks: u64,
}

/// The nearest cab with screens and voltage.
fn cab_near(simulation: &Simulation, scene: &Scene, eyes: DVec3) -> Option<(VehicleId, CabPlace)> {
    let mut best: Option<(f64, (VehicleId, CabPlace))> = None;
    for vehicle in &scene.vehicles {
        let pose = vehicle.motion.pose;
        if pose.position.distance(eyes) > vehicle.kind.length() * 0.5 + NEAR {
            continue;
        }
        let own = pose.to_local(eyes);
        for place in CabPlace::ALL {
            let cab = vehicle.kind.def.mmd.cabs.get(place);
            let Some(cab) = cab.filter(|cab| !cab.screens.is_empty()) else {
                continue;
            };
            let middle = (Vec3::from(cab.room[0]) + Vec3::from(cab.room[1])) * 0.5;
            let away = own.distance(middle.as_dvec3());
            let is_nearer = best.is_none_or(|(nearest, _)| away < nearest);
            if away < NEAR && is_nearer && has_power(simulation, vehicle.id) {
                best = Some((away, (vehicle.id, place)));
            }
        }
    }
    best.map(|(_, cab)| cab)
}

/// Gathers what the displays are told.
#[derive(Default)]
pub struct Watcher {
    looked: Option<u64>,
    told_at: Option<u64>,
    told: DisplayScene,
    signs: BTreeMap<VehicleId, (SignKey, SignScene)>,
    glance: Option<Glance>,
    near: Option<(VehicleId, CabPlace)>,
    objects: Option<Arc<States>>,
}

impl Watcher {
    /// Fills in the part of the displays in a scene which has its vehicles already. `me` is the player here, `feet` where they are.
    pub fn follow(&mut self, simulation: &Simulation, me: PlayerId, feet: DVec3, scene: &mut Scene) {
        let frame = simulation.frames();
        // faster time isn't told more often on the clock on the wall
        let speed = scene.pace.speed.max(1.0) as u64;
        let is_due = |last: Option<u64>, every: u64| last.is_none_or(|last| frame >= last + every * speed);
        if is_due(self.looked, LOOKED_EVERY) {
            self.looked = Some(frame);
            self.near = cab_near(simulation, scene, feet + DVec3::Y * EYES);
            self.look_at_signs(simulation);
            self.look_at_models(simulation);
        }
        if is_due(self.told_at, TOLD_EVERY) {
            self.told_at = Some(frame);
            self.told.cab = self.cab(simulation, me);
        }
        scene.displays = self.told.clone();
    }

    fn cab(&mut self, simulation: &Simulation, me: PlayerId) -> Option<CabDisplay> {
        let fleet = simulation.vehicles().fleet();
        let desks = simulation.desks();
        let own = desks.of_player(me);
        if let Some(vehicle) = own {
            let cab = &desks.get(vehicle)?.cab;
            self.glance = None;
            if cab.definition().is_none_or(|cab| cab.screens.is_empty()) {
                return None;
            }
            let state = cab.screen_state(fleet, &facts(simulation, vehicle));
            return Some(CabDisplay {
                vehicle,
                place: cab.place(),
                is_own: true,
                has_power: has_power(simulation, vehicle),
                values: Arc::new(state.values()),
            });
        }
        let (vehicle, place) = self.near?;
        let facts = facts(simulation, vehicle);
        // somebody else drives from it
        if let Some(desk) = desks.get(vehicle).filter(|desk| desk.cab.place() == place) {
            self.glance = None;
            return Some(CabDisplay {
                vehicle,
                place,
                is_own: false,
                has_power: has_power(simulation, vehicle),
                values: Arc::new(desk.cab.screen_state(fleet, &facts).values()),
            });
        }
        let is_same = |glance: &Glance| {
            (glance.vehicle, glance.place) == (vehicle, place) && glance.looks < RENEWED_EVERY
        };
        if !self.glance.as_ref().is_some_and(is_same) {
            self.glance = glance(simulation, vehicle, place);
        }
        let glance = self.glance.as_mut()?;
        glance.looks += 1;
        let mut state = glance.cab.screen_state(fleet, &facts);
        // the meters of a cab go on only where somebody sits: the voltage is that of the vehicle itself
        let controlled = fleet.vehicle(glance.cab.units().controlled)?;
        state.power.high_voltage = match controlled.definition().engine() {
            EngineKind::DieselElectric | EngineKind::ElectricInductionMotor => state.power.motor_voltage,
            _ => state.power.traction_voltage,
        };
        state.cab = place.number();
        Some(CabDisplay {
            vehicle,
            place,
            is_own: false,
            has_power: has_power(simulation, vehicle),
            values: Arc::new(state.values()),
        })
    }

    fn look_at_models(&mut self, simulation: &Simulation) {
        let view = simulation.view();
        let objects = view.objects();
        if self
            .objects
            .as_ref()
            .is_some_and(|known| Arc::ptr_eq(known, objects))
        {
            return;
        }
        self.objects = Some(Arc::clone(objects));
        // a name with a star is a text on a display and no texture
        let skin = |skin: &Option<Name>| skin.clone().filter(|name| !name.starts_with('*'));
        let given = objects.iter().filter_map(|(id, state)| {
            let skins: GivenSkins = state.skins.each_ref().map(skin);
            // the numbers of the poles are those of models of our own here
            let is_model = simulation.events().program().pole(*id).is_none();
            (is_model && skins.iter().any(Option::is_some)).then_some((*id, skins))
        });
        let given: BTreeMap<_, _> = given.collect();
        if *self.told.skins != given {
            self.told.skins = Arc::new(given);
        }
    }

    fn look_at_signs(&mut self, simulation: &Simulation) {
        let vehicles = simulation.vehicles();
        self.signs.retain(|id, _| vehicles.vehicle(*id).is_some());
        let mut journeys: BTreeMap<String, Arc<Journey>> = BTreeMap::new();
        for vehicle in vehicles.vehicles() {
            let Some(showing) = vehicles.sign(vehicle.id()) else {
                continue;
            };
            let from = vehicles.driver_in_charge(vehicle.id());
            let driver = from.and_then(|from| simulation.driver(from));
            let from = from.and_then(|from| vehicles.vehicle(from)).unwrap_or(vehicle);
            let destination = &vehicle.state.destination;
            let key = SignKey {
                station: destination.station.clone(),
                train: destination.train.clone(),
                driven_from: from.name().to_owned(),
                driver_train: driver.map(|driver| driver.service.run.name().to_owned()),
            };
            let is_known = self
                .signs
                .get(&vehicle.id())
                .is_some_and(|(known, _)| *known == key);
            if !is_known {
                let sign = sign_of(&simulation.content().files, vehicle, &key);
                self.signs.insert(vehicle.id(), (key, sign));
            }
            let Some((_, sign)) = self.signs.get_mut(&vehicle.id()) else {
                continue;
            };
            sign.shows = showing.destination && sign.texture.is_some();
            sign.lit = vehicle
                .stock
                .sign
                .filter(|sign| sign.has_light)
                .map(|_| showing.lit);
            // only scripts read timetables
            let is_made = sign
                .texture
                .as_ref()
                .is_some_and(|name| name.starts_with("make:"));
            if let Some(driver) = driver.filter(|_| is_made) {
                let run = &driver.service.run;
                let name = from.name().to_lowercase();
                journeys.entry(name).or_insert_with_key(|name| {
                    let known = self.told.journeys.get(name).filter(|known| {
                        (known.stop, known.first_shown, known.timetable.train.as_str())
                            == (run.index, run.shown_from, run.name())
                    });
                    known
                        .cloned()
                        .unwrap_or_else(|| Arc::new(journey_of(driver_run(driver))))
                });
            }
        }
        let is_same = self.told.signs.len() == self.signs.len()
            && self
                .told
                .signs
                .values()
                .zip(self.signs.values())
                .all(|(told, (_, sign))| told == sign)
            && self.told.signs.keys().eq(self.signs.keys());
        if !is_same {
            let signs = self.signs.iter().map(|(id, (_, sign))| (*id, sign.clone()));
            self.told.signs = Arc::new(signs.collect());
        }
        let is_same = self.told.journeys.len() == journeys.len()
            && self
                .told
                .journeys
                .iter()
                .zip(&journeys)
                .all(|(one, other)| one.0 == other.0 && Arc::ptr_eq(one.1, other.1));
        if !is_same {
            self.told.journeys = Arc::new(journeys);
        }
    }
}

fn has_power(simulation: &Simulation, vehicle: VehicleId) -> bool {
    let vehicle = simulation.vehicles().fleet().vehicle(vehicle);
    vehicle.is_some_and(|vehicle| {
        let voltage = &vehicle.state.electrics.low_voltage;
        voltage.power_24v || voltage.power_110v
    })
}

/// Sets a cab up as somebody finds it who looks into it. That works switches, so it is done with a copy of the vehicles.
fn glance(simulation: &Simulation, vehicle: VehicleId, place: CabPlace) -> Option<Glance> {
    let mut fleet = simulation.vehicles().fleet().clone();
    let mmd = &simulation.vehicles().vehicle(vehicle)?.stock.mmd;
    let kit = CabKit::new(mmd, |_, _| CabParts::everything());
    let order = VehicleCommand::SetCabOccupied { cab: place.number() };
    // a cab it hasn't got leaves it where it was, which only the script is told
    let _ = fleet.command(vehicle, order);
    let cab = Cab::enter(&mut fleet, vehicle, kit, Crew::Computer, CabSettings::default())?;
    Some(Glance {
        vehicle,
        place,
        cab,
        looks: 0,
    })
}

fn driver_run(driver: &rsz_ai::Driver) -> &rsz_ai::service::Run {
    &driver.service.run
}

fn journey_of(run: &rsz_ai::service::Run) -> Journey {
    Journey {
        timetable: run.timetable.clone(),
        stop: run.index,
        first_shown: run.shown_from,
    }
}

/// What the scripts of a cab are told besides the state of its train.
fn facts(simulation: &Simulation, vehicle: VehicleId) -> ScreenFacts {
    let vehicles = simulation.vehicles();
    let from = vehicles.driver_in_charge(vehicle).unwrap_or(vehicle);
    let driver = simulation.driver(from).or_else(|| simulation.driver(vehicle));
    let sky = simulation.sky();
    let (time, world) = (sky.time(), sky.world());
    let speeds = driver.map(|driver| &driver.speeds);
    let train = vehicles.train(
        vehicle,
        rsz_core::End::Front,
        rsz_vehicle_def::fiz::Couplings::COUPLER,
    );
    let door_count = |id: VehicleId| Some((id, vehicles.vehicle(id)?.stock.mmd.models.animations.doors));
    ScreenFacts {
        driver: speeds.map_or_else(Driver::default, |speeds| Driver {
            wanted_speed: speeds.desired,
            road_speed: speeds.road,
            last_limit: speeds.limit_last,
            last_signal: speeds.signal_last,
            next_signal: speeds.signal_next,
            next_speed: speeds.next,
            distance: speeds.distance,
            is_at_stop: driver.is_some_and(|driver| driver.service.at_stop),
            // filled in by the cab
            train_length: 0.0,
        }),
        journey: driver
            .map(|driver| journey_of(driver_run(driver)))
            .unwrap_or_default(),
        world: Outside {
            scenery: simulation.content().scenery.clone(),
            hour: time.hour,
            minute: time.minute,
            second: time.second as u8,
            air_temperature: world.temperature().into(),
            luminance: world.light().level.into(),
            overcast: world.overcast().into(),
        },
        door_counts: train.into_iter().filter_map(|(id, _)| door_count(id)).collect(),
    }
}

/// The material or the texture of a name in the folder of a vehicle.
fn find(files: &Vfs, folder: &str, name: &str) -> Option<String> {
    let endings = || TEXTURE_EXTENSIONS.iter().copied().chain(["mat"]);
    search_paths(folder, name)
        .into_iter()
        .find(|path| endings().any(|ending| files.find(&format!("{path}.{ending}")).is_some()))
}

fn sign_of(files: &Vfs, vehicle: &WorldVehicle, key: &SignKey) -> SignScene {
    let stock = &vehicle.stock;
    let sign = &stock.mmd.internal.destination_sign;
    let owner = SignOwner {
        name: vehicle.name(),
        type_name: &stock.type_name,
        driven_from: &key.driven_from,
        train: key.driver_train.as_deref(),
    };
    let find = |name: &str| find(files, &stock.folder, name);
    let found = destination_texture(&owner, Some(sign), &key.train, &key.station, |_| true, find);
    let (texture, frames) = found.map_or((None, 0), |(name, frames)| (Some(name), frames));
    let own =
        rsz_script::screen::signs::chosen(sign, |_| true).and_then(|script| script.background.as_deref());
    // looked for as a destination of that name is
    let blank = own.or(sign.background.as_deref()).unwrap_or("nowhere");
    let blank = destination_texture(&owner, None, blank, "", |_| true, find).map(|(name, _)| name);
    SignScene {
        texture: texture.map(Arc::from),
        blank: blank.map(Arc::from),
        frames,
        submodel: stock.sign.map_or(0, |sign| sign.submodel.index() as u32),
        shows: false,
        lit: None,
    }
}
