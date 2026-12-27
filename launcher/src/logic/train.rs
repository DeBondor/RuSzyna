// SPDX-License-Identifier: MPL-2.0
//! Building a train: which cars move together, how large they are drawn, and what there is to say about them.

use std::ops::Range;

use rsz_launcher_core::launcher::TrainView;
use rsz_launcher_core::library::{VehicleKind, VehicleQuery, VehicleSeries};
use rsz_launcher_core::text::{Level, Message};
use rsz_launcher_core::train::{Car, Crew, Joint, units};

/// The length a vehicle is drawn with when nobody knows it, m.
const USUAL_LENGTH: f64 = 15.0;
/// The smallest scale of the train, pixels for a metre: one can still take hold of a car.
const LEAST: f32 = 9.0;
/// So many vehicles are asked for at once.
pub const PAGE: usize = 60;

/// The run of cars which one can't part, as those of a multiple unit, around a place.
pub fn unit_at(cars: &[Car], place: usize) -> Range<usize> {
    units(cars)
        .into_iter()
        .find(|unit| unit.contains(&place))
        .unwrap_or(place..place + 1)
}

/// The gap nearest to the one before the car at `to` which parts no unit; the number of the cars is the end.
pub fn beside_units(cars: &[Car], to: usize) -> usize {
    match cars.get(to).map(|_| unit_at(cars, to)) {
        Some(unit) if to > unit.start => {
            if to - unit.start > unit.len() / 2 {
                unit.end
            } else {
                unit.start
            }
        }
        _ => to,
    }
}

/// Moves the car at `from`, with all it can't be parted from, before the car at `to`; the number of the cars is the end. Gives
/// the place it has then, or nothing if it stays where it is.
pub fn move_car(cars: &mut Vec<Car>, from: usize, to: usize) -> Option<usize> {
    if from >= cars.len() || to > cars.len() {
        return None;
    }
    let unit = unit_at(cars, from);
    // between two cars of a unit there is no place: it goes before or behind it, whichever is nearer
    let to = beside_units(cars, to);
    if (unit.start..=unit.end).contains(&to) {
        return None;
    }
    let moved: Vec<Car> = cars.drain(unit.clone()).collect();
    let to = if to > unit.start { to - unit.len() } else { to };
    cars.splice(to..to, moved);
    Some(to + (from - unit.start))
}

/// Moves the unit at a place by one unit to the front or the rear.
pub fn shift_car(cars: &mut Vec<Car>, place: usize, to_the_rear: bool) -> Option<usize> {
    let unit = unit_at(cars, place);
    let to = if to_the_rear {
        (unit.end < cars.len()).then(|| unit_at(cars, unit.end).end)?
    } else {
        unit.start
            .checked_sub(1)
            .map(|before| unit_at(cars, before).start)?
    };
    move_car(cars, place, to)
}

/// Takes out the car at a place with all it can't be parted from.
pub fn remove_car(cars: &mut Vec<Car>, place: usize) {
    if place < cars.len() {
        cars.drain(unit_at(cars, place));
    }
}

/// The lengths of the cars, m.
pub fn lengths(view: &TrainView) -> Vec<f64> {
    let known = |place: usize| view.report.cars.get(place).map(|car| car.length);
    (0..view.cars.len())
        .map(|place| {
            known(place)
                .filter(|length| *length > 0.5)
                .unwrap_or(USUAL_LENGTH)
        })
        .collect()
}

/// How many pixels a metre has, so that the train fills this width if it can, and `most` at the most.
pub fn scale(lengths: &[f64], width: f32, most: f32) -> f32 {
    let total: f64 = lengths.iter().sum();
    if total <= 0.0 {
        return most;
    }
    ((f64::from(width) / total) as f32).clamp(LEAST, most.max(LEAST))
}

/// Before which car something comes which is held over the train, so many metres behind its front.
pub fn place_at(lengths: &[f64], metres: f64) -> usize {
    let mut front = 0.0;
    for (place, length) in lengths.iter().enumerate() {
        if metres < front + length / 2.0 {
            return place;
        }
        front += length;
    }
    lengths.len()
}

/// Where the front of each car stands behind the front of the train, in metres. Those which are `lifted` leave no gap where they were, and
/// where something would go there is one of its length.
pub fn stand(lengths: &[f64], lifted: Range<usize>, gap: Option<(usize, f64)>) -> Vec<f64> {
    let mut front = 0.0;
    lengths
        .iter()
        .enumerate()
        .map(|(place, length)| {
            if let Some((_, room)) = gap.filter(|(at, _)| *at == place) {
                front += room;
            }
            let at = front;
            if !lifted.contains(&place) {
                front += length;
            }
            at
        })
        .collect()
}

/// Puts a part of a joint on or takes it off, as the brake pipe. What isn't possible stays off.
pub fn toggle_coupling(cars: &mut [Car], place: usize, bit: u32, joint: &Joint) {
    if let Some(car) = cars.get_mut(place) {
        if car.coupling & bit != 0 {
            car.coupling &= !bit;
        } else {
            car.coupling |= bit & joint.possible;
        }
    }
}

/// Whom something is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    /// The whole train.
    Train,
    /// The car at this place.
    Car(usize),
    /// The joint behind the car at this place.
    Joint(usize),
}

/// All there is to say, the worst first.
pub fn notices(view: &TrainView) -> Vec<(Level, About, &Message)> {
    let report = &view.report;
    let train = report.notices.iter().map(|notice| (About::Train, notice));
    let cars = report.cars.iter().enumerate();
    let cars =
        cars.flat_map(|(place, car)| car.notices.iter().map(move |notice| (About::Car(place), notice)));
    let joints = report.joints.iter().enumerate();
    let joints = joints.flat_map(|(place, joint)| {
        joint
            .notices
            .iter()
            .map(move |notice| (About::Joint(place), notice))
    });
    let all = train.chain(joints).chain(cars);
    let mut all: Vec<_> = all
        .map(|(about, notice)| (notice.level, about, &notice.message))
        .collect();
    all.sort_by_key(|(level, ..)| std::cmp::Reverse(*level));
    all
}

/// The worst about a car.
pub fn worst_of_car(view: &TrainView, place: usize) -> Option<Level> {
    let notices = &view.report.cars.get(place)?.notices;
    notices.iter().map(|notice| notice.level).max()
}

/// The worst about a joint.
pub fn worst_of_joint(view: &TrainView, place: usize) -> Option<Level> {
    let notices = &view.report.joints.get(place)?.notices;
    notices.iter().map(|notice| notice.level).max()
}

/// Who may be in a car, as it is offered.
pub const CREWS: [Crew; 4] = [Crew::Front, Crew::Rear, Crew::Passenger, Crew::Nobody];

/// The groups vehicles are looked for in. Each has the kinds of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shelf {
    /// Electric locomotives.
    #[default]
    Electric,
    /// Diesel locomotives.
    Diesel,
    /// Steam locomotives.
    Steam,
    /// Multiple units and railcars.
    Units,
    /// Coaches for people.
    Coaches,
    /// Wagons for goods.
    Wagons,
    /// Those for works on the line, trams and the rest.
    Others,
}

impl Shelf {
    /// All of them, as they are offered.
    pub const ALL: [Self; 7] = [
        Self::Electric,
        Self::Diesel,
        Self::Steam,
        Self::Units,
        Self::Coaches,
        Self::Wagons,
        Self::Others,
    ];

    /// Where a kind of vehicle is found.
    pub fn of(kind: VehicleKind) -> Self {
        use VehicleKind as K;
        match kind {
            K::ElectricLocomotive => Self::Electric,
            K::DieselLocomotive => Self::Diesel,
            K::SteamLocomotive => Self::Steam,
            K::ElectricMultipleUnit | K::Railcar => Self::Units,
            K::Coach => Self::Coaches,
            K::Carriage => Self::Wagons,
            _ => Self::Others,
        }
    }

    /// The series on it.
    pub fn series(self, all: &[VehicleSeries]) -> impl Iterator<Item = &VehicleSeries> {
        all.iter().filter(move |series| Self::of(series.kind) == self)
    }
}

/// The question for vehicles which go by rail: those of a series, or all which fit what was typed.
pub fn query(search: &str, series: Option<&VehicleSeries>, skip: usize) -> VehicleQuery {
    VehicleQuery {
        search: search.trim().to_owned(),
        kinds: series.map(|series| series.kind).into_iter().collect(),
        series: series.map(|series| series.name.clone()),
        on_rails: true,
        skip,
        limit: PAGE,
        ..VehicleQuery::default()
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::text::Notice;
    use rsz_launcher_core::train::{CarReport, Coupling};

    use super::*;

    fn cars(names: &str) -> Vec<Car> {
        // a letter is a car; one in upper case can't be parted from the next
        let car = |letter: char| Car {
            name: letter.to_lowercase().collect(),
            coupling: if letter.is_uppercase() {
                Coupling::COUPLER | Coupling::PERMANENT
            } else {
                Coupling::COUPLER
            },
            ..Car::default()
        };
        names.chars().map(car).collect()
    }

    fn names(cars: &[Car]) -> String {
        cars.iter().map(|car| car.name.as_str()).collect()
    }

    #[test]
    fn the_nearest_joint_takes_a_car() {
        let lengths = [10.0, 20.0, 10.0];
        for (metres, place) in [
            (-5.0, 0),
            (4.0, 0),
            (6.0, 1),
            (19.0, 1),
            (21.0, 2),
            (34.0, 2),
            (36.0, 3),
            (90.0, 3),
        ] {
            assert_eq!(place_at(&lengths, metres), place, "{metres} m");
        }
        assert_eq!(place_at(&[], 3.0), 0);
    }

    #[test]
    fn cars_move() {
        for (from, to, expected, place) in [
            (0, 3, "bcad", Some(2)),
            (3, 0, "dabc", Some(0)),
            (0, 4, "bcda", Some(3)),
            (1, 1, "abcd", None),
            (1, 2, "abcd", None),
            (9, 0, "abcd", None),
            (0, 9, "abcd", None),
        ] {
            let mut train = cars("abcd");
            assert_eq!(move_car(&mut train, from, to), place, "{from} to {to}");
            assert_eq!(names(&train), expected, "{from} to {to}");
        }
    }

    #[test]
    fn what_belongs_together_stays_together() {
        let mut train = cars("aBCde");
        assert_eq!(unit_at(&train, 2), 1..4);
        assert_eq!(move_car(&mut train, 2, 5), Some(3));
        assert_eq!(names(&train), "aebcd");

        // nothing goes in between
        let mut train = cars("aBCde");
        assert_eq!(move_car(&mut train, 0, 2), None);
        assert_eq!(names(&train), "abcde");
        assert_eq!(move_car(&mut train, 0, 3), Some(3));
        assert_eq!(names(&train), "bcdae");

        remove_car(&mut train, 1);
        assert_eq!(names(&train), "ae");
        remove_car(&mut train, 7);
        assert_eq!(names(&train), "ae");
    }

    #[test]
    fn cars_shift_by_one() {
        let mut train = cars("aBcd");
        assert_eq!(shift_car(&mut train, 0, true), Some(2));
        assert_eq!(names(&train), "bcad");
        assert_eq!(shift_car(&mut train, 3, false), Some(2));
        assert_eq!(names(&train), "bcda");
        assert_eq!(shift_car(&mut train, 0, false), None);
        assert_eq!(shift_car(&mut train, 3, true), None);
        assert_eq!(names(&train), "bcda");
    }

    #[test]
    fn a_train_fills_its_place() {
        let mut view = TrainView {
            cars: cars("abc"),
            ..TrainView::default()
        };
        view.report.cars = vec![
            CarReport {
                length: 20.0,
                ..CarReport::default()
            };
            2
        ];
        assert_eq!(lengths(&view), [20.0, 20.0, USUAL_LENGTH]);
        assert_eq!(scale(&[50.0, 50.0], 1000.0, 24.0), 10.0);
        assert_eq!(scale(&[10.0], 1000.0, 24.0), 24.0);
        assert_eq!(scale(&[900.0], 100.0, 24.0), LEAST);
        assert_eq!(scale(&[], 100.0, 24.0), 24.0);
    }

    #[test]
    fn the_others_make_room_and_close_up() {
        let lengths = [10.0, 20.0, 30.0];
        assert_eq!(stand(&lengths, 0..0, None), [0.0, 10.0, 30.0]);
        // the second one is in the hand, and would go to the end
        assert_eq!(stand(&lengths, 1..2, None), [0.0, 10.0, 10.0]);
        assert_eq!(stand(&lengths, 0..0, Some((1, 5.0))), [0.0, 15.0, 35.0]);
        assert_eq!(stand(&lengths, 2..3, Some((0, 30.0))), [30.0, 40.0, 60.0]);
        assert_eq!(stand(&[], 0..0, Some((0, 5.0))), [0.0; 0]);
    }

    #[test]
    fn couplings_are_put_on_and_off() {
        let mut train = cars("ab");
        let joint = Joint {
            possible: Coupling::COUPLER | Coupling::BRAKE_PIPE,
            ..Joint::default()
        };
        toggle_coupling(&mut train, 0, Coupling::BRAKE_PIPE, &joint);
        assert_eq!(train[0].coupling, 3);
        toggle_coupling(&mut train, 0, Coupling::GANGWAY, &joint);
        assert_eq!(train[0].coupling, 3, "a gangway which can't be there");
        toggle_coupling(&mut train, 0, Coupling::COUPLER, &joint);
        assert_eq!(train[0].coupling, 2);
        toggle_coupling(&mut train, 9, 1, &joint);
    }

    #[test]
    fn the_worst_comes_first() {
        let say = |level, text: &str| Notice {
            level,
            message: Message::plain(text),
        };
        let mut view = TrainView::default();
        view.report.notices = vec![say(Level::Note, "a"), say(Level::Fault, "b")];
        view.report.cars = vec![CarReport {
            notices: vec![say(Level::Warning, "c")],
            ..CarReport::default()
        }];
        let order: Vec<_> = notices(&view)
            .iter()
            .map(|(_, about, text)| (*about, text.en.clone()))
            .collect();
        assert_eq!(
            order,
            [
                (About::Train, "b".to_owned()),
                (About::Car(0), "c".to_owned()),
                (About::Train, "a".to_owned())
            ]
        );
        assert_eq!(worst_of_car(&view, 0), Some(Level::Warning));
        assert_eq!(worst_of_car(&view, 1), None);
        assert_eq!(worst_of_joint(&view, 0), None);
    }

    #[test]
    fn every_kind_has_its_shelf() {
        let series = |name: &str, kind| VehicleSeries {
            name: name.to_owned(),
            kind,
            count: 1,
            example: rsz_launcher_core::library::VehicleHit {
                id: String::new(),
                folder: String::new(),
                model: String::new(),
                kind,
                skin: rsz_launcher_core::library::SkinEntry::default(),
                rest: Vec::new(),
            },
        };
        let all = [
            series("a", VehicleKind::ElectricLocomotive),
            series("b", VehicleKind::Railcar),
            series("c", VehicleKind::Unknown),
        ];
        let on = |shelf: Shelf| {
            shelf
                .series(&all)
                .map(|series| series.name.as_str())
                .collect::<String>()
        };
        assert_eq!((on(Shelf::Electric), on(Shelf::Units)), ("a".into(), "b".into()));
        assert_eq!((on(Shelf::Others), on(Shelf::Steam)), ("c".into(), String::new()));
        let query = query(" coal ", Some(&all[1]), 60);
        assert_eq!((query.search.as_str(), query.skip), ("coal", 60));
        assert_eq!(query.kinds, [VehicleKind::Railcar]);
        assert!(query.on_rails);
    }

    #[test]
    fn nothing_goes_between_the_cars_of_a_unit() {
        let train = cars("aBCde");
        let to = [0, 1, 2, 3, 4, 5].map(|to| beside_units(&train, to));
        assert_eq!(to, [0, 1, 1, 4, 4, 5]);
    }
}
