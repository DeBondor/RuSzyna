// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/messaging.cpp (OnCommandGet, WyslijNamiary, WyslijObsadzone), input/zmq_input.cpp (pack_field, poll)
//! What other programs get to know of the simulation, and what they do to it with the rights of the player.
//!
//! The questions come from the [`Board`] of the open door. They are answered here, on the thread of the world, also while the time
//! stands.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use rsz_core::{PlayerId, TrackId, VehicleId};
use rsz_input::{Command, DeskTime, Phase, Response};
use rsz_map::{Aspect, Map, Signal};
use rsz_scenery::TrackKind;
use rsz_sim::{Action, Happening, Refusal, Simulation};
use rsz_track::SectionId;
use serde_json::{Map as Fields, Value as Json, json};

use crate::content::Content;
use crate::devices::programs::words::{self, Ask, Fault, Topic, Wrong};
use crate::devices::programs::{Board, Letter};
use crate::session::Party;
use crate::shell::start::BUILD;
use crate::world::Pace;

/// The least time between two lines about the same, seconds.
const FASTEST: f64 = 0.02;
/// Longer texts than this are no weather.
const LONGEST_WEATHER: usize = 4096;

type Answer = Result<Json, Wrong>;

/// A program which came in.
#[derive(Default)]
struct Guest {
    watches: BTreeSet<Topic>,
    every: f64,
    told: Option<Instant>,
    /// Commands it holds, to be let go when it goes.
    held: BTreeSet<Command>,
    /// How things stood when it was told last, for those of which only the changes are told.
    known: BTreeMap<Topic, Vec<u64>>,
}

/// The map, which knows the signals. It is made on another thread when somebody asks for it first.
enum Signals {
    Unasked,
    Coming(Receiver<Map>),
    There(Box<Map>),
}

/// The programs and what they want to know.
pub struct Outside {
    board: Option<Arc<Board>>,
    guests: BTreeMap<u64, Guest>,
    signals: Signals,
    /// Questions about the signals which wait for the map.
    waiting: Vec<(u64, Json)>,
}

/// What the questions are answered with.
pub struct Within<'w> {
    /// The simulation, with whoever shares it: in a session the others get to know of what a program does.
    pub simulation: &'w mut Party,
    /// The scenery as it was read.
    pub content: &'w Arc<Content>,
    /// The player whose rights the programs have.
    pub me: PlayerId,
    /// How the time goes.
    pub pace: Pace,
}

fn refused(why: Refusal) -> Wrong {
    let code = why.key().rsplit('.').next().unwrap_or_default();
    let [english, _] = why.text();
    Wrong::new(code, english)
}

fn nothing_there(what: &str, name: &str) -> Wrong {
    Wrong::new("no_such_thing", format!("there is no {what} \"{name}\""))
}

fn point(point: rsz_core::glam::DVec3) -> Json {
    json!([point.x, point.y, point.z])
}

impl Default for Outside {
    fn default() -> Self {
        Self {
            board: None,
            guests: BTreeMap::new(),
            signals: Signals::Unasked,
            waiting: Vec::new(),
        }
    }
}

impl Outside {
    /// The door was opened, or shut.
    pub fn connect(&mut self, board: Option<Arc<Board>>, within: &mut Within<'_>) {
        for guest in std::mem::take(&mut self.guests).into_values() {
            let_go(guest, within);
        }
        self.waiting.clear();
        if let Some(board) = &board {
            board.serve();
        }
        self.board = board;
    }

    /// Something happened: those who watch it are told at once.
    pub fn hear(&mut self, simulation: &Simulation, happening: &Happening) {
        let (topic, what) = match happening {
            Happening::Launched { event, by } if self.is_watched(Topic::Events) => {
                let Some(name) = simulation.content().program.event_name(*event) else {
                    return;
                };
                let by = by.and_then(|id| simulation.vehicles().vehicle(id));
                let by = by.map(rsz_vehicle::world::WorldVehicle::name);
                (Topic::Events, json!({"name": &**name, "by": by}))
            }
            Happening::Message(text) if self.is_watched(Topic::Messages) => (Topic::Messages, json!(text)),
            _ => return,
        };
        let Some(board) = &self.board else { return };
        let line = words::tell(topic, &what);
        for (number, _) in self
            .guests
            .iter()
            .filter(|(_, guest)| guest.watches.contains(&topic))
        {
            board.send(*number, line.clone());
        }
    }

    fn is_watched(&self, topic: Topic) -> bool {
        self.guests.values().any(|guest| guest.watches.contains(&topic))
    }

    /// Answers what was asked, and tells what is due.
    pub fn serve(&mut self, mut within: Within<'_>) {
        let Some(board) = self.board.clone() else { return };
        within.pace = board.pace();
        for (number, letter) in board.take_letters() {
            match letter {
                Letter::Asks(id, ask) => {
                    if let Some(answer) = self.answer(number, &id, ask, &mut within) {
                        board.send(number, words::answer(&id, answer));
                    }
                }
                Letter::Gone => {
                    if let Some(guest) = self.guests.remove(&number) {
                        let_go(guest, &mut within);
                    }
                    self.waiting.retain(|(guest, _)| *guest != number);
                }
            }
        }
        self.receive_map();
        if let Signals::There(map) = &self.signals {
            for (number, id) in self.waiting.drain(..) {
                let answer = json!({"signals": all_of(Topic::Signals, within.simulation, Some(map))});
                board.send(number, words::answer(&id, Ok(answer)));
            }
        }
        self.tell(&board, &within);
    }

    fn receive_map(&mut self) {
        if let Signals::Coming(receiver) = &self.signals
            && let Ok(map) = receiver.try_recv()
        {
            self.signals = Signals::There(Box::new(map));
        }
    }

    fn want_map(&mut self, within: &Within<'_>) {
        if !matches!(self.signals, Signals::Unasked) {
            return;
        }
        let (sender, receiver) = channel();
        let content = Arc::clone(within.content);
        let own = Arc::clone(within.simulation.content());
        let events = within.simulation.events().clone();
        rayon::spawn(move || {
            let options = rsz_map::Options::default();
            let map = Map::new(&content.entries, &own.network, &own.wires, &events, &options);
            // the world may be over by then
            let _ = sender.send(map);
        });
        self.signals = Signals::Coming(receiver);
    }

    /// Tells everybody what they watch, when it is due.
    fn tell(&mut self, board: &Board, within: &Within<'_>) {
        let now = Instant::now();
        let is_due = |guest: &Guest| {
            let lasting = guest.watches.iter().any(|topic| !is_told_at_once(*topic));
            lasting
                && guest
                    .told
                    .is_none_or(|told| (now - told).as_secs_f64() >= guest.every)
        };
        let map = match &self.signals {
            Signals::There(map) => Some(&**map),
            _ => None,
        };
        // the same thing is looked at once for all of them
        let mut looked: BTreeMap<Topic, Json> = BTreeMap::new();
        let mut stands: BTreeMap<Topic, Vec<u64>> = BTreeMap::new();
        for (number, guest) in self.guests.iter_mut().filter(|(_, guest)| is_due(guest)) {
            guest.told = Some(now);
            for topic in guest.watches.clone() {
                if is_told_at_once(topic) || topic == Topic::Signals && map.is_none() {
                    continue;
                }
                let what = if by_changes(topic) {
                    let now = stands
                        .entry(topic)
                        .or_insert_with(|| standing(topic, within.simulation, map));
                    let changed = changed(guest.known.get(&topic), now);
                    if changed.is_empty() {
                        continue;
                    }
                    guest.known.insert(topic, now.clone());
                    let things = changed.into_iter();
                    things
                        .filter_map(|place| thing(topic, place, within.simulation, map))
                        .collect()
                } else {
                    looked
                        .entry(topic)
                        .or_insert_with(|| whole(topic, within))
                        .clone()
                };
                board.send(*number, words::tell(topic, &what));
            }
        }
    }

    /// Nothing when the answer comes later.
    fn answer(&mut self, number: u64, id: &Json, ask: Ask, within: &mut Within<'_>) -> Option<Answer> {
        let me = within.me;
        let own_or = |simulation: &Simulation, name: &str| {
            let own = || simulation.desks().of_player(me);
            let found = if name == "*" {
                own()
            } else {
                find_vehicle(simulation, name)
            };
            found.ok_or_else(|| nothing_there("vehicle", name))
        };
        Some(match ask {
            Ask::Get { what: Topic::Signals } => {
                self.want_map(within);
                self.waiting.push((number, id.clone()));
                return None;
            }
            Ask::Get { what } => {
                let all = if by_changes(what) {
                    all_of(what, within.simulation, None)
                } else {
                    whole(what, within)
                };
                Ok(json!({what.name(): all}))
            }
            Ask::Watch { what, every } => {
                if !every.is_finite() || every > 3600.0 {
                    return Some(Err(Wrong::new(
                        "impossible",
                        "every is a time in seconds, up to an hour",
                    )));
                }
                if what.contains(&Topic::Signals) {
                    self.want_map(within);
                }
                let guest = self.guests.entry(number).or_default();
                (guest.watches, guest.every) = (what.into_iter().collect(), every.max(FASTEST));
                (guest.told, guest.known) = (None, BTreeMap::new());
                Ok(Json::Null)
            }
            Ask::Vehicle { name } => own_or(within.simulation, &name).and_then(|id| {
                let vehicle =
                    vehicle(within.simulation, id).ok_or_else(|| nothing_there("vehicle", &name))?;
                Ok(json!({"vehicle": vehicle}))
            }),
            Ask::Track { name } => {
                let network = within.simulation.network();
                let track = network.find(&name.to_lowercase()).or_else(|| network.find(&name));
                track
                    .map(|track| json!({"taken": !network.is_empty(track)}))
                    .ok_or_else(|| nothing_there("track", &name))
            }
            Ask::Section { name } => {
                let network = within.simulation.network();
                let section = network
                    .find_section(&name.to_lowercase())
                    .or_else(|| network.find_section(&name));
                section
                    .map(|section| json!({"taken": network.is_busy(section)}))
                    .ok_or_else(|| nothing_there("section", &name))
            }
            Ask::Cell { name } => {
                let events = within.simulation.events();
                let cell = events.program().cell(&name.to_lowercase());
                cell.and_then(|cell| events.cell(cell))
                    .map(|cell| json!({"text": &*cell.text, "values": cell.values}))
                    .ok_or_else(|| nothing_there("memory cell", &name))
            }
            Ask::Command { name, phase, value } => self.command(number, name, phase, value, within),
            Ask::Power { share } if share.is_finite() => within.act(&Action::Power(share)),
            Ask::Event { name } => {
                let event = within.simulation.content().program.event(&name.to_lowercase());
                event
                    .ok_or_else(|| nothing_there("event", &name))
                    .and_then(|event| within.order(&Action::Event(event)))
            }
            Ask::Order {
                vehicle,
                text,
                values,
            } => own_or(within.simulation, &vehicle).and_then(|vehicle| {
                within.order(&Action::Order {
                    vehicle,
                    text,
                    values,
                })
            }),
            Ask::Switch { track, path } => find_switch(within.simulation, &track)
                .and_then(|track| within.order(&Action::Switch { track, path })),
            Ask::Mend { track } => find_switch(within.simulation, &track)
                .and_then(|track| within.order(&Action::MendSwitch(track))),
            Ask::Time { seconds } if (0.0..86_400.0).contains(&seconds) => {
                let date = within.simulation.sky().world().clock().date();
                let clock = rsz_weather::Command::Clock { date, seconds };
                within.order(&Action::Weather(Box::new(clock)))
            }
            Ask::Weather { text } if text.len() <= LONGEST_WEATHER => {
                let weather = rsz_weather::Command::Text { text, seconds: 0.0 };
                within.order(&Action::Weather(Box::new(weather)))
            }
            Ask::RadioStop => {
                let place = within
                    .simulation
                    .desks()
                    .of_player(me)
                    .and_then(|id| within.simulation.view().vehicle(id))
                    .map(|seen| seen.pose.position);
                place
                    .ok_or_else(|| refused(Refusal::NoCab))
                    .and_then(|place| within.order(&Action::RadioStop(place)))
            }
            Ask::Faults { vehicle, faults } => own_or(within.simulation, &vehicle).and_then(|vehicle| {
                let faults = Fault::together(&faults);
                within.order(&Action::Faults { vehicle, faults })
            }),
            Ask::Power { .. } | Ask::Time { .. } | Ask::Weather { .. } => Err(refused(Refusal::Impossible)),
            // the door answers these itself
            Ask::Hello { .. } | Ask::Ping | Ask::Commands | Ask::Pause { .. } | Ask::Speed { .. } => {
                Ok(Json::Null)
            }
        })
    }

    fn command(
        &mut self,
        number: u64,
        command: Command,
        stroke: words::Stroke,
        value: Option<f64>,
        within: &mut Within<'_>,
    ) -> Answer {
        let takes_value = command.info().response == Response::Value;
        if value.is_some_and(|value| !value.is_finite()) || takes_value && value.is_none() {
            return Err(Wrong::new(
                "impossible",
                "this command needs a number as its value",
            ));
        }
        if !rsz_cab::is_handled(command) {
            return Err(Wrong::new("not_for_a_cab", "no cab knows this command"));
        }
        let value = [value.unwrap_or(0.0), 0.0];
        // a position given is a press which is over
        let phases = if takes_value {
            &[Phase::Press]
        } else {
            stroke.phases()
        };
        let guest = self.guests.entry(number).or_default();
        for phase in phases {
            within.act(&Action::Cab {
                command,
                phase: *phase,
                value,
            })?;
            match phase {
                Phase::Press if !takes_value => drop(guest.held.insert(command)),
                Phase::Release => drop(guest.held.remove(&command)),
                _ => {}
            }
        }
        Ok(Json::Null)
    }
}

/// A program is gone: what it pressed doesn't stay pressed.
fn let_go(guest: Guest, within: &mut Within<'_>) {
    for command in guest.held {
        // the player may have left the cab
        let _ = within.act(&Action::cab(command, Phase::Release));
    }
}

impl Within<'_> {
    /// Something the player's hands do: only what they reach.
    fn act(&mut self, action: &Action) -> Answer {
        let done = self.simulation.act(self.me, action);
        done.map(|()| Json::Null).map_err(refused)
    }

    /// Something which goes by the right alone, as from the desk of a dispatcher.
    fn order(&mut self, action: &Action) -> Answer {
        let done = self.simulation.order(self.me, action);
        done.map(|()| Json::Null).map_err(refused)
    }
}

fn find_vehicle(simulation: &Simulation, name: &str) -> Option<VehicleId> {
    let mut all = simulation.vehicles().vehicles();
    all.find(|vehicle| vehicle.name().eq_ignore_ascii_case(name))
        .map(rsz_vehicle::world::WorldVehicle::id)
}

fn find_switch(simulation: &Simulation, name: &str) -> Result<TrackId, Wrong> {
    let network = simulation.network();
    let track = network.find(&name.to_lowercase()).or_else(|| network.find(name));
    track
        .filter(|track| {
            network
                .track(*track)
                .is_some_and(|track| track.kind == TrackKind::Switch)
        })
        .ok_or_else(|| nothing_there("switch", name))
}

/// Told when it happens, not again and again.
fn is_told_at_once(topic: Topic) -> bool {
    matches!(topic, Topic::Events | Topic::Messages)
}

/// Of these only what changed is told after the first time.
fn by_changes(topic: Topic) -> bool {
    matches!(
        topic,
        Topic::Tracks | Topic::Sections | Topic::Switches | Topic::Signals
    )
}

/// How each thing of a topic stands, as a number, in an order which never changes. Looking at all of them has to be cheap, for a large
/// scenery has twenty thousand tracks.
fn standing(topic: Topic, simulation: &Simulation, map: Option<&Map>) -> Vec<u64> {
    let network = simulation.network();
    let tracks = 0..network.tracks().len();
    match topic {
        Topic::Sections => (0..network.sections().len() as u32)
            .map(|number| network.is_busy(SectionId(number)).into())
            .collect(),
        Topic::Tracks => tracks
            .map(|number| (!network.is_empty(TrackId::from(number))).into())
            .collect(),
        Topic::Switches => tracks
            .map(|number| {
                let state = network.state(TrackId::from(number));
                let bits = [
                    state.set & 1 != 0,
                    state.blades.moving(),
                    state.run_through,
                    !state.vehicles.is_empty(),
                ];
                bits.iter().fold(0, |all, bit| all << 1 | u64::from(*bit))
            })
            .collect(),
        Topic::Signals => {
            let signals = map.map(Map::signals).unwrap_or_default().iter();
            signals
                .map(|signal| {
                    let mut hasher = DefaultHasher::new();
                    if let Some(cell) = simulation.events().cell(signal.cell) {
                        cell.text.hash(&mut hasher);
                        cell.values.map(f64::to_bits).hash(&mut hasher);
                    }
                    hasher.finish()
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// A thing of a topic by its place. Nothing for one without a name, which nobody could ask about.
fn thing(topic: Topic, place: usize, simulation: &Simulation, map: Option<&Map>) -> Option<Json> {
    let network = simulation.network();
    if topic == Topic::Signals {
        let signal = map?.signals().get(place)?;
        let events = simulation.events();
        return Some(signal_now(signal, events.cell(signal.cell)?, events.program()));
    }
    if topic == Topic::Sections {
        let taken = network.is_busy(SectionId(place as u32));
        return Some(json!({"name": &*network.sections().get(place)?.name, "taken": taken}));
    }
    let id = TrackId::from(place);
    let track = network.track(id)?;
    let (name, state) = (&**track.name.as_ref()?, network.state(id));
    match topic {
        Topic::Tracks => Some(json!({"name": name, "taken": !network.is_empty(id)})),
        Topic::Switches if track.kind == TrackKind::Switch => Some(json!({
            "name": name,
            "path": state.set & 1,
            "moving": state.blades.moving(),
            "run_through": state.run_through,
            "taken": !state.vehicles.is_empty(),
        })),
        _ => None,
    }
}

/// The things which stand otherwise than they did; without a time before, all of them.
fn changed(before: Option<&Vec<u64>>, now: &[u64]) -> Vec<usize> {
    let differs = |place: &usize| before.and_then(|before| before.get(*place)) != now.get(*place);
    (0..now.len()).filter(differs).collect()
}

fn all_of(topic: Topic, simulation: &Simulation, map: Option<&Map>) -> Json {
    let count = standing(topic, simulation, map).len();
    (0..count)
        .filter_map(|place| thing(topic, place, simulation, map))
        .collect()
}

fn signal_now(signal: &Signal, cell: &rsz_events::Contents, program: &rsz_events::Program) -> Json {
    let aspect = Aspect::of_cell(cell);
    let (word, speed) = match aspect {
        Aspect::Stop => ("stop", None),
        Aspect::StopThenGo => ("stop_then_go", None),
        Aspect::Go { speed, to_stop: true } => ("go_to_stop", speed),
        Aspect::Go { speed, .. } => ("go", speed),
        Aspect::ShuntingStop => ("shunting_stop", None),
        Aspect::Shunting => ("shunting", None),
        Aspect::Crossing { speed } => ("crossing", speed),
        Aspect::Unknown => ("unknown", None),
    };
    let events = signal
        .events
        .iter()
        .filter_map(|event| program.event_name(event.event));
    json!({
        "name": &*signal.name,
        "position": point(signal.position),
        "aspect": word,
        "speed": speed,
        "cell": {"text": &*cell.text, "values": cell.values},
        "events": events.map(|name| &**name).collect::<Vec<&str>>(),
    })
}

/// A topic which is told as a whole.
fn whole(topic: Topic, within: &Within<'_>) -> Json {
    let simulation: &Simulation = within.simulation;
    match topic {
        Topic::Scenery => json!({"file": simulation.content().scenery, "game": BUILD}),
        Topic::Clock => clock(simulation, within.pace),
        Topic::Drive => drive(simulation, within.me).unwrap_or_default(),
        Topic::Trains => {
            let drivers = simulation.drivers().iter();
            drivers
                .filter(|driver| driver.flags.primary)
                .filter_map(|driver| train(simulation, driver.vehicle))
                .collect()
        }
        Topic::Vehicles => {
            let all = simulation.view();
            all.vehicles()
                .map(|seen| {
                    json!({
                        "name": seen.name(),
                        "position": point(seen.pose.position),
                        "speed": seen.velocity() * 3.6,
                    })
                })
                .collect()
        }
        Topic::Events => {
            let program = &simulation.content().program;
            let numbers = (0..program.event_count()).map(rsz_core::EventId::from);
            numbers
                .filter_map(|event| program.event_name(event))
                .map(|name| Json::from(&**name))
                .collect()
        }
        Topic::Messages | Topic::Tracks | Topic::Sections | Topic::Switches | Topic::Signals => json!([]),
    }
}

/// The time as desks get it.
pub fn desk_time(simulation: &Simulation) -> DeskTime {
    let clock = simulation.sky().world().clock();
    let (date, seconds) = (clock.date(), clock.seconds());
    let whole = seconds as u32;
    DeskTime {
        year: u16::try_from(date.year).unwrap_or_default(),
        month: date.month.into(),
        day: date.day.into(),
        hour: (whole / 3600) as u16,
        minute: (whole / 60 % 60) as u16,
        second: (whole % 60) as u16,
        millisecond: (seconds.fract() * 1000.0) as u16,
    }
}

fn clock(simulation: &Simulation, pace: Pace) -> Json {
    let time = desk_time(simulation);
    let seconds = simulation.sky().world().clock().seconds();
    json!({
        "date": format!("{:04}-{:02}-{:02}", time.year, time.month, time.day),
        "time": format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second),
        "seconds": seconds,
        "since_start": simulation.time(),
        "paused": pace.paused,
        "speed": pace.speed,
    })
}

/// The cab of the player. The names are those of the ZeroMQ interface of the original where that had them.
fn drive(simulation: &Simulation, me: PlayerId) -> Option<Json> {
    let id = simulation.desks().of_player(me)?;
    let fleet = simulation.vehicles().fleet();
    let cab = &simulation.desks().get(id)?.cab;
    let time = desk_time(simulation);
    let state = cab.desk_state(fleet, time, false);
    let levers = cab.input_state(fleet);
    let lamps = state.lamps;
    let [first, second, third] = state.hv_current;
    let month = i64::from(time.year.saturating_sub(1)) * 12 + i64::from(time.month.saturating_sub(1));
    let minute =
        i64::from(time.day.saturating_sub(1)) * 1440 + i64::from(time.hour) * 60 + i64::from(time.minute);
    let parts = [
        json!({
            "vehicle": simulation.vehicles().vehicle(id)?.name(),
            "cab": state.cab,
            "velocity": state.velocity,
            "distance": state.distance,
            "reservoir_pressure": state.reservoir_pressure,
            "pipe_pressure": state.pipe_pressure,
            "brake_pressure": state.brake_pressure,
            "pantograph_pressure": state.pantograph_pressure,
            "hv_voltage": state.hv_voltage,
            "hv_current_1": first,
            "hv_current_2": second,
            "hv_current_3": third,
            "lv_voltage": state.lv_voltage,
            "radio_channel": state.radio_channel,
            "time_month_of_era": month,
            "time_minute_of_month": minute,
            // so it is called there; it is that of the minute
            "time_millisecond_of_day": u32::from(time.second) * 1000 + u32::from(time.millisecond),
        }),
        json!({
            "shp": lamps.shp,
            "alerter": lamps.alerter,
            "alerter_sound": lamps.alerter_sound,
            "radio_stop": lamps.radio_stop,
            "motor_resistors": lamps.motor_resistors,
            "line_breaker": lamps.line_breaker,
            "motor_overload": lamps.motor_overload,
            "motor_connectors": lamps.motor_connectors,
            "wheelslip": lamps.wheelslip,
            "converter_overload": lamps.converter_overload,
            "converter_off": state.converter_off,
            "compressor_overload": lamps.compressor_overload,
            "ventilator_overload": lamps.ventilator_overload,
            "motor_overload_threshold": lamps.motor_overload_threshold,
            "train_heating": lamps.train_heating,
            "recorder_braking": lamps.recorder_braking,
            "recorder_power": lamps.recorder_power,
            "coupled_hv_voltage_relays": lamps.coupled_hv_voltage_relays,
            "springbrake_active": lamps.spring_brake_active,
        }),
        json!({
            "battery": lamps.battery,
            "epbrake_enabled": lamps.epbrake_enabled,
            "lock_pipe": lamps.lock_pipe,
            "ground_relay": lamps.ground_relay,
            "radio_message": lamps.radio_message,
            "direction": i32::from(lamps.direction_forward) - i32::from(lamps.direction_backward),
            "door_left_allowed": lamps.door_left_allowed,
            "door_left_opened": lamps.door_left_opened,
            "door_right_allowed": lamps.door_right_allowed,
            "door_right_opened": lamps.door_right_opened,
            "door_step_allowed": lamps.door_step_allowed,
            "master_position": levers.master_position,
            "master_positions": levers.master_positions,
            "second_position": levers.second_position,
            "second_positions": levers.second_positions,
            "train_brake": levers.train_brake,
            "independent_brake": levers.independent_brake,
            "dynamic_brake": levers.dynamic_brake,
        }),
    ];
    let fields = parts.into_iter().filter_map(|part| match part {
        Json::Object(fields) => Some(fields),
        _ => None,
    });
    Some(Json::Object(fields.flatten().collect::<Fields<_, _>>()))
}

/// The first vehicle of a driver with his train (`WyslijObsadzone`).
fn train(simulation: &Simulation, id: VehicleId) -> Option<Json> {
    let driver = simulation.driver(id)?;
    let seen = simulation.view().vehicle(id)?;
    let network = simulation.network();
    let track = seen.vehicle().track().and_then(|track| network.track(track));
    let sections = track.map(|track| track.sections.as_slice()).unwrap_or_default();
    let sections = sections
        .iter()
        .filter_map(|section| network.sections().get(section.index()));
    let facts = simulation.drivers().train_facts(id);
    let limit = Some(driver.speeds.desired).filter(|limit| *limit >= 0.0);
    Some(json!({
        "vehicle": seen.name(),
        "train": facts.as_ref().map(|facts| &*facts.name),
        "position": point(seen.pose.position),
        "speed": seen.velocity() * 3.6,
        "limit": limit,
        "track": track.and_then(|track| track.name.as_deref()),
        "sections": sections.map(|section| &*section.name).collect::<Vec<&str>>(),
        "next_station": facts.as_ref().map(|facts| &*facts.next_station),
        "orders": driver.assignment.list.current().to_string(),
        "person": driver.person,
        "vehicles": driver.train.vehicles,
        "length": driver.train.length,
        "mass": driver.train.mass,
    }))
}

/// All of a vehicle (`WyslijNamiary`, and the faults of `WyslijUszkodzenia`).
fn vehicle(simulation: &Simulation, id: VehicleId) -> Option<Json> {
    use rsz_physics::types::Side;

    let seen = simulation.view().vehicle(id)?;
    let known = simulation.vehicles().fleet().vehicle(id)?;
    let (fiz, state) = (&known.definition().fiz, &known.state);
    let (body, air, traction) = (&state.body, &state.air, &state.traction);
    let wheels = body.wheels.revolutions * std::f64::consts::PI * f64::from(fiz.wheels.diameter);
    let arms = seen.vehicle().state.moves.pantographs.iter();
    let doors = &state.doors.sides;
    let cab = simulation.desks().get(id).map(|desk| desk.cab.meters().currents);
    let mut all = json!({
        "name": seen.name(),
        "position": point(seen.pose.position),
        "front": point(seen.pose.rotation * rsz_core::glam::DVec3::Z),
        "speed": body.velocity * 3.6,
        "wheel_speed": wheels * 3.6,
        "acceleration": body.acceleration,
        "acceleration_across": body.lateral,
        "acceleration_up": body.vertical,
        "distance": body.distance,
        "brake_pipe": air.brake_pipe.pressure,
        "main_pipe": air.main_pipe.pressure,
        "brake_cylinder": air.brakes.cylinder_pressure,
        "main_reservoir": air.supply.main_reservoir_pressure,
        "total_current": traction.total_current,
        // one by one only a cab with somebody in it shows them
        "currents": cab.map(|[_, branches @ ..]| branches),
        "line_voltage": state.electrics.pantograph_circuit.supply_voltage,
        "pantographs": arms.map(|arms| arms.height).collect::<Vec<f64>>(),
        "main_position": state.controllers.main,
        "second_position": state.controllers.second,
        "main_actual": state.controllers.main_actual,
        "second_actual": state.controllers.second_actual,
    });
    let more = json!({
        "resistors": traction.resistors_on,
        "converter": state.electrics.converter.running,
        "compressor": air.supply.compressor.running,
        "line_breaker": traction.main.line_breaker.closed,
        "door_left_open": !doors[Side::Left].closed,
        "door_right_open": !doors[Side::Right].closed,
        "fuse_blown": traction.fuse_blown,
        "departure_signal": state.cab.departure_signal,
        "horns": state.cab.horns.0,
        "faults": Fault::names(body.faults),
        "derailed": body.damage.has(rsz_physics::types::Damage::DERAILED),
    });
    if let (Some(all), Json::Object(more)) = (all.as_object_mut(), more) {
        all.extend(more);
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_told_again() {
        assert_eq!(changed(None, &[0, 0]), [0, 1]);
        assert!(changed(Some(&vec![0, 1]), &[0, 1]).is_empty());
        assert_eq!(changed(Some(&vec![0, 1]), &[0, 0]), [1]);
        assert_eq!(changed(Some(&vec![0]), &[0, 5]), [1]);
    }

    #[test]
    fn a_refusal_has_its_word() {
        assert_eq!(refused(Refusal::TooFar).code, "too_far");
        assert_eq!(refused(Refusal::NotAllowed).code, "not_allowed");
    }
}
