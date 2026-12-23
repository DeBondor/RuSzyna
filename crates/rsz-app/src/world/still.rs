// SPDX-License-Identifier: MPL-2.0
//! A scenery at rest: the trains stand on their tracks, only the weather, the clock and the doors go. It is what the game shows
//! while there is no simulation behind it.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_core::glam::{DVec3, Vec3};
use rsz_launcher_core::text::Message;
use rsz_model::Motion;
use rsz_scenery::TrackKind;
use rsz_track::Network;
use rsz_vehicle_def::cab::Shows;
use rsz_vehicle_def::fiz::DoorKind;
use rsz_walk::vehicle::{OpeningKind, Side};
use rsz_walk::{VehicleMotion, VehicleWalk};

use crate::content::footing::{self, Cell, Footing, ModelGrid, cell_of};
use crate::content::vehicle::VehicleKind;
use crate::content::{Content, Watch};
use crate::text::{plain, say, say_with};
use crate::world::scene::{Looked, PartState, Scene, SceneLamp, VehicleModel, VehicleScene};
use crate::world::standing::{Standing, place_all};
use crate::world::weather::{begin_weather, weather_scene};
use crate::world::{Act, Made, Me, News, Start, Thing, World, WorldMaker};

/// Seconds a door takes to open or to close.
const DOOR_TIME: f32 = 1.6;
/// Wings of doors farther along the vehicle than this from an opening belong to another one, metres.
const WING_REACH: f64 = 1.6;
/// Platforms are looked for beside trains this near to where the player begins, metres.
const PLATFORM_LOOK: f64 = 400.0;

/// A wing of a door on the model.
#[derive(Clone, Debug)]
struct Wing {
    submodel: Arc<str>,
    opening: usize,
    kind: DoorKind,
    range: f32,
    range_out: f32,
}

/// How the doors of a kind of vehicles are made.
#[derive(Clone, Debug, Default)]
struct DoorPlan {
    openings: usize,
    /// Those which can be opened: the ones for passengers and those opened by hand.
    can_open: Vec<bool>,
    wings: Vec<Wing>,
}

struct Doors {
    plan: Arc<DoorPlan>,
    open: Vec<f32>,
    wanted: Vec<bool>,
}

struct Kept {
    standing: Standing,
    platform: Option<Side>,
    doors: Option<Doors>,
    parts: Arc<[PartState]>,
    openness: Arc<[f32]>,
    lamps: Arc<[SceneLamp]>,
}

/// The scenery at rest.
pub struct StillWorld {
    content: Arc<Content>,
    network: Network,
    vehicles: Vec<Kept>,
    plans: HashMap<usize, Arc<DoorPlan>>,
    weather: rsz_weather::World,
    cuts: u32,
    looked: Option<Arc<Looked>>,
    news: Vec<News>,
    dark: Arc<[SceneLamp]>,
}

/// Makes a [`StillWorld`].
#[derive(Clone, Debug, Default)]
pub struct StillMaker {
    /// The vehicle to begin in, by its name.
    pub vehicle: Option<String>,
    /// Begin beside the track although somebody drives a train.
    pub on_foot: bool,
}

impl WorldMaker for StillMaker {
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let world = StillWorld::new(content, watch);
        let start = world.start(self.vehicle.as_deref(), self.on_foot);
        Ok(Made {
            world: Box::new(world),
            sound: None,
            start,
        })
    }
}

impl StillWorld {
    /// Puts the trains on the tracks and begins the weather.
    pub fn new(content: &Arc<Content>, watch: &Watch) -> Self {
        let mut network = content.network.clone();
        let vehicles = place_all(content, &mut network);
        watch.at(crate::content::Stage::World, 0.7);
        let weather = begin_weather(&content.weather);
        let camera = content.cameras().into_values().next();
        let first = vehicles.iter().find(|standing| standing.driver.is_some());
        let around = camera
            .map(|camera| camera.position)
            .or(first.map(|standing| standing.pose.position))
            .unwrap_or_default();
        let sides = platform_sides(content, &vehicles, around);
        Self {
            content: Arc::clone(content),
            network,
            vehicles: vehicles
                .into_iter()
                .zip(sides)
                .map(|(standing, platform)| {
                    let mut kept = Kept {
                        lamps: headlights(&standing),
                        standing,
                        platform,
                        doors: None,
                        parts: Arc::from([]),
                        openness: Arc::from([]),
                    };
                    kept.show_parts();
                    kept
                })
                .collect(),
            plans: HashMap::new(),
            weather,
            cuts: 0,
            looked: None,
            news: Vec::new(),
            dark: Arc::from([]),
        }
    }

    /// Where the player begins: in the cab they asked for, or on foot where the scenery has its first camera, or beside the first
    /// train.
    pub fn start(&self, vehicle: Option<&str>, on_foot: bool) -> Start {
        if let Some(name) = vehicle.filter(|_| !on_foot) {
            let found = self
                .vehicles
                .iter()
                .find(|kept| kept.standing.name.eq_ignore_ascii_case(name));
            if let Some(kept) = found {
                return Start::Cab(kept.standing.id, kept.standing.driver.unwrap_or(1));
            }
            tracing::warn!("there is no vehicle {name} to begin in");
        }
        if let Some(camera) = self.content.cameras().into_values().next()
            && camera.position != DVec3::ZERO
        {
            let (position, yaw, _) = crate::content::places::camera_view(&camera);
            return Start::OnFoot { position, yaw };
        }
        let driven = self.vehicles.iter().find(|kept| kept.standing.driver.is_some());
        if let Some(kept) = driven.or(self.vehicles.first()) {
            let pose = kept.standing.pose;
            // beside its head, looking along it, not at a wall
            let kind = &kept.standing.kind;
            let ahead = if kept.standing.driver == Some(2) {
                -1.0
            } else {
                1.0
            };
            let corner = DVec3::new(kind.cross().0 * 0.5, 0.0, ahead * kind.length() * 0.5);
            let position = pose.to_parent(corner + DVec3::new(2.6, 1.7, ahead * 3.0));
            let ahead = pose.position - position;
            return Start::OnFoot {
                position,
                yaw: ahead.x.atan2(ahead.z),
            };
        }
        let place = self
            .network
            .tracks()
            .first()
            .map_or(DVec3::ZERO, |track| track.middle);
        Start::OnFoot {
            position: place + DVec3::new(4.0, 1.7, 0.0),
            yaw: 0.0,
        }
    }

    fn plan(&mut self, kind: &Arc<VehicleKind>, form: &VehicleWalk) -> Arc<DoorPlan> {
        let address = Arc::as_ptr(kind) as usize;
        if let Some(known) = self.plans.get(&address) {
            return Arc::clone(known);
        }
        let plan = Arc::new(plan_doors(&self.content, kind, form));
        self.plans.insert(address, Arc::clone(&plan));
        plan
    }

    fn use_door(&mut self, id: VehicleId, opening: usize) {
        let doors = self
            .vehicles
            .get_mut(id.index())
            .and_then(|kept| kept.doors.as_mut());
        if let Some(doors) = doors
            && doors.plan.can_open.get(opening) == Some(&true)
            && let Some(wanted) = doors.wanted.get_mut(opening)
        {
            *wanted = !*wanted;
        }
    }

    fn look(&mut self, thing: Option<Thing>) {
        self.looked = thing.and_then(|thing| self.describe(thing)).map(Arc::new);
    }

    fn describe(&self, thing: Thing) -> Option<Looked> {
        let (name, facts) = match &thing {
            Thing::Vehicle(id) => {
                let kept = self.vehicles.get(id.index())?;
                (
                    plain(kept.standing.name.to_uppercase()),
                    self.about_vehicle(&kept.standing),
                )
            }
            Thing::Door(id, opening) => {
                let doors = self.vehicles.get(id.index())?.doors.as_ref()?;
                let open = *doors.wanted.get(*opening)?;
                let state = if open {
                    "look.door_open"
                } else {
                    "look.door_closed"
                };
                (say("look.door"), vec![say(state)])
            }
            Thing::Track(id) => {
                let track = self.network.track(*id)?;
                let name = match &track.name {
                    Some(name) => plain(&**name),
                    None => say("look.track"),
                };
                let mut facts = Vec::new();
                let speed = self.network.velocity(*id);
                if speed > 0.0 {
                    facts.push(say_with("look.limit", &[("speed", &format!("{speed:.0}"))]));
                }
                if track.kind == TrackKind::Switch {
                    let set = self.network.state(*id).set & 1;
                    facts.push(say(if set == 0 {
                        "look.switch_main"
                    } else {
                        "look.switch_branch"
                    }));
                }
                (name, facts)
            }
            Thing::Model(id) => {
                let place = self.content.places.models.get(id.index())?;
                let name = match &place.name {
                    Some(name) => plain(&**name),
                    None => plain(place.path.as_deref()?.rsplit('/').next().unwrap_or_default()),
                };
                let facts = if place.lights.is_empty() {
                    Vec::new()
                } else {
                    let lit = place.lights.iter().filter(|state| state.abs() >= 1.0).count();
                    let all = place.lights.len();
                    vec![say_with(
                        "look.lamps",
                        &[("lit", &lit.to_string()), ("all", &all.to_string())],
                    )]
                };
                (name, facts)
            }
            Thing::Control(id, submodel) => {
                let kind = &self.vehicles.get(id.index())?.standing.kind;
                (control_name(kind, submodel)?, Vec::new())
            }
            Thing::Person(_) => return None,
        };
        Some(Looked { thing, name, facts })
    }

    fn about_vehicle(&self, standing: &Standing) -> Vec<Message> {
        let kind = &standing.kind;
        let body = &kind.def.fiz.body;
        let mut facts = vec![say_with("look.type", &[("type", &kind.type_name.to_uppercase())])];
        let measures = [
            ("length", format!("{:.1}", kind.length())),
            ("mass", format!("{:.0}", body.empty_mass / 1000.0)),
        ];
        let measures = measures.each_ref().map(|(name, value)| (*name, value.as_str()));
        facts.push(say_with("look.measures", &measures));
        if body.max_speed > 0.0 {
            facts.push(say_with(
                "look.top_speed",
                &[("speed", &format!("{:.0}", body.max_speed))],
            ));
        }
        if let Some(load) = &kind.load {
            let count = load.count.to_string();
            facts.push(say_with("look.load", &[("load", &load.kind), ("count", &count)]));
        }
        let (place, train) = standing.train;
        let all = self
            .content
            .trains
            .get(train)
            .map_or(1, |train| train.vehicles.len());
        if all > 1 {
            facts.push(say_with(
                "look.in_train",
                &[("place", &(place + 1).to_string()), ("all", &all.to_string())],
            ));
        }
        facts
    }
}

/// Finds which wings of the model belong to which opening, by where they are.
fn plan_doors(content: &Content, kind: &VehicleKind, form: &VehicleWalk) -> DoorPlan {
    let mut plan = DoorPlan {
        openings: form.openings.len(),
        can_open: form
            .openings
            .iter()
            .map(|opening| matches!(opening.kind, OpeningKind::Side(_) | OpeningKind::Manual))
            .collect(),
        wings: Vec::new(),
    };
    let models = &kind.def.mmd.models;
    let main = kind.models.iter().find(|(which, _)| *which == VehicleModel::Main);
    let (Some(prefix), Some((_, path))) = (&models.doors, main) else {
        return plan;
    };
    let loaded = kind.load_model(
        &content.files,
        &content.materials,
        &content.shelf,
        path,
        &content.diagnostics,
    );
    let Ok(loaded) = loaded else { return plan };
    let doors = &kind.def.fiz.doors;
    for number in 1..=models.animations.doors.clamp(0, 64) {
        let name = format!("{prefix}{number}");
        let Some(bounds) = loaded
            .model
            .find(&name)
            .and_then(|submodel| loaded.model.branch_bounds(submodel))
        else {
            continue;
        };
        let middle = bounds.centre().as_dvec3();
        let nearest = form
            .openings
            .iter()
            .enumerate()
            .filter(|(index, opening)| plan.can_open[*index] && opening.center.x * middle.x > 0.0)
            .map(|(index, opening)| (index, (opening.center.z - middle.z).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((opening, _)) = nearest.filter(|(_, away)| *away < WING_REACH) else {
            continue;
        };
        let own = models.door_wings.iter().rev().find(|wing| wing.number == number);
        plan.wings.push(Wing {
            submodel: name.into(),
            opening,
            kind: own.map_or(doors.kind, |wing| wing.kind),
            range: own.map_or(doors.range, |wing| wing.range),
            range_out: own.map_or(doors.range_out, |wing| wing.range_out),
        });
    }
    plan
}

/// What a control does, by the command a click on it gives. A needle has none, and only a cab in use can tell of it.
fn control_name(kind: &VehicleKind, submodel: &str) -> Option<Message> {
    let Shows::Control(control) = kind.control_at(submodel)? else {
        return None;
    };
    let [left, right] = rsz_input::cab_control(&control.key())?;
    let command = left.or(right)?;
    // "the train brake: its place" is the train brake
    let text = |language| {
        let name = command.text(language).name;
        name.split(':').next().unwrap_or(name).to_owned()
    };
    Some(Message {
        pl: text(rsz_input::Language::Polish),
        en: text(rsz_input::Language::English),
        ..plain("")
    })
}

/// The light of the lamps at the head of a train: two low ones and one high up.
fn headlights(standing: &Standing) -> Arc<[SceneLamp]> {
    let Some(end) = standing.heads else {
        return Arc::from([]);
    };
    let sign = end.sign();
    let along = standing.kind.length() * 0.5 + 0.1;
    let places = [(0.85, 1.7), (-0.85, 1.7), (0.0, 3.6)];
    places
        .map(|(x, y)| SceneLamp {
            position: DVec3::new(x, y, along * sign),
            direction: Some(Vec3::new(0.0, -0.025, sign as f32)),
            colour: Vec3::new(1.0, 0.86, 0.62) * 0.45,
            range: 250.0,
            angle: 0.32,
            beam: true,
        })
        .into()
}

/// How a wing stands with its door open so far, 0 to 1.
fn wing_motion(wing: &Wing, open: f32) -> Motion {
    let position = wing.range * open;
    match wing.kind {
        DoorKind::Shift => Motion::Translate(Vec3::new(0.0, 0.0, position)),
        DoorKind::Rotate | DoorKind::Fold => Motion::Rotate {
            axis: Vec3::X,
            degrees: position,
        },
        DoorKind::Plug => Motion::Translate(Vec3::new(
            (position * 2.0).min(wing.range_out),
            0.0,
            (position - wing.range_out * 0.5).max(0.0),
        )),
    }
}

impl Kept {
    /// Moves the doors on by some seconds.
    fn step(&mut self, dt: f32) {
        let Some(doors) = &mut self.doors else { return };
        let mut moved = false;
        for (open, wanted) in doors.open.iter_mut().zip(&doors.wanted) {
            let goal = if *wanted { 1.0 } else { 0.0 };
            if *open != goal {
                let step = dt / DOOR_TIME;
                *open += (goal - *open).clamp(-step, step);
                if (*open - goal).abs() < 1e-4 {
                    *open = goal;
                }
                moved = true;
            }
        }
        if moved {
            self.show_parts();
        }
    }

    /// The figures of the drivers, what the vehicles are coupled with, the marks of the ends of trains, and the doors.
    fn show_parts(&mut self) {
        let standing = &self.standing;
        let mut shown: Vec<(VehicleModel, String, bool)> = vec![
            (
                VehicleModel::Interior,
                "mechanik1".into(),
                standing.driver == Some(1),
            ),
            (
                VehicleModel::Interior,
                "mechanik2".into(),
                standing.driver == Some(2),
            ),
            (VehicleModel::Main, "external_only".into(), true),
            (VehicleModel::Main, "shutters1".into(), false),
            (VehicleModel::Main, "shutters2".into(), false),
        ];
        for end in rsz_core::End::BOTH {
            let (number, joined) = (end.index() + 1, standing.coupled[end.index()]);
            // of two joined vehicles the first one shows what they share
            let shows = joined.is_some_and(|(other, _)| standing.id < other);
            let head = standing.heads == Some(end);
            for name in ["coupler", "cpneumatic", "cpass"] {
                shown.push((VehicleModel::Main, format!("{name}{number}"), shows));
            }
            for lamp in 1..=3 {
                shown.push((VehicleModel::Main, format!("headlamp{number}{lamp}"), head));
            }
            // files show what isn't mentioned, and with red lamps lit in the middle of a train
            for name in [
                "cpneumatic#r",
                "pneumatic#",
                "pneumatic#r",
                "cctrl#",
                "endsignal#2",
                "endsignal#3",
                "endsignals#",
                "headsignal#2",
                "headsignal#3",
                "highbeam#2",
                "highbeam#3",
            ] {
                let name = name.replace('#', &number.to_string());
                shown.push((VehicleModel::Main, name, false));
            }
            let tail = standing.tail == Some(end);
            shown.push((VehicleModel::Main, format!("endtab{number}"), tail));
        }
        let figures = shown.into_iter().flat_map(|(model, name, on)| {
            [("on", on), ("off", !on)].map(|(ending, visible)| PartState {
                model,
                submodel: format!("{name}_{ending}").into(),
                motion: Motion::None,
                visible: Some(visible),
                emission: None,
            })
        });
        let Some(doors) = &self.doors else {
            self.parts = figures.collect();
            return;
        };
        self.openness = doors.open.iter().copied().collect();
        let wings = doors.plan.wings.iter().flat_map(|wing| {
            let motion = wing_motion(wing, doors.open.get(wing.opening).copied().unwrap_or(0.0));
            [VehicleModel::Main, VehicleModel::Interior].map(|model| PartState {
                model,
                submodel: Arc::clone(&wing.submodel),
                motion,
                visible: None,
                emission: None,
            })
        });
        let parts = figures.chain(wings).collect();
        self.parts = parts;
    }
}

/// Looks for platforms beside the doors of the trains around a place: for each vehicle the side which has one.
fn platform_sides(content: &Content, vehicles: &[Standing], around: DVec3) -> Vec<Option<Side>> {
    let grid = ModelGrid::new(&content.places.models);
    let mut squares: HashMap<Cell, Arc<Footing>> = HashMap::new();
    let mut height = |place: DVec3| {
        let cell = cell_of(place);
        let footing = squares
            .entry(cell)
            .or_insert_with(|| footing::build(content, &grid, cell).footing);
        footing.height(place)
    };
    let mut side_of = |standing: &Standing| {
        if standing.pose.position.distance(around) > PLATFORM_LOOK {
            return None;
        }
        let door = standing.kind.def.mmd.locations.doors.first()?;
        let along = f64::from(door.place[2]);
        let away = standing.kind.cross().0 * 0.5 + 0.9;
        let mut is_high = |x: f64| {
            // a platform is at least 0.3 m over the rails and lower than the floor of a coach
            let feet = standing.pose.to_parent(DVec3::new(x, 1.3, along));
            height(feet).is_some_and(|height| height > feet.y - 1.0)
        };
        match (is_high(away), is_high(-away)) {
            (true, false) => Some(Side::Left),
            (false, true) => Some(Side::Right),
            _ => None,
        }
    };
    vehicles.iter().map(&mut side_of).collect()
}

impl World for StillWorld {
    fn step(&mut self, dt: f64, _me: &Me) {
        self.weather.advance(dt);
        for kept in &mut self.vehicles {
            kept.step(dt as f32);
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Use(Thing::Door(vehicle, opening)) => self.use_door(vehicle, opening),
            Act::Weather(command) => {
                let jumps = matches!(command, rsz_weather::Command::Clock { .. });
                match self.weather.apply(&command) {
                    Ok(faults) => {
                        self.cuts += u32::from(jumps);
                        if !faults.is_empty() {
                            self.news.push(News::Say(say("weather.half_understood")));
                        }
                    }
                    Err(error) => {
                        tracing::warn!("the weather: {error}");
                        self.news.push(News::Say(say("weather.not_understood")));
                    }
                }
            }
            Act::Look(thing) => self.look(thing),
            // there is nobody here to answer the rest
            Act::Use(_) | Act::Input(_) | Act::SceneryEvent(_) => {}
        }
    }

    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<VehicleWalk>) {
        let plan = self.plan(kind, form);
        for kept in &mut self.vehicles {
            if !Arc::ptr_eq(&kept.standing.kind, kind) || kept.doors.is_some() {
                continue;
            }
            // a train at a platform waits with its doors open
            let side = kept.platform;
            let wanted: Vec<bool> = form
                .openings
                .iter()
                .map(|opening| side.is_some_and(|side| opening.kind == OpeningKind::Side(side)))
                .collect();
            kept.doors = Some(Doors {
                open: wanted.iter().map(|open| if *open { 1.0 } else { 0.0 }).collect(),
                wanted,
                plan: Arc::clone(&plan),
            });
            debug_assert_eq!(plan.openings, form.openings.len());
            kept.show_parts();
        }
    }

    fn show(&mut self, scene: &mut Scene) {
        scene.vehicles = self
            .vehicles
            .iter()
            .map(|kept| VehicleScene {
                id: kept.standing.id,
                name: kept.standing.name.clone(),
                kind: Arc::clone(&kept.standing.kind),
                motion: VehicleMotion::at(kept.standing.pose),
                parts: Arc::clone(&kept.parts),
                doors: Arc::clone(&kept.openness),
                coupled: kept.standing.coupled,
                lamps: if kept.standing.heads.is_some() {
                    Arc::clone(&kept.lamps)
                } else {
                    Arc::clone(&self.dark)
                },
            })
            .collect();
        scene.weather = weather_scene(&self.weather, self.cuts);
        scene.looked = self.looked.clone();
    }

    fn take_news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }
}
