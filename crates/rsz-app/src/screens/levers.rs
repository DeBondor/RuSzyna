// SPDX-License-Identifier: MPL-2.0
//! The handles of the desk and the pressures as slim rows, for who can't see the desk or doesn't know it yet, and the one line which
//! says where a handle is that was just moved.

use crate::screens::aid::number;
use crate::screens::panels::Panels;
use crate::ui::Ui;
use crate::world::running::facts::aid::AidFacts;
use crate::world::scene::DrivingScene;

/// With less than this in the main reservoir the train can't be braked and let go for long, bar: then it is worth telling.
const LITTLE_AIR: f64 = 5.5;
/// The most rows there are.
pub const MOST: usize = 7;
/// A handle which was moved is told of for so long after the last move, seconds.
const STAYS: f64 = 2.5;
/// A handle without notches has moved when it is somewhere else by so much.
const MOVED: f64 = 0.05;

/// The key of the name of something, and what there is to say of it.
pub type Row = (&'static str, String);

/// The handles there are, from left to right on the desk, each with where it stands.
fn places(driving: &DrivingScene, aid: Option<&AidFacts>) -> Vec<(&'static str, f64)> {
    let [main, second] = driving.throttle;
    [
        Some(("lever.direction", f64::from(driving.direction.signum()))),
        Some(("lever.throttle", f64::from(main) + f64::from(second) * 1000.0)),
        aid.and_then(|aid| aid.dynamic_brake)
            .map(|percent| ("lever.electric", f64::from(percent))),
        driving.brake_positions.map(|_| ("lever.brake", driving.brake)),
        driving
            .independent_brake
            .map(|brake| ("lever.independent", brake)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Which handle was moved last.
#[derive(Clone, Debug, Default)]
pub struct Moved {
    last: Vec<(&'static str, f64)>,
    now: Option<(&'static str, f64)>,
}

impl Moved {
    /// Looks at the handles after some seconds.
    pub fn follow(&mut self, driving: &DrivingScene, aid: Option<&AidFacts>, seconds: f64) {
        if let Some((_, left)) = &mut self.now {
            *left -= seconds;
        }
        self.now = self.now.filter(|(_, left)| *left > 0.0);
        let places = places(driving, aid);
        for (name, place) in &places {
            let before = self.last.iter().find(|(own, _)| own == name);
            if before.is_some_and(|(_, before)| (before - place).abs() >= MOVED) {
                self.now = Some((name, STAYS));
            }
        }
        // a handle which goes slowly is measured from where it was told of last
        for (name, place) in places {
            match self.last.iter_mut().find(|(own, _)| *own == name) {
                Some(kept) if (kept.1 - place).abs() >= MOVED => kept.1 = place,
                Some(_) => {}
                None => self.last.push((name, place)),
            }
        }
    }

    /// Nobody drives any more.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// The handle, and how long it is still told of, seconds.
    pub fn now(&self) -> Option<(&'static str, f64)> {
        self.now
    }
}

/// The handles with what they say.
pub fn handles(ui: &Ui, driving: &DrivingScene, aid: Option<&AidFacts>) -> Vec<Row> {
    let language = ui.language();
    let mut all = Vec::new();
    all.push((
        "lever.direction",
        ui.tr(match driving.direction.signum() {
            1 => "lever.forward",
            0 => "lever.neutral",
            _ => "lever.backward",
        }),
    ));
    let ([main, second], [most, most_second]) = (driving.throttle, driving.throttle_positions);
    let mut sign = if most == 100 {
        format!("{main} %")
    } else if most_second > 0 {
        format!("{main}/{second}")
    } else {
        main.to_string()
    };
    if aid.is_some_and(|aid| aid.holds_speed) {
        sign.push_str(" T");
    }
    all.push(("lever.throttle", sign.replace('-', "−")));
    if let Some(percent) = aid.and_then(|aid| aid.dynamic_brake) {
        all.push(("lever.electric", format!("{percent} %")));
    }
    if driving.brake_positions.is_some() {
        let is_whole = (driving.brake - driving.brake.round()).abs() < 0.05;
        all.push((
            "lever.brake",
            number(language, driving.brake, usize::from(!is_whole)),
        ));
    }
    if let Some(brake) = driving.independent_brake {
        all.push(("lever.independent", number(language, brake, 0)));
    }
    all
}

/// All the rows the player wants, the most important first, and no more than [`MOST`].
pub fn rows(ui: &Ui, panels: &Panels, driving: &DrivingScene, aid: Option<&AidFacts>) -> Vec<Row> {
    let language = ui.language();
    let mut all = Vec::new();
    if panels.levers {
        all = handles(ui, driving, aid);
    }
    if panels.pressures {
        let [pipe, cylinders, main] = driving.pressures;
        let bar = |value: f64| format!("{} bar", number(language, value, 2));
        all.push(("lever.pipe", bar(pipe)));
        all.push(("lever.cylinders", bar(cylinders)));
        if main < LITTLE_AIR {
            all.push(("lever.reservoir", bar(main)));
            // it is worth more than where the direction is
            if all.len() > MOST {
                all.remove(0);
            }
        }
    }
    if let Some(grade) = aid.and_then(|aid| aid.grade).filter(|_| panels.grade) {
        all.push(("lever.grade", format!("{} ‰", number(language, grade, 1))));
    }
    if let Some(aid) = aid.filter(|_| panels.engine) {
        let value = |value: f64, unit: &str| format!("{} {unit}", number(language, value, 0));
        all.extend(aid.voltage.map(|volts| ("engine.voltage", value(volts, "V"))));
        all.extend(aid.current.map(|amperes| ("engine.current", value(amperes, "A"))));
        all.extend(aid.force.map(|force| ("engine.force", value(force, "kN"))));
        all.push(("engine.battery", value(aid.battery, "V")));
    }
    all.truncate(MOST);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_launcher_core::text::Language;

    fn driving() -> DrivingScene {
        DrivingScene {
            direction: -1,
            throttle: [12, 1],
            throttle_positions: [43, 3],
            brake: 2.5,
            brake_positions: Some([-1.0, 6.0, 0.0]),
            independent_brake: Some(4.0),
            pressures: [4.35, 1.0, 8.0],
            ..DrivingScene::default()
        }
    }

    fn ui() -> Ui {
        let mut ui = Ui::default();
        ui.set_look(Language::Polish, 1.0, 0.65);
        ui
    }

    #[test]
    fn the_rows_say_where_the_handles_are() {
        let ui = ui();
        let of = |driving: &DrivingScene, aid: Option<&AidFacts>| -> Vec<String> {
            let rows = rows(&ui, &Panels::default(), driving, aid);
            rows.into_iter().map(|row| row.1).collect()
        };
        assert_eq!(
            of(&driving(), None),
            ["Tył", "12/1", "2,5", "4", "4,35 bar", "1,00 bar"]
        );
        let mut demand = driving();
        (demand.throttle, demand.throttle_positions) = ([45, 0], [100, 0]);
        demand.pressures[2] = 3.0;
        let aid = AidFacts {
            dynamic_brake: Some(30),
            holds_speed: true,
            grade: Some(-5.0),
            ..AidFacts::default()
        };
        let all = of(&demand, Some(&aid));
        assert_eq!(all.len(), MOST, "never more than one can take in");
        assert_eq!(all[..2], ["45 % T", "30 %"], "the direction makes room");
        assert_eq!(all[MOST - 1], "3,00 bar");
    }

    #[test]
    fn a_handle_is_told_of_while_it_moves_and_a_little_after() {
        let (mut moved, mut now) = (Moved::default(), driving());
        moved.follow(&now, None, 0.1);
        assert_eq!(moved.now(), None, "who sits down has moved nothing");
        now.throttle[0] = 13;
        moved.follow(&now, None, 0.1);
        assert_eq!(moved.now().map(|now| now.0), Some("lever.throttle"));
        moved.follow(&now, None, 2.4);
        assert!(moved.now().is_some());
        moved.follow(&now, None, 0.2);
        assert_eq!(moved.now(), None);
        // slowly, so that no single step is a move
        for _ in 0..4 {
            now.brake += 0.02;
            moved.follow(&now, None, 0.01);
        }
        assert_eq!(moved.now().map(|now| now.0), Some("lever.brake"));
        moved.forget();
        assert_eq!(moved.now(), None);
    }
}
