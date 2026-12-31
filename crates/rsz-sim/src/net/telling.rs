// SPDX-License-Identifier: MPL-2.0
//! What the machine which leads tells of its world after a frame.

use rsz_ai::service::Duty;
use rsz_ai::{Driver, Orders};
use rsz_core::MemCellId;
use rsz_events::Effect;
use rsz_net::bounded::List;
use rsz_net::channel::ChannelId;
use rsz_net::host::HostSession;
use rsz_net::message::{RadioSignal, WorldChange};
use rsz_net::radio::RadioKind;
use rsz_scenery::timetable::Timetable;

use super::host::HostBridge;
use super::parcel::{MOVEMENTS, OfVehicles, PARTS, write};
use crate::happening::Happening;
use crate::signals::DispatchNews;
use crate::sim::Simulation;

/// The memory cells are compared with what was told of them once in so many frames.
const CELLS_EVERY: u64 = 5;
/// How far the trains are along their timetables is compared with what was told of it once in so many frames.
const DUTIES_EVERY: u64 = 25;
/// Who serves the trains as conductors is said again once in so many frames, for who came since.
const CONDUCTORS_AGAIN: u64 = 500;
/// Cells in a message.
const MOST_CELLS: usize = 200;
/// Effects in a message.
const MOST_EFFECTS: usize = 100;

/// What was told last of who leads a train. The clocks among his duties run on without a word.
#[derive(Clone, Debug, PartialEq)]
pub struct ToldDuty {
    person: bool,
    timetable: Timetable,
    /// The next stop, and the first one shown.
    stops: (usize, usize),
    at_stop: bool,
    radio_channel: i32,
    /// The order in force, and the text of his job.
    order: (usize, Orders, String),
}

impl ToldDuty {
    fn of(driver: &Driver) -> Self {
        let (service, assignment) = (&driver.service, &driver.assignment);
        Self {
            person: driver.person,
            timetable: service.run.timetable.clone(),
            stops: (service.run.index, service.run.shown_from),
            at_stop: service.at_stop,
            radio_channel: service.radio_channel,
            order: (
                assignment.list.position(),
                assignment.list.current(),
                assignment.text.clone(),
            ),
        }
    }
}

impl HostBridge {
    pub(super) fn tell(&mut self, simulation: &mut Simulation, session: &mut HostSession, time: f64) {
        self.told.tell(simulation, session, time);
        for vehicle in std::mem::take(&mut self.told.rerailed) {
            session.tell(ChannelId::VEHICLES, write(&OfVehicles::Rerailed(vehicle)));
        }
        let effects = simulation
            .rail
            .told
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        for some in effects.chunks(MOST_EFFECTS) {
            let some: Vec<Effect> = some.to_vec();
            session.tell(ChannelId::EVENTS, write(&some));
        }
        let frame = simulation.frames();
        if frame.is_multiple_of(CELLS_EVERY) {
            self.tell_cells(simulation, session);
            self.tell_switches(simulation, session);
            self.tell_parts(simulation, session);
        }
        self.tell_movements(simulation, session);
        for change in simulation.wildlife.take_changes() {
            session.tell(ChannelId::ANIMALS, write(&change));
        }
        if session.wants_weather()
            && let Some(state) = simulation.sky.session_state()
        {
            session.keep_weather(state);
        }
        if frame.is_multiple_of(DUTIES_EVERY) {
            self.tell_duties(simulation, session);
            let seats = session.seats().iter().map(|seat| (seat.player, seat.vehicle));
            simulation.relieve_drivers(&seats.collect::<Vec<_>>());
        }
        self.tell_conductors(simulation, session);
        self.tell_dispatch(simulation, session);
        self.tell_happenings(simulation, session);
    }

    /// How far the trains are along their timetables, for whoever rides in one of them. Of those led by other machines as they told it.
    fn tell_duties(&mut self, simulation: &Simulation, session: &mut HostSession) {
        let drivers = &simulation.rail.drivers;
        self.duties.retain(|vehicle, _| {
            let is_led = drivers.get(*vehicle).is_some_and(|driver| driver.flags.primary);
            if !is_led {
                session.tell(ChannelId::VEHICLES, write(&OfVehicles::Duty(*vehicle, None)));
            }
            is_led
        });
        for driver in drivers.iter().filter(|driver| driver.flags.primary) {
            let run = &driver.service.run;
            let known = self.duties.get(&driver.vehicle);
            if known.is_none() && !driver.person && run.timetable.stops.is_empty() {
                // cars, and engines which wait
                continue;
            }
            let now = ToldDuty::of(driver);
            if known == Some(&now) {
                continue;
            }
            let mut duty = Duty {
                service: driver.service.clone(),
                assignment: driver.assignment.clone(),
                cab: 0,
            };
            if known.is_some_and(|known| known.timetable == now.timetable) {
                duty.service.run.timetable = Timetable {
                    train: run.name().to_owned(),
                    ..Timetable::default()
                };
            }
            let message = OfVehicles::Duty(driver.vehicle, Some(Box::new((driver.person, duty))));
            session.tell(ChannelId::VEHICLES, write(&message));
            self.duties.insert(driver.vehicle, now);
        }
    }

    /// Who serves which train, at once when that changes: a driver waits for the signal.
    fn tell_conductors(&mut self, simulation: &Simulation, session: &mut HostSession) {
        let now = simulation.drivers().conductors();
        let again = !now.is_empty() && simulation.frames().is_multiple_of(CONDUCTORS_AGAIN);
        if *now != *self.conductors || again {
            self.conductors = now.to_vec();
            let all = OfVehicles::Conductors(List::first(now.to_vec()));
            session.tell(ChannelId::VEHICLES, write(&all));
        }
    }

    /// The routes and the obstacles, as they change, and what became of a route.
    fn tell_dispatch(&mut self, simulation: &Simulation, session: &mut HostSession) {
        let mut tell = |news: DispatchNews| {
            session.tell(ChannelId::VEHICLES, write(&OfVehicles::Dispatch(Box::new(news))));
        };
        let now = simulation.dispatch();
        if self.dispatch.as_ref() != Some(now) {
            // nobody has anything to forget where there never was anything
            let known = self.dispatch.take();
            if known.is_none() && !now.is_empty() {
                tell(DispatchNews::Anew);
            }
            now.changes_since(&known.unwrap_or_default()).into_iter().for_each(&mut tell);
            self.dispatch = Some(now.clone());
        }
        for happening in &simulation.rail.out {
            if let Happening::Route { number, news } = happening {
                tell(DispatchNews::Told(*number, *news));
            }
        }
    }

    fn tell_happenings(&mut self, simulation: &mut Simulation, session: &mut HostSession) {
        let news = std::mem::take(&mut simulation.rail.out);
        self.heard.tell(simulation, session, &news);
        for happening in &news {
            match happening {
                Happening::WeatherAsked(command) => {
                    session.publish(WorldChange::Weather(command.clone()));
                }
                Happening::Removed(id) => {
                    if session.fleet().get(*id).is_some() {
                        session.tell(ChannelId::VEHICLES, write(&OfVehicles::Removed(*id)));
                        session.publish(WorldChange::Removed { vehicle: *id });
                    }
                }
                Happening::RadioStop { position } => {
                    // whatever channel a set is on
                    for channel in rsz_net::radio::CHANNELS {
                        session.send_radio_signal(channel, RadioKind::Cab, *position, RadioSignal::Stop);
                    }
                }
                Happening::OffRoad(id, _) => {
                    if simulation.rail.traffic.keeps(*id) {
                        session.tell(ChannelId::VEHICLES, write(&OfVehicles::Waits(*id)));
                    }
                }
                Happening::OnRoad {
                    vehicle,
                    track,
                    distance,
                    velocity,
                } => {
                    let message = OfVehicles::OnRoad {
                        vehicle: *vehicle,
                        track: *track,
                        distance: *distance,
                        velocity: *velocity,
                    };
                    session.tell(ChannelId::VEHICLES, write(&message));
                }
                Happening::Driver(telling) => {
                    let boards = match &telling.what {
                        rsz_ai::Told::Destination { station, train, .. } => {
                            Some((station.clone(), train.clone()))
                        }
                        rsz_ai::Told::DestinationOver => None,
                        _ => continue,
                    };
                    let message = OfVehicles::Destination(telling.by, boards);
                    session.tell(ChannelId::VEHICLES, write(&message));
                }
                _ => {}
            }
        }
        self.happenings.extend(news);
    }

    fn tell_cells(&mut self, simulation: &Simulation, session: &mut HostSession) {
        let mut news = Vec::new();
        for (number, known) in self.cells.iter_mut().enumerate() {
            let id = MemCellId::from(number);
            let now = simulation.events.cell(id);
            if known.as_ref() != now
                && let Some(now) = now
            {
                news.push((id, now.clone()));
                *known = Some(now.clone());
            }
        }
        for some in news.chunks(MOST_CELLS) {
            session.tell(ChannelId::CELLS, write(&some.to_vec()));
        }
    }

    fn tell_switches(&mut self, simulation: &Simulation, session: &mut HostSession) {
        for (track, known) in &mut self.switches {
            let now = simulation.network().state(*track).set;
            if now != *known {
                *known = now;
                session.publish(WorldChange::Switch {
                    track: *track,
                    position: now,
                });
            }
        }
    }

    fn tell_movements(&mut self, simulation: &Simulation, session: &mut HostSession) {
        for (model, state) in simulation.objects().states().iter() {
            let known = self.movements.get(model);
            if known.map_or(state.movement.is_empty(), |known| *known == state.movement) {
                continue;
            }
            self.movements.insert(*model, state.movement.clone());
            session.tell(MOVEMENTS, write(&(*model, &state.movement)));
        }
    }

    fn tell_parts(&mut self, simulation: &Simulation, session: &mut HostSession) {
        for (model, state) in simulation.objects().states().iter() {
            if state.parts.is_empty() {
                continue;
            }
            let is_moving = state.parts.iter().any(|part| part.moving);
            // once more after the last movement
            if !is_moving && self.parts.get(model) == Some(&false) {
                continue;
            }
            self.parts.insert(*model, is_moving);
            let place = simulation.content.places.models.get(model.index());
            let place = place.map(|place| place.transform.w_axis.truncate());
            session.show(PARTS, model.0, place, write(&state.parts));
        }
    }
}
