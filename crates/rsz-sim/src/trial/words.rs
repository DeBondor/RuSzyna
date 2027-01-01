// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/{collisions,bufferstops}.cpp, vehicle/dynamic/offtrack.cpp, vehicle/crew.cpp, world/MemCell.cpp, vehicle/ai/speedtable.cpp
//! What happened, in the words of the log of the original: the case files look for them.
//!
//! What a sentence of the original goes on to say, and RuSzyna doesn't know, is left out; none is made up. [`UNTOLD`] has the words of
//! which this log has nothing at all.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rsz_ai::told::{StationVisit, Visit};
use rsz_ai::{Telling, Told};
use rsz_core::{End, VehicleId};
use rsz_events::crew::Decision;
use rsz_physics::settings::CollisionModel;
use rsz_physics::{Event, VehicleEvent};
use rsz_vehicle::world::{Notice, Sign};

use super::tidings;
use crate::happening::Happening;
use crate::record::off_axis;
use crate::sim::{FRAME, Simulation};

/// The log says nothing of these, so a check that they don't appear in it says nothing either.
pub(super) const UNTOLD: [&str; 2] = ["counted other axles", "SelfIllum"];

/// What is told of a saved drive which is gone on from, as the original has it of a snapshot.
pub(super) fn of_snapshot(text: &str) -> String {
    text.replace("the drive", "the snapshot")
        .replace(" it is a", " it's a")
}

/// Writes the log of a run.
#[derive(Default)]
pub(super) struct Teller {
    /// The vehicles off the track, with the time of the simulation of their next line; none once they are at rest.
    off_track: BTreeMap<VehicleId, Option<f64>>,
    /// The end which crushed last, of which the text of the hit speaks.
    crushed: BTreeMap<VehicleId, End>,
    /// The vehicles which lost their power, with the time of it told last \[s\].
    without_power: BTreeMap<VehicleId, f64>,
    /// How deep the end of a vehicle was crushed by a buffer stop \[m\], from the text which follows the hit.
    at_stop: BTreeMap<VehicleId, f64>,
    /// The most the bodies off the track were in each other since the last line of it \[m\], and which two.
    overlap: (f64, String),
    /// When that is told next \[s\]; none once all of them rest.
    overlap_due: Option<f64>,
    /// What was told of switches once and for all.
    once: tidings::Once,
}

/// A line as the log of the original has it, with the seconds since the start.
pub(super) fn line(log: &mut String, time: f64, text: &str) {
    let _ = writeln!(log, "[ {time:8.3} ]\t\t{text}");
}

fn end_name(end: End) -> &'static str {
    match end {
        End::Front => "front",
        End::Rear => "rear",
    }
}

fn number(numbers: &[f64], place: usize) -> f64 {
    numbers.get(place).copied().unwrap_or_default()
}

/// Why, after a comma, if it is known.
fn because(why: &str) -> String {
    if why.is_empty() {
        String::new()
    } else {
        format!(", {why}")
    }
}

/// What came of a command which gives a vehicle a driver or takes him off (`crew::describe`).
pub(crate) fn crew(decision: Decision) -> &'static str {
    match decision {
        Decision::AddFront => "an AI driver takes cab A",
        Decision::AddRear => "an AI driver takes cab B",
        Decision::Remove => "the AI driver leaves",
        Decision::Nothing => "no driver to take off",
        Decision::UnknownCab => "refused, the cab has to be 1, -1 or 0",
        Decision::Player => "refused, a user is in the vehicle",
        Decision::HasDriver => "refused, the vehicle has a driver already",
        Decision::NoCab => "refused, the vehicle has no cab",
        Decision::DrivenFromElsewhere => "refused, the consist has a driver in charge in another vehicle",
    }
}

/// How many vehicles a driver who leaves was in charge of (`crew_remove`).
pub(crate) fn in_charge(name: &str, count: usize) -> String {
    let vehicles = if count == 1 { "vehicle" } else { "vehicles" };
    format!("Crew: [{name}] the driver was in charge of {count} {vehicles}")
}

/// The command an event gives (`putvalues_event::run_`).
pub(crate) fn put(text: &str, [first, second]: [f64; 2]) -> String {
    format!("Type: PutValues - [{text}] [{first:.2}] [{second:.2}]")
}

/// What a memory cell holds (`TMemCell::LogValues`).
pub(crate) fn cell(name: &str, text: &str, [first, second]: [f64; 2]) -> String {
    format!("Memcell {name}: [{text}] [{first:.2}] [{second:.2}]")
}

impl Teller {
    /// Begins with a simulation as it is: what a snapshot has off the track left it before.
    pub fn new(simulation: &Simulation) -> Self {
        let world = simulation.vehicles();
        let off = world.ids().into_iter().filter_map(|id| {
            let motion = &world.fleet().vehicle(id)?.state.off_track;
            let next = (!motion.is_at_rest()).then(|| simulation.time() + 1.0);
            motion.active.then_some((id, next))
        });
        Self {
            off_track: off.collect(),
            ..Self::default()
        }
    }

    /// The lines of an event of the physics.
    pub fn vehicle(&mut self, simulation: &Simulation, event: &VehicleEvent) -> Option<String> {
        let name = |id: VehicleId| {
            let vehicle = simulation.vehicles().vehicle(id);
            vehicle.map_or("(none)", |vehicle| vehicle.name())
        };
        let message = match &event.event {
            Event::Crushed { end, .. } => {
                self.crushed.insert(event.vehicle, *end);
                return None;
            }
            Event::Message(message) => message,
            _ => return None,
        };
        let own = name(event.vehicle);
        let other = message.other.map_or("(none)", name);
        let end = self
            .crushed
            .get(&event.vehicle)
            .copied()
            .map_or("front", end_name);
        let at = |place| number(&message.numbers, place);
        let why = because(&message.why);
        Some(match &*message.key {
            "physics.collision.collided" => {
                format!(
                    "Bad driving: {own} and {other} collided with velocity {:.0} km/h",
                    at(0)
                )
            }
            "physics.collision.crushed" => {
                format!(
                    "Bad driving: {own} and {other} collided at {:.0} km/h, the {end} end of {own} crushed",
                    at(0)
                )
            }
            "physics.collision.inside" => format!(
                "Bad scenery: {own} and {other} are inside each other, their buffers pressed {:.2} m past their stop, no crush",
                at(0)
            ),
            "physics.collision.rode_up" => {
                format!("Bad driving: {own} derailed in a collision, overriding: with {other}")
            }
            "physics.collision.body_torn" => format!(
                "Bad driving: {own} derailed in a collision, overriding: its {end} end crushed by {:.2} m at {:.0} km/h, into its \
                 running gear {:.2} m behind the headstock",
                at(1),
                at(0),
                at(2)
            ),
            "physics.collision.lifted_off" | "physics.collision.pushed_off" => format!(
                "Bad driving: {own} derailed in a collision, pushed off the track: {:.0} kN pressing its end in, at {:.0} km/h, \
                 curve radius {:.0} m: Y/Q {:.2}",
                at(0),
                at(1),
                at(2),
                at(3)
            ),
            "physics.collision.crushed_on_road" => {
                format!(
                    "Bad driving: the {end} end of {own} crushed to {:.2} m in a road collision{why}",
                    at(0)
                )
            }
            "physics.derailment.end_of_track" => format!("Bad driving: {own} derailed due to end of track"),
            "physics.derailment.too_fast" => format!("Bad driving: {own} derailed due to too high speed"),
            "physics.derailment.wrong_gauge" => format!("Bad dynamic: {own} derailed due to track width"),
            "physics.derailment.wrong_track" => {
                format!("Bad dynamic: {own} derailed due to wrong track type")
            }
            "physics.derailment.collision" => format!("Bad driving: {own} derailed"),
            "physics.derailment.trailed_switch" => {
                format!(
                    "Bad driving: {own} derailed trailing through a switch with a movable nose set the other way"
                )
            }
            "physics.derailment.overturned" => format!("Bad driving: {own} overturned"),
            "physics.derailment.off_rails" => {
                format!("Bad driving: {own} derailed, the flange climbed the rail")
            }
            "physics.derailment.buckled_with_curve" => format!(
                "Bad driving: {own} derailed on buckled track, the buckle bending the line by 1/{:.0} m with the curve",
                at(0)
            ),
            "physics.derailment.buckled_against_curve" => format!(
                "Bad driving: {own} derailed on buckled track, the buckle bending the line by 1/{:.0} m against the curve",
                at(0)
            ),
            "physics.derailment.forked" => format!("Bad driving: {own} derailed running forked{why}"),
            "physics.derailment.at_switch" => format!("Bad driving: {own} derailed {}", message.why),
            "physics.derailment.flank" => format!("Bad driving: {own} derailed in a flank collision{why}"),
            "physics.derailment.pulled_off" => {
                format!("Bad driving: {own} pulled off the track by the vehicle coupled to it{why}")
            }
            "physics.derailment.road_wreck" => {
                format!("Bad driving: {own} wrecked in a road collision{why}")
            }
            "physics.derailment.held_back" => {
                tidings::criteria(simulation, event.vehicle, "", &message.numbers)
            }
            "physics.derailment.monitor_overturned" => {
                tidings::criteria(simulation, event.vehicle, "overturned", &message.numbers)
            }
            "physics.derailment.monitor_off_rails" => {
                let what = "derailed, the flange climbed the rail";
                tidings::criteria(simulation, event.vehicle, what, &message.numbers)
            }
            "physics.couplers.broke" => format!("Bad driving: {own} broke a coupler"),
            "physics.electrics.genset_running" => format!("Genset of {own}: running"),
            "physics.electrics.genset_stopped" => format!("Genset of {own}: stopped"),
            "physics.electrics.genset_out_of_fuel" => format!("Genset of {own}: out of fuel"),
            "physics.electrics.lost_power" => {
                self.without_power.insert(event.vehicle, at(0));
                format!("Bad traction: {own} lost power for {:.2} sec.", at(0))
            }
            "physics.bufferstop.crushed" => {
                format!(
                    "Bad driving: {own} hit the buffer stop at {:.0} km/h, the {end} end of {own} crushed by {:.2} m",
                    at(0),
                    at(1)
                )
            }
            key if key.starts_with("physics.bufferstop.monitor_") => {
                let outcome = key
                    .trim_start_matches("physics.bufferstop.monitor_")
                    .replace('_', " ");
                let world = simulation.vehicles();
                let track = world.vehicle(event.vehicle).and_then(|own| own.track());
                let track = track.and_then(|track| simulation.network().track(track)?.name.as_deref());
                let track = track.unwrap_or_default();
                let mut stops = world.fleet().buffer_stops().iter();
                let kind = stops
                    .find(|stop| stop.track == track)
                    .map_or("none", |stop| stop.stop.kind.name());
                format!(
                    "bufferstop monitor: {own} hit the buffer stop of {track} ({kind}) at {:.0} km/h: would {outcome}, stop deformed \
                     {:.2} m, peak {:.0} kN, slid {:.2} m, end crushed {:.2} m",
                    at(0),
                    at(1),
                    at(2),
                    at(3),
                    at(4)
                )
            }
            key if key.starts_with("physics.bufferstop.") => {
                // the hit itself is told with its notice, which knows the track
                self.at_stop.insert(event.vehicle, at(4));
                return None;
            }
            key => format!("{own}: {key} {:?}{why}", message.numbers),
        })
    }

    /// The line of anything which is one line in the log; an accident has several ([`Teller::accident`]).
    pub fn happened(&mut self, simulation: &Simulation, happening: &Happening) -> Option<String> {
        match happening {
            Happening::Vehicle(event) => self.vehicle(simulation, event),
            Happening::Sign(vehicle, sign) => Self::sign(simulation, *vehicle, sign),
            Happening::Driver(Telling {
                by,
                what: Told::Station(visit),
            }) => Self::station(simulation, *by, visit),
            Happening::Driver(Telling { by, what }) => tidings::driver(simulation, *by, what),
            other => self.once.say(simulation, other),
        }
    }

    /// The lines of an accident, with what the memory cells of the scenery for it get.
    pub fn accident(&self, simulation: &Simulation, notice: &Notice) -> Vec<String> {
        let mut lines = Vec::new();
        match notice {
            Notice::Derailed { notice, .. } => lines.push(format!("derailment: {}", notice.describe())),
            Notice::RunThrough {
                name, switch, speed, ..
            } => {
                let switch = if switch.is_empty() { "(unnamed)" } else { switch };
                lines.push(format!(
                    "switch {switch} run through by {name} at {:.0} km/h",
                    speed.abs()
                ));
            }
            Notice::BufferStop { vehicle, notice, .. } => {
                let stops = simulation.vehicles().fleet().buffer_stops();
                let stop = stops
                    .iter()
                    .find(|stop| stop.track == notice.track && stop.now.peak_force > 0.0);
                if let Some(stop) = stop {
                    lines.push(format!(
                        "bufferstop: {} hit the buffer stop of {} ({}) at {:.0} km/h: {}, stop deformed {:.2} m, peak {:.0} kN, slid \
                         {:.2} m, absorber {:.2} m, end crushed {:.2} m",
                        notice.vehicle,
                        stop.track,
                        stop.stop.kind.name(),
                        notice.velocity,
                        match notice.outcome.name() {
                            "rode_up" => "rode up",
                            "none" => "held",
                            name => name,
                        },
                        stop.now.crush,
                        stop.now.peak_force / 1000.0,
                        stop.now.slid,
                        stop.now.absorber,
                        self.at_stop.get(vehicle).copied().unwrap_or_default()
                    ));
                }
            }
        }
        let content = notice.content();
        let program = simulation.events().program();
        for name in notice.names() {
            if program.cell(&name).is_some() {
                lines.push(cell(&name, &content.text, content.values));
            }
        }
        lines
    }

    /// A hit of two vehicles on different tracks.
    pub fn sign(simulation: &Simulation, vehicle: VehicleId, sign: &Sign) -> Option<String> {
        let Sign::Hit(other, closing) = sign else {
            return None;
        };
        let world = simulation.vehicles();
        let (own, other) = (world.vehicle(vehicle)?, world.vehicle(*other)?);
        let on_road = [own, other]
            .iter()
            .any(|vehicle| !vehicle.stock.definition.is_rail());
        let kind = if on_road { "road" } else { "flank" };
        let monitored = simulation.rules().physics.collisions == CollisionModel::Monitor;
        let (monitor, hit) = if monitored {
            (" monitor", "would hit")
        } else {
            ("", "hit")
        };
        Some(format!(
            "{kind} collision{monitor}: {} {hit} {} at {:.0} km/h",
            own.name(),
            other.name(),
            closing.abs() * 3.6
        ))
    }

    /// A station passed or left.
    pub fn station(simulation: &Simulation, by: VehicleId, visit: &Visit) -> Option<String> {
        let run = &simulation.driver(by)?.service.run;
        let name = simulation.vehicles().vehicle(by)?.name();
        // the clock adds up its steps, and may be a hair before the minute the driver waited for
        let clock = simulation.sky().time();
        let seconds =
            f64::from(clock.hour) * 3600.0 + f64::from(clock.minute) * 60.0 + clock.second + 0.5 * FRAME;
        let minutes = (seconds / 60.0) as u32;
        let what = match visit.kind {
            StationVisit::Passed => format!("passed {}", visit.station),
            StationVisit::Ready => format!("next {}", run.next_stop()),
            StationVisit::Stopped | StationVisit::Missed => return None,
        };
        Some(format!(
            "{name} as {}: at {}:{} {what}",
            run.name(),
            minutes / 60 % 24,
            minutes % 60
        ))
    }

    /// How long the vehicles which lost their power are without it by now, every tenth of a second; the original tells in every frame.
    pub fn power(&mut self, simulation: &Simulation) -> Vec<String> {
        let mut lines = Vec::new();
        let world = simulation.vehicles();
        self.without_power.retain(|id, told| {
            let (Some(vehicle), Some(body)) = (world.vehicle(*id), world.fleet().vehicle(*id)) else {
                return false;
            };
            let state = &body.state;
            let time = state.electrics.pantograph_circuit.no_voltage_time;
            if time < *told {
                return false;
            }
            if time - *told >= 0.1 && state.body.speed > 0.5 && state.traction.main.line_breaker.closed {
                *told = time;
                lines.push(format!(
                    "Bad traction: {} lost power for {time:.2} sec.",
                    vehicle.name()
                ));
            }
            true
        });
        lines
    }

    /// How deep the bodies off the track are in each other: every second the most of it, and once more as all of them rest
    /// (`update_off_track_contacts`).
    fn overlap(&mut self, simulation: &Simulation, time: f64) -> Option<String> {
        let world = simulation.vehicles();
        let Some(now) = world.deepest_overlap() else {
            self.overlap_due = Some(time);
            return None;
        };
        if let Some((one, other)) = now.pair.filter(|_| now.depth > self.overlap.0) {
            let name = |id| world.vehicle(id).map_or("", |vehicle| vehicle.name());
            self.overlap = (now.depth, format!(" ({} and {})", name(one), name(other)));
        }
        let is_due = self.overlap_due.is_some_and(|due| now.resting || time >= due);
        self.overlap_due = match (now.resting, is_due) {
            (true, _) => None,
            (false, true) => Some(time + 1.0),
            (false, false) => Some(self.overlap_due.unwrap_or(time)),
        };
        is_due.then(|| {
            let (most, pair) = std::mem::take(&mut self.overlap);
            format!(
                "derailment: the bodies overlap by up to {most:.2} m{pair} over the last second, {:.2} m now{}",
                now.depth,
                if now.resting { ", all at rest" } else { "" }
            )
        })
    }

    /// The vehicles off the track: as they leave it, every second, and once as they come to rest (`update_off_track`).
    pub fn off_track(&mut self, simulation: &Simulation, time: f64) -> Vec<String> {
        let mut lines = Vec::new();
        let world = simulation.vehicles();
        for id in world.ids() {
            let (Some(vehicle), Some(body)) = (world.vehicle(id), world.fleet().vehicle(id)) else {
                continue;
            };
            let (name, motion) = (vehicle.name(), &body.state.off_track);
            if !motion.active {
                self.off_track.remove(&id);
                continue;
            }
            let speed = body.state.body.velocity.abs() * 3.6;
            let due = self.off_track.entry(id).or_insert_with(|| {
                let network = simulation.network();
                let track = vehicle.track().and_then(|track| network.track(track));
                let track = track.and_then(|track| track.name.as_deref()).unwrap_or("(none)");
                lines.push(format!(
                    "derailment: {name} leaves the track at {speed:.0} km/h on track {track}"
                ));
                Some(time)
            });
            let resting = motion.is_at_rest();
            let Some(next) = *due else { continue };
            if time < next && !resting {
                continue;
            }
            *due = (!resting).then_some(time + 1.0);
            lines.push(format!(
                "derailment: {name} {} {:.1} m from where it left the rails, {:.1} m from the axis of the track, at {speed:.1} km/h, \
                 tipped {:.0} deg, roll {:.0} deg{}",
                if resting { "came to rest" } else { "off the track" },
                motion.travelled,
                off_axis(vehicle),
                motion.tipped().to_degrees(),
                motion.roll().to_degrees(),
                if motion.is_lying() { ", lying on its side" } else { "" }
            ));
        }
        lines.extend(self.overlap(simulation, time));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_look_as_those_of_the_original() {
        let mut log = String::new();
        line(&mut log, 12.5, &cell("autotest_seen", "rode_up_seen", [1.0, 0.0]));
        assert_eq!(
            log,
            "[   12.500 ]\t\tMemcell autotest_seen: [rode_up_seen] [1.00] [0.00]\n"
        );
        assert_eq!(crew(Decision::AddRear), "an AI driver takes cab B");
        assert_eq!((because(""), because("so")), (String::new(), ", so".to_owned()));
    }
}
