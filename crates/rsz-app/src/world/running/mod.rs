// SPDX-License-Identifier: MPL-2.0
//! A scenery which lives: the simulation of `rsz-sim` behind the line. The trains drive by their timetables, signals and events work,
//! and who sits down in a cab drives.
//!
//! The simulation goes in frames of two steps, so every second step of the runner is one of its frames and the one between shows the
//! trains half way. The player's person is walked by the runner, as anywhere in the game, and only shown to the simulation.

pub mod facts;
mod kinds;
mod panel;
mod shape;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rsz_core::glam::DVec3;
use rsz_core::{InstanceId, PlayerId, Pose, VehicleId};
use rsz_input::{Command, Phase};
use rsz_launcher_core::profile::{ReportForm, drive_report};
use rsz_launcher_core::text::{Language, Message};
use rsz_model::Motion;
use rsz_scenery::Name;
use rsz_sim::load::kind::{Kind, KindKey};
use rsz_sim::objects::ObjectState;
use rsz_sim::pace::blend;
use rsz_sim::record::Begin;
use rsz_sim::{Action, FRAME, Happening, Leaving, Refusal, Rules, Simulation};
use rsz_vfs::UserDir;
use rsz_walk::vehicle::OpeningKind;
use rsz_walk::{VehicleMotion, VehicleWalk};

use crate::content::vehicle::VehicleKind;
use crate::content::{Content, Stage, Watch};
use crate::text::{plain, say, say_with};
use crate::world::looks::{self, Stand};
use crate::world::scene::{CabScene, DrivingScene, Looked, ModelChange, Scene, VehicleScene};
use crate::world::weather::weather_scene;
use crate::world::{Act, Made, Me, News, Start, Thing, World, WorldMaker};
use facts::Reporter;
use facts::rules::RulesFacts;
use kinds::Kinds;
use shape::Shape;

/// The forms of the vehicles this near to the start are worked out while the game loads, metres.
const FORMS_FIRST: f64 = 150.0;
/// The parts of vehicles this near to the player are looked at in every frame, metres.
const CLOSE: f64 = 120.0;
/// Those of vehicles which move are this far, metres.
const LIVELY: f64 = 700.0;
/// So many frames go by between two looks at a vehicle which stands farther away than [`CLOSE`], and at one beyond [`LIVELY`].
const SELDOM: [u64; 2] = [5, 25];
/// Frames a cab is asked for again when the player was just put into it.
const LONGEST_WAY: u32 = 50;
/// The assistant is asked this many frames apart.
const ADVISED: u64 = 10;

/// Makes a [`RunningWorld`].
#[derive(Clone, Debug, Default)]
pub struct RunningMaker {
    /// The vehicle to begin in, by its name.
    pub vehicle: Option<String>,
    /// Begin beside the track although somebody drives a train.
    pub on_foot: bool,
    /// The name others see.
    pub player: Option<String>,
    /// Where the forms people walk in are kept.
    pub cache: Option<UserDir>,
    /// The difficulty the player chose.
    pub rules: rsz_launcher_core::settings::Rules,
    /// Where the recording of the black box goes. Without one there is a driving log all the same.
    pub recordings: Option<PathBuf>,
    /// Where the reports of drives go.
    pub reports: Option<UserDir>,
}

impl WorldMaker for RunningMaker {
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let simulated = read(content, watch)?;
        // nobody draws animals yet, and one can't be struck by what isn't seen
        let rules = Rules {
            animals: false,
            ..facts::rules::rules(&self.rules)
        };
        let simulation = Simulation::new(&simulated, rules);
        let kinds = Kinds::new(content);
        let start = {
            let view = simulation.view();
            let stands: Vec<_> = view
                .vehicles()
                .filter_map(|seen| {
                    let kind = kinds.known(seen.vehicle())?;
                    let driven = simulation.driver(seen.id()).is_some();
                    let cab = simulation.vehicles().fleet().vehicle(seen.id());
                    let cab = cab.map_or(1, |body| body.state.cab.occupied);
                    Some((seen.id(), seen.name(), kind, seen.pose, driven, cab))
                })
                .collect();
            let stands: Vec<_> = stands
                .iter()
                .map(|(id, name, kind, pose, driven, cab)| Stand {
                    id: *id,
                    name,
                    kind,
                    pose: *pose,
                    driver: driven.then_some(if *cab < 0 { 2 } else { 1 }),
                })
                .collect();
            looks::start(content, &stands, self.vehicle.as_deref(), self.on_foot)
        };
        let in_force = RulesFacts {
            chosen: self.rules.clone(),
            locked: false,
        };
        let mut world = RunningWorld::new(content, simulation, kinds, in_force);
        world.enter(self.player.as_deref().unwrap_or("Player"), &start);
        world.prepare_forms(self.cache.as_ref());
        world.record(self.recordings.clone());
        world.reports = self.reports;
        watch.at(Stage::World, 1.0);
        Ok(Made {
            world: Box::new(world),
            sound: None,
            start,
        })
    }
}

/// Reads the scenery for the simulation, which keeps other things of it than the picture does.
fn read(content: &Arc<Content>, watch: &Watch) -> Result<Arc<rsz_sim::load::Content>, Message> {
    let wish = rsz_sim::load::Wish {
        scenery: content.scenery.clone(),
        seed: content.seed,
        ..Default::default()
    };
    let inner = rsz_sim::load::Watch::new();
    let read = std::thread::scope(|scope| {
        let loading = scope.spawn(|| rsz_sim::load::Content::load(content.files.clone(), &wish, &inner));
        while !loading.is_finished() {
            if watch.is_stopped() {
                inner.stop();
            }
            watch.at(Stage::World, inner.progress() * 0.8);
            std::thread::sleep(Duration::from_millis(10));
        }
        loading.join()
    });
    let Ok(read) = read else {
        return Err(say("fault.world_stopped"));
    };
    let mut read = read.map_err(|error| say_with("fault.scenery", &[("reason", &error.to_string())]))?;
    if let Some(read) = Arc::get_mut(&mut read) {
        // what the player asked of the day and the weather is worked out once, for the picture
        read.weather = content.weather.clone();
    }
    Ok(read)
}

/// What is kept of a vehicle.
struct Kept {
    name: Name,
    kind: Arc<VehicleKind>,
    /// The same for the simulation.
    own: Option<Arc<Kind>>,
    shape: Shape,
}

/// The running scenery.
pub struct RunningWorld {
    content: Arc<Content>,
    simulation: Simulation,
    kinds: Kinds,
    me: PlayerId,
    place: DVec3,
    /// The cab the player sat down in last, asked for once.
    seat: Option<(VehicleId, u8)>,
    /// Frames that cab was waited for.
    waited: u32,
    /// The next step is the second one of a frame.
    halfway: bool,
    kept: BTreeMap<VehicleId, Kept>,
    names: shape::Names,
    /// The forms the player walks in, by the addresses of the kinds.
    forms: HashMap<usize, Arc<VehicleWalk>>,
    objects: Arc<BTreeMap<InstanceId, ObjectState>>,
    models: Arc<BTreeMap<InstanceId, ModelChange>>,
    /// Buttons pressed by hand, to be let go after the next frame.
    pressed: Vec<Command>,
    cab: Option<Arc<CabScene>>,
    driving: Option<Arc<DrivingScene>>,
    asked: Option<Thing>,
    looked: Option<Arc<Looked>>,
    cuts: u32,
    news: Vec<News>,
    reporter: Reporter,
    reports: Option<UserDir>,
}

/// The clock of the computer, in the time of the player.
pub fn local_time() -> rsz_record::blackbox::LocalTime {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now();
    let part = |value: u32| u8::try_from(value).unwrap_or_default();
    rsz_record::blackbox::LocalTime {
        year: u16::try_from(now.year()).unwrap_or_default(),
        month: part(now.month()),
        day: part(now.day()),
        hour: part(now.hour()),
        minute: part(now.minute()),
        second: part(now.second()),
    }
}

fn address(kind: &Arc<VehicleKind>) -> usize {
    Arc::as_ptr(kind) as usize
}

impl RunningWorld {
    fn new(content: &Arc<Content>, simulation: Simulation, kinds: Kinds, rules: RulesFacts) -> Self {
        Self {
            content: Arc::clone(content),
            simulation,
            kinds,
            me: PlayerId(0),
            place: DVec3::ZERO,
            seat: None,
            waited: 0,
            halfway: false,
            kept: BTreeMap::new(),
            names: shape::Names::default(),
            forms: HashMap::new(),
            objects: Arc::default(),
            models: Arc::default(),
            pressed: Vec::new(),
            cab: None,
            driving: None,
            asked: None,
            looked: None,
            cuts: 0,
            news: Vec::new(),
            reporter: Reporter::new(content, rules),
            reports: None,
        }
    }

    /// The simulation, for whoever wants to know more than is drawn.
    pub fn simulation(&self) -> &Simulation {
        &self.simulation
    }

    fn enter(&mut self, name: &str, start: &Start) {
        let (position, yaw) = match start {
            Start::OnFoot { position, yaw } => (*position, *yaw),
            Start::Cab(vehicle, _) => {
                let view = self.simulation.view();
                let pose = view.vehicle(*vehicle).map(|seen| seen.pose);
                (
                    pose.map_or(DVec3::ZERO, |pose| pose.to_parent(DVec3::new(4.0, 1.0, 0.0))),
                    0.0,
                )
            }
        };
        self.place = position;
        self.me = self.simulation.enter_alone(name, position, yaw);
        self.look_over(true);
    }

    /// Begins the driving log of the player, and the recording of the black box if there is a folder for it.
    fn record(&mut self, folder: Option<PathBuf>) {
        let begin = Begin {
            player: self.me,
            folder,
            local: local_time(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        };
        if let Err(error) = self.simulation.begin_recording(&begin) {
            tracing::warn!("nothing is recorded: {error}");
            let begin = Begin {
                folder: None,
                ..begin
            };
            // without a file nothing can go wrong
            let _ = self.simulation.begin_recording(&begin);
        }
    }

    /// Writes the report of the drive up to now as a page. Gives the name of its file.
    fn write_report(&mut self, language: Language) -> Result<String, String> {
        let log = (self.simulation.records_mut().log()).ok_or("nothing of this drive is kept")?;
        let folder = self.reports.as_ref().ok_or("there is no folder for it")?;
        let day = local_time();
        let page = drive_report(&log, ReportForm::Page, language, Some(day), true);
        let name = format!(
            "RuSzyna {:04}-{:02}-{:02} {:02}-{:02}-{:02}.html",
            day.year, day.month, day.day, day.hour, day.minute, day.second
        );
        let written = folder.write(&name, page.as_bytes());
        written.map_err(|error| error.to_string())?;
        Ok(name)
    }

    /// Works out how one walks in the vehicles around, or reads it where it was kept. The simulation needs it as well, and would do it anew.
    fn prepare_forms(&mut self, cache: Option<&UserDir>) {
        use rayon::prelude::*;

        let near = self.simulation.view();
        let near = near
            .vehicles()
            .filter(|seen| seen.pose.position.distance(self.place) < FORMS_FIRST);
        let mut wanted: HashMap<usize, (Arc<VehicleKind>, VehicleId)> = HashMap::new();
        for seen in near {
            if let Some(kept) = self.kept.get(&seen.id()) {
                let first = || (Arc::clone(&kept.kind), seen.id());
                wanted.entry(address(&kept.kind)).or_insert_with(first);
            }
        }
        let content = &self.content;
        let made: Vec<_> = wanted
            .into_par_iter()
            .map(|(_, (kind, id))| {
                let form = crate::stage::trains::form(content, &kind, cache);
                (id, Arc::new(form))
            })
            .collect();
        for (id, form) in made {
            if let Some(kind) = self.simulation.view().kind(id) {
                kind.set_walk(form);
            }
        }
    }

    /// Looks at the vehicles after a frame. `all`: also at those far away.
    fn look_over(&mut self, all: bool) {
        self.kinds.receive();
        let frame = self.simulation.frames();
        let view = self.simulation.view();
        let inside = self.simulation.desks().of_player(self.me);
        self.kept.retain(|id, _| view.vehicle(*id).is_some());
        for seen in view.vehicles() {
            let id = seen.id();
            if !self.kept.contains_key(&id) {
                let Some(kind) = self.kinds.find(&self.content, seen.vehicle()) else {
                    continue;
                };
                let kept = Kept {
                    name: seen.name().into(),
                    kind,
                    own: view.kind(id),
                    shape: Shape::default(),
                };
                self.kept.insert(id, kept);
            }
            let Some(kept) = self.kept.get_mut(&id) else {
                continue;
            };
            let away = seen.pose.position.distance_squared(self.place);
            let near = away < LIVELY * LIVELY;
            let every = if away < CLOSE * CLOSE || near && seen.velocity().abs() > 0.01 {
                1
            } else {
                SELDOM[usize::from(!near)]
            };
            if all || (frame + u64::from(id.0)).is_multiple_of(every) {
                let desk = self.simulation.desks().get(id);
                let form = self.forms.get(&address(&kept.kind));
                let look = shape::Look {
                    simulation: &self.simulation,
                    seen: &seen,
                    kind: &kept.kind,
                    form: form.map(|form| &**form),
                    own: kept.own.as_deref(),
                    cab: desk.map(|desk| (&desk.cab, desk.place)),
                    from_cab: inside == Some(id),
                };
                kept.shape.update(&look, &mut self.names);
            }
        }
        if !Arc::ptr_eq(&self.objects, view.objects()) {
            self.objects = Arc::clone(view.objects());
            self.models = Arc::new(changes(&self.content, &self.objects, &self.models));
        }
    }

    /// Whoever sits down at the desk of a cab drives, and whoever gets up leaves it.
    fn follow_seat(&mut self, driving: Option<(VehicleId, u8)>) {
        if driving == self.seat {
            return;
        }
        let at = self.simulation.desks().of_player(self.me);
        let before = std::mem::replace(&mut self.seat, driving);
        match driving {
            Some((vehicle, cab)) => match self.simulation.act(self.me, &Action::TakeCab { vehicle, cab }) {
                // who was put into a train far away is there for the simulation some frames later
                Err(Refusal::TooFar) if self.waited < LONGEST_WAY => {
                    self.waited += 1;
                    self.seat = before;
                    return;
                }
                Ok(()) => self.news.push(News::Say(say("say.cab_taken"))),
                Err(Refusal::NothingToDo | Refusal::NoSuchThing) => {
                    self.news.push(News::Say(say("say.no_controls")));
                }
                Err(why) => self.refuse(why),
            },
            None => {
                if let Some(vehicle) = at {
                    // a train the program drives while the player looks on goes on by itself
                    let person = self.simulation.driver(vehicle).is_none_or(|driver| driver.person);
                    let leaving = if person {
                        Leaving::Braked
                    } else {
                        Leaving::ToComputer
                    };
                    if self.simulation.act(self.me, &Action::LeaveCab(leaving)).is_ok() && person {
                        self.news.push(News::Say(say("say.cab_left")));
                    }
                }
            }
        }
        self.waited = 0;
    }

    fn refuse(&mut self, why: Refusal) {
        let [en, pl] = why.text();
        self.news.push(News::Say(Message {
            key: why.key().to_owned(),
            pl: pl.to_owned(),
            en: en.to_owned(),
        }));
    }

    /// Does something. Why it can't be done is told, unless there was nothing to be done with the thing at all.
    fn attempt(&mut self, action: &Action) {
        match self.simulation.act(self.me, action) {
            Ok(()) | Err(Refusal::NoCab | Refusal::NothingToDo | Refusal::NoSuchThing) => {}
            Err(why) => self.refuse(why),
        }
    }

    fn use_thing(&mut self, thing: &Thing) {
        match thing {
            Thing::Door(vehicle, opening) => {
                if let Some((opening, open)) = self.door(*vehicle, *opening) {
                    self.attempt(&Action::Door {
                        vehicle: *vehicle,
                        opening,
                        open: !open,
                    });
                }
            }
            Thing::Control(vehicle, submodel) => {
                let desk = self.simulation.desks().get(*vehicle);
                let clicked = desk.and_then(|desk| desk.cab.clicked(submodel));
                if let Some(command) = clicked.and_then(|clicked| clicked.left.or(clicked.right)) {
                    self.attempt(&Action::cab(command, Phase::Press));
                    self.pressed.push(command);
                }
            }
            Thing::Model(model) => self.attempt(&Action::Click {
                model: *model,
                shift: false,
            }),
            Thing::Track(track) => {
                let is_switch = self
                    .simulation
                    .network()
                    .track(*track)
                    .is_some_and(|track| track.kind == rsz_scenery::TrackKind::Switch);
                if is_switch {
                    let path = 1 - (self.simulation.network().state(*track).set & 1);
                    self.attempt(&Action::Switch { track: *track, path });
                }
            }
            Thing::Vehicle(_) | Thing::Person(_) => {}
        }
    }

    /// A door by its number in the form the player walks in: its number in the simulation, and whether it is open.
    fn door(&self, vehicle: VehicleId, opening: usize) -> Option<(u16, bool)> {
        let kept = self.kept.get(&vehicle)?;
        let form = self.forms.get(&address(&kept.kind))?;
        let number = shape::same_opening(form, opening, kept.own.as_deref()?)?;
        let open = match form.openings.get(opening)?.kind {
            OpeningKind::Side(side) => {
                let doors = self.simulation.vehicles();
                doors
                    .doors(vehicle, rsz_sim::people::doors::physical(side))
                    .openness
                    > 0.5
            }
            _ => self.simulation.folk().doors().is_open(vehicle, number),
        };
        Some((number, open))
    }

    fn describe(&self, thing: &Thing) -> Option<Looked> {
        let (name, facts) = match thing {
            Thing::Vehicle(id) => {
                let kept = self.kept.get(id)?;
                let mut facts = looks::vehicle(&kept.kind);
                let speed = self.simulation.view().vehicle(*id)?.velocity().abs() * 3.6;
                if speed >= 1.0 {
                    facts.push(say_with("look.speed", &[("speed", &format!("{speed:.0}"))]));
                }
                if let Some(driver) = self.simulation.driver(*id) {
                    facts.push(say(if driver.person {
                        "look.driven_by_person"
                    } else {
                        "look.driven_by_computer"
                    }));
                }
                (plain(kept.name.to_uppercase()), facts)
            }
            Thing::Door(id, opening) => {
                let (_, open) = self.door(*id, *opening)?;
                let state = if open {
                    "look.door_open"
                } else {
                    "look.door_closed"
                };
                (say("look.door"), vec![say(state)])
            }
            Thing::Track(id) => looks::track(self.simulation.network(), *id)?,
            Thing::Model(id) => {
                let lights = self.models.get(id).and_then(|change| change.lights.as_deref());
                looks::model(&self.content, *id, lights)?
            }
            Thing::Control(id, submodel) => {
                let kept = self.kept.get(id)?;
                let desk = self.simulation.desks().get(*id);
                let clicked = desk.and_then(|desk| Some((&desk.cab, desk.cab.clicked(submodel)?.control)));
                match clicked {
                    Some((cab, control)) => {
                        let fleet = self.simulation.vehicles().fleet();
                        let condition = cab.condition(control, fleet);
                        (
                            looks::in_both(|language| rsz_cab::guide::control_name(control, language)),
                            vec![looks::in_both(|language| condition.text(language))],
                        )
                    }
                    None => (looks::control(&kept.kind, submodel)?, Vec::new()),
                }
            }
            Thing::Person(_) => return None,
        };
        Some(Looked {
            thing: thing.clone(),
            name,
            facts,
        })
    }

    fn look(&mut self) {
        let looked = self.asked.as_ref().and_then(|thing| self.describe(thing));
        if looked.as_ref() != self.looked.as_deref() {
            self.looked = looked.map(Arc::new);
        }
    }

    /// A frame of the simulation, with what came of it.
    fn frame(&mut self, me: &Me) {
        self.simulation.show_person(self.me, &me.state);
        if let Some(pose) = self.simulation.view().frame(me.state.frame) {
            self.place = pose.0.to_parent(me.state.position);
        }
        self.follow_seat(me.driving);
        self.simulation.step();
        for command in std::mem::take(&mut self.pressed) {
            self.attempt(&Action::cab(command, Phase::Release));
        }
        for happening in self.simulation.take_happenings() {
            self.tell(happening);
        }
        self.look_over(false);
        let frame = self.simulation.frames();
        let advice = frame.is_multiple_of(ADVISED).then(|| {
            let vehicle = self.simulation.desks().of_player(self.me);
            let advice = self.simulation.advise(self.me, rsz_cab::guide::Goal::Moving);
            advice
                .zip(vehicle)
                .map(|(advice, vehicle)| panel::advice(&self.simulation, vehicle, advice))
        });
        let vehicle = self.simulation.desks().of_player(self.me);
        let before = self.driving.take();
        if let Some(vehicle) = vehicle {
            // nobody plays them yet, and they would gather
            if let Some(desk) = self.simulation.desks_mut().get_mut(vehicle) {
                desk.cab.noise_mut().take_cues();
            }
            let last = before.and_then(|before| before.advice.clone());
            self.driving = panel::driving(&self.simulation, vehicle, advice.unwrap_or(last)).map(Arc::new);
        }
        self.cab = vehicle
            .and_then(|vehicle| panel::cab(&self.simulation, vehicle))
            .map(Arc::new);
        if frame.is_multiple_of(ADVISED) {
            self.look();
        }
        self.reporter.follow(&mut self.simulation, self.me);
    }

    fn tell(&mut self, happening: Happening) {
        match happening {
            Happening::Message(text) => self.news.push(News::Say(plain(text))),
            Happening::Refused { why, .. } => self.refuse(why),
            Happening::Script { error, text } => {
                if error {
                    tracing::warn!("a script: {text}");
                } else {
                    tracing::info!("a script: {text}");
                }
            }
            Happening::Driver(telling) => self.reporter.hear(&self.simulation, &telling),
            Happening::Accident(notice) => tracing::info!("an accident: {notice:?}"),
            _ => {}
        }
    }
}

/// The models which aren't as the scenery has them. What didn't change keeps its lights.
fn changes(
    content: &Content,
    states: &BTreeMap<InstanceId, ObjectState>,
    before: &BTreeMap<InstanceId, ModelChange>,
) -> BTreeMap<InstanceId, ModelChange> {
    let change = |(id, state): (&InstanceId, &ObjectState)| {
        let place = content.places.models.get(id.index())?;
        let last = state.lights.iter().rposition(Option::is_some);
        let lights = last.map(|last| {
            let count = place.lights.len().max(last + 1);
            let lights: Vec<f32> = (0..count)
                .map(|number| {
                    let own = place.lights.get(number).copied().unwrap_or(0.0);
                    state.lights.get(number).copied().flatten().unwrap_or(own)
                })
                .collect();
            let old = before.get(id).and_then(|old| old.lights.as_ref());
            match old.filter(|old| ***old == *lights) {
                Some(old) => Arc::clone(old),
                None => lights.into(),
            }
        });
        let motions = state.parts.iter().map(|part| {
            let motion = Motion::RotateXyz {
                degrees: part.angles,
                offset: part.shift.as_vec3(),
            };
            (part.submodel.clone(), motion)
        });
        let text = state.skins[0].as_ref().filter(|skin| skin.starts_with('*'));
        Some((
            *id,
            ModelChange {
                lights,
                text: text.cloned(),
                motions: motions.collect(),
                hidden: state.visible == Some(false),
            },
        ))
    };
    states.iter().filter_map(change).collect()
}

impl World for RunningWorld {
    fn step(&mut self, _dt: f64, me: &Me) {
        if self.halfway {
            self.halfway = false;
        } else {
            self.frame(me);
            self.halfway = true;
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Use(thing) => self.use_thing(&thing),
            Act::Input(event) => {
                if let rsz_input::Action::Command(command) = event.action {
                    self.attempt(&Action::Cab {
                        command,
                        phase: event.phase,
                        value: event.value,
                    });
                }
            }
            Act::SceneryEvent(number) => {
                let name = format!("keyctrl{number:02}");
                if let Some(event) = self.simulation.content().program.event(&name) {
                    self.attempt(&Action::Event(event));
                }
            }
            Act::Weather(command) => {
                let jumps = matches!(command, rsz_weather::Command::Clock { .. });
                match self.simulation.act(self.me, &Action::Weather(Box::new(command))) {
                    Ok(()) => self.cuts += u32::from(jumps),
                    Err(why) => {
                        tracing::warn!("the weather: {why:?}");
                        self.news.push(News::Say(say("weather.not_understood")));
                    }
                }
            }
            Act::Watch(wanted) => self.reporter.want(wanted, &mut self.simulation, self.me),
            Act::Do { action, afar } => {
                let done = if afar {
                    self.simulation.act_from_afar(self.me, &action)
                } else {
                    self.simulation.act(self.me, &action)
                };
                if let Err(why) = done {
                    self.refuse(why);
                }
                self.reporter.hurry(&mut self.simulation, self.me);
            }
            Act::Report(language) => {
                let written = self.write_report(language);
                self.news.push(News::Say(match written {
                    Ok(name) => say_with("say.report_written", &[("file", &name)]),
                    Err(why) => {
                        tracing::warn!("the report can't be written: {why}");
                        say("say.report_failed")
                    }
                }));
            }
            Act::EndDrive => {
                let ended = self.simulation.records_mut().end();
                self.news
                    .push(News::Ended(ended.map(|ended| facts::EndedDrive(Box::new(ended)))));
            }
            Act::Look(thing) => {
                self.asked = thing;
                self.look();
            }
        }
    }

    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<VehicleWalk>) {
        // so that both walk in the same one, if the simulation hasn't made its own yet
        let key = KindKey::new(&kind.folder, &kind.type_name, kind.skin.as_deref());
        let depot = &self.simulation.content().depot;
        if let Some(own) = depot.all().into_iter().find(|own| own.key == key) {
            own.set_walk(Arc::clone(form));
        }
        self.forms.insert(address(kind), Arc::clone(form));
        self.look_over(true);
    }

    fn show(&mut self, scene: &mut Scene) {
        let share = if self.halfway { 0.5 } else { 1.0 };
        let view = self.simulation.view();
        let vehicles = view.vehicles().filter_map(|seen| {
            let kept = self.kept.get(&seen.id())?;
            let motion = self.simulation.vehicles().motion(seen.id())?;
            let before = seen.before;
            let pose: Pose = blend(&before, &seen.pose, share);
            Some(VehicleScene {
                id: seen.id(),
                name: kept.name.clone(),
                kind: Arc::clone(&kept.kind),
                motion: VehicleMotion {
                    pose,
                    velocity: motion.velocity,
                    angular_velocity: motion.angular_velocity,
                    acceleration: motion.acceleration,
                },
                parts: Arc::clone(&kept.shape.parts),
                doors: Arc::clone(&kept.shape.doors),
                coupled: rsz_core::End::BOTH.map(|end| seen.coupled(end)),
                lamps: Arc::clone(&kept.shape.lamps),
            })
        });
        scene.vehicles = vehicles.collect();
        scene.vehicles.sort_by_key(|vehicle| vehicle.id);
        scene.models = Arc::clone(&self.models);
        scene.weather = weather_scene(self.simulation.sky().world(), self.cuts);
        scene.weather.seconds -= (1.0 - share) * FRAME;
        scene.looked = self.looked.clone();
        scene.drives = self.simulation.desks().of_player(self.me).is_some();
        scene.cab = self.cab.clone();
        scene.driving = self.driving.clone();
        scene.facts = self.reporter.facts();
    }

    fn take_news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }
}
