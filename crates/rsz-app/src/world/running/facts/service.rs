// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (timetable_panel::update, timetable_panel::stationColor, scenario_panel::update)
//! The timetable of a train with where it is along it, and what its driver is to do.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_ai::service::minutes_between;
use rsz_ai::told::{StationVisit, Visit};
use rsz_ai::{Driver, Orders};
use rsz_core::VehicleId;
use rsz_launcher_core::text::Message;
use rsz_scenery::Item;
use rsz_scenery::timetable::Timetable;
use rsz_sim::Simulation;
use rsz_vehicle_def::fiz::Couplings;

/// Slower than this a train stands, km/h, as the original has it for the colour of a station.
const STANDS: f64 = 1.0;
/// Faster than this it has left a stop, km/h, as the driving log has it.
const GOES: f64 = 2.0;

/// How the train is at the first station shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AtStation {
    /// On its way there.
    #[default]
    Coming,
    /// It stands at its stop.
    Standing,
    /// Passengers get on and off, or a load is moved.
    Exchanging,
    /// All is done there and the time has come: it may leave.
    MayLeave,
}

/// When the train really was at a stop, seconds of the day.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RealTimes {
    /// It came to a stand.
    pub arrived: Option<f64>,
    /// It moved again.
    pub departed: Option<f64>,
}

/// When all trains were at their stops, by the name of the train and the row of its timetable from 1.
#[derive(Clone, Debug, Default)]
pub struct Visits {
    times: BTreeMap<(String, usize), RealTimes>,
    /// Those which stand at one now, by the vehicle of the driver.
    standing: BTreeMap<VehicleId, (String, usize)>,
}

impl Visits {
    /// A driver told that his train came to a stop.
    pub fn arrived(&mut self, simulation: &Simulation, by: VehicleId, visit: &Visit) {
        if visit.kind != StationVisit::Stopped {
            return;
        }
        let Some(driver) = simulation.driver(by) else {
            return;
        };
        let key = (driver.service.run.name().to_owned(), visit.row);
        let now = simulation.sky().world().clock().seconds();
        let times = self.times.entry(key.clone()).or_default();
        times.arrived = times.arrived.or(Some(now));
        self.standing.insert(by, key);
    }

    /// Notes those which moved on.
    pub fn follow(&mut self, simulation: &Simulation) {
        let times = &mut self.times;
        let now = simulation.sky().world().clock().seconds();
        self.standing.retain(|vehicle, key| {
            let Some(seen) = simulation.view().vehicle(*vehicle) else {
                return false;
            };
            if seen.velocity().abs() * 3.6 <= GOES {
                return true;
            }
            if let Some(times) = times.get_mut(key) {
                times.departed = Some(now);
            }
            false
        });
    }
}

/// The timetable and the task of a train.
#[derive(Clone, Debug, PartialEq)]
pub struct ServiceFacts {
    /// The vehicle of the driver.
    pub vehicle: VehicleId,
    /// Its name.
    pub name: String,
    /// The timetable, moved by the hours of the scenery. One without stops for a train which has none.
    pub timetable: Arc<Timetable>,
    /// The first stop still shown, by its place in the list.
    pub shown_from: usize,
    /// The stop the train makes for or stands at, by its place; as many as there are when it is over.
    pub next: usize,
    /// How it is at the first one shown.
    pub at: AtStation,
    /// How many minutes it is late, negative when it is early. Nothing without a timetable.
    pub late: Option<f64>,
    /// When it really was at each stop.
    pub real: Vec<RealTimes>,
    /// What the engine pulls, tonnes: all but the vehicles which drive.
    pub mass: f64,
    /// The length of the whole train, metres.
    pub length: f64,
    /// How many vehicles.
    pub vehicles: u32,
    /// The highest speed all of it may go at, km/h.
    pub max_speed: f64,
    /// The channel of the radio to be on.
    pub radio_channel: i32,
    /// It runs on rails.
    pub is_train: bool,
    /// What the author of the scenario wants of the player.
    pub task: Option<Message>,
    /// What is to be done now, and after that.
    pub orders: Vec<Message>,
}

/// The name of an order.
fn order(orders: Orders, driver: &Driver) -> Option<Message> {
    let text = rsz_ai::texts::find(orders.text_key(driver.assignment.keep_vehicles.is_some()))?;
    Some(Message {
        key: text.key.to_owned(),
        pl: text.polish.to_owned(),
        en: text.english.to_owned(),
    })
}

fn orders(driver: &Driver) -> Vec<Message> {
    let list = &driver.assignment.list;
    let mut all = Vec::new();
    for place in list.position()..list.all().len().max(list.position() + 1) {
        let next = order(list.get(place), driver);
        if next.is_some() && next.as_ref() != all.last() {
            all.extend(next);
        }
    }
    all
}

/// What the scenario says of the trainset one of these vehicles is of: its `assignment`, or else the description for the menu.
fn task(simulation: &Simulation, train: &[VehicleId]) -> Option<Message> {
    let content = simulation.content();
    let names: Vec<&str> = train
        .iter()
        .filter_map(|id| Some(simulation.vehicles().vehicle(*id)?.name()))
        .collect();
    let has = |set: &rsz_scenery::Trainset| {
        let mut own = set
            .vehicles
            .iter()
            .filter_map(|vehicle| vehicle.node.name.as_deref());
        own.any(|name| names.iter().any(|known| known.eq_ignore_ascii_case(name)))
    };
    let sets = content.trains.iter().filter_map(|item| match item {
        Item::Trainset(set) => Some(&**set),
        _ => None,
    });
    let set = sets.into_iter().find(|set| has(set));
    if let Some(set) = set.filter(|set| !set.assignments.is_empty()) {
        let of = |language: &str| {
            let own = |text: &&rsz_scenery::Assignment| text.language.eq_ignore_ascii_case(language);
            let text = set.assignments.iter().find(own);
            text.or(set.assignments.first())
                .map(|text| text.text.clone())
                .unwrap_or_default()
        };
        return Some(Message {
            key: String::new(),
            pl: of("pl"),
            en: of("en"),
        });
    }
    let described = content.header.trainsets.iter().find(|set| has(set))?;
    // one in each language as a rule, line by line, and nothing says which is which
    let texts: Vec<String> = content
        .header
        .marks
        .iter()
        .filter(|mark| mark.letter == 'o' && (described.lines.0..=described.lines.1).contains(&mark.line))
        .map(|mark| mark.text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect();
    let of = |polish| in_language(&texts, polish).join("\n");
    (!texts.is_empty()).then(|| Message {
        key: String::new(),
        pl: of(true),
        en: of(false),
    })
}

/// Which of the paragraphs of a description are in a language. The files don't say: Polish letters and words tell.
fn in_language(description: &[String], polish: bool) -> Vec<&str> {
    let is_polish = |text: &str| {
        const WORDS: [&str; 8] = [
            " się ", " na ", " do ", " jest ", " nie ", " po ", " przez ", " oraz ",
        ];
        text.contains(|letter| "ąćęłńśźżĄĆĘŁŃŚŹŻ".contains(letter))
            || WORDS.iter().any(|word| text.contains(word))
    };
    let own: Vec<&str> = description
        .iter()
        .map(String::as_str)
        .filter(|text| !text.trim().is_empty() && is_polish(text) == polish)
        .collect();
    if own.is_empty() {
        description.iter().map(String::as_str).collect()
    } else {
        own
    }
}

/// What the original shows as the weight of the train: without the driver's vehicle and what is one with it, but for multiple units.
fn pulled(simulation: &Simulation, driver: &Driver) -> f64 {
    let fleet = simulation.vehicles().fleet();
    let Some(own) = fleet.vehicle(driver.vehicle) else {
        return 0.0;
    };
    let mut mass = driver.train.mass;
    if !own.definition().is_multiple_unit() {
        let unit = simulation
            .vehicles()
            .train(driver.vehicle, rsz_core::End::Front, Couplings::PERMANENT);
        mass -= unit
            .iter()
            .filter_map(|(id, _)| Some(fleet.vehicle(*id)?.state.body.mass.total))
            .sum::<f64>();
    }
    (mass / 1000.0).max(0.0).round()
}

/// How late the train is, minutes. On its way it is as late as it left the last station, and past the time of the next one at least
/// so much; at a station it is late once its time to leave has gone by. `left` is when it left which stop.
fn lateness(driver: &Driver, second_of_day: f64, at: AtStation, real: &[RealTimes]) -> Option<f64> {
    let run = &driver.service.run;
    if run.count() == 0 || run.index > run.count() {
        return None;
    }
    let (hour, minute) = ((second_of_day / 3600.0).floor(), second_of_day / 60.0 % 60.0);
    let since = |time| -minutes_between(hour, minute, time);
    let left = |place: usize| {
        let planned = run.stop(place)?.departure?.minutes();
        let was = real.get(place.checked_sub(1)?)?.departed? / 60.0;
        Some((was - planned + 720.0).rem_euclid(1440.0) - 720.0)
    };
    // nobody is early for having come early to a station it waited at
    let mut late = run
        .index
        .checked_sub(1)
        .and_then(left)
        .unwrap_or_else(|| (-run.latency()).max(0.0));
    if at == AtStation::Coming {
        let next = run.current()?;
        if let Some(time) = next.arrival.or(next.departure) {
            late = late.max(since(Some(time)));
        }
    } else if let Some(stop) = run.stop(run.shown_from)
        && let Some(time) = stop.departure
        && run.shown_from < run.count()
    {
        // still there after its time
        late = since(Some(time)).max(0.0);
    }
    // to the tenth, or it would change with every look
    Some((late * 10.0).round() / 10.0)
}

fn at_station(simulation: &Simulation, driver: &Driver, second_of_day: f64) -> AtStation {
    let run = &driver.service.run;
    let Some(stop) = run.stop(run.shown_from) else {
        return AtStation::Coming;
    };
    if simulation.vehicles().train_exchange_time(driver.vehicle) > 0.0 {
        return AtStation::Exchanging;
    }
    let speed = simulation.view().vehicle(driver.vehicle);
    let stands = speed.is_some_and(|seen| seen.velocity().abs() * 3.6 < STANDS);
    if run.shown_from < run.index {
        let (hour, minute) = ((second_of_day / 3600.0).floor(), second_of_day / 60.0 % 60.0);
        let due = stop
            .departure
            .is_none_or(|time| minutes_between(hour, minute, Some(time)) <= 0.0);
        if stop.arrival.is_none() || stop.technical || due {
            return AtStation::MayLeave;
        }
    }
    if driver.service.at_stop && stands {
        AtStation::Standing
    } else {
        AtStation::Coming
    }
}

/// The facts for the train a vehicle is in. `visits` are the times of the trains at their stops, `before` the facts of the last look.
pub fn service(
    simulation: &Simulation,
    vehicle: VehicleId,
    visits: &Visits,
    before: Option<&ServiceFacts>,
) -> Option<ServiceFacts> {
    let world = simulation.vehicles();
    let driver = world
        .driver_in_charge(vehicle)
        .and_then(|leader| simulation.driver(leader))
        .or_else(|| simulation.driver(vehicle))?;
    let run = &driver.service.run;
    let second_of_day = simulation.sky().world().clock().seconds();
    let at = at_station(simulation, driver, second_of_day);
    let known = before.filter(|before| *before.timetable == run.timetable);
    let timetable = known.map_or_else(
        || Arc::new(run.timetable.clone()),
        |before| Arc::clone(&before.timetable),
    );
    let real: Vec<RealTimes> = (1..=timetable.stops.len())
        .map(|row| {
            let row = (run.name().to_owned(), row);
            visits.times.get(&row).copied().unwrap_or_default()
        })
        .collect();
    let task = match before.filter(|before| before.vehicle == driver.vehicle) {
        Some(before) => before.task.clone(),
        None => task(simulation, &super::train_of(simulation, driver.vehicle)),
    };
    Some(ServiceFacts {
        vehicle: driver.vehicle,
        name: world
            .vehicle(driver.vehicle)
            .map_or_else(String::new, |vehicle| vehicle.name().to_uppercase()),
        shown_from: run.shown_from.saturating_sub(1),
        next: run.index.saturating_sub(1),
        at,
        late: lateness(driver, second_of_day, at, &real),
        real,
        mass: pulled(simulation, driver),
        length: driver.train.length.round(),
        vehicles: driver.train.vehicles,
        max_speed: driver.train.max_speed,
        radio_channel: driver.service.radio_channel,
        is_train: world
            .vehicle(driver.vehicle)
            .is_some_and(|vehicle| vehicle.is_rail()),
        task,
        orders: orders(driver),
        timetable,
    })
}

#[cfg(test)]
mod tests {
    use super::in_language;

    #[test]
    fn a_description_is_shown_in_the_language_of_the_player() {
        let description = ["Pociąg odjeżdża o 10:15.", "The train leaves at 10:15.", ""].map(str::to_owned);
        assert_eq!(in_language(&description, true), ["Pociąg odjeżdża o 10:15."]);
        assert_eq!(in_language(&description, false), ["The train leaves at 10:15."]);
        let only = ["Jazda po torach".to_owned()];
        assert_eq!(
            in_language(&only, false).len(),
            1,
            "better the other language than none"
        );
    }
}
