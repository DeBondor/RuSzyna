// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp (dynobj_getcabs to dynobj_getcoupler, dynobj_settimetable), vehicle/ai/orders.cpp (PutTimetableText)
//! The vehicles and their drivers.

use rsz_ai::Drivers;
use rsz_core::{End, VehicleId};
use rsz_events::crew::Place;
use rsz_events::{Contents, Effect, Events, World};
use rsz_physics::definition::VehicleDefinition;
use rsz_scenery::timetable::Timetable;
use rsz_script::CellValues;
use rsz_script::request::{Kind, Reply, Request, Seat, Told};
use rsz_text::{Diagnostics, MemoryFiles};
use rsz_vehicle::world::WorldVehicle;
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use super::{Asked, done, one, vehicle};
use crate::sim::railway::Railway;

/// The longest timetable of a script \[bytes\].
const LONGEST_TIMETABLE: usize = 1 << 17;
/// The times of a timetable are moved by a day at most \[min\].
const MOST_MINUTES: f64 = 1440.0;
/// Metres per second to km/h.
const KMH: f64 = 3.6;

/// Reads a timetable given as a text. The error says what the original does.
fn read(text: &str) -> Result<Timetable, String> {
    if text.len() > LONGEST_TIMETABLE {
        return Err(format!("the timetable is longer than {LONGEST_TIMETABLE} bytes"));
    }
    let mut files = MemoryFiles::default();
    files.insert("scenery/given.txt", text);
    Timetable::load(&files, "given", &Diagnostics::default()).map_err(|unread| {
        let (code, stops) = (unread.fault.code(), unread.read.stops.len());
        format!("the timetable can't be read: error {code} in position {stops}")
    })
}

impl Railway {
    /// The driver in a vehicle goes by this timetable from now on. An error says why they don't, and they keep the one they have.
    pub(crate) fn give_timetable(
        &mut self,
        events: &mut Events,
        vehicle: VehicleId,
        text: &str,
        speed: f64,
        minutes: i32,
    ) -> Result<(), String> {
        let timetable = read(text)?;
        let timetable = timetable.moved(minutes + (self.content.hours_later * 60.0).round() as i32);
        let given = self.with_drivers(events, |drivers: &mut Drivers, around| {
            drivers.give_timetable(around, vehicle, &timetable, speed)
        });
        given
            .then_some(())
            .ok_or_else(|| "the vehicle has no driver".to_owned())
    }

    /// What is done to a vehicle right now is told where another machine moves it, which does it instead.
    fn tell_mover(&mut self, vehicle: VehicleId, effect: impl FnOnce() -> Effect) {
        if self.moves_elsewhere(vehicle)
            && let Some(told) = &mut self.told
        {
            told.push(effect());
        }
    }

    /// A command a script gives to the driver of a vehicle, or to the vehicle where nobody drives, at once.
    pub(crate) fn command_at_once(&mut self, events: &mut Events, vehicle: VehicleId, command: Contents) {
        let Some(known) = self.vehicles.vehicle(vehicle) else {
            return;
        };
        let position = known.state.frame.position;
        self.command_driver(events, vehicle, &command, position);
        self.tell_mover(vehicle, || Effect::DriverCommand {
            vehicle,
            command,
            position,
        });
    }
}

fn engine_word(kind: EngineKind) -> &'static str {
    match kind {
        EngineKind::None => "None",
        EngineKind::ElectricSeriesMotor => "ElectricSeriesMotor",
        EngineKind::DieselEngine => "DieselEngine",
        EngineKind::SteamEngine => "SteamEngine",
        EngineKind::WheelsDriven => "WheelsDriven",
        EngineKind::Dumb => "Dumb",
        EngineKind::DieselElectric => "DieselElectric",
        EngineKind::ElectricInductionMotor => "ElectricInductionMotor",
        EngineKind::Main => "Main",
    }
}

impl Asked<'_> {
    fn known(&self, id: VehicleId) -> Result<(&WorldVehicle, &VehicleDefinition), String> {
        let known = self.rail.vehicles.vehicle(id).ok_or("the vehicle is gone")?;
        Ok((known, &known.stock.definition))
    }

    fn length(&self, id: VehicleId) -> Reply {
        let (_, definition) = self.known(id)?;
        let body = self
            .rail
            .vehicles
            .fleet()
            .vehicle(id)
            .ok_or("the vehicle is gone")?;
        let adapters = End::BOTH.map(|end| {
            let adapter = &body.state.couplers[end].adapter;
            adapter.as_ref().map_or(0.0, |adapter| adapter.length)
        });
        one(definition.length() + adapters[0] + adapters[1])
    }

    fn cabs(&self, id: VehicleId) -> Reply {
        let (known, _) = self.known(id)?;
        let cabs = &known.stock.mmd.cabs;
        let body = self.rail.vehicles.fleet().vehicle(id);
        let sits = body.map_or(0, |body| body.state.cab.occupied);
        let end = match (known.state.crew.is_some(), sits) {
            (true, 1) => Told::Number(0.0),
            (true, -1) => Told::Number(1.0),
            _ => Told::Nil,
        };
        Ok(vec![cabs.front.is_some().into(), cabs.rear.is_some().into(), end])
    }

    fn coupled(&self, id: VehicleId, end: End) -> Reply {
        let Some(joint) = self.rail.vehicles.joined(id, end, Couplings(u16::MAX.into())) else {
            return done();
        };
        let body = self
            .rail
            .vehicles
            .fleet()
            .vehicle(id)
            .ok_or("the vehicle is gone")?;
        let couplings = body.state.couplers[end].couplings;
        Ok(vec![
            vehicle(joint.vehicle),
            (joint.end.index() as f64).into(),
            f64::from(couplings.0).into(),
        ])
    }

    fn load(&self, id: VehicleId) -> Reply {
        let facts = self.rail.vehicles.facts(id).ok_or("the vehicle is gone")?;
        let kind = Some(facts.load).filter(|load| !load.is_empty());
        Ok(vec![
            kind.into(),
            f64::from(facts.load_amount).into(),
            f64::from(facts.load_limit).into(),
        ])
    }

    fn driver_facts(&self, id: VehicleId) -> Reply {
        let Some((facts, driver)) = self.rail.train(id).zip(self.rail.drivers.get(id)) else {
            return one(Told::Nil);
        };
        let station = |name: &str| Told::from(Some(name).filter(|name| *name != "none"));
        one(Told::table([
            ("name", (&*facts.name).into()),
            ("by_player", driver.person.into()),
            ("stations_left", f64::from(facts.stations_left).into()),
            ("next_station", station(&facts.next_station)),
            ("stops_next", facts.stops_next.into()),
            ("station_after_next", station(&facts.station_after_next)),
            ("stops_after_next", facts.stops_after_next.into()),
            ("brake_release", facts.brake_release.into()),
            (
                "obstacle",
                Some(facts.obstacle).filter(|metres| *metres >= 0.0).into(),
            ),
        ]))
    }

    fn order(&mut self, id: VehicleId, command: &CellValues, place: Option<rsz_core::glam::DVec3>) -> Reply {
        let (known, _) = self.known(id)?;
        let place = place.unwrap_or(known.state.frame.position);
        let contents = Contents::new(command.text.as_str(), [command.value1, command.value2]);
        Events::put_command(self.rail, contents, place, Some(id));
        done()
    }

    fn seat(&mut self, id: VehicleId, seat: Seat) -> Reply {
        let request = rsz_events::crew::Request {
            vehicle: None,
            place: Some(match seat {
                Seat::Front => Place::Front,
                Seat::Rear => Place::Rear,
                Seat::Nowhere => Place::Nowhere,
            }),
            flags: 0,
        };
        let activator = Some(id);
        self.rail.apply(Effect::Crew { request, activator });
        done()
    }

    fn timetable(&mut self, id: VehicleId, text: &str, speed: f64, minutes: f64) -> Reply {
        let refused = |why: String| Ok(vec![Told::Nil, why.into()]);
        if !self.rail.has_driver(id) {
            return refused("the vehicle has no driver".into());
        }
        if !speed.is_finite() {
            return refused("bad speed".into());
        }
        if minutes.is_nan() || minutes.abs() > MOST_MINUTES {
            return refused("bad shift".into());
        }
        let minutes = (minutes + 0.5).floor() as i32;
        let given = if self.rail.moves_elsewhere(id) {
            // the machine with the train does it; whether it can be read is known here
            read(text).map(|_| ())
        } else {
            self.rail.give_timetable(self.events, id, text, speed, minutes)
        };
        if let Err(why) = given {
            return refused(why);
        }
        self.rail.tell_mover(id, || Effect::Timetable {
            vehicle: id,
            text: text.to_owned(),
            speed,
            minutes,
        });
        one(true)
    }

    fn departure(&self, id: VehicleId) -> Reply {
        let clock = self.rail.outlook.clock;
        let driver = self.rail.drivers.get(id);
        one(driver.map(|_| {
            self.rail
                .drivers
                .seconds_until_departure(id, clock.hour, clock.minutes())
        }))
    }

    /// Answers what is about vehicles and their drivers.
    pub(super) fn of_vehicles(&mut self, request: &Request) -> Reply {
        let vehicles = &self.rail.vehicles;
        match request {
            Request::Vehicles => {
                let all = vehicles.vehicles().map(|known| vehicle(known.id()));
                Ok(vec![Told::List(all.collect())])
            }
            Request::VehicleType(id) => one(self.known(*id)?.0.stock.type_name.as_str()),
            Request::VehicleLength(id) => self.length(*id),
            Request::VehicleEngine(id) => one(engine_word(self.known(*id)?.1.engine())),
            Request::VehicleSpeed(id) => {
                let body = vehicles.fleet().vehicle(*id).ok_or("the vehicle is gone")?;
                one(body.state.body.velocity.abs() * KMH)
            }
            Request::VehicleCabs(id) => self.cabs(*id),
            Request::VehicleCoupled(id, end) => self.coupled(*id, *end),
            Request::VehicleTrain(id) => {
                let train = vehicles.train(*id, End::Front, Couplings::COUPLER);
                Ok(vec![Told::List(
                    train.into_iter().map(|(id, _)| vehicle(id)).collect(),
                )])
            }
            Request::VehicleTrack(id) => {
                let track = self.known(*id)?.0.track();
                one(track.map_or(Told::Nil, |track| Told::Object(Kind::Track, track.0)))
            }
            Request::VehicleLoad(id) => self.load(*id),
            Request::VehiclePower(id) => one(vehicles.facts(*id).map(|facts| facts.power)),
            Request::VehicleDestination(id) => {
                let sign = &self.known(*id)?.0.state.destination;
                Ok(vec![sign.station.as_str().into(), sign.train.as_str().into()])
            }
            Request::VehicleDirection(id) => {
                let facts = vehicles.facts(*id);
                one(facts.map(|facts| if facts.along { 1.0 } else { -1.0 }))
            }
            Request::VehicleDriver(id) => one(vehicles.driver_in_charge(*id).map_or(Told::Nil, vehicle)),
            Request::VehicleHasPlayer(id) => {
                let crew = self.known(*id)?.0.state.crew.as_ref();
                one(self.rail.manned.contains(id) || crew.is_some_and(|crew| crew.person))
            }
            Request::Order(id, command, place) => self.order(*id, command, *place),
            Request::Crew(id, seat) => self.seat(*id, *seat),
            Request::Timetable {
                vehicle,
                text,
                speed,
                minutes,
            } => self.timetable(*vehicle, text, *speed, *minutes),
            Request::DriverFacts(id) => self.driver_facts(*id),
            Request::Departure(id) => self.departure(*id),
            other => Err(format!("the simulation has no answer to {other:?}")),
        }
    }
}
